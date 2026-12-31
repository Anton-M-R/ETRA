//! Never give Git the input work tree, its config, hooks, attributes or path names.
//! Compare opaque index IDs to raw blob IDs from numbered files in a private directory.
use super::scan::regular;
use crate::{Project, STAGING};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn head(dir: &Path) -> Result<String> {
    let read = |name: &str| -> Result<String> {
        let mut s = String::new();
        regular(dir, name)?
            .take(4 * 1024 * 1024)
            .read_to_string(&mut s)?;
        Ok(s.trim().to_owned())
    };
    let head = read(".git/HEAD")?;
    let id = if let Some(r) = head.strip_prefix("ref: ") {
        ensure!(r.starts_with("refs/"), "unsupported Git ref");
        if let Ok(id) = read(&format!(".git/{r}")) {
            id
        } else {
            let packed = read(".git/packed-refs")?;
            packed
                .lines()
                .find_map(|s| {
                    s.split_once(' ')
                        .filter(|(_, name)| *name == r)
                        .map(|(id, _)| id.to_owned())
                })
                .context("unresolved HEAD")?
        }
    } else {
        head
    };
    ensure!(
        matches!(id.len(), 40 | 64) && id.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid Git object ID"
    );
    Ok(id)
}

fn run(stage: &Path, args: &[&str], stdin: Stdio) -> Result<Vec<u8>> {
    let output = Command::new("/usr/bin/git")
        .current_dir(stage)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .stdin(stdin)
        .output()?;
    ensure!(
        output.status.success(),
        "Git index reader unavailable or unsupported index"
    );
    Ok(output.stdout)
}

// Only open a loose commit by its hexadecimal ID. Never read project configuration,
// alternates or packed-object redirects. A packed HEAD leaves staged status unknown.
fn staged(dir: &Path, stage: &Path) -> Result<bool> {
    let commit = head(dir)?;
    ensure!(commit.len() == 40, "unsupported index format");
    let relative = format!(".git/objects/{}/{}", &commit[..2], &commit[2..]);
    let input = regular(dir, &relative)?;
    let dest = stage.join(&relative);
    fs::create_dir_all(dest.parent().unwrap())?;
    io::copy(&mut &input, &mut File::create_new(dest)?)?;
    let data = run(stage, &["cat-file", "commit", &commit], Stdio::null())?;
    let tree = data
        .split(|b| *b == b'\n')
        .next()
        .unwrap_or_default()
        .strip_prefix(b"tree ")
        .context("invalid commit")?;
    let index = run(stage, &["write-tree", "--missing-ok"], Stdio::null())?;
    Ok(tree != index.trim_ascii())
}

fn changes(
    project: &Project,
    dir: &Path,
    prefix: &str,
    entries: &BTreeMap<String, Value>,
    excluded: &[Value],
    result: &mut Value,
) -> Result<Vec<Value>> {
    let tmp = tempfile::tempdir_in(project.root.join(STAGING))?;
    let stage = tmp.path();
    fs::create_dir_all(stage.join(".git/refs"))?;
    fs::create_dir(stage.join(".git/objects"))?;
    fs::write(stage.join(".git/HEAD"), b"ref: refs/heads/inventory\n")?;
    io::copy(
        &mut regular(dir, ".git/index")?,
        &mut File::create_new(stage.join(".git/index"))?,
    )?;
    if let Ok(changed) = staged(dir, stage) {
        result["staged"] = json!(changed);
    }
    let list = run(stage, &["ls-files", "--stage", "-z"], Stdio::null())?;
    let mut tracked = BTreeSet::new();
    let mut compare = Vec::new();
    let mut changes = Vec::new();
    let mut names = tempfile::tempfile_in(stage)?;
    for line in std::str::from_utf8(&list)?.split_terminator('\0') {
        let (header, name) = line.split_once('\t').context("Git index entry")?;
        let path = format!("{prefix}{name}");
        tracked.insert(path.clone());
        let mut parts = header.split_whitespace();
        let mode = parts.next().context("Git mode")?;
        let oid = parts.next().context("Git blob")?;
        if parts.next() != Some("0") || !matches!(mode, "100755" | "100644") {
            changes.push(json!({"path":path,"kind":"unresolved","mode":mode,"object":oid}));
        } else if let Some(item) = entries.get(&path).filter(|e| e["kind"] == "file") {
            let n = compare.len();
            let input = regular(dir, name)?;
            io::copy(
                &mut &input,
                &mut File::create_new(stage.join(n.to_string()))?,
            )?;
            writeln!(names, "{n}")?;
            compare.push((
                path,
                oid,
                (mode == "100755") != (item["execute"].as_u64().unwrap() & 0o100 != 0),
            ));
        } else {
            let kind = if entries.contains_key(&path)
                || excluded.iter().any(|e| {
                    e["path"]
                        .as_str()
                        .is_some_and(|p| Path::new(&path).starts_with(p))
                }) {
                "unavailable"
            } else {
                "removed"
            };
            changes.push(json!({"path":path,"kind":kind,"index":oid}));
        }
    }
    names.rewind()?;
    let hashes = run(
        stage,
        &["hash-object", "--no-filters", "--stdin-paths"],
        names.into(),
    )?;
    let hashes = std::str::from_utf8(&hashes)?;
    ensure!(hashes.lines().count() == compare.len(), "short Git reply");
    for ((path, oid, mode), actual) in compare.into_iter().zip(hashes.lines()) {
        if mode || actual != oid {
            changes.push(json!({"path":path,"kind":"modified","index":oid,"working":actual}));
        }
    }
    for (path, item) in entries {
        if path.starts_with(prefix) && item["kind"] == "file" && !tracked.contains(path) {
            changes.push(json!({"path":path,"kind":"untracked"}));
        }
    }
    Ok(changes)
}

pub(super) fn repository(
    project: &Project,
    root: &Path,
    prefix: &str,
    entries: &BTreeMap<String, Value>,
    excluded: &[Value],
) -> Value {
    let dir = root.join(prefix);
    let mut result = json!({"root":if prefix.is_empty(){"."}else{prefix.trim_end_matches('/')},
        "commit":null,"changes":[],"basis":"raw working bytes vs Git index, including ignored files","staged":"unknown"});
    if let Ok(commit) = head(&dir) {
        result["commit"] = json!(commit);
    }
    match changes(project, &dir, prefix, entries, excluded, &mut result) {
        Ok(changes) => result["changes"] = json!(changes),
        Err(e) => result["gap"] = json!(format!("Git working differences unknown: {e}")),
    }
    result
}
