//! Independent, versioned review questions. A question points at a claim.
//! It does not become an input of the design or invalidate a recorded run.
use crate::error::{Result, ensure};
use crate::fields::{names, text};
use crate::graph::{Graph, Pins, walk};
use crate::model::{DESIGNS, OBLIGATIONS, split_pin};
use serde_json::{Value, json};

pub(crate) const TARGETS: &[&str] = &[
    "need",
    "function",
    "quality",
    "constraint",
    "preference",
    "assumption",
    "interface",
    "calculation",
    "proposal",
    "decision",
    "position",
    "schematic",
    "pcb",
    "mechanical",
    "assembly",
    "software",
    "test",
    "part",
    "bom",
];

pub(crate) fn revision(old: &Value, new: &Value) -> Result<()> {
    let (a, before) = split_pin(text(old, "target"))?;
    let (b, after) = split_pin(text(new, "target"))?;
    ensure!(
        a == b && before <= after && old["title"] == new["title"],
        "invalid",
        "Keep the original question and the same target ID at this revision or later"
    );
    if old.get("answer").is_some() && new.get("answer").is_none() {
        ensure!(
            new.get("reason").is_some() && old["reason"] != new["reason"],
            "invalid",
            "Give a new reason for reopening the question"
        );
    }
    Ok(())
}

/// A new draft never displaces a reviewed question or answer. An objection
/// to an experimental revision does not apply to its predecessors.
pub(crate) fn applicable<'a>(g: &'a Graph, active: &'a Pins) -> Vec<(&'a str, &'a str)> {
    let mut matched = Vec::new();
    for (id, head) in &g.store.heads {
        if g.spec(head)["kind"] != "challenge" {
            continue;
        }
        let first = &g.store.specs[&format!("{id}@1")];
        let (key, start) = split_pin(text(first, "target")).unwrap();
        for p in g.reviewed.get(id).into_iter().chain(Some(head).filter(|p| {
            g.store.records[*p]["state"] == "draft"
                && g.store.records[*p].get("retirement").is_none()
        })) {
            let target = text(g.spec(p), "target");
            if g.config.is_none() {
                matched.push((p.as_str(), target));
                continue;
            }
            for current in active.iter().filter(|v| g.spec(v)["id"] == key) {
                if crate::graph::revision(current) >= start {
                    matched.push((p.as_str(), current.as_str()));
                }
            }
        }
    }
    matched
}

/// Only a current result credited in this configuration can support an answer.
/// Matching a design means that a test exercised it. Matching a requirement
/// means the matrix credited this exact result for this requirement.
fn rejecting_reason(
    g: &Graph,
    target: &str,
    support: &str,
    matrix: &[Value],
) -> Option<&'static str> {
    let config = g.spec(g.config.as_ref().unwrap());
    if !names(config, "evidence").any(|p| p == support) {
        return Some("support-unselected");
    }
    let credit: Pins = matrix
        .iter()
        .filter(|r| names(r, "passes").any(|p| p == support))
        .map(|r| text(r, "requirement").to_owned())
        .collect();
    if credit.is_empty() {
        return Some("support-uncredited");
    }
    let claim = g.spec(target);
    let kind = text(claim, "kind");
    let result = g.spec(support);
    let test = text(result, "test");
    let relevant = if OBLIGATIONS.contains(&kind) || kind == "interface" {
        credit.contains(target)
    } else if kind == "test" {
        test == target
    } else if matches!(kind, "part" | "bom") {
        // The result must depend on the exact purchase or bill, not just
        // a drawing of something that happens to use it.
        g.upstream(support).contains(target)
    } else {
        let design = walk(&g.inputs, names(config, "roots"));
        let implemented = crate::evidence::source_designs(g, &design);
        let tested = crate::evidence::tested_designs(g, &design, &implemented, result);
        let subject = claim["choice"].as_str().unwrap_or(target);
        tested.iter().any(|d| {
            let upstream = g.upstream(d);
            !credit.is_disjoint(&upstream)
                && if DESIGNS.contains(&kind) {
                    d == subject
                } else {
                    upstream.contains(subject)
                }
        })
    };
    (!relevant).then_some("support-unrelated")
}

pub(crate) fn evaluate(
    g: &Graph,
    active: &Pins,
    matrix: &[Value],
    review: &mut Pins,
    out: &mut Vec<Value>,
) -> Vec<Value> {
    let mut rows = Vec::new();
    for (pin, current) in applicable(g, active) {
        let mut row = g.node(pin);
        let spec = g.spec(pin);
        let target = text(spec, "target");
        let mut causes = Vec::new();
        if g.config.is_some() {
            if current != target {
                causes.push(json!({"code":"target-changed","pin":current,"previous":target}));
            }
            for result in names(spec, "support") {
                if let Some(reason) = rejecting_reason(g, current, result, matrix) {
                    causes.push(json!({"code":reason,"pin":result}));
                }
            }
        }
        let status = if row["state"] == "draft" {
            "proposed"
        } else if spec.get("answer").is_none() {
            "open"
        } else if g.config.is_none() {
            "unassessed"
        } else if !causes.is_empty() {
            "reopened"
        } else {
            "resolved"
        };
        let blocking = g.config.is_some() && matches!(status, "open" | "reopened");
        if blocking {
            review.insert(current.to_owned());
            let affected = walk(&g.consumers, [current]);
            let decisions: Vec<_> = affected
                .intersection(active)
                .filter(|p| g.spec(p)["kind"] == "decision")
                .collect();
            review.extend(decisions.iter().copied().cloned());
            out.push(
                json!({"code":"challenge","pin":current,"challenge":pin,"status":status,
                "causes":causes,"decisions":decisions,"message":spec["title"]}),
            );
        }
        row["status"] = json!(status);
        row["blocking"] = json!(blocking);
        if g.config.is_some() {
            row["selected"] = json!(current);
        }
        row["causes"] = json!(causes);
        row["next"] = json!(["history", pin]);
        rows.push(row);
    }
    rows.sort_by_key(|r| (r["blocking"] != true, r["status"] == "resolved"));
    rows
}
