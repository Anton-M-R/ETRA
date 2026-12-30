//! Match the test method, subjects and exact requirement revisions in a selection.

use crate::fields::{items, names, text};
use crate::graph::{Edges, Graph, Pins, revision, walk};
use crate::model::{DESIGNS, OBLIGATIONS, same_test};
use crate::store::Store;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn issue(code: &str, pin: &str, message: &str) -> Value {
    json!({"code":code,"pin":pin,"message":message})
}

pub(crate) struct Adverse {
    pub(crate) pin: String,
    targets: Pins,
    subjects: Pins,
    pub retest: Option<String>,
    rejected: Vec<Value>,
}

fn matches_target(store: &Store, candidates: &Pins, pin: &str) -> bool {
    let target = store.before_clarifications(pin);
    candidates
        .iter()
        .any(|p| store.before_clarifications(p) == target)
}

/// A test may be revised to correct its method. With an unchanged procedure,
/// replacing a failed command or its directly bound driver is a different check.
fn procedure_change(store: &Store, failed: &str, later: &str) -> Option<&'static str> {
    let before = &store.specs[failed];
    let after = &store.specs[later];
    if !same_test(&store.specs, before, after) {
        return Some("test-changed");
    }
    let a = &store.records[failed];
    let b = &store.records[later];
    a.get("execution")?;
    if b.get("execution").is_none() {
        return Some("run-required");
    }
    if after["test"] == before["test"] {
        if a["execution"]["argv"] != b["execution"]["argv"] {
            return Some("command-changed");
        }
        if a["hashes"] != b["hashes"] {
            return Some("driver-changed");
        }
    }
    None
}

/// Objects in a shared parameter file can have different source selections.
fn binding<'a>(store: &'a Store, pin: &str) -> Option<(&'a Value, &'a Value, &'a Value)> {
    let hashes = &store.records[pin]["hashes"];
    let spec = &store.specs[pin];
    (!hashes.as_object()?.is_empty()).then_some((&spec["kind"], &spec["read"], hashes))
}

/// Follow renumberings through identical bindings, then follow each ID
/// forward to its selected revision. Never infer a pass from this path.
pub(crate) fn replacements<'a>(
    store: &Store,
    old: &str,
    candidates: impl Iterator<Item = &'a String>,
    historical_format: Option<u64>,
) -> Pins {
    let Some(first) = binding(store, old) else {
        return Pins::new();
    };
    if historical_format.is_some_and(|f| f < 16) {
        return candidates
            .filter(|p| binding(store, p) == Some(first))
            .cloned()
            .collect();
    }
    let id = |pin: &str| text(&store.specs[pin], "id");
    let selected: BTreeMap<_, _> = candidates
        .filter(|p| &store.specs[*p]["kind"] == first.0)
        .map(|p| (id(p), p))
        .collect();
    if selected.is_empty() {
        return Pins::new();
    }
    let mut aliases = HashMap::new();
    for (pin, spec) in &store.specs {
        if &spec["kind"] == first.0
            && id(pin) != id(old)
            && (selected.contains_key(id(pin)) || store.records[pin]["state"] == "reviewed")
            && let Some(key) = binding(store, pin)
        {
            aliases
                .entry(key)
                .or_insert_with(Vec::new)
                .push(pin.as_str());
        }
    }
    let mut found = Pins::new();
    let mut pending = vec![old];
    let mut seen = BTreeSet::new();
    while let Some(pin) = pending.pop() {
        if !seen.insert(pin) {
            continue;
        }
        if let Some(current) = selected.get(id(pin)) {
            if revision(pin) <= revision(current) {
                found.insert((*current).clone());
            }
            continue;
        }
        // A speculative edit of an unrelated draft cannot join two drawings.
        if (pin == old || store.records[pin]["state"] == "reviewed")
            && let Some(key) = binding(store, pin)
            && let Some(matches) = aliases.remove(&key)
        {
            pending.extend(matches.into_iter().filter(|p| id(p) != id(pin)));
        }
        let next = format!("{}@{}", id(pin), revision(pin) + 1);
        if let Some((next, _)) = store.specs.get_key_value(&next) {
            pending.push(next);
        }
    }
    found
}

/// Follow a disassembled unit to the first retained designs on each branch.
/// A shared member unrelated to this requirement does not carry the failure.
fn assembly_subjects(
    store: &Store,
    inputs: &Edges,
    old: &str,
    design: &Pins,
    targets: &Pins,
    retained: &impl Fn(&str) -> Pins,
) -> Pins {
    let mut shared = Pins::new();
    let mut pending = vec![old];
    let mut seen = BTreeSet::new();
    while let Some(assembly) = pending.pop() {
        if !seen.insert(assembly) {
            continue;
        }
        for part in &inputs[assembly] {
            let kind = text(&store.specs[part], "kind");
            if !DESIGNS.contains(&kind) {
                continue;
            }
            let members = retained(part);
            if kind == "assembly" && members.is_empty() {
                pending.push(part);
            }
            shared.extend(members);
        }
    }
    let applies = |pins: &Pins| targets.iter().any(|t| matches_target(store, pins, t));
    let relevant: Pins = shared
        .iter()
        .filter(|p| applies(&walk(inputs, [p.as_str()])))
        .cloned()
        .collect();
    let mut subjects = Pins::new();
    let mut separate = relevant.clone();
    for parent in design
        .iter()
        .filter(|p| store.specs[*p]["kind"] == "assembly")
    {
        let members = &inputs[parent];
        if !members.is_disjoint(&relevant) {
            subjects.insert(parent.clone());
            separate.retain(|p| !members.contains(p));
            continue;
        }
        // An assembly can impose its own limit even when each part has
        // different requirements. Check that link separately from its parts.
        let own = members
            .iter()
            .filter(|p| !DESIGNS.contains(&text(&store.specs[*p], "kind")))
            .map(String::as_str);
        if applies(&walk(inputs, own)) && !walk(inputs, [parent.as_str()]).is_disjoint(&shared) {
            subjects.insert(parent.clone());
        }
    }
    subjects.extend(separate);
    subjects
}

/// A selected parent pins its nested bills through installed lines. A bill
/// mentioned as background, or in a different variant, cannot stand in for one.
fn pinned_bills<'a>(
    store: &'a Store,
    selection: &Value,
    roots: impl Iterator<Item = &'a String>,
    nested: bool,
) -> Pins {
    let variant = selection["variant"].as_str();
    let mut bills = Pins::new();
    let mut pending: Vec<_> = roots.map(String::as_str).collect();
    while let Some(pin) = pending.pop() {
        let spec = &store.specs[pin];
        if spec["kind"] == "bom" && bills.insert(pin.to_owned()) && nested {
            pending.extend(
                crate::materials::active(spec, variant)
                    .map(|r| text(r, "item"))
                    .filter(|p| store.specs[*p]["kind"] == "bom"),
            );
        }
    }
    bills
}

/// A failure follows the affected work forward, including reissued assemblies.
/// A trial of a later draft does not disqualify an earlier selection.
pub(crate) fn adverse(
    store: &Store,
    config: &str,
    inputs: &Edges,
    reviewed: &BTreeMap<String, String>,
    historical_format: Option<u64>,
) -> Vec<Adverse> {
    let selected = &store.specs[config];
    let design = walk(inputs, names(selected, "roots"));
    let id = |p: &str| text(&store.specs[p], "id");
    let by_id: BTreeMap<_, _> = design.iter().map(|p| (id(p), p)).collect();
    let active = |pin: &str| {
        by_id.get(id(pin)).copied().filter(|p| {
            revision(p) >= revision(pin)
                || store.before_clarifications(p) == store.before_clarifications(pin)
        })
    };
    let retained = |old: &str| -> Pins {
        if by_id.contains_key(id(old)) {
            return active(old).into_iter().cloned().collect();
        }
        replacements(store, old, design.iter(), historical_format)
    };
    let purchased = |pin: &str| {
        store.specs[pin]["kind"] == "assembly"
            && store.records[pin]["hashes"] == json!({})
            && !inputs[pin]
                .iter()
                .any(|p| DESIGNS.contains(&text(&store.specs[p], "kind")))
    };
    let follow_bills = historical_format.is_none_or(|f| f >= 11);
    let mut findings = Vec::new();
    'results: for (pin, result) in &store.specs {
        if result["kind"] != "evidence"
            || result["outcome"] == "pass"
            || names(selected, "evidence").any(|p| p == pin)
        {
            continue;
        }
        let targets: Pins = inputs[text(result, "test")]
            .iter()
            .flat_map(|p| {
                if historical_format.is_none_or(|f| f >= 16)
                    && DESIGNS.contains(&text(&store.specs[p], "kind"))
                {
                    retained(p)
                } else {
                    active(p).into_iter().cloned().collect()
                }
            })
            .collect();
        if targets.is_empty() {
            continue;
        }
        let mut subjects = Pins::new();
        for old in names(result, "subjects") {
            if by_id.contains_key(id(old)) && active(old).is_none() {
                // This experiment used a later revision than the selection.
                continue 'results;
            }
            let current = retained(old);
            if current.is_empty() && store.specs[old]["kind"] == "assembly" {
                subjects.extend(assembly_subjects(
                    store, inputs, old, &design, &targets, &retained,
                ));
                // A bought unit may have neither drawings nor design members.
                // Its pinned bill supplies the continuity across a renumber.
                // Do not match other units by a common requirement or SKU.
                if follow_bills && purchased(old) {
                    let bills =
                        pinned_bills(store, selected, inputs[text(result, "test")].iter(), true);
                    for before in bills.iter().filter(|b| inputs[*b].contains(old)) {
                        let Some(after) = active(before) else {
                            continue;
                        };
                        for next in &inputs[after] {
                            if purchased(next)
                                && !inputs[before].iter().any(|p| id(p) == id(next))
                                && !walk(inputs, [next.as_str()]).is_disjoint(&targets)
                            {
                                subjects.insert(next.clone());
                            }
                        }
                    }
                }
            } else {
                subjects.extend(current);
            }
        }
        if subjects.is_empty() {
            continue;
        }
        // A reviewed repeat must address every surviving subject and requirement.
        // Include its sources and procedure in the normal checks and the release.
        let same_id = [reviewed.get(id(pin)), store.heads.get(id(pin))]
            .into_iter()
            .flatten()
            .filter(|new| revision(new) > revision(pin))
            .map(String::as_str);
        let linked = names(selected, "evidence")
            .filter(|p| names(&store.specs[*p], "retests").any(|old| old == pin));
        let mut rejected = Vec::new();
        let mut seen = BTreeSet::new();
        let mut retest = None;
        for new in linked.chain(same_id).filter(|p| seen.insert(*p)) {
            let repeat = &store.specs[new];
            let reason = if store.records[new]["state"] != "reviewed" {
                "draft"
            } else if reviewed[id(new)] != new {
                "superseded"
            } else if repeat["outcome"] != "pass" {
                "not-passing"
            } else if let Some(reason) = procedure_change(store, pin, new) {
                reason
            } else if names(repeat, "subjects").any(|p| !design.contains(p)) {
                "outside-design"
            } else if subjects
                .iter()
                .any(|s| !names(repeat, "subjects").any(|p| p == s))
            {
                "missing-subject"
            } else if targets.iter().any(|p| {
                let uses = &inputs[text(repeat, "test")];
                !matches_target(store, uses, p)
                    && !(follow_bills
                        && store.specs[p]["kind"] == "bom"
                        && pinned_bills(store, selected, uses.intersection(&design), true)
                            .contains(p))
            }) {
                "missing-target"
            } else {
                retest = Some(new.to_owned());
                break;
            };
            rejected.push(json!({"pin":new,"reason":reason}));
        }
        findings.push(Adverse {
            pin: pin.clone(),
            targets,
            subjects,
            retest,
            rejected,
        });
    }
    findings
}

/// Include related reviewed obligations and contradictions even if the configuration omits them.
fn scope(graph: &Graph, selected: &Value, design: &Pins, review: &mut Pins, out: &mut Vec<Value>) {
    let excluded = &selected["exclude"];
    let missing = graph.missing_requirements(design);
    for pin in &missing {
        if excluded.get(pin).is_none() {
            out.push(issue(
                "unallocated",
                pin,
                "Allocate this requirement or explain its exclusion",
            ));
        }
    }
    for pin in excluded.as_object().into_iter().flat_map(|m| m.keys()) {
        if !missing.contains(pin) {
            out.push(issue(
                "exclusion",
                pin,
                "Review this obsolete or inapplicable exclusion",
            ));
        }
    }
    let mut chosen = BTreeSet::new();
    for pin in names(selected, "decisions") {
        let choice = graph.spec(pin);
        crate::reasoning::assessment(graph, pin, out);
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
    for Adverse {
        pin,
        targets,
        subjects,
        retest,
        rejected,
    } in &graph.adverse
    {
        if retest.as_ref().is_some_and(|p| !review.contains(p)) {
            continue;
        }
        // A bench measurement on the assembly can contradict a component calculation.
        let conflicting: Vec<_> = evidence
            .iter()
            .copied()
            .filter(|e| {
                names(graph.spec(text(graph.spec(e), "test")), "uses")
                    .any(|target| matches_target(graph.store, targets, target))
            })
            .collect();
        let failed = graph.spec(pin);
        let id = text(failed, "id");
        let test = text(failed, "test");
        let mode = text(graph.spec(test), "mode");
        let mut attempts = rejected.clone();
        if let Some(repeat) = retest {
            attempts.push(json!({"pin":repeat,"reason":"stale"}));
        }
        out.push(json!({
            "code":"conflicting-evidence", "pin":pin, "conflicts":conflicting,
            "test":test, "targets":targets, "subjects":subjects,"rejected_retests":attempts,
            "message":format!("Use the same test ID as {test} in {mode} mode. Revise it for changed inputs or commands. Check the current targets and subjects. Review the pass under result ID {id} or select evidence that explicitly retests {pin}.")
        }));
        review.extend(conflicting.into_iter().map(String::from));
    }
}

/// Stop at the first implementation on each branch. A container downstream
/// of a design does not add another implementation or another side to a fit.
pub(crate) fn implementations<'a>(
    graph: &'a Graph,
    design: &'a Pins,
    pin: &'a str,
    checked_joint: impl Fn(&str) -> bool,
) -> BTreeSet<&'a str> {
    let mut subjects = BTreeSet::new();
    let interface = graph.spec(pin)["kind"] == "interface";
    let joint = interface || graph.spec(pin)["joint"] == true;
    let legacy_fit = graph.historical_format.is_some_and(|f| f < 6);
    let mut pending = vec![pin];
    let mut seen = BTreeSet::new();
    while let Some(input) = pending.pop() {
        if !seen.insert(input) {
            continue;
        }
        for consumer in graph.consumers[input].intersection(design) {
            match text(graph.spec(consumer), "kind") {
                "interface" if checked_joint(consumer) => (),
                kind if DESIGNS.contains(&kind) && (!interface || kind != "assembly") => {
                    subjects.insert(consumer.as_str());
                }
                "interface" | "calculation" => pending.push(consumer),
                "proposal" | "position" if !interface || !legacy_fit => pending.push(consumer),
                // A derived obligation has its own acceptance check. Its
                // consumers still have to participate in a shared fit.
                kind if joint && !legacy_fit && OBLIGATIONS.contains(&kind) => {
                    pending.push(consumer)
                }
                _ => (),
            }
        }
    }
    subjects
}

/// Inputs precede their consumers. An assembly can rely on its members'
/// sources, but not on an unrelated device elsewhere in the selection.
pub(crate) fn source_designs(graph: &Graph, design: &Pins) -> Pins {
    let mut implemented = Pins::new();
    for pin in &graph.order {
        let kind = text(graph.spec(pin), "kind");
        if DESIGNS.contains(&kind)
            && design.contains(pin)
            && (graph.store.records[pin]["hashes"] != json!({})
                || (kind == "assembly" && !graph.inputs[pin].is_disjoint(&implemented)))
        {
            implemented.insert(pin.clone());
        }
    }
    implemented
}

/// A dependency explains why a test applies. Only the subject, its assembly
/// members and the schematic realized by a board receive implementation credit.
pub(crate) fn tested_designs(
    graph: &Graph,
    design: &Pins,
    implemented: &Pins,
    claim: &Value,
) -> Pins {
    let subjects = names(claim, "subjects").filter(|p| design.contains(*p));
    if let Some(format) = graph.historical_format.filter(|f| *f < 9) {
        return walk(
            &graph.inputs,
            subjects.filter(|p| format < 8 || implemented.contains(*p)),
        );
    }

    let mut tested = Pins::new();
    let mut pending = subjects.collect::<Vec<_>>();
    while let Some(pin) = pending.pop() {
        if !tested.insert(pin.to_owned()) {
            continue;
        }
        let parent = text(graph.spec(pin), "kind");
        if matches!(parent, "assembly" | "pcb") {
            for input in &graph.inputs[pin] {
                let kind = text(graph.spec(input), "kind");
                if (parent == "assembly" && DESIGNS.contains(&kind))
                    || (parent == "pcb" && kind == "schematic")
                {
                    pending.push(input);
                }
            }
        }
    }
    // A purchased assembly may have no drawing. Bind the check to its
    // selected bill so changing the purchased parts invalidates the result.
    let targets = &graph.inputs[text(claim, "test")];
    let bills = pinned_bills(
        graph.store,
        graph.spec(graph.config.as_ref().unwrap()),
        targets.intersection(design),
        graph.historical_format.is_none_or(|f| f >= 11),
    );
    tested.retain(|p| {
        implemented.contains(p)
            || (graph.spec(p)["kind"] == "assembly"
                && bills.iter().any(|b| graph.inputs[b].contains(p)))
    });
    tested
}

fn verification_matrix(
    graph: &Graph,
    design: &Pins,
    implemented: &Pins,
    evidence: &[&str],
    review: &Pins,
) -> (Vec<Value>, Pins) {
    let mut rows = Vec::new();
    let mut covered = Pins::new();
    let mut joints = BTreeMap::new();
    let legacy = graph.historical_format.is_some_and(|f| f < 8);
    for pin in design
        .iter()
        .filter(|p| graph.spec(p)["kind"] == "interface" || graph.spec(p)["joint"] == true)
    {
        let sides = implementations(graph, design, pin, |_| false);
        if sides.len() > 1 {
            joints.insert(pin.as_str(), sides);
        }
    }
    let tested: BTreeMap<_, _> = evidence
        .iter()
        .map(|&result| {
            (
                result,
                tested_designs(graph, design, implemented, graph.spec(result)),
            )
        })
        .collect();
    let empty = BTreeSet::new();
    for pin in design {
        let spec = graph.spec(pin);
        let obligation = OBLIGATIONS.contains(&text(spec, "kind"));
        let fit = joints.get(pin.as_str()).unwrap_or(&empty);
        if !obligation && spec.get("verification").is_none() && fit.is_empty() {
            continue;
        }
        let mut passes = BTreeSet::new();
        let mut verified = Pins::new();
        let mut rejected = Vec::new();
        let consumers = walk(&graph.consumers, [pin.as_str()]);
        for &result in evidence {
            let claim = graph.spec(result);
            let test = text(claim, "test");
            let targets = &graph.inputs[test];
            if !targets.iter().any(|t| graph.spec(t)["id"] == spec["id"]) {
                continue;
            }
            let subjects: BTreeSet<_> = names(claim, "subjects").collect();
            let reason = if !matches_target(graph.store, targets, pin) {
                "wrong-revision"
            } else if claim["outcome"] != "pass" {
                "not-passing"
            } else if graph.latest(result) != result {
                "superseded"
            } else if review.contains(result) {
                "needs-review"
            } else if spec
                .get("verification")
                .is_some_and(|v| v != &graph.spec(test)["mode"])
            {
                "wrong-mode"
            } else if !subjects.iter().all(|s| design.contains(*s)) {
                "outside-design"
            } else if !fit.is_subset(&subjects) {
                "missing-side"
            } else if !subjects.iter().any(|s| consumers.contains(*s)) {
                "unrelated-subject"
            } else if obligation && tested[result].is_disjoint(&consumers) {
                "no-implementation"
            } else {
                passes.insert(result);
                if !obligation && graph.historical_format == Some(8) {
                    // This writer still followed supporting subjects on interface rows.
                    verified.extend(
                        walk(&graph.inputs, subjects)
                            .intersection(&consumers)
                            .cloned(),
                    );
                } else {
                    verified.extend(tested[result].intersection(&consumers).cloned());
                }
                continue;
            };
            rejected.push(json!({"pin":result,"test":test,"reason":reason}));
        }
        let mut row = json!({"requirement":pin,"title":spec["title"],"criterion":spec["criterion"],
            "verification":spec["verification"],"passes":passes,"fit_subjects":fit});
        if passes.is_empty() {
            row["rejected"] = Value::Array(rejected);
        } else if obligation && !legacy {
            // A separate joint check covers the link to the other sides only
            // if this obligation was checked on an actual implementation.
            let required = implementations(graph, design, pin, |p| {
                joints
                    .get(p)
                    .is_some_and(|sides| sides.iter().any(|side| verified.contains(*side)))
            });
            let missing: Vec<_> = required
                .into_iter()
                .filter(|p| !verified.contains(*p))
                .collect();
            if !missing.is_empty() {
                row["missing_subjects"] = json!(missing);
            }
        }
        covered.extend(verified);
        rows.push(row);
    }
    (rows, covered)
}

pub fn evaluate(
    graph: &Graph,
    config: &str,
    design: &Pins,
    review: &mut Pins,
    out: &mut Vec<Value>,
) -> Vec<Value> {
    let selected = graph.spec(config);
    scope(graph, selected, design, review, out);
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
    let implemented = source_designs(graph, design);
    let (matrix, covered) = verification_matrix(graph, design, &implemented, &evidence, review);
    if (implemented.is_empty() && covered.is_empty())
        || !design.iter().any(|p| graph.spec(p)["kind"] == "need")
    {
        out.push(issue(
            "empty-design",
            config,
            "Select a need and a design with native sources or a checked bill",
        ));
    }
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
        let pin = text(row, "requirement");
        // A test of another obligation cannot fill a gap on this one.
        // Designs with no applicable evidence already have untested-design.
        let missing: Vec<_> = names(row, "missing_subjects")
            .filter(|s| covered.contains(*s) || graph.spec(s)["kind"] == "assembly")
            .collect();
        if !missing.is_empty() {
            review.extend(missing.iter().map(|s| s.to_string()));
            let message = if missing
                .iter()
                .any(|p| graph.spec(p)["kind"] == "assembly" && !implemented.contains(*p))
            {
                "Check the remaining implementations. For a purchased assembly, pin its bill in the test's uses"
            } else {
                "Check this requirement on the remaining implementations"
            };
            out.push(
                json!({"code":"partial-coverage","pin":pin,"subjects":missing,"message":message}),
            );
        }
        if row["passes"] != json!([]) {
            continue;
        }
        if row["fit_subjects"] != json!([]) {
            let message = if graph.spec(pin)["joint"] == true {
                "Check this limit on the combined design. Name every listed subject in one result"
            } else {
                "Check all sides of the interface together"
            };
            out.push(
                json!({"code":"fit","pin":pin,"subjects":row["fit_subjects"],"message":message}),
            );
        } else if items(row, "rejected")
            .iter()
            .any(|r| r["reason"] == "no-implementation")
        {
            out.push(issue(
                "unverified",
                pin,
                "Check the linked implementation. For a purchased assembly, pin its bill in the test's uses",
            ));
        } else {
            out.push(issue("unverified", pin, "No applicable passing evidence"));
        }
    }
    matrix
}
