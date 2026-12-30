//! Independent, versioned review questions. A question points at a claim.
//! It does not become an input of the design or invalidate a recorded run.
use crate::error::{Result, ensure};
use crate::fields::{names, text};
use crate::graph::{Graph, Pins, walk, walk_where};
use crate::materials;
use crate::model::{DESIGNS, OBLIGATIONS, split_pin};
use serde_json::{Value, json};
use std::collections::BTreeMap;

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

/// A new draft never displaces a reviewed question or answer. Reviewed
/// clarifications and re-quotes can retain an earlier pin in the selection.
fn equivalent(g: &Graph, current: &str, target: &str) -> bool {
    current == target
        || (g.historical_format.is_none_or(|f| f >= 12)
            && g.store.records[target]["state"] == "reviewed"
            && g.equivalent(current, target))
}

pub(crate) fn applicable<'a>(g: &'a Graph, active: &'a Pins) -> Vec<(&'a str, &'a str)> {
    let mut matched = Vec::new();
    let renumbers = g
        .config
        .as_ref()
        .filter(|_| g.historical_format.is_none_or(|f| f >= 24))
        .map(|config| {
            crate::renumber::Renumberings::new(g.store, g.historical_format, active, config)
        });
    for (id, head) in &g.store.heads {
        if g.spec(head)["kind"] != "challenge" {
            continue;
        }
        let first = &g.store.specs[&format!("{id}@1")];
        let original = text(first, "target");
        let (key, start) = split_pin(original).unwrap();
        // A declared continuation carries the question, even when the kit
        // also contains the original. A shared file or slot is only a lead.
        let continued = renumbers
            .as_ref()
            .filter(|_| DESIGNS.contains(&text(g.spec(original), "kind")))
            .map(|index| index.declared_replacements(original))
            .unwrap_or_default();
        for p in g.reviewed.get(id).into_iter().chain(Some(head).filter(|p| {
            g.store.records[*p]["state"] == "draft"
                && g.store.records[*p].get("retirement").is_none()
        })) {
            let target = text(g.spec(p), "target");
            if g.config.is_none() {
                matched.push((p.as_str(), target));
                continue;
            }
            for current in active {
                if (g.spec(current)["id"] == key
                    && (crate::graph::revision(current) >= start
                        || equivalent(g, current, original)))
                    || continued.contains(current)
                {
                    matched.push((p.as_str(), current.as_str()));
                }
            }
        }
    }
    matched
}

fn names_subject(g: &Graph, result: &str, current: &str) -> bool {
    names(g.spec(result), "subjects").any(|p| p == current)
}

pub(crate) struct Previous {
    pub selection: Option<String>,
    subject: String,
    replacements: Pins,
    prompt: bool,
}

/// A shared binding or a matching slot can direct a reviewer to the
/// question. Neither establishes the identity of the replacement.
fn replacements(
    g: &Graph,
    old: &Graph,
    previous: &Pins,
    subject: &str,
    renumbers: &crate::renumber::Renumberings,
) -> Pins {
    let kind = text(old.spec(subject), "kind");
    if DESIGNS.contains(&kind) {
        // A successor can already be in use while the last batch of
        // the earlier drawing is still selected.
        if g.historical_format.is_none_or(|f| f >= 19) {
            return renumbers.replacements(subject, g.active.iter()).matched;
        }
        return renumbers
            .replacements(subject, g.active.difference(previous))
            .matched;
    }
    let mut found = Pins::new();
    if matches!(kind, "part" | "bom") {
        let mut slots = std::collections::BTreeSet::new();
        for pin in old.consumers[subject].intersection(previous) {
            let bill = old.spec(pin);
            for line in materials::active(bill, old.variant()).filter(|r| r["item"] == subject) {
                slots.insert((text(bill, "id"), text(line, "slot")));
            }
        }
        for pin in g.active.iter().filter(|p| g.spec(p)["kind"] == "bom") {
            let bill = g.spec(pin);
            for line in materials::active(bill, g.variant()) {
                if slots.contains(&(text(bill, "id"), text(line, "slot"))) {
                    found.insert(text(line, "item").to_owned());
                }
            }
        }
    }
    found
}

/// Show all removed questions at a transition. Keep a lead in later
/// revisions while the same drawing or bill slot still connects them.
pub(crate) fn previous(g: &Graph, visible: &Pins) -> BTreeMap<String, Previous> {
    let mut prior = BTreeMap::new();
    let Some(config) = &g.config else {
        return prior;
    };
    let (id, rev) = split_pin(config).unwrap();
    if g.historical_format
        .is_some_and(|f| f < 15 || (f < 20 && rev == 1))
    {
        return prior;
    }
    let mut missing: Pins = g
        .reviewed
        .values()
        .filter(|p| g.spec(p)["kind"] == "challenge" && !visible.contains(*p))
        .cloned()
        .collect();
    let mut transition = true;
    let mut added = Pins::new();
    let renumbers =
        crate::renumber::Renumberings::new(g.store, g.historical_format, &g.active, config);
    for n in (1..rev).rev() {
        if missing.is_empty() {
            break;
        }
        let base = format!("{id}@{n}");
        if g.store.records[&base]["state"] != "reviewed" {
            continue;
        }
        // Reconstruct the preceding review including inferred repeats.
        // Older design leads need only the explicit selection. Reuse the
        // index when the variant and board substitutions are identical.
        let earlier;
        let selected;
        let (old, active) = if !transition
            && ["variant", "compatibility"]
                .iter()
                .all(|k| g.spec(&base)[k] == g.spec(config)[k])
        {
            selected = g.upstream(&base);
            (g, &selected)
        } else {
            let Ok(index) = Graph::at_format(g.store, Some(&base), g.historical_format) else {
                transition = false;
                continue;
            };
            earlier = index;
            (&earlier, &earlier.active)
        };
        for (pin, subject) in applicable(old, active) {
            if !missing.remove(pin) {
                continue;
            }
            let replacements = replacements(g, old, active, subject, &renumbers);
            if transition || !replacements.is_empty() {
                prior.insert(
                    pin.into(),
                    Previous {
                        selection: Some(base.clone()),
                        subject: subject.into(),
                        prompt: transition || !replacements.is_disjoint(&added),
                        replacements,
                    },
                );
            }
        }
        if transition {
            missing.retain(|p| {
                let kind = text(g.spec(text(g.spec(p), "target")), "kind");
                matches!(kind, "part" | "bom") || DESIGNS.contains(&kind)
            });
            if !missing.is_empty() {
                added = &g.active - active;
            }
        }
        transition = false;
    }
    // A replacement may be the first configuration the team adopted.
    // Keep a lead when a design names a predecessor or a trial already
    // links the two. Neither link grants approval to the earlier answer.
    for pin in missing {
        let subject = text(g.spec(&pin), "target");
        if !DESIGNS.contains(&text(g.spec(subject), "kind")) {
            continue;
        }
        let mut replacements = renumbers.declared_replacements(subject);
        if g.historical_format.is_none_or(|f| f >= 21) {
            for (old, current) in g.adverse.iter().flat_map(|a| &a.renamed) {
                if g.spec(old)["id"] != g.spec(subject)["id"] {
                    continue;
                }
                if crate::graph::revision(old) >= crate::graph::revision(subject) {
                    replacements.extend(current.iter().cloned());
                } else if g.historical_format.is_none_or(|f| f >= 22) {
                    // A question raised after the trial still matters if its
                    // own revision leads to the same replacement.
                    let later = renumbers.replacements(subject, g.active.iter());
                    replacements.extend(current.intersection(&later.matched).cloned());
                }
            }
        }
        if !replacements.is_empty() {
            prior.insert(
                pin,
                Previous {
                    selection: None,
                    subject: subject.into(),
                    prompt: transition || !replacements.is_disjoint(&added),
                    replacements,
                },
            );
        }
    }
    prior
}

/// Approval records a review of a pin. It cannot certify every selection.
pub(crate) fn approval_prompts(g: &Graph, pin: &str) -> Vec<Value> {
    let spec = g.spec(pin);
    match text(spec, "kind") {
        "challenge" if spec.get("answer").is_some() => vec![json!({
            "code":"answer-scope","pin":pin,"next":["find",pin],
            "question":"This approval does not check the answer against a selection. Check the causes and applied support in each configuration listed in challenge_in."
        })],
        "configuration"
            if g.store.specs.values().any(|s| {
                s["kind"] == "challenge" || (s["kind"] == "evidence" && s["outcome"] != "pass")
            }) =>
        {
            let Ok(selected) = Graph::new(g.store, Some(pin)) else {
                return vec![];
            };
            let mut out = Vec::new();
            let options: Pins = selected.other_options(pin).into_keys().collect();
            let mut visible = Pins::new();
            let mut prior = Pins::new();
            for (p, current) in applicable(&selected, &(&selected.active | &options)) {
                visible.insert(p.to_owned());
                let question = g.spec(p);
                if selected.active.contains(current)
                    && g.store.records[p]["state"] == "reviewed"
                    && g.spec(text(question, "target"))["id"] != g.spec(current)["id"]
                    && !names(question, "support")
                        .any(|s| selected.active.contains(s) && names_subject(g, s, current))
                {
                    prior.insert(p.to_owned());
                }
            }
            prior.extend(
                previous(&selected, &visible)
                    .into_iter()
                    .filter_map(|(pin, lead)| lead.prompt.then_some(pin)),
            );
            if !prior.is_empty() {
                out.push(json!({
                    "code":"prior-questions","pin":pin,"challenges":prior,
                    "next":["check","--config",pin],
                    "question":"Do any questions about earlier targets still apply to this selection?"
                }));
            }
            let failures: Vec<_> = selected
                .adverse
                .iter()
                .filter(|a| a.retest.is_none())
                .map(|a| &a.pin)
                .collect();
            if !failures.is_empty() {
                out.push(json!({
                    "code":"prior-failures","pin":pin,"failures":failures,
                    "next":["check","--config",pin],
                    "question":"These earlier trials have no matching reviewed repeat. Which checks must you repeat on this selection?"
                }));
            }
            out.extend(selected.trial_questions);
            out
        }
        _ => Vec::new(),
    }
}

/// Follow the implementation's own rationale, including derived limits.
/// A member design and a bill each start a separate scope. Testing a
/// cabinet's fit does not test the assumptions of every device inside.
fn supports_claim(g: &Graph, tested: &Pins, credit: &Pins, test: &str, target: &str) -> bool {
    let claim = g.spec(target);
    let kind = text(claim, "kind");
    let subject = claim["choice"].as_str().unwrap_or(target);
    let procedure = &g.inputs[test];
    let mut placements = Pins::new();
    if kind == "part" {
        // A bill pin can identify a purchase through a line that names
        // the tested design. Do not descend into other bills or positions.
        let variant = g.variant();
        for pin in procedure.iter().filter(|p| g.spec(p)["kind"] == "bom") {
            for line in materials::active(g.spec(pin), variant) {
                if line["item"] == target
                    && let Some(d) = line["design"].as_str()
                {
                    placements.insert(d.to_owned());
                }
            }
        }
    }
    tested.iter().any(|d| {
        if kind == "part" && !placements.contains(d) {
            return false;
        }
        if DESIGNS.contains(&kind) {
            if d != subject {
                return false;
            }
            if procedure.contains(subject) {
                // The procedure explicitly checks integration of this design.
                return !credit.is_disjoint(&g.upstream(d));
            }
        }
        let local = walk_where(&g.inputs, [d.as_str()], |p| {
            let k = text(g.spec(p), "kind");
            k != "bom" && !DESIGNS.contains(&k)
        });
        (kind == "part" || local.contains(subject)) && !credit.is_disjoint(&local)
    })
}

/// A requirement needs credit on its own row. An exact purchasing check
/// can answer a question about a part or bill without adding a requirement.
fn rejecting_reason(
    g: &Graph,
    target: &str,
    support: &str,
    matrix: &[Value],
    review: &Pins,
) -> Option<&'static str> {
    let config = g.spec(g.config.as_ref().unwrap());
    if !names(config, "evidence").any(|p| p == support) {
        return Some("support-unselected");
    }
    let claim = g.spec(target);
    let kind = text(claim, "kind");
    let result = g.spec(support);
    let test = text(result, "test");
    let historical = g.historical_format.is_some_and(|f| f < 13);
    if !historical && matches!(kind, "part" | "bom") && g.inputs[test].contains(target) {
        if result["outcome"] != "pass" || g.latest(support) != support || review.contains(support) {
            return Some("support-uncredited");
        }
        let design = walk(&g.inputs, names(config, "roots"));
        return (!design.contains(target)).then_some("support-unrelated");
    }
    let credit: Pins = matrix
        .iter()
        .filter(|r| names(r, "passes").any(|p| p == support))
        .map(|r| text(r, "requirement").to_owned())
        .collect();
    if credit.is_empty() {
        return Some("support-uncredited");
    }
    let relevant = if OBLIGATIONS.contains(&kind)
        || (kind == "interface" && matrix.iter().any(|r| r["requirement"] == target))
    {
        credit.contains(target)
    } else if kind == "test" {
        test == target
    } else if matches!(kind, "part" | "bom") && g.historical_format.is_some_and(|f| f < 14) {
        g.upstream(support).contains(target)
    } else {
        let design = walk(&g.inputs, names(config, "roots"));
        let implemented = crate::evidence::source_designs(g, &design);
        let mut tested = crate::evidence::tested_designs(g, &design, &implemented, result);
        let scoped = g.historical_format.is_none_or(|f| f >= 14);
        let subject = claim["choice"].as_str().unwrap_or(target);
        if !historical && !g.inputs[test].contains(subject) {
            // A whole-machine test includes many members. Unless the
            // procedure pins the claim itself, follow only the designs
            // implementing the credited requirement.
            let mut relevant: std::collections::BTreeSet<_> = credit
                .iter()
                .flat_map(|p| crate::evidence::implementations(g, &design, p, |_| false))
                .collect();
            if scoped {
                // Only a named subject can claim credit through a derived
                // requirement that has its own acceptance check.
                relevant.extend(names(result, "subjects"));
            }
            tested.retain(|d| relevant.contains(d.as_str()));
        }
        if scoped {
            return (!supports_claim(g, &tested, &credit, test, target))
                .then_some("support-unrelated");
        }
        // Reconstruct answers that the earlier writers accepted.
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

fn rejection(g: &Graph, config: &str, target: &str, result: &str, code: &str) -> Value {
    let test = text(g.spec(result), "test");
    let (message, next) = match code {
        "support-unselected" => (
            "This result is outside the selection. Check the evidence pins.".into(),
            json!(["show", config]),
        ),
        "support-uncredited" => (
            "This result has no current credit. Check the outcome, inputs and coverage.".into(),
            json!(["context", result, "--config", config]),
        ),
        _ => {
            let message = if matches!(text(g.spec(target), "kind"), "pcb" | "assembly")
                && !g.inputs[test].contains(target)
            {
                let design = if g.spec(target)["kind"] == "pcb" {
                    "layout"
                } else {
                    "assembled unit"
                };
                format!(
                    "This result does not cover the claim. Check the actual {design}. Pin {target} in the test's uses and repeat the check. Adding the link alone is insufficient."
                )
            } else {
                "This result does not cover the claim. Compare the test inputs and subjects with the credited requirement.".into()
            };
            (message, json!(["show", test]))
        }
    };
    json!({"code":code,"pin":result,"message":message,"next":next})
}

pub(crate) fn evaluate(
    g: &Graph,
    active: &Pins,
    matrix: &[Value],
    review: &mut Pins,
    out: &mut Vec<Value>,
) -> Vec<Value> {
    let mut rows = Vec::new();
    let claims = applicable(g, active);
    for &(pin, current) in &claims {
        let mut row = g.node(pin);
        let spec = g.spec(pin);
        let target = text(spec, "target");
        let mut causes = Vec::new();
        if let Some(config) = &g.config {
            let replacement = g.spec(current)["id"] != g.spec(target)["id"];
            if !replacement && !equivalent(g, current, target) {
                causes.push(
                    json!({"code":"target-changed","pin":current,"previous":target,
                    "message":"The subject changed. Review the question against the new revision.",
                    "next":["diff",target,current]}),
                );
            }
            let mut applied = Vec::new();
            let mut rejected = Vec::new();
            for result in names(spec, "support") {
                if let Some(code) = rejecting_reason(g, current, result, matrix, review) {
                    rejected.push(rejection(g, config, current, result, code));
                } else {
                    applied.push(result);
                }
            }
            if applied.is_empty() {
                causes.extend(rejected);
            } else if spec["support_mode"] != "any" {
                // In a kit, test each named result on its own model. Every
                // required result must still be selected and credited.
                causes.extend(rejected.into_iter().filter(|row| {
                    let result = text(row, "pin");
                    g.historical_format.is_some_and(|f| f < 26)
                        || row["code"] != "support-unrelated"
                        || names_subject(g, result, current)
                        || !claims.iter().any(|&(question, model)| {
                            question == pin && names_subject(g, result, model)
                        })
                }));
            }
            if replacement
                && !applied
                    .iter()
                    .any(|result| names_subject(g, result, current))
            {
                causes.push(json!({"code":"target-changed","pin":current,"previous":target,
                    "message":"This design names a predecessor. Review the question and support the answer with a credited result that names this exact replacement in subjects.",
                    "next":["context",current,"--config",config]}));
            }
            if spec.get("answer").is_some() {
                row["applied_support"] = json!(applied);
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
    if let Some(config) = &g.config {
        let via = g.other_options(config);
        let options: Pins = via
            .keys()
            .filter(|p| !active.contains(*p))
            .cloned()
            .collect();
        for (pin, option) in applicable(g, &options) {
            let mut row = g.node(pin);
            row["option"] = json!(option);
            row["via"] = json!(via[option]);
            row["status"] = json!("outside-selection");
            row["blocking"] = json!(false);
            row["causes"] = json!([]);
            row["next"] = json!(["history", pin]);
            rows.push(row);
        }
        let visible = rows.iter().map(|r| text(r, "pin").to_owned()).collect();
        for (pin, prior) in previous(g, &visible) {
            let mut row = g.node(&pin);
            if let Some(selection) = prior.selection {
                row["previous_selection"] = json!(selection);
                row["status"] = json!("previous-selection");
                row["next"] = json!(["context", pin, "--config", selection]);
            } else {
                row["status"] = json!("previous-design");
                row["next"] = json!(["history", pin]);
            }
            row["previous_target"] = json!(prior.subject);
            row["possible_replacements"] = json!(prior.replacements);
            row["blocking"] = json!(false);
            row["causes"] = json!([]);
            rows.push(row);
        }
    }
    rows.sort_by_key(|r| (r["blocking"] != true, r["status"] == "resolved"));
    rows
}
