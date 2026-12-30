//! Match the test method, subjects and exact requirement revisions in a selection.

use crate::fields::{items, names, text};
use crate::graph::{Edges, Graph, Pins, revision, walk};
use crate::model::{DESIGNS, OBLIGATIONS, same_test};
use crate::store::Store;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn issue(code: &str, pin: &str, message: &str) -> Value {
    json!({"code":code,"pin":pin,"message":message})
}

pub(crate) struct Adverse {
    pub(crate) pin: String,
    targets: Pins,
    subjects: Pins,
    /// Old numbers that actually carried this result into the selection.
    pub(crate) renamed: Edges,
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

/// A test of a unit includes its design members. It does not cover every
/// supporting input in the dependency graph.
fn tested_members<'a>(
    store: &Store,
    inputs: &'a Edges,
    roots: impl Iterator<Item = &'a str>,
) -> Pins {
    let mut tested = Pins::new();
    let mut pending = roots.collect::<Vec<_>>();
    while let Some(pin) = pending.pop() {
        if !tested.insert(pin.to_owned()) {
            continue;
        }
        let parent = text(&store.specs[pin], "kind");
        if matches!(parent, "assembly" | "pcb") {
            for input in &inputs[pin] {
                let kind = text(&store.specs[input], "kind");
                if (parent == "assembly" && DESIGNS.contains(&kind))
                    || (parent == "pcb" && kind == "schematic")
                {
                    pending.push(input);
                }
            }
        }
    }
    tested
}

/// Follow a disassembled unit to the first retained designs on each branch.
/// A shared member unrelated to this requirement does not carry the failure.
fn assembly_subjects(
    store: &Store,
    inputs: &Edges,
    old: &str,
    design: &Pins,
    targets: &Pins,
    retained: &mut impl FnMut(&str) -> Pins,
    successors: Option<&Pins>,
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
            if kind == "assembly" && (members.is_empty() || successors.is_some()) {
                pending.push(part);
            }
            shared.extend(members);
        }
    }
    if let Some(current) = successors {
        // A retained assembly can shrink. Its repeat covers only the parts
        // still inside it. Check the ones that moved outside separately.
        let inside = current
            .union(&shared)
            .filter(|p| store.specs[*p]["kind"] == "assembly")
            .flat_map(|p| &inputs[p])
            .filter(|p| DESIGNS.contains(&text(&store.specs[*p], "kind")))
            .map(String::as_str);
        let covered = tested_members(store, inputs, inside);
        shared.retain(|p| !covered.contains(p));
    }
    if shared.is_empty() {
        return shared;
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

/// Show the affected work without claiming that a new limit is equivalent.
fn removed_target(
    store: &Store,
    inputs: &Edges,
    pin: &str,
    previous: &Pins,
    later: Option<&String>,
    follow_models: bool,
    retained: &impl Fn(&str) -> crate::renumber::Successors,
) -> Option<Value> {
    if previous.is_empty() {
        return None;
    }
    let result = &store.specs[pin];
    let test = text(result, "test");
    let mut subjects = Pins::new();
    for old in names(result, "subjects") {
        if follow_models {
            // A shared fixture can be present without having
            // implemented the absent limit, even in the old test.
            let before = walk(inputs, [old]);
            if !previous.iter().any(|t| matches_target(store, &before, t)) {
                continue;
            }
        }
        let current = retained(old).matched;
        if follow_models && current.is_empty() {
            for member in tested_members(store, inputs, [old].into_iter()) {
                if member != old {
                    subjects.extend(retained(&member).matched);
                }
            }
        } else {
            subjects.extend(current);
        }
    }
    let first = subjects.first()?;
    let joint = previous.iter().any(|p| store.specs[p]["joint"] == true);
    let scope = if joint {
        "a joint limit"
    } else {
        "a test target"
    };
    let mut row = json!({"code":"removed-target","pin":first,
        "failure":pin,"test":test,"subjects":subjects,"previous_targets":previous,
        "next":["show",pin],
        "question":format!("{pin} tested related work against {scope} outside this selection. Does the earlier limit still apply? Check the scope of any repeat.")});
    if let Some(later) = later
        && revision(later) > revision(pin)
        && store.specs[later]["outcome"] == "pass"
    {
        row["later_pass"] = json!(later);
    }
    Some(row)
}

/// A failure follows the affected work forward, including reissued assemblies.
/// A trial of a later draft does not disqualify an earlier selection.
pub(crate) fn adverse(
    store: &Store,
    config: &str,
    inputs: &Edges,
    reviewed: &BTreeMap<String, String>,
    historical_format: Option<u64>,
) -> (Vec<Adverse>, Vec<Value>) {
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
    let renumbers = crate::renumber::Renumberings::new(store, historical_format, &design, config);
    let follow_explicit = historical_format.is_none_or(|f| f >= 23);
    let follow_models = historical_format.is_none_or(|f| f >= 27);
    let retained = |old: &str| {
        if follow_models && active(old).is_none() {
            return renumbers.trial_successors(old);
        }
        if by_id.contains_key(id(old)) {
            // A service kit can contain the original and a named upgrade
            // of a later prototype. Keep each continuing role in the trial.
            let mut matched: Pins = active(old).into_iter().cloned().collect();
            if follow_explicit {
                matched.extend(renumbers.declared_replacements(old));
            }
            return crate::renumber::Successors {
                matched,
                ..Default::default()
            };
        }
        renumbers.replacements(old, design.iter())
    };
    let purchased = |pin: &str| {
        store.specs[pin]["kind"] == "assembly"
            && store.records[pin]["hashes"] == json!({})
            && !inputs[pin]
                .iter()
                .any(|p| DESIGNS.contains(&text(&store.specs[p], "kind")))
    };
    let follow_bills = historical_format.is_none_or(|f| f >= 11);
    let follow_members = historical_format.is_none_or(|f| f >= 22);
    let mut findings = Vec::new();
    let mut questions = Vec::new();
    'results: for (pin, result) in &store.specs {
        if result["kind"] != "evidence"
            || result["outcome"] == "pass"
            || names(selected, "evidence").any(|p| p == pin)
        {
            continue;
        }
        let mut renamed = Edges::new();
        let mut siblings = Edges::new();
        let mut compared = Pins::new();
        let mut follow = |old: &str| {
            if let Some(current) = renamed.get(old) {
                return current.clone();
            }
            let current = retained(old);
            if follow_members && !by_id.contains_key(id(old)) {
                compared.insert(old.to_owned());
            }
            if !current.matched.is_empty() && !by_id.contains_key(id(old)) {
                renamed.insert(old.to_owned(), current.matched.clone());
                if !current.siblings.is_empty() {
                    siblings.insert(old.to_owned(), current.siblings);
                }
            }
            current.matched
        };
        let test = text(result, "test");
        let targets: Pins = inputs[test]
            .iter()
            .flat_map(|p| {
                if historical_format.is_none_or(|f| f >= 16)
                    && DESIGNS.contains(&text(&store.specs[p], "kind"))
                {
                    follow(p)
                } else {
                    active(p).into_iter().cloned().collect()
                }
            })
            .collect();
        // A repeat may address the surviving targets only. Keep the other
        // limits visible even after the team dismantles the tested unit.
        if follow_models || (historical_format == Some(26) && targets.is_empty()) {
            let previous: Pins = inputs[test]
                .iter()
                .filter(|p| {
                    let kind = text(&store.specs[*p], "kind");
                    (OBLIGATIONS.contains(&kind) || kind == "interface")
                        && !by_id.contains_key(id(p))
                })
                .cloned()
                .collect();
            if let Some(row) = removed_target(
                store,
                inputs,
                pin,
                &previous,
                reviewed.get(id(pin)),
                follow_models,
                &retained,
            ) {
                questions.push(row);
            }
        }
        let mut separate_roles = |old: &str, covered: &Pins, matched: Option<&Pins>| {
            if by_id.contains_key(id(old)) {
                return;
            }
            for (current, group) in renumbers.separate_roles(old, matched) {
                if covered.contains(current) {
                    continue;
                }
                questions.push(json!({"code":"separate-roles","pin":current,"other_subject":old,
                    "failure":pin,"together_in":group,"next":["show",pin],
                    "question":format!("{group} used both designs from one source. The check treats {old} as a separate role. Does its result {pin} also apply here? If {current} is a new number for {old}, name {old} with replaces and repeat the test.")}));
            }
        };
        if targets.is_empty() {
            if names(result, "subjects").any(|old| inputs[test].contains(old)) {
                for old in names(result, "subjects") {
                    separate_roles(old, &targets, None);
                }
            }
            continue;
        }
        let mut subjects = Pins::new();
        let mut shared_assemblies = Vec::new();
        let mut later_trial = false;
        let mut unchanged_fixture = true;
        for old in names(result, "subjects") {
            let current = follow(old);
            if !follow_models && by_id.contains_key(id(old)) && current.is_empty() {
                // This experiment used a later revision than the selection.
                continue 'results;
            }
            let assembly = store.specs[old]["kind"] == "assembly";
            let earlier = if current.is_empty() {
                let mut pins = renumbers.earlier_reissues(old);
                if follow_models && let Some(prior) = by_id.get(id(old)) {
                    pins.insert((*prior).clone());
                }
                pins
            } else {
                Pins::new()
            };
            if follow_models {
                if earlier.is_empty() {
                    unchanged_fixture &= renumbers.unchanged_role(old, &current);
                } else {
                    later_trial = true;
                }
            } else if !assembly
                && !earlier.is_empty()
                && names(result, "subjects").all(|p| {
                    p == old
                        || (design.contains(p) && renumbers.declared_replacements(p).is_empty())
                })
            {
                // Format 26 stopped at the first qualifying reissue.
                continue 'results;
            }
            if assembly && (current.is_empty() || follow_members) {
                let mut member = |p: &str| {
                    if follow_members {
                        follow(p)
                    } else {
                        retained(p).matched
                    }
                };
                let outside = assembly_subjects(
                    store,
                    inputs,
                    old,
                    &design,
                    &targets,
                    &mut member,
                    // Members that left a prototype still need a check if
                    // they appear elsewhere in the selection.
                    follow_members.then_some(if current.is_empty() {
                        &earlier
                    } else {
                        &current
                    }),
                );
                for other in outside {
                    if follow_explicit
                        && !current.is_empty()
                        && let Some(group) = renumbers.existing_assembly(old, &other)
                        && !walk(inputs, [old]).contains(&other)
                    {
                        shared_assemblies.push((old, other, group));
                    } else {
                        unchanged_fixture = false;
                        subjects.insert(other);
                    }
                }
                // A bought unit may have neither drawings nor design members.
                // Its pinned bill supplies the continuity across a renumber.
                // Do not match other units by a common requirement or SKU.
                if current.is_empty() && follow_bills && purchased(old) {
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
                                unchanged_fixture = false;
                                subjects.insert(next.clone());
                            }
                        }
                    }
                }
            }
            subjects.extend(current);
        }
        // A later prototype can have several changed parts. Exempt the
        // earlier selection only after accounting for every role and spare.
        if later_trial && unchanged_fixture {
            continue;
        }
        let covered = if follow_members
            && (!compared.is_empty() || !siblings.is_empty() || !shared_assemblies.is_empty())
        {
            tested_members(store, inputs, subjects.iter().map(String::as_str))
        } else {
            subjects.clone()
        };
        if follow_members {
            for old in &compared {
                separate_roles(old, &covered, renamed.get(old));
            }
        } else if subjects.is_empty() {
            for old in names(result, "subjects") {
                separate_roles(old, &subjects, None);
            }
        }
        if subjects.is_empty() {
            continue;
        }
        for (old, other, group) in shared_assemblies {
            if !covered.contains(&other) {
                questions.push(json!({"code":"separate-roles","pin":other,"other_subject":old,
                    "failure":pin,"together_in":group,"next":["show",pin],
                    "question":format!("{group} already used {other} alongside {old}. Does the failure {pin} concern a shared member that still needs a check on {other}?")}));
            }
        }
        // A joint trial can name a sibling directly. Ask only about parts
        // that would otherwise escape review of this particular failure.
        for (old, others) in siblings {
            let named = renumbers.declared_replacements(&old);
            let numbers = named.iter().cloned().collect::<Vec<_>>().join(", ");
            for other in others
                .difference(&covered)
                .filter(|p| !targets.contains(*p))
            {
                questions.push(json!({"code":"separate-roles","pin":other,"other_subject":old,
                    "failure":pin,"together_in":config,"named_replacements":named,"next":["show",pin],
                    "question":format!("The replacements for {old} include {numbers}. The check treats {other} as a separate role. Does the result {pin} also apply to it?")}));
            }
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
            renamed,
            retest,
            rejected,
        });
    }
    (findings, questions)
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
    // Assess each repeat against its own inputs before withholding credit
    // for other unresolved failures. The result IDs cannot decide freshness.
    let mut disputed = Pins::new();
    for Adverse {
        pin,
        targets,
        subjects,
        retest,
        rejected,
        ..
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
        let mut issue = json!({
            "code":"conflicting-evidence", "pin":pin, "conflicts":conflicting,
            "test":test, "targets":targets, "subjects":subjects,"rejected_retests":attempts,
            "message":format!("Use the same test ID as {test} in {mode} mode. Revise it for changed inputs or commands. Check the current targets and subjects. Review the pass under result ID {id} or select evidence that explicitly retests {pin}.")
        });
        if names(failed, "subjects").any(|p| !subjects.contains(p)) {
            issue["observed_subjects"] = failed["subjects"].clone();
            if subjects.len() > items(failed, "subjects").len() {
                issue["message"] = json!(format!(
                    "{} If one generator makes several parts, check the bill slots or name each prior design with replaces.",
                    text(&issue, "message")
                ));
            }
        }
        out.push(issue);
        disputed.extend(conflicting.into_iter().map(String::from));
    }
    review.extend(disputed);
}

/// Stop at the first implementation on each branch. A container downstream
/// of a design does not add another implementation or another side to a fit.
pub(crate) fn implementations<'a>(
    graph: &'a Graph,
    design: &'a Pins,
    pin: &'a str,
    checked_joint: impl Fn(&'a str) -> bool,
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

    let mut tested = tested_members(graph.store, &graph.inputs, subjects);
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

fn verification_matrix<'a>(
    graph: &'a Graph,
    design: &'a Pins,
    implemented: &Pins,
    evidence: &[&str],
    review: &Pins,
) -> (Vec<Value>, Pins) {
    let mut rows = Vec::new();
    let mut covered = Pins::new();
    // Keep both exact rows, but a spelling correction cannot divide the
    // contributors to a single combined limit into two independent groups.
    let joint_key = |p: &'a str| {
        if graph.historical_format.is_none_or(|f| f >= 23) {
            graph.store.before_clarifications(p)
        } else {
            p
        }
    };
    let mut joints = BTreeMap::<_, BTreeSet<_>>::new();
    let legacy = graph.historical_format.is_some_and(|f| f < 8);
    for pin in design
        .iter()
        .filter(|p| graph.spec(p)["kind"] == "interface" || graph.spec(p)["joint"] == true)
    {
        let sides = implementations(graph, design, pin, |_| false);
        joints.entry(joint_key(pin)).or_default().extend(sides);
    }
    joints.retain(|_, sides| sides.len() > 1);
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
        let fit = joints.get(joint_key(pin)).unwrap_or(&empty);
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
                    .get(joint_key(p))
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
