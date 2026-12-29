//! Questions for engineering review. None of these observations determines whether
//! a requirement is necessary or whether an experiment was appropriate.
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins, revision};
use crate::model::OBLIGATIONS;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) fn pending(g: &Graph, selected: &str) -> Option<Value> {
    let head = &g.store.heads[text(g.spec(selected), "id")];
    let record = &g.store.records[head];
    if head == selected || record["state"] != "draft" || record.get("retirement").is_some() {
        return None;
    }
    let spec = g.spec(head);
    let mut row =
        json!({"selected":selected,"pin":head,"title":spec["title"],"reason":spec["reason"]});
    if let Some(open) = spec.get("open") {
        row["open"] = open.clone();
    }
    Some(row)
}

pub(crate) fn prompts(g: &Graph, active: &Pins, matrix: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for pin in active {
        let s = g.spec(pin);
        let kind = text(s, "kind");
        if matches!(kind, "constraint" | "quality")
            && s.get("parameters").is_none()
            && g.store.records[pin]["hashes"] == json!({})
            && !names(s, "uses")
                .any(|p| matches!(text(g.spec(p), "kind"), "calculation" | "interface"))
        {
            if kind == "quality" {
                out.push(json!({"code":"quality-basis","pin":pin,
                    "question":"No direct source, interface or calculation sets this quality. What measurable limit applies, under which loads, and why?"}));
            } else {
                out.push(json!({"code":"constraint-origin","pin":pin,
                    "question":"What independently imposes this constraint? Check the source, load case and failure limit. Would another implementation meet the need?"}));
            }
        }
        if kind == "decision" && items(s, "options").len() == 1 {
            out.push(json!({"code":"single-option","pin":pin,
                "question":"Only one option is recorded. What existing or simpler approach was considered?"}));
        }
        if kind == "decision"
            && s.get("reopen").is_none()
            && g.spec(text(s, "choice")).get("reopen").is_none()
        {
            out.push(json!({"code":"reopen","pin":pin,
                "question":"Which change in assumptions, limits or evidence would reverse this decision?"}));
        }
        // The exact revision graph can be acyclic while the rationale for
        // a new requirement depends on a design based on its predecessor.
        if OBLIGATIONS.contains(&kind) && revision(pin) > 1 {
            let prior: Vec<_> = g
                .upstream(pin)
                .into_iter()
                .filter(|p| p != pin && g.spec(p)["id"] == s["id"])
                .collect();
            if !prior.is_empty() {
                out.push(json!({"code":"circular-basis","pin":pin,"prior":prior,
                    "question":"The justification leads back to an earlier revision of this requirement. What independent need or measurement supports the change?"}));
            }
        }
        if kind != "evidence" {
            continue;
        }
        let test = text(s, "test");
        let procedure = g.spec(test);
        let targets: Vec<_> = names(procedure, "uses")
            .filter(|p| OBLIGATIONS.contains(&text(g.spec(p), "kind")))
            .collect();
        if procedure["mode"] == "inspection" && targets.len() > 1 {
            out.push(json!({"code":"inspection-scope","pin":pin,"test":test,"targets":targets,
                "question":"One inspection addresses several claims. What did it observe for each claim? Could the design match the drawing and still fail in use?"}));
        }
        let different: Vec<_> = targets
            .iter()
            .filter(|&&p| {
                g.spec(p)
                    .get("conditions")
                    .is_some_and(|c| *c != s["conditions"])
            })
            .collect();
        if procedure["conditions"] != s["conditions"] || !different.is_empty() {
            out.push(json!({"code":"conditions-differ","pin":pin,"test":test,"targets":different,
                "test_conditions":procedure["conditions"],"result_conditions":s["conditions"],
                "question":"The stated conditions differ. Does the procedure cover the operating limits and uncertainty of the claim?"}));
        }
    }
    for row in matrix {
        if items(row, "passes").len() < 2 || !items(row, "fit_subjects").is_empty() {
            continue;
        }
        let passes = || names(row, "passes").map(|p| g.spec(p));
        let subjects: BTreeSet<_> = passes().flat_map(|s| names(s, "subjects")).collect();
        if passes().all(|s| items(s, "subjects").len() < subjects.len()) {
            out.push(json!({"code":"separate-coverage","pin":row["requirement"],
                "subjects":subjects,"passes":row["passes"],
                "question":"No single pass names all these subjects. Does the limit apply to each item or to the combined design?"}));
        }
    }
    for row in &mut out {
        row["next"] = match &g.config {
            Some(config) => json!(["context", row["pin"], "--config", config]),
            None => json!(["show", row["pin"]]),
        };
    }
    out
}
