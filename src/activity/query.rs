use super::disk::{Location, project_key};
use crate::error::{Error, Result, ensure};
use crate::fields::{items, names, text};
use crate::store::Store;
use clap::Args;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Args)]
pub struct Query {
    /// Start at an RFC 3339 timestamp or a duration ago, such as 2h, 15m or 1d.
    #[arg(long,value_parser=when)]
    since: Option<OffsetDateTime>,
    /// Stop before this timestamp or relative time.
    #[arg(long,value_parser=when)]
    until: Option<OffsetDateTime>,
    /// Match a CLI operation, such as save, approve, run or check.
    #[arg(long,value_parser=["init","save","repin","approve","retire","run","check","release","verify"])]
    operation: Option<String>,
    /// Match a recorded outcome.
    #[arg(long,value_parser=["ok","pass","fail","error","skipped","timeout","stale","started","interrupted"])]
    outcome: Option<String>,
    /// Match a record ID or an exact revision.
    #[arg(long)]
    pin: Option<String>,
    /// Match a project-relative source or output path.
    #[arg(long)]
    file: Option<String>,
    /// Read one event and follow its pinned record if still available.
    #[arg(long)]
    event: Option<String>,
    /// Count all matching events by operation, outcome and actor. Omit the event list.
    #[arg(long,conflicts_with_all=["event","findings"])]
    summary: bool,
    /// Read private stream tails for this one event, if explicitly captured.
    #[arg(long, requires = "event")]
    output: bool,
    /// Compare findings to the latest completed check or run for each target.
    #[arg(long, conflicts_with = "event")]
    findings: bool,
    /// Return findings that remain open, were resolved or cannot be compared.
    #[arg(long, requires="findings",value_parser=["open","resolved","unknown"])]
    status: Option<String>,
    /// Return the most recent matching entries in chronological order.
    #[arg(long,default_value_t=50,value_parser=clap::value_parser!(u32).range(1..=1000))]
    limit: u32,
}

fn when(s: &str) -> std::result::Result<OffsetDateTime, String> {
    if let Ok(date) = OffsetDateTime::parse(s, &Rfc3339) {
        return Ok(date);
    }
    for (unit, seconds) in [("s", 1), ("m", 60), ("h", 3600), ("d", 86400)] {
        if let Some(n) = s.strip_suffix(unit).and_then(|s| s.parse::<u32>().ok()) {
            return OffsetDateTime::now_utc()
                .checked_sub(time::Duration::seconds(i64::from(n) * i64::from(seconds)))
                .ok_or_else(|| "Relative time is out of range".into());
        }
    }
    Err("Use an RFC 3339 timestamp or a relative time such as 2h".into())
}

fn has_pin(row: &Value, key: &str) -> bool {
    let matches = |pin: &str| pin == key || pin.split_once('@').is_some_and(|(id, _)| id == key);
    ["pin", "configuration", "test", "result_id"]
        .iter()
        .any(|k| matches(text(row, k)))
        || names(row, "pins")
            .chain(names(row, "subjects"))
            .any(matches)
        || items(row, "diagnostics")
            .iter()
            .any(|d| matches(text(d, "pin")))
}

fn detail(store: &Store, row: &Value) -> Option<Value> {
    let pin = text(row, "pin");
    let registered = store.records.get(pin)?;
    if registered["digest"] != row["digest"] {
        return None;
    }
    let spec = &store.specs[pin];
    let mut link = json!({"pin":pin,"title":spec["title"],"kind":spec["kind"]});
    for field in [
        "reason",
        "assessment",
        "choice",
        "options",
        "uses",
        "evidence",
        "retests",
        "test",
        "subjects",
    ] {
        if let Some(v) = spec.get(field) {
            link[field] = v.clone();
        }
    }
    if spec["kind"] == "decision" {
        let selections:Vec<_>=store.specs.iter()
            .filter(|(_,s)|s["kind"]=="configuration"&&names(s,"decisions").any(|n|n==pin))
            .map(|(key,s)|json!({"pin":key,"state":store.records[key]["state"],"evidence":s["evidence"]}))
            .collect();
        link["configurations"] = json!(selections);
    }
    Some(link)
}

impl Query {
    fn matches(&self, row: &Value, actor: Option<&str>) -> bool {
        if let Ok(at) = OffsetDateTime::parse(text(row, "time"), &Rfc3339) {
            if self.since.is_some_and(|s| at < s) || self.until.is_some_and(|s| at >= s) {
                return false;
            }
        } else {
            return false;
        }
        [
            ("actor", actor),
            ("operation", self.operation.as_deref()),
            ("outcome", self.outcome.as_deref()),
            ("id", self.event.as_deref()),
        ]
        .iter()
        .all(|(key, s)| s.is_none_or(|v| row[*key] == v))
            && self.status.as_deref().is_none_or(|s| row["status"] == s)
            && self.pin.as_deref().is_none_or(|pin| has_pin(row, pin))
            && self.file.as_deref().is_none_or(|path| {
                row["path"] == path
                    || items(row, "files")
                        .iter()
                        .chain(items(row, "diagnostics"))
                        .any(|r| r["path"] == path)
            })
    }

    pub fn read(&self, root: &Path, actor: Option<&str>) -> Result<Value> {
        if self
            .since
            .zip(self.until)
            .is_some_and(|(start, end)| start >= end)
        {
            return Err(Error::invalid("--since must precede --until"));
        }
        let history = Location::at(root).read();
        let mut rows = history.events;
        let mut data = json!({"project":project_key(root),"recording":history.status,
            "retained":rows.len(),"invalid":history.invalid});
        if let Some(reason) = history.issue {
            data["storage_issue"] = json!(reason);
        }
        if self.findings {
            rows = super::findings::list(&rows, Store::load(root).ok().as_ref(), history.invalid);
        }
        rows.retain(|row| self.matches(row, actor));
        if self.summary {
            let counts = |key: &str| {
                let mut by_key = BTreeMap::new();
                for label in rows.iter().filter_map(|row| row[key].as_str()) {
                    *by_key.entry(label).or_insert(0usize) += 1;
                }
                by_key
            };
            data["matched"] = json!(rows.len());
            data["operations"] = json!(counts("operation"));
            data["outcomes"] = json!(counts("outcome"));
            data["actors"] = json!(counts("actor"));
            data["unattributed"] = json!(rows.iter().filter(|r| r["actor"].is_null()).count());
            return Ok(data);
        }
        if self.findings {
            rows = super::findings::group(rows);
        }
        let count = rows.len();
        rows.drain(..count.saturating_sub(self.limit as usize));
        data["matched"] = json!(count);
        data["limited"] = json!(rows.len() < count);
        if self.event.is_some() {
            ensure!(!rows.is_empty(), "unknown", "No matching retained event");
            data["record"] = json!(Store::load(root).ok().and_then(|s| detail(&s, &rows[0])));
            if self.output {
                data["output"] = rows[0]["output"].take();
            }
        }
        for row in &mut rows {
            row.as_object_mut().unwrap().remove("output");
        }
        data[if self.findings { "findings" } else { "events" }] = Value::Array(rows);
        Ok(data)
    }
}
