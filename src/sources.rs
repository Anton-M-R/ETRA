//! Read native bytes and snapshot selected JSON facts. Never import project code.

use crate::error::{Error, Result, ensure};
use crate::fields::{fields, object, string, strings, text};
use crate::json::{digest, fingerprint, parse};
use crate::kicad;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn relative(s: &str) -> Result<()> {
    ensure!(
        !s.is_empty()
            && !s.contains(['\\', '\0', ':'])
            && s.split('/').all(|c| !matches!(c, "" | "." | "..")
                && !c.eq_ignore_ascii_case(".git")
                && !c.eq_ignore_ascii_case(".engtrace")),
        "invalid",
        "Expected a relative project path: {s:?}"
    );
    Ok(())
}

pub fn path(root: &Path, name: &str) -> Result<PathBuf> {
    relative(name)?;
    let mut path = root.to_path_buf();
    for segment in name.split('/') {
        path.push(segment);
        ensure!(
            !path.is_symlink(),
            "symlink",
            "Symlink in source path: {name}"
        );
    }
    Ok(path)
}

fn globs<'a>(patterns: impl IntoIterator<Item = &'a str>) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        relative(pattern)?;
        let glob = GlobBuilder::new(pattern)
            .literal_separator(true)
            .build()
            .map_err(|e| Error::invalid(e.to_string()))?;
        builder.add(glob);
    }
    builder.build().map_err(|e| Error::invalid(e.to_string()))
}

pub struct Policy {
    pub(crate) name: String,
    include: GlobSet,
    ignore: GlobSet,
    roots: Vec<PathBuf>,
    ignored_trees: GlobSet,
    pub(crate) digest: String,
}

impl Policy {
    pub fn new(data: &Value) -> Result<Self> {
        fields(
            data,
            &["format", "name", "control", "ignore"],
            &["format", "name", "control"],
            "project",
        )?;
        ensure!(data["format"] == 1, "invalid", "Unsupported project format");
        string(&data["name"], "name")?;
        let control = strings(&data["control"], "control", true)?;
        let empty = json!([]);
        let ignore = strings(data.get("ignore").unwrap_or(&empty), "ignore", false)?;
        // Only the literal prefix can rule out a directory. A leading wildcard
        // gives an empty prefix, so discovery still visits the whole project.
        let roots = control
            .iter()
            .map(|pattern| {
                pattern
                    .split('/')
                    .take_while(|part| !part.contains(['*', '?', '[', '{']))
                    .collect()
            })
            .collect();
        Ok(Self {
            name: text(data, "name").to_owned(),
            digest: digest(&crate::json::encode(data)),
            include: globs(control)?,
            ignore: globs(ignore.iter().copied())?,
            roots,
            // An ignore such as "out/*" can still have controlled descendants.
            ignored_trees: globs(ignore.iter().filter_map(|s| s.strip_suffix("/**")))?,
        })
    }
    pub fn controls(&self, name: &str) -> bool {
        !name.split('/').any(|n| matches!(n, ".git" | ".engtrace"))
            && self.include.is_match(name)
            && !self.ignore.is_match(name)
    }
    pub fn inventory(&self, root: &Path) -> Result<BTreeSet<String>> {
        let mut pending = vec![root.to_path_buf()];
        let mut files = BTreeSet::new();
        while let Some(dir) = pending.pop() {
            let entries = fs::read_dir(&dir).map_err(|error| {
                let name = dir.strip_prefix(root).unwrap().display();
                Error::new("io", format!("Cannot inspect ./{name}: {error}"))
            })?;
            for entry in entries {
                let entry = entry?;
                if entry.file_name() == ".git" || entry.file_name() == ".engtrace" {
                    continue;
                }
                let absolute = entry.path();
                let name = absolute
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .ok_or_else(|| Error::invalid("Expected a UTF-8 project path"))?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    if !self.ignored_trees.is_match(&name)
                        && self.roots.iter().any(|prefix| {
                            prefix.starts_with(&name) || Path::new(&name).starts_with(prefix)
                        })
                    {
                        pending.push(absolute);
                    }
                } else if self.controls(&name) {
                    files.insert(name);
                } else if kind.is_symlink()
                    && !self.ignored_trees.is_match(&name)
                    && (self.controls(&format!("{name}/"))
                        || self.roots.iter().any(|prefix| prefix.starts_with(&name)))
                {
                    return Err(Error::new(
                        "symlink",
                        format!("Cannot inspect linked directory {name}"),
                    ));
                }
            }
        }
        Ok(files)
    }
}

pub const READ: crate::fields::Shape = crate::fields::Shape {
    allowed: &["format", "path", "pointer"],
    required: &["path"],
};

pub fn formats(kind: &str) -> &'static [&'static str] {
    if kind == "schematic" {
        &["json", "kicad"]
    } else {
        &["json"]
    }
}

pub fn files(spec: &Value) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for key in ["sources", "outputs"] {
        if let Some(value) = spec.get(key) {
            for s in strings(value, key, false)? {
                relative(s)?;
                ensure!(
                    out.insert(s.into()),
                    "invalid",
                    "Declare each file once: {s}"
                );
            }
        }
    }
    if let Some(read) = spec.get("read") {
        READ.check(read, "read")?;
        let name = string(&read["path"], "read.path")?;
        relative(name)?;
        ensure!(
            out.insert(name.to_owned()),
            "invalid",
            "Declare each file once: {name}"
        );
        if let Some(format) = read.get("format") {
            ensure!(
                formats(text(spec, "kind")).contains(&string(format, "read.format")?),
                "invalid",
                "Unsupported source format"
            );
        }
        if let Some(p) = read.get("pointer") {
            ensure!(
                read["format"] != "kicad"
                    && p.as_str()
                        .is_some_and(|s| s.is_empty() || s.starts_with('/')),
                "invalid",
                "Use a JSON pointer only with JSON sources"
            );
        }
    }
    Ok(out)
}

pub fn selection(raw: &[u8], read: &Value) -> Result<Value> {
    if read["format"] == "kicad" {
        return Ok(json!({"components":kicad::positions(raw)?}));
    }
    let pointer = text(read, "pointer");
    for part in pointer.split('~').skip(1) {
        ensure!(
            part.starts_with(['0', '1']),
            "invalid",
            "Invalid JSON pointer: {pointer}"
        );
    }
    let mut data = parse(raw)?;
    let selected = data
        .pointer_mut(pointer)
        .ok_or_else(|| Error::invalid(format!("Missing pointer: {pointer}")))?
        .take();
    ensure!(
        !object(&selected, "Selected data")?.is_empty(),
        "invalid",
        "Empty selected object"
    );
    Ok(selected)
}

pub fn effective(record: &Value) -> Result<Value> {
    let mut merged = object(&record["spec"], "spec")?.clone();
    ensure!(
        merged.contains_key("read") == record.get("snapshot").is_some(),
        "invalid",
        "Missing or unexpected snapshot"
    );
    if let Some(snapshot) = record.get("snapshot") {
        for (k, v) in object(snapshot, "snapshot")? {
            ensure!(
                !merged.contains_key(k)
                    && !matches!(
                        k.as_str(),
                        "id" | "kind" | "base" | "read" | "sources" | "outputs"
                    ),
                "invalid",
                "Source and record cannot both supply {k}"
            );
            merged.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(merged))
}

pub fn capture(root: &Path, spec: &Value) -> Result<Value> {
    let mut record = json!({"spec":spec,"hashes":{}});
    for name in files(spec)? {
        let p = path(root, &name)?;
        ensure!(p.is_file(), "missing", "Missing source: {name}");
        let hash = if name == text(&spec["read"], "path") {
            let raw = fs::read(p)?;
            record["snapshot"] = selection(&raw, &spec["read"])?;
            digest(&raw)
        } else {
            fingerprint(&p)?
        };
        record["hashes"][&name] = Value::String(hash);
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_bindings_preserve_ownership() {
        let read = json!({"path":"sizes.json","pointer":"/sizes/body~1lid"});
        let data = br#"{"sizes":{"body/lid":{"diameter":75}}}"#;
        let snapshot = selection(data, &read).unwrap();
        assert_eq!(snapshot, json!({"diameter":75}));
        let mut record = json!({"spec":{"read":read}, "snapshot":snapshot});
        assert_eq!(effective(&record).unwrap()["diameter"], 75);
        record["spec"]["diameter"] = json!(75);
        assert!(effective(&record).is_err());
        assert!(relative("../borrowed").is_err());
        assert!(relative(".git/HEAD").is_err());
    }
    #[test]
    fn policy_applies_at_the_root_and_in_nested_directories() {
        let policy=Policy::new(&json!({"name":"Example","format":1,"control":["**/*.kicad_sch","src/**"],"ignore":["src/output/**"]})).unwrap();
        for path in [
            "main.kicad_sch",
            "parts/front.kicad_sch",
            "src/board/main.c",
        ] {
            assert!(policy.controls(path));
        }
        for path in ["src/output/log", "src/.git/model.kicad_sch", "manual.md"] {
            assert!(!policy.controls(path));
        }
    }
}
