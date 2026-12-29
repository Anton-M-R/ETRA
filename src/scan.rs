//! Propose structure, ownership and gaps from existing files.
//!
//! The scan never writes, never starts a process and never follows a symlink.
//! Output includes paths, Markdown headings, imported field names and reader errors.
//! A fact comes from an existing reader or from literal text at a locator.
//! Everything under `inferred` comes from file names and needs confirmation.

use crate::error::{Result, ensure};
use crate::fields::names;
use crate::graph::Graph;
use crate::store::Store;
use crate::{checks, json, kicad, model, sources};
use clap::Args;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;

const MAX_GROUPS: usize = 24;
const MAX_PATHS: usize = 12;
const MAX_REFERENCES: usize = 6;
const MAX_FACTS: usize = 20;
const MAX_TABLES: usize = 4;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_READ_BYTES: u64 = 64 * 1024 * 1024;

const CLASSES: &[(&str, &[&str])] = &[
    (
        "software",
        &[
            "c", "h", "cc", "cpp", "hpp", "rs", "py", "sh", "js", "ts", "go", "java", "ino", "s",
            "ld",
        ],
    ),
    ("schematic", &["kicad_sch"]),
    ("pcb", &["kicad_pcb"]),
    (
        "mechanical",
        &[
            "step", "stp", "stl", "scad", "fcstd", "f3d", "sldprt", "dxf", "3mf",
        ],
    ),
    ("document", &["md", "txt", "rst", "adoc", "pdf"]),
    ("data", &["json", "xml", "yaml", "yml", "toml", "csv"]),
];
/// Classes that name a record kind. The other classes only describe files.
const KINDS: &[&str] = &[
    "software",
    "test",
    "schematic",
    "pcb",
    "mechanical",
    "interface",
    "evidence",
];
const TEXT: &[&str] = &["software", "test", "document", "data"];
const TABLES: [(&str, &str); 2] = [("parameters", "interface"), ("components", "schematic")];

#[derive(Args)]
pub struct Scan {
    /// Project-relative files or directories. Omit them to scan the whole project.
    paths: Vec<String>,
    /// Stop the inventory after this many files. Unvisited directories are reported.
    #[arg(long, default_value_t = 20000, value_parser = clap::value_parser!(u32).range(1..=1_000_000))]
    max_files: u32,
}

#[derive(Default)]
struct Walk {
    files: Vec<String>,
    symlinks: u64,
    hidden: u64,
    nested: BTreeSet<String>,
    unvisited: BTreeSet<String>,
    unreadable: BTreeSet<String>,
}

/// Each bound file with the working records that bind it.
type Owners = BTreeMap<String, BTreeSet<String>>;

struct Reference {
    from: String,
    line: usize,
    target: String,
    by_name: bool,
}

fn extension(name: &str) -> String {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_ascii_lowercase())
}

fn directory(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// A lead from the file name alone. It establishes nothing about the content.
fn classify(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let mut parts: Vec<&str> = lower.split('/').collect();
    let file = parts.pop().unwrap_or_default();
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let within = |words: &[&str]| parts.iter().any(|part| words.contains(part));
    if ext == "log" || within(&["results", "reports", "logs", "evidence", "measurements"]) {
        return "evidence";
    }
    let class = CLASSES
        .iter()
        .find(|(_, extensions)| extensions.contains(&ext))
        .map_or("other", |row| row.0);
    if class == "software"
        && (within(&["test", "tests", "check", "checks"])
            || matches!(stem, "check" | "replay" | "test" | "verify")
            || stem.starts_with("check_")
            || stem.starts_with("test_")
            || stem.ends_with("_test"))
    {
        return "test";
    }
    class
}

/// A directory with its own Git or register data is a separate project.
fn marked(root: &Path, dir: &str) -> bool {
    [".git", ".engtrace"]
        .iter()
        .any(|mark| root.join(dir).join(mark).symlink_metadata().is_ok())
}

/// The outermost separate project that contains this path.
fn enclosing(root: &Path, name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split('/').collect();
    (1..=parts.len())
        .map(|n| parts[..n].join("/"))
        .find(|dir| marked(root, dir))
}

fn label(dir: &str) -> String {
    if dir.is_empty() { "." } else { dir }.to_owned()
}

/// Breadth first in name order, so a deep tree cannot starve the top level.
fn walk(root: &Path, scope: &[String], limit: usize) -> Walk {
    let mut found = Walk::default();
    let mut listed = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut pending = VecDeque::new();
    for name in scope {
        if name == "." {
            pending.push_back(String::new());
        } else if let Some(project) = enclosing(root, name) {
            found.nested.insert(project);
        } else if root.join(name).is_dir() {
            pending.push_back(name.clone());
        } else if found.files.len() >= limit {
            found.unvisited.insert(label(directory(name)));
        } else if listed.insert(name.clone()) {
            found.files.push(name.clone());
        }
    }
    while let Some(dir) = pending.pop_front() {
        if !visited.insert(dir.clone()) {
            continue;
        }
        if found.files.len() >= limit {
            found.unvisited.insert(label(&dir));
            continue;
        }
        let Ok(entries) = fs::read_dir(root.join(&dir)) else {
            found.unreadable.insert(label(&dir));
            continue;
        };
        let mut rows = Vec::new();
        for entry in entries {
            let Ok(entry) = entry else {
                found.unreadable.insert(label(&dir));
                continue;
            };
            match (entry.file_name().into_string(), entry.file_type()) {
                (Ok(name), Ok(kind)) => rows.push((name, kind)),
                _ => {
                    found.unreadable.insert(label(&dir));
                }
            }
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        for (file, kind) in rows {
            if file == ".git" || file == ".engtrace" {
                continue;
            }
            if kind.is_symlink() {
                found.symlinks += 1;
                continue;
            }
            if file.starts_with('.') {
                found.hidden += 1;
                continue;
            }
            let name = if dir.is_empty() {
                file
            } else {
                format!("{dir}/{file}")
            };
            if kind.is_dir() {
                if marked(root, &name) {
                    found.nested.insert(name);
                } else {
                    pending.push_back(name);
                }
            } else if kind.is_file() {
                if found.files.len() >= limit {
                    found.unvisited.insert(label(&dir));
                    break;
                }
                if listed.insert(name.clone()) {
                    found.files.push(name);
                }
            }
        }
    }
    found
}

/// Resolve a mention against a directory. A path above the project gives nothing.
fn normal(dir: &str, token: &str) -> Option<String> {
    if token.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in dir.split('/').chain(token.split('/')) {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop()?;
            }
            part if part.starts_with('.') => return None,
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Ask the existing reader and validator whether a record could import this object.
fn probe(kind: &str, name: &str, pointer: &str, raw: &[u8]) -> Result<Value> {
    let mut read = json!({"path":name});
    if !pointer.is_empty() {
        read["pointer"] = json!(pointer);
    }
    let snapshot = sources::selection(raw, &read)?;
    let imports: Vec<&String> = snapshot
        .as_object()
        .into_iter()
        .flat_map(|o| o.keys())
        .collect();
    let spec = json!({"id":"probe","kind":kind,"title":"Probe","read":read});
    let record = json!({"spec":spec,"snapshot":snapshot});
    model::validate(&sources::effective(&record)?)?;
    Ok(json!({"path":name,"kind":kind,"read":read,"imports":imports}))
}

/// Objects near the top of a JSON file that hold a parameter or component table.
fn tables(value: &Value, pointer: &str, depth: usize, found: &mut Vec<(String, &'static str)>) {
    let Some(object) = value.as_object() else {
        return;
    };
    for (key, kind) in TABLES {
        if object.contains_key(key) {
            found.push((pointer.to_owned(), kind));
        }
    }
    if depth == 2 {
        return;
    }
    for (key, child) in object {
        if TABLES.iter().all(|row| row.0 != key) {
            let escaped = key.replace('~', "~0").replace('/', "~1");
            tables(child, &format!("{pointer}/{escaped}"), depth + 1, found);
        }
    }
}

fn clip(text: &str, length: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(length)
        .collect()
}

/// Markdown headings that name a decision. A decision log directory holds one per file.
fn decisions(name: &str, text: &str, found: &mut Vec<Value>) {
    let log = directory(name)
        .to_ascii_lowercase()
        .split('/')
        .any(|part| matches!(part, "adr" | "adrs" | "decisions"));
    let decision_list = matches!(
        name.rsplit('/')
            .next()
            .unwrap()
            .to_ascii_lowercase()
            .as_str(),
        "decisions.md" | "decision-log.md"
    );
    let mut fenced = false;
    let mut first = true;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim_start();
        if line.starts_with("```") || line.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        let level = line.bytes().take_while(|b| *b == b'#').count();
        if fenced || !(1..=6).contains(&level) || !line[level..].starts_with(' ') {
            continue;
        }
        let title = line[level..].trim().trim_end_matches('#').trim_end();
        let lower = title.to_lowercase();
        let named = lower.contains("decision")
            || lower
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word == "adr");
        if named || (log && first) || (decision_list && level == 2) {
            found.push(json!({"path":name,"line":index + 1,"title":clip(title, 80)}));
        }
        first = false;
    }
}

fn generated_marker(text: &str) -> Option<usize> {
    let marks = [
        "do not edit",
        "generated by",
        "autogenerated",
        "auto-generated",
    ];
    text.lines()
        .take(5)
        .position(|line| {
            let line = line.to_ascii_lowercase();
            marks.iter().any(|mark| line.contains(mark))
        })
        .map(|index| index + 1)
}

/// Put a bounded list under `key`. Report the remainder under `key_more`.
fn capped(target: &mut Value, key: &str, mut rows: Vec<Value>, limit: usize) {
    if rows.len() > limit {
        target[format!("{key}_more")] = json!(rows.len() - limit);
        rows.truncate(limit);
    }
    target[key] = Value::Array(rows);
}

fn gap<T: Into<Value>>(
    priority: &str,
    code: &str,
    message: &str,
    paths: impl IntoIterator<Item = T>,
) -> Option<Value> {
    let paths: Vec<Value> = paths.into_iter().map(Into::into).collect();
    if paths.is_empty() {
        return None;
    }
    let mut row = json!({"priority":priority,"code":code,"message":message});
    capped(&mut row, "paths", paths, MAX_PATHS);
    Some(row)
}

fn question(kind: &str) -> &'static str {
    match kind {
        "software" => "Which requirement or chosen proposal does this code implement?",
        "test" => {
            "Which requirement does this check, in which mode, and which exact design revisions are its subjects?"
        }
        "schematic" => {
            "Which circuit proposal does this implement, and does the export match the editable sheets?"
        }
        "interface" => {
            "Do these values define a shared interface, or the limits of one requirement?"
        }
        "evidence" => "Which recorded test and exact subject revisions produced these results?",
        _ => {
            "Which requirement or interface drives this design, and is each file a controlling source or an export?"
        }
    }
}

struct Content {
    classes: BTreeMap<String, &'static str>,
    bindings: Vec<Value>,
    rejected: Vec<Value>,
    decisions: Vec<Value>,
    generated: BTreeMap<String, usize>,
    references: Vec<Reference>,
    unread: u64,
}

impl Content {
    /// Read bounded text files once. Owned files only contribute their mentions.
    fn read(root: &Path, files: &[String], owners: &Owners, narrow: bool) -> Self {
        let mut content = Self {
            classes: files.iter().map(|f| (f.clone(), classify(f))).collect(),
            bindings: Vec::new(),
            rejected: Vec::new(),
            decisions: Vec::new(),
            generated: BTreeMap::new(),
            references: Vec::new(),
            unread: 0,
        };
        // A bare file name is a lead only when one scanned file has that name.
        let mut unique = BTreeMap::<&str, Option<&str>>::new();
        for name in files {
            let file = name.rsplit('/').next().unwrap_or(name);
            unique
                .entry(file)
                .and_modify(|path| *path = None)
                .or_insert(Some(name));
        }
        let mut budget = MAX_READ_BYTES;
        for name in files {
            let ext = extension(name);
            if !TEXT.contains(&content.classes[name]) || ext == "pdf" {
                continue;
            }
            let text = sources::path(root, name)
                .ok()
                .filter(|path| {
                    path.symlink_metadata().is_ok_and(|data| {
                        data.is_file() && data.len() <= MAX_FILE_BYTES.min(budget)
                    })
                })
                .and_then(|path| fs::read(path).ok())
                .and_then(|raw| String::from_utf8(raw).ok());
            let Some(text) = text else {
                content.unread += 1;
                continue;
            };
            budget -= text.len() as u64;
            if !owners.contains_key(name) {
                content.facts(name, &ext, &text);
            }
            content.mentions(root, name, &text, &unique, narrow);
        }
        content
    }

    fn facts(&mut self, name: &str, ext: &str, text: &str) {
        let raw = text.as_bytes();
        let mut found = Vec::new();
        if ext == "json"
            && let Ok(value) = json::parse(raw)
        {
            tables(&value, "", 0, &mut found);
        }
        for (pointer, kind) in found.into_iter().take(MAX_TABLES) {
            match probe(kind, name, &pointer, raw) {
                Ok(binding) => {
                    self.classes.insert(name.to_owned(), kind);
                    self.bindings.push(binding);
                }
                Err(error) => self.rejected.push(
                    json!({"path":name,"pointer":pointer,"reason":clip(&error.message, 160)}),
                ),
            }
        }
        if ext == "xml" && kicad::positions(raw).is_ok() {
            self.classes.insert(name.to_owned(), "schematic");
            self.bindings.push(json!({"path":name,"kind":"schematic",
                "read":{"format":"kicad","path":name},"imports":["components"]}));
        }
        if ext == "md" {
            decisions(name, text, &mut self.decisions);
        }
        if let Some(line) = generated_marker(text) {
            self.generated.insert(name.to_owned(), line);
        }
    }

    /// Literal mentions of other project files, with the line of the first one.
    fn mentions(
        &mut self,
        root: &Path,
        name: &str,
        text: &str,
        unique: &BTreeMap<&str, Option<&str>>,
        narrow: bool,
    ) {
        let on_disk = |path: &String| {
            sources::path(root, path).is_ok_and(|file| file.is_file())
                && enclosing(root, path).is_none()
        };
        let mut tried = BTreeSet::new();
        let mut targets = BTreeSet::new();
        for (index, line) in text.lines().enumerate() {
            let words = line
                .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '-')))
                .map(|word| word.trim_end_matches('.'));
            for word in words {
                if word.len() < 3 || !word.contains(['.', '/']) || !tried.insert(word) {
                    continue;
                }
                let places = [normal(directory(name), word), normal("", word)];
                let scanned = |path: &&String| self.classes.contains_key(*path);
                let by_path = places.iter().flatten().find(scanned);
                let by_name = (by_path.is_none() && !word.contains('/'))
                    .then(|| unique.get(word).copied().flatten())
                    .flatten();
                let target = match (by_path, by_name) {
                    (Some(path), _) => Some(path.clone()),
                    (None, Some(path)) => Some(path.to_owned()),
                    (None, None) if narrow => {
                        places.iter().flatten().find(|path| on_disk(path)).cloned()
                    }
                    _ => None,
                };
                if let Some(target) = target
                    && target != name
                    && targets.insert(target.clone())
                {
                    self.references.push(Reference {
                        from: name.to_owned(),
                        line: index + 1,
                        target,
                        by_name: by_name.is_some(),
                    });
                }
            }
        }
    }
}

/// The directory and every ancestor below the project root, outermost first.
fn ancestors(dir: &str) -> impl Iterator<Item = &str> {
    dir.match_indices('/')
        .map(|(end, _)| &dir[..end])
        .chain([dir])
}

/// A subtree that holds one kind of design file is one group. A mixed directory
/// keeps one group per type. Directories below one depth then merge until the
/// list is short.
fn groups<'a>(
    classes: &'a BTreeMap<String, &'static str>,
) -> (usize, bool, BTreeMap<&'a str, (String, &'static str)>) {
    let mut kinds = BTreeMap::<&str, BTreeSet<&str>>::new();
    for (name, class) in classes {
        if KINDS.contains(class) {
            for dir in ancestors(directory(name)) {
                kinds.entry(dir).or_default().insert(class);
            }
        }
    }
    let home = |name: &'a str, class: &str| {
        let single = |dir: &&str| kinds.get(dir).is_none_or(|k| k.iter().all(|k| *k == class));
        let dir = directory(name);
        ancestors(dir).find(single).unwrap_or(dir)
    };
    let homes: Vec<(&str, &str, &'static str)> = classes
        .iter()
        .map(|(name, class)| (name.as_str(), home(name, class), *class))
        .collect();
    let depth = |dir: &str| dir.split('/').filter(|part| !part.is_empty()).count();
    let deepest = homes.iter().map(|row| depth(row.1)).max().unwrap_or(0);
    let at = |level: usize| -> BTreeMap<&'a str, (String, &'static str)> {
        homes
            .iter()
            .map(|(name, dir, class)| {
                let dirs: Vec<&str> = dir.split('/').take(level).collect();
                (*name, (label(&dirs.join("/")), *class))
            })
            .collect()
    };
    let mut level = deepest;
    loop {
        let grouped = at(level);
        let count = grouped.values().collect::<BTreeSet<_>>().len();
        if count <= MAX_GROUPS || level == 0 {
            return (level, level < deepest, grouped);
        }
        level -= 1;
    }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

impl Scan {
    fn scope(&self, root: &Path) -> Result<Vec<String>> {
        let mut scope = Vec::new();
        for given in &self.paths {
            let name = given.strip_suffix('/').unwrap_or(given);
            if name != "." {
                ensure!(
                    sources::path(root, name)?.symlink_metadata().is_ok(),
                    "missing",
                    "No such project path: {name}"
                );
            }
            scope.push(name.to_owned());
        }
        if scope.is_empty() {
            scope.push(".".to_owned());
        }
        Ok(scope)
    }

    pub fn read(&self, root: &Path) -> Result<Value> {
        let scope = self.scope(root)?;
        let store = if root.join(".engtrace").symlink_metadata().is_ok() {
            Some(Store::load(root)?)
        } else {
            None
        };
        // The working check is the one definition of an owner.
        let mut owners = Owners::new();
        if let Some(store) = &store {
            let graph = Graph::working(store, &mut vec![])?;
            for pin in checks::owner_pins(&graph) {
                for file in store.records[&pin]["hashes"].as_object().unwrap().keys() {
                    owners.entry(file.clone()).or_default().insert(pin.clone());
                }
            }
        }
        let controls = |name: &str| store.as_ref().is_some_and(|s| s.policy.controls(name));
        let found = walk(root, &scope, self.max_files as usize);
        let narrow = scope.iter().any(|name| name != ".");
        let content = Content::read(root, &found.files, &owners, narrow);
        let classes = &content.classes;
        let fresh = |name: &str| !owners.contains_key(name);
        let (level, merged, group_of) = groups(classes);

        let mut members = BTreeMap::<&(String, &str), Vec<&str>>::new();
        for (name, group) in &group_of {
            members.entry(group).or_default().push(name);
        }
        let mut outgoing = BTreeMap::<&(String, &str), Vec<&Reference>>::new();
        let mut mentioned = BTreeMap::<&str, BTreeSet<&str>>::new();
        for reference in &content.references {
            mentioned
                .entry(&reference.from)
                .or_default()
                .insert(&reference.target);
            let from = &group_of[reference.from.as_str()];
            if group_of.get(reference.target.as_str()) != Some(from) {
                outgoing.entry(from).or_default().push(reference);
            }
        }

        let mut rows = Vec::new();
        let mut globs = BTreeSet::new();
        for (group, files) in &members {
            let (path, class) = group;
            let open: Vec<&str> = files.iter().copied().filter(|f| fresh(f)).collect();
            let mut row = json!({"path":path,"type":class,"files":files.len()});
            if store.is_some() {
                let uncovered = open.iter().filter(|f| controls(f)).count();
                row["state"] = json!({"owned":files.len() - open.len(),"uncovered":uncovered,
                    "outside":open.len() - uncovered});
                let pins: BTreeSet<_> = files
                    .iter()
                    .filter_map(|f| owners.get(*f))
                    .flatten()
                    .collect();
                if !pins.is_empty() {
                    capped(
                        &mut row,
                        "owners",
                        pins.into_iter().map(|p| json!(p)).collect(),
                        MAX_PATHS,
                    );
                }
            }
            if let Some(references) = outgoing.get(group) {
                let references = references
                    .iter()
                    .map(|r| {
                        json!({"path":r.from,"line":r.line,"target":r.target,
                            "match":if r.by_name { "name" } else { "path" }})
                    })
                    .collect();
                capped(&mut row, "references", references, MAX_REFERENCES);
            }
            if KINDS.contains(class) && !open.is_empty() {
                row["inferred"] = inferred(class, &open, &content)?;
            }
            if store.is_none()
                && !open.is_empty()
                && ((KINDS.contains(class) && *class != "evidence")
                    || (*class == "document"
                        && content
                            .decisions
                            .iter()
                            .any(|d| open.iter().any(|f| d["path"] == *f))))
            {
                // Root files get one pattern per extension. A subtree gets one pattern.
                let patterns: BTreeSet<String> = if path == "." {
                    open.iter().map(|f| format!("*.{}", extension(f))).collect()
                } else {
                    [format!("{path}/**")].into()
                };
                for pattern in patterns {
                    let policy = json!({"name":"NAME","format":1,"control":[pattern]});
                    if sources::Policy::new(&policy)
                        .is_ok_and(|p| open.iter().any(|f| p.controls(f)))
                    {
                        globs.insert(pattern);
                    }
                }
            }
            // A draft already names every file without an owner.
            if row["inferred"]["draft"].is_null() {
                let paths = open.iter().map(|f| json!(f)).collect();
                capped(&mut row, "paths", paths, MAX_PATHS);
            }
            rows.push(row);
        }

        let mut facts = json!({});
        capped(&mut facts, "bindings", content.bindings.clone(), MAX_FACTS);
        capped(&mut facts, "rejected", content.rejected.clone(), MAX_FACTS);
        capped(
            &mut facts,
            "decisions",
            content.decisions.clone(),
            MAX_FACTS,
        );
        let generated = content
            .generated
            .iter()
            .map(|(path, line)| json!({"path":path,"line":line}))
            .collect();
        capped(&mut facts, "generated", generated, MAX_FACTS);

        let mut gaps = Vec::new();
        if found.files.is_empty() {
            let message = if store.is_some() {
                "No files in scope."
            } else {
                "No files in scope. Agree on the product, its first need and where the native files will live. Scan proposes no scope for an empty tree."
            };
            gaps.push(json!({"priority":"high","code":"empty","message":message}));
        } else if store.is_none() {
            gaps.push(json!({"priority":"high","code":"no-register",
                "message":"No register here. Agree on the controlled scope before init. Scan saved nothing."}));
        }
        let exported: BTreeSet<&str> = content
            .bindings
            .iter()
            .filter(|b| b["read"]["format"] == "kicad")
            .filter_map(|b| b["path"].as_str())
            .chain(
                owners
                    .keys()
                    .map(String::as_str)
                    .filter(|f| extension(f) == "xml"),
            )
            .map(directory)
            .collect();
        let paths = |rows: &[Value]| -> BTreeSet<String> {
            rows.iter()
                .filter_map(|row| row["path"].as_str())
                .map(String::from)
                .collect()
        };
        let unprotected = content
            .references
            .iter()
            .filter(|r| controls(&r.from) || !fresh(&r.from))
            .map(|r| r.target.as_str())
            .filter(|t| fresh(t) && !controls(t))
            .collect::<BTreeSet<_>>();
        gaps.extend(
            [
                gap(
                    "high",
                    "uncovered",
                    "Controlled files without an owner. Bind each in a record, or defer known legacy files with check --incremental.",
                    classes.keys().filter(|f| fresh(f) && controls(f)).cloned(),
                ),
                gap(
                    "high",
                    "outside",
                    "Controlled work mentions these files outside control. A change to them stays invisible to check. Bind them or extend control.",
                    unprotected.iter().copied(),
                ),
                gap(
                    "high",
                    "netlist-missing",
                    "Schematic sheets without an importable netlist in the same directory. Export one with kicad-cli sch export netlist --format kicadxml and bind it with read.",
                    classes
                        .keys()
                        .filter(|f| extension(f) == "kicad_sch" && fresh(f))
                        .filter(|f| !exported.contains(directory(f)))
                        .cloned(),
                ),
                gap(
                    "medium",
                    "inputs",
                    "Code or tests mention these data files, and no draft binds them. Bind each in sources of the record that reads it. Do not copy the values.",
                    content
                        .references
                        .iter()
                        .filter(|r| KINDS.contains(&classes[&r.from]))
                        .map(|r| r.target.as_str())
                        .filter(|t| matches!(classes.get(*t), Some(&"data" | &"other")))
                        .filter(|t| fresh(t) && !unprotected.contains(t))
                        .collect::<BTreeSet<_>>(),
                ),
                gap(
                    "medium",
                    "read-rejected",
                    "The existing reader rejects these tables. Bind the file in sources, or agree on a format change with its owner. Do not copy the values.",
                    paths(&content.rejected),
                ),
                gap(
                    "medium",
                    "generated",
                    "Files with a generated marker. Bind each in outputs of the record that owns its generator and inputs. Scan cannot identify the generator.",
                    content.generated.keys().cloned(),
                ),
                gap(
                    "medium",
                    "decisions",
                    "Decision headings in files without an owner. Scan cannot tell which are current, approved or complete.",
                    paths(&content.decisions),
                ),
                gap(
                    "medium",
                    "unscanned",
                    "Scanned files mention these files outside the requested paths. Scan them before you propose ownership.",
                    content
                        .references
                        .iter()
                        .map(|r| r.target.as_str())
                        .filter(|t| !classes.contains_key(*t))
                        .collect::<BTreeSet<_>>(),
                ),
            ]
            .into_iter()
            .flatten(),
        );

        let mut omitted = json!({"symlinks":found.symlinks,"hidden":found.hidden,
            "unread":content.unread});
        for (key, dirs) in [
            ("nested_projects", &found.nested),
            ("unvisited", &found.unvisited),
            ("unreadable", &found.unreadable),
        ] {
            let dirs = dirs.iter().map(|d| json!(d)).collect();
            capped(&mut omitted, key, dirs, MAX_PATHS);
        }
        if merged {
            omitted["merged_below"] = json!(level);
        }

        let mut next = Vec::new();
        let index = mentioned
            .iter()
            .filter(|(from, targets)| classes[**from] == "document" && targets.len() >= 3)
            .max_by_key(|(from, targets)| (targets.len(), std::cmp::Reverse(**from)));
        if let Some((from, targets)) = index {
            next.push(format!(
                "Read {from} first. It mentions {} other project files.",
                targets.len()
            ));
        }
        if store.is_some() {
            next.push("Complete one draft with the fields in needs. Validate it with engtrace save FILE --dry-run.".to_owned());
            next.push("engtrace check --incremental --base BASE".to_owned());
        } else if globs.is_empty() {
            next.push("engtrace schema need".to_owned());
            next.push("engtrace init --name NAME --control GLOB".to_owned());
        } else {
            // A pattern for a whole subtree already covers the patterns below it.
            let covered = |pattern: &&String| {
                ancestors(directory(pattern))
                    .map(|dir| format!("{dir}/**"))
                    .any(|wide| wide != **pattern && globs.contains(&wide))
            };
            let control: Vec<_> = globs
                .iter()
                .filter(|pattern| !covered(pattern))
                .map(|pattern| format!("--control {}", quote(pattern)))
                .collect();
            next.push(format!(
                "Confirm the scope, then run: engtrace init --name NAME {}",
                control.join(" ")
            ));
            next.push(
                "After init, scan again and complete one draft with the fields in needs."
                    .to_owned(),
            );
        }

        Ok(json!({
            "note":"Facts come from existing readers and literal text at a locator. Types, inferred items and next steps come from file names and mentions. Confirm them before you save. Scan claims no authority, approval, test adequacy or complete dependencies.",
            "register":store.as_ref().map(|s| json!({"name":s.policy.name,"records":s.heads.len()})),
            "scope":scope,
            "files":found.files.len(),
            "groups":rows,
            "facts":facts,
            "gaps":gaps,
            "omitted":omitted,
            "next":next,
        }))
    }
}

/// A partial record for the files of one group that have no owner.
fn inferred(kind: &str, open: &[&str], content: &Content) -> Result<Value> {
    let reads: Vec<&Value> = content
        .bindings
        .iter()
        .filter(|b| b["kind"] == kind && open.iter().any(|f| b["path"] == *f))
        .collect();
    let mut confirm = vec![question(kind).to_owned()];
    // One record imports one object and names a bounded list of files.
    let split = if open.len() > MAX_PATHS {
        Some(format!(
            "{} files. Scan a narrower PATH to split the ownership, or control them and defer with check --incremental.",
            open.len()
        ))
    } else if reads.len() > 1 {
        Some(format!(
            "{} importable objects. Give each one its own record with the read from facts.bindings.",
            reads.len()
        ))
    } else {
        None
    };
    if let Some(reason) = split {
        confirm.push(reason);
        return Ok(json!({"kind":kind,"confirm":confirm}));
    }
    let mut out = json!({"kind":kind});
    let mut draft = json!({"kind":kind});
    let mut bound = None;
    if let [binding] = reads[..] {
        draft["read"] = binding["read"].clone();
        bound = binding["path"].as_str();
    }
    let (outputs, inputs): (Vec<&str>, Vec<&str>) =
        open.iter().filter(|f| Some(**f) != bound).partition(|f| {
            content.generated.contains_key(**f)
                || directory(f)
                    .split('/')
                    .any(|dir| dir.eq_ignore_ascii_case("generated"))
        });
    if !inputs.is_empty() {
        draft["sources"] = json!(inputs);
    }
    if !outputs.is_empty() {
        draft["outputs"] = json!(outputs);
        confirm.push("A marker or directory suggests generated files. Keep outputs here only if this record also owns the generator and its inputs.".to_owned());
    }
    let required = model::schema(Some(kind))?;
    out["needs"] = names(&required, "required")
        .filter(|field| draft.get(field).is_none())
        .collect();
    out["draft"] = draft;
    out["confirm"] = json!(confirm);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_resolve_inside_the_project_only() {
        assert_eq!(normal("a/b", "../c.h").as_deref(), Some("a/c.h"));
        assert_eq!(normal("", "./docs/x.md").as_deref(), Some("docs/x.md"));
        assert_eq!(normal("a", "../../etc/passwd"), None);
    }

    #[test]
    fn names_give_only_a_lead() {
        for (name, class) in [
            ("firmware/main.c", "software"),
            ("checks/host.c", "test"),
            ("tools/test_gain.py", "test"),
            ("cad/Concept.FCStd", "mechanical"),
            ("bench/results/run1.csv", "evidence"),
            ("Makefile", "other"),
        ] {
            assert_eq!(classify(name), class, "{name}");
        }
    }
}
