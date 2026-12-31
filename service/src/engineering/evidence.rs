use super::checks::{Basis, Selections};
use super::*;
use math::Unit;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Installation {
    unit: String,
    occurrence: String,
    at: String,
    configuration: String,
    ended: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Method {
    #[serde(default)]
    controls: Ids,
    model: Option<Model>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    executable: String,
    environment: String,
    settings: Table<Value>,
    inputs: Table<String>,
    outputs: Table<String>,
    files: Table<String>,
    scope: String,
    neglected: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    method: String,
    inputs: Table<String>,
    outputs: Table<String>,
    files: Table<String>,
    status: String,
    diagnostics: Option<String>,
    basis_sha256: Option<String>,
    #[serde(default)]
    gaps: Ids,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Specimen {
    design_sha256: Option<String>,
    installation: String,
    unit: String,
    configuration: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    check: String,
    quantity: Option<String>,
    method: String,
    compare_method: Option<String>,
    policy: String,
    subjects: Table<Specimen>,
    captured_at: String,
    setup: Option<String>,
    status: String,
    #[serde(default)]
    controls: Ids,
    #[serde(default)]
    files: Table<String>,
    #[serde(default)]
    challenges: Ids,
}

fn artifacts(pins: &Table<String>, files: &Table<String>) -> Result<()> {
    ensure!(!pins.is_empty(), "no pinned artifacts");
    for (path, hash) in pins {
        ensure!(
            files.get(path) == Some(hash),
            "missing or changed artifact {path} (expected {hash})"
        );
    }
    Ok(())
}

impl Run {
    fn verify(&self, d: &Document, files: &Table<String>, basis_matches: bool) -> Result<()> {
        let model = d
            .methods
            .get(&self.method)
            .and_then(|m| m.model.as_ref())
            .context("missing model manifest")?;
        ensure!(
            !model.environment.trim().is_empty()
                && !model.scope.trim().is_empty()
                && !model.settings.is_empty(),
            "incomplete solver settings, environment or scope"
        );
        ensure!(
            model.files.contains_key(&model.executable),
            "unbound executable {}",
            model.executable
        );
        artifacts(&model.files, files)?;
        artifacts(&self.files, files)?;
        ensure!(
            self.gaps.is_empty(),
            "unobserved model dependencies {:?}",
            self.gaps
        );
        ensure!(!model.outputs.is_empty(), "missing output declaration");
        for (ports, bindings, output) in [
            (&model.inputs, &self.inputs, false),
            (&model.outputs, &self.outputs, true),
        ] {
            ensure!(
                ports.keys().eq(bindings.keys()),
                "port bindings differ from manifest"
            );
            for (name, unit) in ports {
                let key = &bindings[name];
                let q = d
                    .quantities
                    .get(key)
                    .with_context(|| format!("missing binding {key}"))?;
                ensure!(
                    q.unit == *unit && q.mode == model.scope,
                    "port {name} requires {unit} in mode {}",
                    model.scope
                );
                ensure!(
                    !output || q.basis == Basis::Estimate,
                    "model output {key} must remain an estimate"
                );
                q.interval()?;
            }
        }
        ensure!(basis_matches, "missing or stale model basis");
        Ok(())
    }
}

pub(super) fn runs(d: &Document, a: &mut Analysis, files: &Table<String>) -> Result<Table<Value>> {
    let mut results = Table::new();
    let mut producers = Ids::new();
    for (id, m) in &d.methods {
        if let Some(model) = &m.model {
            for path in model.files.keys() {
                a.edge(&format!("file:{path}"), id)
            }
        }
    }
    for (id, run) in &d.runs {
        a.edge(&run.method, id);
        for key in run.inputs.values() {
            a.edge(key, id)
        }
        for key in run.outputs.values() {
            ensure!(
                producers.insert(key.clone()),
                "multiple model outputs for {key}"
            );
            if d.quantities.contains_key(key) {
                a.edge(id, key)
            }
        }
        for path in run.files.keys() {
            a.edge(&format!("file:{path}"), id)
        }
    }
    // Include transitive inputs (for example solver defaults read by an
    // upstream generator). Exclude this run's own receipt from its basis.
    if d.runs.is_empty() {
        return Ok(results);
    }
    let upstream = a.upstream();
    for (id, run) in &d.runs {
        let mut pending = vec![id];
        let mut bindings = BTreeMap::new();
        while let Some(node) = pending.pop() {
            for dep in upstream.get(node).into_iter().flatten() {
                if dep != id && bindings.insert(dep, a.design_node(dep)).is_none() {
                    pending.push(dep);
                }
            }
        }
        let outputs: Table<_> = run
            .outputs
            .values()
            .map(|key| (key.clone(), a.nodes.get(key)))
            .collect();
        let basis_digest = |bindings: &BTreeMap<_, _>| -> Result<String> {
            let basis = json!({"method":run.method, "upstream":bindings,"inputs":run.inputs,
                "outputs":run.outputs,"quantities":outputs,"files":run.files});
            Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(&basis)?)))
        };
        let digest = basis_digest(&bindings)?;
        let mut basis_matches = run.basis_sha256.as_ref() == Some(&digest);
        if !basis_matches
            && let Some(pin) = &run.basis_sha256
            && bindings
                .keys()
                .any(|key| a.unquoted_items.contains_key(*key))
        {
            for (key, node) in &mut bindings {
                *node = a.nodes.get(*key);
            }
            basis_matches = *pin == basis_digest(&bindings)?;
            if basis_matches {
                a.legacy_bindings
                    .insert(id.clone(), Ids::from([id.clone()]));
                a.finding(
                    "warning",
                    id,
                    "legacy model basis includes a supplier offer",
                    "Verify the original run and record its current basis before changing the offer.",
                );
            }
        }
        let (status, reason) = if run.status != "converged" {
            ensure!(
                matches!(
                    run.status.as_str(),
                    "failed"
                        | "timeout"
                        | "ambiguous"
                        | "nonconverged"
                        | "unavailable"
                        | "missing_input"
                ),
                "unknown termination for {id}"
            );
            (
                run.status.as_str(),
                format!(
                    "model terminated: {} ({})",
                    run.status,
                    run.diagnostics.as_deref().unwrap_or("no diagnostics")
                ),
            )
        } else if let Err(e) = run.verify(d, files, basis_matches) {
            ("stale", format!("{e:#}"))
        } else {
            (
                "candidate",
                "pinned model output, requires independent review".into(),
            )
        };
        if status != "candidate" {
            a.block(id, &reason);
        }
        results.insert(id.clone(),json!({"status":status,"reason":reason,"basis_sha256":digest,"method":run.method,
            "diagnostics":run.diagnostics,"neglected":d.methods.get(&run.method).and_then(|m|m.model.as_ref()).map(|model|&model.neglected)}));
    }
    Ok(results)
}

pub(super) fn installations(d: &Document, a: &mut Analysis) -> Result<()> {
    for (id, o) in &d.observations {
        if let Some(reading) = &o.quantity {
            a.edge(reading, id)
        }
        for path in o.files.keys() {
            a.edge(&format!("file:{path}"), id)
        }
    }
    let mut active = Ids::new();
    let mut occupied = Ids::new();
    for (id, entry) in &d.installations {
        ensure!(
            [&entry.unit, &entry.at, &entry.configuration]
                .iter()
                .all(|v| !v.trim().is_empty()),
            "incomplete installation {id}"
        );
        if entry.ended.is_none() {
            ensure!(
                active.insert(entry.unit.clone()) && occupied.insert(entry.occurrence.clone()),
                "conflicting active installation {id}"
            );
            a.edge(&entry.occurrence, id);
            if !d.occurrences.contains_key(&entry.occurrence) {
                a.block(id, "unresolved installation position")
            }
        }
    }
    Ok(())
}

// Normalize the two supported UTC precisions before comparing dates.
pub(crate) fn timestamp(text: &str) -> Result<[u32; 6]> {
    ensure!(
        text.is_ascii()
            && matches!(text.len(), 17 | 20)
            && text.ends_with('Z')
            && &text[4..5] == "-"
            && &text[7..8] == "-"
            && &text[10..11] == "T"
            && &text[13..14] == ":"
            && (text.len() == 17 || &text[16..17] == ":"),
        "need UTC time YYYY-MM-DDTHH:MM[:SS]Z"
    );
    let number = |part: &str| -> Result<u32> {
        ensure!(part.bytes().all(|b| b.is_ascii_digit()), "invalid UTC time");
        Ok(part.parse()?)
    };
    let year = number(&text[..4])?;
    let month = number(&text[5..7])?;
    let day = number(&text[8..10])?;
    let hour = number(&text[11..13])?;
    let minute = number(&text[14..16])?;
    let second = if text.len() == 20 {
        number(&text[17..19])?
    } else {
        0
    };
    let days = match month {
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    ensure!(
        (1..=12).contains(&month)
            && (1..=days).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60,
        "invalid UTC time {text}"
    );
    Ok([year, month, day, hour, minute, second])
}

impl Observation {
    fn assess(
        &self,
        d: &Document,
        a: &Analysis,
        files: &Table<String>,
        members: &Selections,
        checks: &Table<Value>,
        method: &str,
    ) -> Value {
        let mut applicability = "unchecked";
        let mut row = json!({"physical_credit":false,"criterion":"unresolved","agreement":"unchecked",
            "method":method,"check":self.check,"policy":self.policy,"subjects":self.subjects,
            "quantity":self.quantity,"files":self.files,"challenges":self.challenges});
        let result = (|| -> Result<()> {
            ensure!(self.status == "complete", "intake is {}", self.status);
            ensure!(
                !self.captured_at.trim().is_empty()
                    && self.setup.as_ref().is_some_and(|s| !s.trim().is_empty()),
                "missing capture time or setup"
            );
            ensure!(!self.files.is_empty(), "no raw evidence");
            applicability = "stale";
            artifacts(&self.files, files)?;
            let id = self.quantity.as_ref().context("missing measurement")?;
            let measurement = d.quantities.get(id).context("missing measured quantity")?;
            a.usable(id)?;
            let check = d.checks.get(&self.check).context("missing check")?;
            let procedure = d.methods.get(method).context("missing evidence method")?;
            a.usable(method)?;
            applicability = "outside";
            ensure!(
                check.method.as_deref() == Some(&self.method)
                    && check.policy.as_deref() == Some(&self.policy)
                    && !self.policy.is_empty(),
                "method or policy differs from required basis"
            );
            ensure!(
                procedure.model.is_none(),
                "model cannot establish a measurement"
            );
            ensure!(
                measurement.basis == Basis::Measurement && measurement.kind == check.kind,
                "wrong quantity kind or basis"
            );
            let mode = &measurement.mode;
            row["mode"] = json!(mode);
            ensure!(check.modes.contains(mode), "mode outside claim");
            check.compatible(measurement, mode)?;
            let scope = &members[&self.check][mode];
            ensure!(
                scope.missing.is_empty(),
                "incomplete subject selection: {}",
                scope.missing.join(", ")
            );
            applicability = "unchecked";
            ensure!(
                scope.evidence_gaps.is_empty(),
                "{}",
                scope.evidence_gaps.join(", ")
            );
            let expected = scope.subjects(d);
            let point = measurement
                .subject
                .as_deref()
                .context("missing measurement point")?;
            row["point"] = json!(point);
            check.measurement_scope(point, scope, &expected)?;
            ensure!(
                !expected.is_empty()
                    && (self.subjects.keys().eq(expected.iter())
                        || (check.per_member()
                            && self.subjects.len() == 1
                            && self.subjects.contains_key(point))),
                "test does not cover the exact subjects {expected:?}"
            );
            let captured = super::timestamp(&self.captured_at)?;
            for (occurrence, specimen) in &self.subjects {
                applicability = "outside";
                let installed = &specimen.installation;
                let entry = d
                    .installations
                    .get(installed)
                    .with_context(|| format!("missing installation {installed}"))?;
                ensure!(
                    entry.ended.is_none()
                        && &entry.occurrence == occurrence
                        && entry.unit == specimen.unit
                        && entry.configuration == specimen.configuration,
                    "installation {installed} no longer applies at {occurrence}"
                );
                a.usable(installed)?;
                ensure!(
                    captured >= super::timestamp(&entry.at)?,
                    "observation predates installation {installed}"
                );
                applicability = "stale";
                let pin = specimen
                    .design_sha256
                    .as_ref()
                    .with_context(|| format!("missing design pin for {occurrence}"))?;
                if a.designs.get(occurrence) != Some(pin) {
                    ensure!(
                        a.legacy_designs.get(occurrence) == Some(pin),
                        "changed design pin for {occurrence}"
                    );
                    row["legacy_design_pins"][occurrence] = json!(pin);
                }
            }
            applicability = "unchecked";
            ensure!(
                self.challenges.is_empty(),
                "open challenges {:?}",
                self.challenges
            );
            let missing: Vec<_> = procedure.controls.difference(&self.controls).collect();
            ensure!(missing.is_empty(), "missing controls {missing:?}");
            let (lower, upper) = check.limits()?;
            let unit = Unit::parse(&check.unit)?;
            let mut observed = measurement.interval()?;
            observed.resolve();
            row["observed"] = json!({"unit":check.unit,"min":observed.min.map(|n|unit.display(n)),"max":observed.max.map(|n|unit.display(n))});
            row["lower"] = json!(lower.map(|n| unit.display(n)));
            row["upper"] = json!(upper.map(|n| unit.display(n)));
            let prediction = &checks[&self.check]["modes"][mode];
            if matches!(check.basis, Basis::Estimate | Basis::Bound) {
                let min = prediction["min"]
                    .as_str()
                    .map(|n| unit.ticks(n))
                    .transpose()?;
                let max = prediction["max"]
                    .as_str()
                    .map(|n| unit.ticks(n))
                    .transpose()?;
                if min.is_some() || max.is_some() {
                    row["agreement"] = json!(match observed.compare(min, max) {
                        "violated" => "contradicted",
                        "met" => "consistent",
                        _ => "inconclusive",
                    });
                }
            }
            applicability = "applicable";
            row["criterion"] = json!(observed.compare(lower, upper));
            Ok(())
        })();
        row["applicability"] = json!(applicability);
        row["reason"] = json!(match result {
            Ok(()) => "comparison limited to recorded installation, method and conditions".into(),
            Err(err) => format!("{err:#}"),
        });
        row
    }
}

pub(super) fn assess(
    d: &Document,
    a: &mut Analysis,
    files: &Table<String>,
    members: &Selections,
    checks: &mut Table<Value>,
    upstream: &Table<Ids>,
) -> Table<Value> {
    let mut results = Table::new();
    let mut coverage = BTreeMap::<_, Ids>::new();
    for (id, o) in &d.observations {
        for pin in [&o.check, &o.method]
            .into_iter()
            .chain(o.subjects.values().map(|s| &s.installation))
            .chain(o.compare_method.iter())
        {
            a.edge(pin, id);
        }
        // An observation can change reliance on a check. This edge is
        // for impact only, never a premise of the numerical prediction.
        a.edge(id, &o.check);
        let mut row = o.assess(d, a, files, members, checks, &o.method);
        if let Some(pins) = row["legacy_design_pins"].as_object() {
            a.legacy_bindings
                .insert(id.clone(), pins.keys().cloned().collect());
            a.finding(
                "warning",
                id,
                "legacy design pin includes a supplier offer",
                "Verify the original tested checkpoint and record its current design pin before changing the offer.",
            );
        }
        if let Some(proposal) = &o.compare_method {
            row["comparison"] = o.assess(d, a, files, members, checks, proposal);
            a.finding(
                "warning",
                id,
                "method comparison only",
                "independent review and counterexample checks required before adoption",
            );
        }
        if checks::premises(d, upstream, id).contains(&o.check) {
            let circular = |current: &mut Value| {
                current["applicability"] = json!("unchecked");
                current["criterion"] = json!("unresolved");
                current["agreement"] = json!("unchecked");
                current["reason"] =
                    json!("circular justification: reading relies on the claim under test");
            };
            circular(&mut row);
            if let Some(other) = row.get_mut("comparison") {
                circular(other);
            }
        }
        if row["applicability"] == "applicable" {
            if row["agreement"] == "contradicted" {
                a.finding(
                    "warning",
                    id,
                    "prediction contradicted",
                    &format!("recheck reliance on {} in {}", o.check, row["mode"]),
                );
            }
            if row["criterion"] == "violated" {
                a.finding("error", id, "observed criterion violation", &o.check);
            }
            let point = if d.checks[&o.check].per_member() {
                row["point"].as_str().unwrap()
            } else {
                ""
            };
            let key = (
                &o.check,
                row["mode"].as_str().unwrap().to_owned(),
                point.to_owned(),
            );
            coverage
                .entry(key)
                .or_default()
                .insert(row["criterion"].as_str().unwrap().into());
        } else {
            a.finding(
                "warning",
                id,
                "evidence does not establish claim",
                row["reason"].as_str().unwrap(),
            );
        }
        results.insert(id.clone(), row);
    }
    // Only legacy receipts bind offers directly. Add these impact edges after
    // verifying the pins, so they cannot become new premises of the digests.
    for (receipt, roots) in &a.legacy_bindings {
        let mut pending: Vec<_> = roots.iter().collect();
        let mut visited = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !visited.insert(node) {
                continue;
            }
            if a.unquoted_items.contains_key(node) {
                a.consumers
                    .entry(node.clone())
                    .or_default()
                    .insert(receipt.clone());
            }
            pending.extend(upstream.get(node).into_iter().flatten());
        }
    }
    for (id, c) in &d.checks {
        if c.method.is_none() && c.policy.is_none() && c.basis != Basis::Measurement {
            continue;
        }
        for mode in &c.modes {
            let scope = &members[id][mode];
            if !scope.evidence_gaps.is_empty() {
                for reason in &scope.evidence_gaps {
                    a.gap(id, mode, reason);
                }
                checks.get_mut(id).unwrap()["modes"][mode]["evidence"] = json!("unresolved");
                continue;
            }
            let mut points = if c.per_member() {
                scope.subjects(d)
            } else {
                Ids::new()
            };
            if points.is_empty() {
                points.insert(String::new());
            }
            let mut states = Vec::new();
            for point in points {
                let outcome = match coverage.get(&(id, mode.clone(), point.clone())) {
                    None => {
                        a.gap(
                            id,
                            mode,
                            &format!(
                                "no applicable observation for {}",
                                if point.is_empty() {
                                    "required evidence method"
                                } else {
                                    &point
                                }
                            ),
                        );
                        "unresolved"
                    }
                    Some(values) if values.contains("met") && values.contains("violated") => {
                        a.gap(id, mode, "conflicting observations retained");
                        "unresolved"
                    }
                    Some(values) if values.contains("violated") => "violated",
                    Some(values) if values.contains("unresolved") => {
                        a.gap(id, mode, "observed bounds span the criterion");
                        "unresolved"
                    }
                    _ => "met",
                };
                states.push(outcome);
            }
            checks.get_mut(id).unwrap()["modes"][mode]["evidence"] =
                json!(checks::combine(&states));
        }
    }
    results
}
