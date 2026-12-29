//! Resolve observations only against a completed rerun of the same work.
use crate::fields::{items, names, text};
use crate::store::Store;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn target(row: &Value) -> [&str; 5] {
    [
        "operation",
        "result_id",
        "configuration",
        "base_commit",
        "release",
    ]
    .map(|k| text(row, k))
}

fn recorded<'a>(store: Option<&'a Store>, row: &Value) -> Option<&'a Value> {
    let record = store?.records.get(text(row, "pin"))?;
    (record["digest"] == row["digest"] && record["execution"].is_object()).then_some(record)
}

fn subjects(record: &Value) -> BTreeSet<&str> {
    names(&record["spec"], "subjects")
        .filter_map(|pin| pin.split_once('@').map(|(id, _)| id))
        .collect()
}

fn run_comparison(store: Option<&Store>, before: &Value, after: &Value) -> Option<&'static str> {
    let (Some(a), Some(b)) = (recorded(store, before), recorded(store, after)) else {
        return Some("record-unavailable");
    };
    // The subject revision can change with a fix. The procedure must stay the same.
    if a["spec"]["test"] != b["spec"]["test"]
        || subjects(a) != subjects(b)
        || a["execution"]["argv"] != b["execution"]["argv"]
        || a["execution"]["tool"] != b["execution"]["tool"]
        || a["hashes"] != b["hashes"]
    {
        return Some("definition-changed");
    }
    None
}

fn status(
    row: &Value,
    last: &Value,
    issue: &Value,
    store: Option<&Store>,
) -> (&'static str, &'static str) {
    if row["outcome"] != "fail" {
        return ("unknown", "incomplete");
    }
    if row["truncated"] == true || last["truncated"] == true {
        return ("unknown", "truncated");
    }
    if row["engine"] != last["engine"] {
        return ("unknown", "engine-changed");
    }
    if row["operation"] == "run" {
        if let Some(reason) = run_comparison(store, row, last) {
            return ("unknown", reason);
        }
    } else {
        // A newly bound file changes the set of checked records. Its coverage
        // decision still uses the same policy, configuration and Git base.
        let key = if issue["code"] == "uncovered" {
            "coverage"
        } else {
            "scope"
        };
        if !row[key].is_string() || row[key] != last[key] || row["mode"] != last["mode"] {
            return ("unknown", "scope-changed");
        }
    }
    if row["id"] == last["id"] {
        return ("open", "last-failure");
    }
    let end = OffsetDateTime::parse(text(row, "finished"), &Rfc3339);
    let next = OffsetDateTime::parse(text(last, "time"), &Rfc3339);
    if !matches!((end,next),(Ok(a),Ok(b)) if a<=b) {
        return ("unknown", "overlap");
    }
    if matches!(text(last, "outcome"), "pass" | "ok") {
        return ("resolved", "passed");
    }
    if row["operation"] == "run" || items(last, "diagnostics").contains(issue) {
        return ("open", "repeated");
    }
    ("unknown", "other-findings")
}

pub(super) fn list(events: &[Value], store: Option<&Store>, invalid: usize) -> Vec<Value> {
    let mut latest = BTreeMap::new();
    let mut rows = Vec::new();
    for row in events.iter().rev() {
        if !matches!(
            text(row, "operation"),
            "check" | "run" | "release" | "verify"
        ) {
            continue;
        }
        let last = if matches!(text(row, "outcome"), "pass" | "fail" | "ok") {
            *latest.entry(target(row)).or_insert(row)
        } else {
            row
        };
        for issue in items(row, "diagnostics")
            .iter()
            .rev()
            .filter(|v| v["code"].is_string())
        {
            let (state, reason) = match status(row, last, issue, store) {
                ("resolved", _) if invalid > 0 => ("unknown", "damaged-history"),
                other => other,
            };
            let mut item = issue.clone();
            for key in [
                "operation",
                "time",
                "actor",
                "result_id",
                "configuration",
                "base_commit",
                "release",
                "test",
                "subjects",
                "outcome",
            ] {
                if let Some(value) = row.get(key) {
                    item[key] = value.clone();
                }
            }
            item["event"] = row["id"].clone();
            item["status"] = json!(state);
            item["reason"] = json!(reason);
            if last["id"] != row["id"] {
                item["compared_with"] = last["id"].clone();
            }
            rows.push(item);
        }
    }
    rows.reverse();
    rows
}

/// Keep the latest matching occurrence of each issue after actor and time filters.
pub(super) fn group(rows: Vec<Value>) -> Vec<Value> {
    let mut index = BTreeMap::<_, usize>::new();
    let mut result = Vec::<Value>::new();
    for mut item in rows.into_iter().rev() {
        let key = (
            target(&item).map(str::to_owned),
            (
                text(&item, "status").to_owned(),
                text(&item, "code").to_owned(),
            ),
            super::DIAGNOSTIC_KEYS.map(|k| text(&item, k).to_owned()),
        );
        if let Some(i) = index.get(&key) {
            let count = &mut result[*i]["occurrences"];
            *count = json!(count.as_u64().unwrap() + 1);
        } else {
            index.insert(key, result.len());
            item["occurrences"] = json!(1);
            result.push(item);
        }
    }
    result.reverse();
    result
}
