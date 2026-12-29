//! Match the test method, subjects and exact requirement revisions in a selection.

use crate::bom;
use crate::fields::{names, text};
use crate::graph::{Graph, Pins, walk};
use crate::model::{DESIGNS, OBLIGATIONS, questions};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn issue(code: &str, pin: &str, message: &str) -> Value {
    json!({"code":code,"pin":pin,"message":message})
}

/// Include related reviewed obligations and contradictions even if the configuration omits them.
fn scope(graph: &Graph, selected: &Value, design: &Pins, review: &mut Pins, out: &mut Vec<Value>) {
    let reviewed = graph.reviewed.values().cloned().collect::<Pins>();
    let excluded = &selected["exclude"];
    let clarified: BTreeSet<_> = graph
        .clarifications(design)
        .into_iter()
        .map(|n| text(&n, "pin").to_owned())
        .collect();
    for pin in reviewed.difference(design) {
        if OBLIGATIONS.contains(&text(graph.spec(pin), "kind"))
            && !graph.inputs[pin].is_disjoint(design)
            && !clarified.contains(pin)
            && excluded.get(pin).is_none()
        {
            out.push(issue(
                "unallocated",
                pin,
                "Allocate this derived requirement or explain its exclusion",
            ));
        }
    }
    for pin in excluded.as_object().into_iter().flat_map(|m| m.keys()) {
        if !reviewed.contains(pin) || design.contains(pin) || graph.inputs[pin].is_disjoint(design)
        {
            out.push(issue(
                "exclusion",
                pin,
                "Review this obsolete or inapplicable exclusion",
            ));
        }
    }
    let questions = questions();
    let mut chosen = BTreeSet::new();
    for pin in names(selected, "decisions") {
        let choice = graph.spec(pin);
        let mut missing = json!({});
        for (k, v) in questions.as_object().unwrap() {
            if choice["assessment"].get(k).is_none() {
                missing[k] = v.clone();
            }
        }
        if missing != json!({}) {
            out.push(json!({"code":"judgment","pin":pin,"questions":missing,"message":"Record the engineering judgment behind the choice"}));
        }
        let proposal = text(choice, "choice");
        chosen.insert(proposal);
        if names(choice, "options").any(|option| option != proposal && design.contains(option)) {
            out.push(issue(
                "conflicting-choice",
                pin,
                "The design also depends on a rejected option",
            ));
        }
        if !design.contains(proposal) {
            out.push(issue(
                "unused",
                proposal,
                "Chosen proposal is absent from the design",
            ));
        }
    }
    for pin in design {
        if graph.spec(pin)["kind"] == "proposal" && !chosen.contains(pin.as_str()) {
            out.push(issue(
                "unselected",
                pin,
                "No decision selects this proposal",
            ));
        }
    }
    let evidence: BTreeSet<_> = names(selected, "evidence").collect();
    let candidates: BTreeSet<_> = graph.store.heads.values().chain(reviewed.iter()).collect();
    for pin in candidates {
        let result = graph.spec(pin);
        if result["kind"] != "evidence"
            || evidence.contains(pin.as_str())
            || result["outcome"] == "pass"
            || !names(result, "subjects").all(|s| design.contains(s))
        {
            continue;
        }
        // Changing the procedure ID must not hide a failure for the same selected work.
        let failed_test = text(result, "test");
        let targets = &graph.inputs[failed_test];
        let conflicting: Vec<_> = evidence
            .iter()
            .copied()
            .filter(|e| {
                let claim = graph.spec(e);
                let procedure = text(claim, "test");
                failed_test == procedure
                    || (!targets.is_disjoint(&graph.inputs[procedure])
                        && names(claim, "subjects")
                            .any(|s| names(result, "subjects").any(|other| other == s)))
            })
            .collect();
        if !conflicting.is_empty() {
            out.push(
                json!({"code":"conflicting-evidence","pin":pin,"conflicts":conflicting,
                "message":"Resolve the non-passing result for this work"}),
            );
            review.extend(conflicting.into_iter().map(String::from));
        }
    }
}

/// Follow local datum or calculation records to the first physical consumers.
/// A whole assembly further downstream does not add another side to a fit.
fn fit_subjects<'a>(graph: &'a Graph, design: &'a Pins, pin: &'a str) -> BTreeSet<&'a str> {
    let mut subjects = BTreeSet::new();
    if graph.spec(pin)["kind"] != "interface" {
        return subjects;
    }
    let mut pending = vec![pin];
    let mut seen = BTreeSet::new();
    while let Some(input) = pending.pop() {
        if !seen.insert(input) {
            continue;
        }
        for consumer in graph.consumers[input].intersection(design) {
            match text(graph.spec(consumer), "kind") {
                "mechanical" | "pcb" => {
                    subjects.insert(consumer.as_str());
                }
                "interface" | "calculation" => pending.push(consumer),
                _ => (),
            }
        }
    }
    if subjects.len() < 2 {
        subjects.clear();
    }
    subjects
}

fn verification_matrix(
    graph: &Graph,
    design: &Pins,
    evidence: &[&str],
    review: &Pins,
) -> (Vec<Value>, Pins) {
    let mut rows = Vec::new();
    let mut covered = Pins::new();
    let mut ancestry = BTreeMap::new();
    for result in evidence {
        for subject in names(graph.spec(result), "subjects").filter(|s| design.contains(*s)) {
            ancestry
                .entry(subject)
                .or_insert_with(|| graph.upstream(subject));
        }
    }
    for pin in design {
        let spec = graph.spec(pin);
        let fit = fit_subjects(graph, design, pin);
        if !OBLIGATIONS.contains(&text(spec, "kind"))
            && spec.get("verification").is_none()
            && fit.is_empty()
        {
            continue;
        }
        let mut passes = BTreeSet::new();
        let consumers = walk(&graph.consumers, [pin.as_str()]);
        for &result in evidence {
            let claim = graph.spec(result);
            if review.contains(result)
                || claim["outcome"] != "pass"
                || graph.latest(result) != result
            {
                continue;
            }
            let test = graph.spec(text(claim, "test"));
            if !names(test, "uses").any(|p| p == pin)
                || spec.get("verification").is_some_and(|v| v != &test["mode"])
            {
                continue;
            }
            let subjects: BTreeSet<_> = names(claim, "subjects").collect();
            if !fit.is_subset(&subjects) || !subjects.iter().all(|s| design.contains(*s)) {
                continue;
            }
            for subject in subjects {
                if ancestry[subject].contains(pin) {
                    passes.insert(result);
                    // Only designs on a path from the subject to this requirement receive credit.
                    covered.extend(ancestry[subject].intersection(&consumers).cloned());
                }
            }
        }
        rows.push(
            json!({"requirement":pin,"title":spec["title"],"criterion":spec["criterion"],
            "verification":spec["verification"],"passes":passes,"fit_subjects":fit}),
        );
    }
    (rows, covered)
}

pub fn evaluate(
    graph: &Graph,
    config: &str,
    review: &mut Pins,
    out: &mut Vec<Value>,
) -> Vec<Value> {
    let selected = graph.spec(config);
    let design = walk(&graph.inputs, names(selected, "roots"));
    out.extend(bom::check(graph, &design));
    scope(graph, selected, &design, review, out);
    let evidence: Vec<_> = names(selected, "evidence").collect();
    for pin in names(selected, "compatibility") {
        let claim = graph.spec(pin);
        let pair = [text(claim, "board"), text(claim, "replacement")];
        if !pair.iter().all(|p| design.contains(*p)) {
            out.push(issue(
                "unused",
                pin,
                "The board and replacement must belong to the design",
            ));
        }
        if !evidence.iter().any(|e| {
            let result = graph.spec(e);
            !review.contains(*e)
                && result["outcome"] == "pass"
                && graph.latest(e) == *e
                && pair
                    .iter()
                    .all(|p| names(result, "subjects").any(|s| s == *p))
        }) {
            out.push(issue(
                "compatibility-evidence",
                pin,
                "Check the board with the replacement schematic",
            ));
        }
    }
    for &pin in &evidence {
        if !names(graph.spec(pin), "subjects").all(|s| design.contains(s)) {
            out.push(issue(
                "wrong-subject",
                pin,
                "Evidence names work outside the design",
            ));
        }
    }
    if !design.iter().any(|p| graph.spec(p)["kind"] == "need")
        || !design.iter().any(|p| {
            DESIGNS.contains(&text(graph.spec(p), "kind"))
                && graph.store.records[p]["hashes"] != json!({})
        })
    {
        out.push(issue(
            "empty-design",
            config,
            "Select a design with native sources and a need",
        ));
    }
    let (matrix, covered) = verification_matrix(graph, &design, &evidence, review);
    for pin in design.difference(&covered) {
        let kind = text(graph.spec(pin), "kind");
        if DESIGNS.contains(&kind) && kind != "assembly" {
            out.push(issue(
                "untested-design",
                pin,
                "No applicable test covers this implementation",
            ));
        }
    }
    for row in &matrix {
        if row["passes"] != json!([]) {
            continue;
        }
        let pin = text(row, "requirement");
        if row["fit_subjects"] != json!([]) {
            out.push(json!({"code":"fit","pin":pin,"subjects":row["fit_subjects"],"message":"Check all sides of the interface together"}));
        } else {
            out.push(issue("unverified", pin, "No applicable passing evidence"));
        }
    }
    matrix
}
