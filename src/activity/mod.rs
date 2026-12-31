//! Observe CLI activity outside the register. Never trust a log as engineering evidence.
mod disk;
mod findings;
mod query;
pub use query::Query;

use crate::error::Result;
use crate::fields::{names, text};
use crate::json::{digest, encode};
use crate::model::{identifier, split_pin};
use crate::store::Store;
use disk::Location;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MAX_ITEMS: usize = 64;
const DIAGNOSTIC_KEYS: [&str; 7] = ["path", "pin", "ref", "input", "current", "field", "board"];

fn file_role(spec: &Value, path: &str) -> &'static str {
    if names(spec, "outputs").any(|n| n == path) {
        "output"
    } else if spec["read"]["path"] == path {
        "read"
    } else {
        "source"
    }
}

fn tail(file: &mut File) -> io::Result<Value> {
    const LIMIT: u64 = 4096;
    let bytes = file.metadata()?.len();
    file.seek(SeekFrom::Start(bytes.saturating_sub(LIMIT)))?;
    let mut buffer = Vec::new();
    file.take(LIMIT).read_to_end(&mut buffer)?;
    Ok(json!({"tail":String::from_utf8_lossy(&buffer),"bytes":bytes,"truncated":bytes>LIMIT}))
}

pub fn actor_label(s: &str) -> std::result::Result<String, String> {
    if !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        Ok(s.to_owned())
    } else {
        Err("Use an actor label of up to 64 letters, digits, dots, underscores or hyphens".into())
    }
}

pub struct Event {
    location: Location,
    started: OffsetDateTime,
    clock: Instant,
    row: Value,
}

impl Event {
    pub fn start(root: &Path, operation: Option<&str>, actor: Option<&str>) -> Self {
        let started = OffsetDateTime::now_utc();
        let clock = Instant::now();
        let location = if operation.is_some()
            && (operation == Some("init") || root.join(".engtrace/project.json").is_file())
        {
            Location::at(root)
        } else {
            Location::Off
        };
        let configured =
            std::env::var_os("ETRA_ACTOR").or_else(|| std::env::var_os("ENGTRACE_ACTOR"));
        let actor = actor
            .or_else(|| configured.as_ref()?.to_str())
            .and_then(|s| actor_label(s).ok());
        let mut row = json!({"format":1,"operation":operation,"actor":actor,"engine":env!("CARGO_PKG_VERSION"),
            "time":started.format(&Rfc3339).ok(),"diagnostics":[]});
        if configured.is_some() && actor.is_none() {
            row["invalid_actor"] = json!(true);
        }
        Self {
            location,
            started,
            clock,
            row,
        }
    }

    pub fn record(&mut self, store: &Store, record: &Value) {
        let spec = &record["spec"];
        let key = text(spec, "id");
        self.row["kind"] = spec["kind"].clone();
        for field in ["pin", "digest", "state"] {
            self.row[field] = record[field].clone();
        }
        let previous = store.heads.get(key).map(|p| &store.records[p]);
        if let Some(old) = previous {
            self.row["base"] = old["pin"].clone();
        }
        let hashes = &record["hashes"];
        let old_hashes = previous.map(|r| &r["hashes"]).unwrap_or(&Value::Null);
        let all = hashes
            .as_object()
            .into_iter()
            .chain(old_hashes.as_object())
            .flat_map(|m| m.keys())
            .collect::<BTreeSet<_>>();
        let mut files = Vec::new();
        for path in all {
            let removed = hashes.get(path).is_none();
            let relevant = if removed {
                &previous.unwrap()["spec"]
            } else {
                spec
            };
            let role = file_role(relevant, path);
            let change = if removed {
                "removed"
            } else if old_hashes.get(path).is_none() {
                "added"
            } else if old_hashes[path] != hashes[path] {
                "changed"
            } else if previous.is_some_and(|r| file_role(&r["spec"], path) != role) {
                "rebound"
            } else {
                continue;
            };
            if files.len() == MAX_ITEMS || path.len() > 384 {
                self.row["truncated"] = json!(true);
                continue;
            }
            files.push(json!({"path":path,"role":role,"change":change}));
        }
        self.row["files"] = json!(files);
    }

    pub fn selection(&mut self, config: Option<&str>, name: Option<&str>) {
        if let Some(pin) = config.filter(|s| split_pin(s).is_ok() || identifier(s).is_ok()) {
            self.row["configuration"] = json!(pin);
        }
        if let Some(release) = name.filter(|s| identifier(s).is_ok()) {
            self.row["release"] = json!(release);
        }
    }

    pub fn checked(&mut self, store: &Store, report: &Value) {
        if !matches!(self.location, Location::Local(_)) {
            return;
        }
        let pins: Vec<_> = names(report, "pins")
            .map(|pin| &store.records[pin]["digest"])
            .collect();
        self.row["scope"] = json!(digest(&encode(&json!([store.policy.digest, pins]))));
        let selection = store
            .records
            .get(text(&self.row, "configuration"))
            .map(|r| &r["digest"]);
        self.row["coverage"] = json!(digest(&encode(&json!([store.policy.digest, selection]))));
        if let Some(base) = report.get("base") {
            self.row["base_commit"] = base.clone();
        }
    }

    pub fn verifying(&mut self, store: &Store, name: &str) {
        if let Some(release) = store.releases.get(name) {
            self.row["scope"] = release["digest"].clone();
            self.row["configuration"] = release["configuration"].clone();
        }
    }

    pub(crate) fn attempt(&mut self, id: &str, test: &str, subjects: &[String], timeout: u32) {
        if identifier(id).is_ok() {
            self.row["result_id"] = json!(id);
        }
        if split_pin(test).is_ok() {
            self.row["test"] = json!(test);
        }
        self.row["subjects"] = json!(
            subjects
                .iter()
                .take(MAX_ITEMS)
                .filter(|s| split_pin(s).is_ok())
                .collect::<Vec<_>>()
        );
        if subjects.len() > MAX_ITEMS {
            self.row["truncated"] = json!(true);
        }
        self.row["timeout_s"] = json!(timeout);
        self.row["has_output"] = json!(false);
    }

    pub(crate) fn executing(&mut self) {
        // The same file is replaced on completion. An interruption leaves an attempt.
        self.row["outcome"] = json!("started");
        let _ = self.location.write(&mut self.row, "run", self.started);
    }

    pub(crate) fn process(
        &mut self,
        exit: Option<i32>,
        stdout: &mut File,
        stderr: &mut File,
        capture: bool,
    ) {
        self.row["exit"] = json!(exit);
        if capture && matches!(self.location, Location::Local(_)) {
            let (out, err) = (tail(stdout).ok(), tail(stderr).ok());
            self.row["has_output"] = json!(out.is_some() || err.is_some());
            self.row["output"] = json!({"stdout":out,"stderr":err});
        }
    }

    fn details(&mut self, data: &Value) {
        match text(&self.row, "operation") {
            "repin" | "save" if data.get("drafts").is_some() => {
                let drafts = crate::fields::items(data, "drafts");
                self.row["pins"] = json!(
                    drafts
                        .iter()
                        .take(MAX_ITEMS)
                        .map(|r| &r["pin"])
                        .collect::<Vec<_>>()
                );
                if drafts.len() > MAX_ITEMS {
                    self.row["truncated"] = json!(true);
                }
            }
            "approve" | "retire" => {
                let records = data["records"].as_object().unwrap();
                self.row["pins"] = json!(records.keys().take(MAX_ITEMS).collect::<Vec<_>>());
                self.row["digest"] = data["digest"].clone();
                if records.len() > MAX_ITEMS {
                    self.row["truncated"] = json!(true);
                }
            }
            "release" | "verify" => {
                for field in ["configuration", "commit", "digest"] {
                    if let Some(value) = data.get(field) {
                        self.row[field] = value.clone();
                    }
                }
            }
            "check" => {
                self.row["mode"] = data["mode"].clone();
                self.row["review_count"] = json!(crate::fields::items(data, "needs_review").len());
            }
            _ => (),
        }
    }

    pub fn finish(mut self, result: &Result<(Value, Vec<Value>)>) {
        if !matches!(self.location, Location::Local(_)) {
            return;
        }
        let error;
        let (outcome, diagnostics) = match result {
            Ok((data, diagnostics)) => {
                self.details(data);
                let outcome = if !diagnostics.is_empty() {
                    "fail"
                } else if matches!(text(&self.row, "operation"), "check" | "verify" | "run") {
                    "pass"
                } else {
                    "ok"
                };
                (outcome, diagnostics.as_slice())
            }
            Err(e) => {
                error = [json!({"code":e.code})];
                let outcome = match e.code.as_str() {
                    "skipped" if self.row.get("exit") == Some(&Value::Null) => "timeout",
                    "skipped" => "skipped",
                    "interrupted" => "interrupted",
                    "stale" if self.row["operation"] == "run" => "stale",
                    _ => "error",
                };
                (outcome, &error[..])
            }
        };
        self.row["outcome"] = json!(outcome);
        self.row["duration_ms"] = json!(self.clock.elapsed().as_millis());
        self.row["finished"] = json!(OffsetDateTime::now_utc().format(&Rfc3339).ok());
        self.row["diagnostic_count"] = json!(diagnostics.len());
        if diagnostics.len() > MAX_ITEMS {
            self.row["truncated"] = json!(true);
        }
        // Messages can echo arguments, user text or program output.
        let mut rows = Vec::new();
        for finding in diagnostics.iter().take(MAX_ITEMS) {
            let mut item = json!({"code":finding["code"]});
            for key in DIAGNOSTIC_KEYS {
                if let Some(value) = finding[key].as_str() {
                    if value.len() <= 384 {
                        item[key] = json!(value);
                    } else {
                        self.row["truncated"] = json!(true);
                    }
                }
            }
            rows.push(item);
        }
        self.row["diagnostics"] = json!(rows);
        let group = match text(&self.row, "operation") {
            "check" | "verify" if outcome != "pass" => "finding",
            "check" | "verify" => "check",
            "run" => "run",
            _ => "change",
        };
        let _ = self.location.write(&mut self.row, group, self.started);
    }
}

/// An export can leave this checkout. Only include timing, outcomes and issue codes.
pub(crate) fn report(store: &Store) -> Value {
    use crate::fields::items;
    use std::collections::BTreeMap;

    fn code(row: &Value) -> &str {
        let name = text(row, "code");
        if (1..=64).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        {
            name
        } else {
            "other"
        }
    }

    let history = Location::at(&store.root).read();
    let attempts: Vec<_> = history
        .events
        .iter()
        .filter(|row| {
            matches!(
                text(row, "operation"),
                "check" | "run" | "verify" | "release"
            )
        })
        .collect();
    let mut events = Vec::new();
    for row in attempts.iter().skip(attempts.len().saturating_sub(50)) {
        let time = OffsetDateTime::parse(text(row, "time"), &Rfc3339)
            .ok()
            .and_then(|t| t.format(&Rfc3339).ok());
        let outcome = match text(row, "outcome") {
            name @ ("ok" | "pass" | "fail" | "error" | "skipped" | "timeout" | "stale"
            | "started" | "interrupted") => name,
            _ => "unknown",
        };
        let codes: BTreeSet<_> = items(row, "diagnostics").iter().map(code).collect();
        events.push(json!({
            "operation":row["operation"], "time":time, "outcome":outcome,
            "duration_ms":row["duration_ms"].as_u64(), "codes":codes,
        }));
    }
    let findings = findings::list(&history.events, Some(store), history.invalid);
    let mut counts = BTreeMap::new();
    for issue in &findings {
        *counts
            .entry((text(issue, "status"), code(issue)))
            .or_insert(0usize) += 1;
    }
    let issues: Vec<_> = counts
        .into_iter()
        .map(|((status, code), count)| json!({"status":status,"code":code,"count":count}))
        .collect();
    json!({"recording":history.status,"invalid":history.invalid,"matched":attempts.len(),"events":events,"issues":issues})
}
