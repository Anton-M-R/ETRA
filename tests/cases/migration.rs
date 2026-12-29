//! Reopen a format-1 project and Git release written by the original Python CLI.

use crate::support::*;
use std::process::Command;

const FIXTURE: &str = include_str!("../fixtures/python-v1.json");

/// Write a float as Python `repr` does. Both sides use the shortest digits that round-trip.
fn python_float(number: f64) -> String {
    let text = format!("{number:?}");
    match text.split_once('e') {
        Some((mantissa, exponent)) => {
            let exponent: i32 = exponent.parse().unwrap();
            format!("{mantissa}e{exponent:+03}")
        }
        None => text,
    }
}

fn python_write(value: &Value, out: &mut String, depth: usize) {
    let indent = "  ".repeat(depth + 1);
    match value {
        Value::Object(object) if !object.is_empty() => {
            let mut members: Vec<_> = object.iter().collect();
            members.sort_by_key(|(key, _)| key.as_str());
            out.push('{');
            for (i, (key, child)) in members.into_iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "\n" });
                out.push_str(&indent);
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push_str(": ");
                python_write(child, out, depth + 1);
            }
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push('}');
        }
        Value::Array(values) if !values.is_empty() => {
            out.push('[');
            for (i, child) in values.iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "\n" });
                out.push_str(&indent);
                python_write(child, out, depth + 1);
            }
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push(']');
        }
        Value::Number(number) if number.is_f64() => {
            out.push_str(&python_float(number.as_f64().unwrap()));
        }
        other => out.push_str(&other.to_string()),
    }
}

/// Match `json.dumps(value, sort_keys=True, ensure_ascii=False, indent=2) + "\n"`.
/// Format-1 digests and the fixture commit depend on these exact bytes.
pub(super) fn python_json(value: &Value) -> String {
    let mut out = String::new();
    python_write(value, &mut out, 0);
    out.push('\n');
    out
}

/// Rebuild the fixture repository. Fixed identities and dates reproduce the original commit.
fn restore(p: &Project, files: &Value) -> String {
    p.git(&["init", "-q", "--object-format=sha1"]);
    for (name, value) in files.as_object().unwrap() {
        match value {
            Value::String(text) => p.write(name, text),
            record => p.write(name, python_json(record)),
        };
    }
    p.git(&["-c", "core.autocrlf=false", "add", "."]);
    let tree = p.git(&["write-tree"]);
    let mut commit = Command::new("git");
    commit
        .arg("-C")
        .arg(&p.root)
        .args(["commit-tree", &tree, "-m", "Synthetic inputs"]);
    for role in ["AUTHOR", "COMMITTER"] {
        commit
            .env(format!("GIT_{role}_NAME"), "Example")
            .env(format!("GIT_{role}_EMAIL"), "fixture@example.invalid")
            .env(format!("GIT_{role}_DATE"), "2026-01-01T00:00:00 +0000");
    }
    let output = commit.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let commit = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    p.git(&["update-ref", "HEAD", &commit]);
    commit
}

#[test]
fn existing_revision_hashes_and_released_bom_survive() {
    let old: Value = serde_json::from_str(FIXTURE).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/original.json", release.to_string());
    assert_eq!(p.ok(&["verify", "original"]), *release);
    assert_eq!(p.ok(&["bom", "--release", "original"]), release["bom"]);
    for (pin, digest) in release["records"].as_object().unwrap() {
        assert_eq!(p.ok(&["show", pin])["digest"], *digest, "{pin}");
    }
    let next = p.cli(&["save", "-"], Some(old["edit"].clone()), 0);
    assert_eq!(next["data"], old["next"]);
    p.write("design/sensor.c", "changed");
    let report = p.fail(&["check", "--config", "kit"], 1);
    assert!(codes(&report).contains("changed"));
    assert_eq!(p.ok(&["verify", "original"]), *release);
}
