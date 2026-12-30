//! Questions for engineering review. None of these observations determines whether
//! a requirement is necessary or whether an experiment was appropriate.
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins, revision};
use crate::model::OBLIGATIONS;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) fn pending_pin<'a>(g: &'a Graph, selected: &str) -> Option<&'a str> {
    let head = &g.store.heads[text(g.spec(selected), "id")];
    let record = &g.store.records[head];
    (head != selected && record["state"] == "draft" && record.get("retirement").is_none())
        .then_some(head)
}

pub(crate) fn pending(g: &Graph, selected: &str) -> Option<Value> {
    let head = pending_pin(g, selected)?;
    let spec = g.spec(head);
    let mut row =
        json!({"selected":selected,"pin":head,"title":spec["title"],"reason":spec["reason"]});
    if let Some(open) = spec.get("open") {
        row["open"] = open.clone();
    }
    Some(row)
}

pub(crate) fn prompts(g: &Graph, active: &Pins, matrix: &[Value]) -> Vec<Value> {
    let mut out = g.trial_questions.clone();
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
        let mut flagged = BTreeSet::new();
        let mut asked = BTreeSet::new();
        let prior = g.store.prior_for_review(pin);
        for (index, &base) in prior.iter().enumerate() {
            let old = g.spec(base);
            let removed: Vec<_> = ["critical", "joint"]
                .into_iter()
                .filter(|&key| old[key] == true && s[key] != true && flagged.insert(key))
                .collect();
            if !removed.is_empty() {
                out.push(json!({"code":"weaker-check","pin":pin,"removed":removed,
                    "next":["diff",base,pin],
                    "question":"This revision removes a check. What changed in the risk or the need for combined verification?"}));
            }
            // Check the revision that dropped the question. A reason on
            // a later draft might describe a completely different change.
            let next = prior.get(index + 1).map_or(s, |p| g.spec(p));
            if old.get("open").is_some()
                && (next.get("reason").is_none() || next["reason"] == old["reason"])
            {
                let removed: Vec<_> = names(old, "open")
                    .filter(|q| {
                        !names(next, "open")
                            .chain(names(s, "open"))
                            .any(|new| new == *q)
                            && asked.insert(*q)
                    })
                    .collect();
                if !removed.is_empty() {
                    out.push(json!({"code":"question-removed","pin":pin,"removed":removed,
                        "next":["diff",base,pin],
                        "question":"An open point disappeared without a new reason. What resolved it?"}));
                }
            }
        }
        // The exact revision graph can be acyclic while the rationale
        // for a change depends on an earlier version of the same claim.
        if (OBLIGATIONS.contains(&kind)
            || matches!(
                kind,
                "proposal" | "assumption" | "interface" | "calculation"
            ))
            && revision(pin) > 1
        {
            let prior: Vec<_> = g
                .upstream(pin)
                .into_iter()
                .filter(|p| p != pin && g.spec(p)["id"] == s["id"])
                .collect();
            if !prior.is_empty() {
                out.push(json!({"code":"circular-basis","pin":pin,"prior":prior,
                    "question":"The justification leads back to an earlier revision of this claim. What independent need or measurement supports the change?"}));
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
    let mut design = None;
    for row in matrix {
        let pin = text(row, "requirement");
        if g.spec(pin)["joint"] == true
            && items(row, "fit_subjects").is_empty()
            && let Some(config) = &g.config
        {
            let roots = design.get_or_insert_with(|| {
                crate::graph::walk(&g.inputs, names(g.spec(config), "roots"))
            });
            let sides = crate::evidence::implementations(g, roots, pin, |_| false);
            if !sides.iter().any(|p| g.spec(p)["kind"] == "assembly") {
                out.push(json!({"code":"joint-scope","pin":pin,"subjects":sides,
                    "question":"This combined limit has fewer than two linked contributors. Does the check include every contributor?"}));
            }
        }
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
    for row in out.iter_mut().filter(|r| r.get("next").is_none()) {
        row["next"] = match &g.config {
            Some(config) => json!(["context", row["pin"], "--config", config]),
            None => json!(["show", row["pin"]]),
        };
    }
    out
}

/// A consequential decision or critical limit needs explicit engineering judgment.
/// Check its structure without scoring the quality of the answers.
pub(crate) fn assessment(g: &Graph, pin: &str, out: &mut Vec<Value>) {
    let claim = g.spec(pin);
    let mut missing = crate::model::questions();
    missing
        .as_object_mut()
        .unwrap()
        .retain(|key, _| claim["assessment"].get(key).is_none());
    if missing != json!({}) {
        out.push(json!({"code":"judgment","pin":pin,"questions":missing,
            "message":"Record the engineering judgment behind the choice"}));
    }
    if claim["critical"] != true {
        return;
    }
    if claim.get("reopen").is_none() {
        out.push(json!({"code":"reopen","pin":pin,
            "message":"State when to revisit the critical limit"}));
    }
    let linked = || names(claim, "uses").filter(|p| g.spec(p)["kind"] == "interface");
    if claim.get("parameters").is_none() && !linked().any(|p| g.spec(p).get("parameters").is_some())
    {
        out.push(json!({"code":"critical-limit","pin":pin,
            "message":"Supply numeric parameters with units here or on a directly linked interface"}));
    }
    let has_basis = |p: &str| {
        let s = g.spec(p);
        s.get("read").is_some()
            || !items(s, "sources").is_empty()
            || names(s, "uses").any(|input| g.spec(input)["kind"] == "calculation")
    };
    if !has_basis(pin) && !linked().any(has_basis) {
        out.push(json!({"code":"critical-basis","pin":pin,
            "message":"Bind the source or pin a calculation for this limit here or on the controlling interface"}));
    }
}
