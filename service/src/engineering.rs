//! Pure checkpoint evaluation. Caller supplies the authorized selection.
//! No tool invocation, global knowledge, acceptance or stock mutation here.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

mod bill;
mod checks;
mod evidence;
mod library;
mod math;
pub(crate) use bill::{Selection, bills, combine, demand};
use checks::{Check, Quantity};
pub(crate) use evidence::timestamp;

type Table<T> = BTreeMap<String, T>;
type Ids = BTreeSet<String>;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Document {
    schema: String,
    definitions: Table<Definition>,
    occurrences: Table<Occurrence>,
    quantities: Table<Quantity>,
    checks: Table<Check>,
    records: Table<Record>,
    links: Table<library::Link>,
    lessons: Table<library::Lesson>,
    methods: Table<evidence::Method>,
    installations: Table<evidence::Installation>,
    runs: Table<evidence::Run>,
    observations: Table<evidence::Observation>,
    items: Table<bill::Item>,
    lots: Table<bill::Lot>,
    reservations: Table<bill::Reservation>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Definition {
    revision: Option<String>,
    parts: Table<u64>,
    roles: Ids,
    uses: Ids,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    #[serde(default)]
    usage: bill::Usage,
    definition: String,
    parent: Option<String>,
    #[serde(default)]
    roles: Ids,
    #[serde(default)]
    modes: Ids,
    #[serde(default)]
    uses: Ids,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Record {
    interfaces: Ids,
    native_facts: Ids,
    reads: Ids,
    gaps: Ids,
    kind: String,
    uses: Ids,
}

#[derive(Default)]
struct Analysis {
    nodes: Table<Value>,
    unquoted_items: Table<Value>,
    consumers: Table<Ids>,
    selected_inputs: Table<Ids>,
    invalid: Table<String>,
    paths: Table<Vec<String>>,
    designs: Table<String>,
    legacy_designs: Table<String>,
    legacy_bindings: Table<Ids>,
    findings: Vec<Value>,
    uncovered: Vec<Value>,
}

impl Analysis {
    fn edge(&mut self, from: &str, to: &str) {
        self.consumers
            .entry(from.into())
            .or_default()
            .insert(to.into());
    }

    fn upstream(&self) -> Table<Ids> {
        let mut inputs = Table::<Ids>::new();
        for (dep, consumers) in &self.consumers {
            for target in consumers {
                inputs
                    .entry(target.clone())
                    .or_default()
                    .insert(dep.clone());
            }
        }
        inputs
    }

    fn active(&self, d: &Document, occ: &str, mode: &str) -> bool {
        self.paths[occ].iter().all(|id| {
            let item = &d.occurrences[id];
            item.usage == bill::Usage::Fitted
                && (item.modes.is_empty() || item.modes.contains(mode))
        })
    }

    fn finding(&mut self, severity: &str, subject: &str, title: &str, reason: &str) {
        self.findings.push(json!({"severity":severity,"subject":subject,"title":format!("{subject}: {title}"),"reason":reason}));
    }

    fn gap(&mut self, id: &str, mode: &str, reason: &str) {
        self.uncovered
            .push(json!({"subject":id,"mode":mode,"reason":reason}));
        self.finding(
            "warning",
            id,
            "uncovered obligation",
            &format!("{mode}: {reason}"),
        );
    }

    fn block(&mut self, id: &str, reason: impl Into<String>) {
        self.invalid
            .entry(id.to_owned())
            .or_insert_with(|| reason.into());
    }

    fn usable(&self, id: &str) -> Result<()> {
        if let Some(reason) = self.invalid.get(id) {
            bail!("{id}: {reason}");
        }
        Ok(())
    }

    fn index(&mut self, raw: &Value, files: &Table<String>) -> Result<()> {
        for (section, rows) in raw.as_object().context("expected etra.json object")? {
            if section == "schema" {
                continue;
            }
            for (id, row) in rows.as_object().context("expected a map of IDs")? {
                ensure!(
                    !id.trim().is_empty() && !id.starts_with("file:") && !id.starts_with('$'),
                    "invalid project ID {id:?}"
                );
                ensure!(
                    self.nodes
                        .insert(id.clone(), json!([section, row]))
                        .is_none(),
                    "duplicate project ID {id}"
                );
                if section == "items" && row.get("offer").is_some() {
                    let mut item = row.as_object().unwrap().clone();
                    item.remove("offer");
                    self.unquoted_items
                        .insert(id.clone(), json!([section, item]));
                }
            }
        }
        for (path, hash) in files {
            ensure!(
                hash.len() == 64
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "invalid SHA256 for {path}"
            );
            self.nodes.insert(format!("file:{path}"), json!(hash));
        }
        Ok(())
    }

    fn design_node(&self, id: &str) -> Option<&Value> {
        self.unquoted_items.get(id).or_else(|| self.nodes.get(id))
    }

    // Topological removal leaves each circular justification and everything
    // that depends on one. Interfaces do not create justification edges.
    fn validate_premises(&mut self, d: &Document, upstream: &Table<Ids>) -> Result<()> {
        let mut degree: Table<usize> = self.nodes.keys().map(|id| (id.clone(), 0)).collect();
        for (from, targets) in &self.consumers {
            for target in targets {
                if !self.nodes.contains_key(target) {
                    continue;
                }
                if self.nodes.contains_key(from) {
                    *degree.entry(target.clone()).or_default() += 1;
                } else {
                    self.invalid
                        .entry(target.clone())
                        .or_insert_with(|| format!("missing premise {from}"));
                }
            }
        }
        let mut ready: VecDeque<_> = degree
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(id, _)| id.clone())
            .collect();
        // Hash each resolved node after its premises. An occurrence
        // inherits its ancestors, definition, parts and referenced files.
        // Trials and installation records have their own evidence bindings.
        let mut digests = Table::<String>::new();
        let mut legacy = Table::<String>::new();
        while let Some(id) = ready.pop_front() {
            if !d.observations.contains_key(&id) && !d.installations.contains_key(&id) {
                let mut inputs: BTreeMap<_, _> = upstream
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .filter_map(|dep| digests.get(dep).map(|hash| (dep, hash)))
                    .collect();
                let digest = |node: &Value, inputs: &BTreeMap<_, _>| -> Result<String> {
                    let bytes = serde_json::to_vec(&(&id, node, inputs))?;
                    Ok(format!("{:x}", Sha256::digest(bytes)))
                };
                let hash = digest(self.design_node(&id).unwrap(), &inputs)?;
                // Reproduce v0.2.0 pins only on paths that include an offer.
                let mut quoted = self.unquoted_items.contains_key(&id);
                for (dep, input) in &mut inputs {
                    if let Some(old) = legacy.get(*dep) {
                        *input = old;
                        quoted = true;
                    }
                }
                if quoted {
                    legacy.insert(id.clone(), digest(&self.nodes[&id], &inputs)?);
                }
                digests.insert(id.clone(), hash);
            }
            for target in self.consumers.get(&id).into_iter().flatten() {
                if !degree.contains_key(target) {
                    continue;
                }
                // Only invalidate the modes that select this contribution.
                if self.invalid.contains_key(&id)
                    && !self
                        .selected_inputs
                        .get(target)
                        .is_some_and(|ids| ids.contains(&id))
                {
                    let reason = format!("premise {id} unavailable");
                    self.invalid.entry(target.clone()).or_insert(reason);
                }
                let count = degree.get_mut(target).expect("edge target");
                *count -= 1;
                if *count == 0 {
                    ready.push_back(target.clone())
                }
            }
        }
        for (id, count) in degree {
            if count > 0 {
                self.block(&id, "circular justification or dependence on a cycle");
            }
        }
        for (id, reason) in self.invalid.clone() {
            self.finding("warning", &id, "unsupported premise", &reason);
        }
        digests.retain(|id, _| self.paths.contains_key(id) && !self.invalid.contains_key(id));
        legacy.retain(|id, _| digests.contains_key(id));
        self.designs = digests;
        self.legacy_designs = legacy;
        Ok(())
    }

    fn assembly(&mut self, d: &Document) -> Result<Table<Value>> {
        let mut placements = Table::new();
        let mut children = Table::<Vec<&str>>::new();
        let mut ready = VecDeque::new();
        for (id, definition) in &d.definitions {
            for dep in &definition.uses {
                self.edge(dep, id)
            }
            for item in definition.parts.keys() {
                self.edge(item, id);
                if !d.items.contains_key(item) {
                    self.block(id, format!("unresolved part {item}"));
                }
            }
        }
        for (id, o) in &d.occurrences {
            self.edge(&o.definition, id);
            for dep in &o.uses {
                self.edge(dep, id)
            }
            if !d.definitions.contains_key(&o.definition) {
                self.block(id, format!("unresolved definition {}", o.definition));
            }
            if let Some(parent) = &o.parent {
                self.edge(parent, id);
                if d.occurrences.contains_key(parent) {
                    children.entry(parent.clone()).or_default().push(id);
                    continue;
                }
                self.block(id, format!("unresolved parent {parent}"));
            }
            ready.push_back(id.as_str());
        }
        while let Some(id) = ready.pop_front() {
            let o = &d.occurrences[id];
            let mut path = o
                .parent
                .as_ref()
                .and_then(|p| self.paths.get(p))
                .cloned()
                .unwrap_or_default();
            path.push(id.into());
            placements.insert(id.into(),json!({"definition":o.definition, "path":path, "roles":d.roles(id),"modes":o.modes}));
            self.paths.insert(id.into(), path);
            ready.extend(children.remove(id).unwrap_or_default());
        }
        if let Some((id, _)) = children.first_key_value() {
            bail!("containment cycle at {id}")
        }
        Ok(placements)
    }

    // Walk the union. An erased edge is often the only way back to an old
    // conclusion. Keep one shortest explanation per cause and consumer.
    fn impact(&self, before: &Analysis) -> (Vec<Value>, bool) {
        // Always include every direct change. Limit the sum of path lengths
        // for propagated explanations, including paths still in the queue.
        let mut budget = 100_000usize;
        let mut truncated = false;
        let mut changes = vec![];
        let ids: BTreeSet<_> = self.nodes.keys().chain(before.nodes.keys()).collect();
        for id in ids {
            let change = match (before.nodes.get(id), self.nodes.get(id)) {
                (Some(a), Some(b)) if a == b => continue,
                (None, _) => "added",
                (_, None) => "removed",
                _ => "changed",
            };
            let offer_only = before.design_node(id) == self.design_node(id);
            let mut queue = VecDeque::from([vec![id]]);
            let mut visited = BTreeSet::from([id]);
            while let Some(path) = queue.pop_front() {
                let current = *path.last().unwrap();
                changes.push(json!({"cause":id, "change":change,"subject":current,"path":path}));
                for graph in [before, self] {
                    for next in graph.consumers.get(current).into_iter().flatten() {
                        if offer_only
                            && current == id
                            && next != "$bill"
                            && !graph.legacy_bindings.contains_key(next)
                        {
                            continue;
                        }
                        if visited.insert(next) {
                            let Some(left) = budget.checked_sub(path.len() + 1) else {
                                truncated = true;
                                continue;
                            };
                            budget = left;
                            let mut step = path.clone();
                            step.push(next);
                            queue.push_back(step);
                        }
                    }
                }
            }
        }
        (changes, truncated)
    }
}

impl Document {
    fn roles(&self, id: &str) -> Ids {
        let o = &self.occurrences[id];
        let mut roles = o.roles.clone();
        if let Some(def) = self.definitions.get(&o.definition) {
            roles.extend(def.roles.clone())
        }
        roles
    }
}

fn analyze(snapshot: &Value) -> Result<(Analysis, Value, Document)> {
    let raw = &snapshot["document"];
    ensure!(
        raw["schema"] == "etra.engineering/1",
        "expected etra.engineering/1 in etra.json"
    );
    let d: Document = serde_json::from_value(raw.clone()).context("invalid etra.json")?;
    let files: Table<String> =
        serde_json::from_value(snapshot["files"].clone()).context("expected checkpoint files")?;
    let mut a = Analysis::default();
    a.index(raw, &files)?;
    let mut placements = a.assembly(&d)?;
    for (id, record) in &d.records {
        ensure!(
            !record.kind.trim().is_empty(),
            "missing kind on record {id}"
        );
        for dep in &record.uses {
            a.edge(dep, id)
        }
    }
    let discovery = library::discover(&d, &mut a)?;
    let members = checks::dependencies(&d, &mut a)?;
    evidence::installations(&d, &mut a)?;
    let mut runs = evidence::runs(&d, &mut a, &files)?;
    let upstream = a.upstream();
    a.validate_premises(&d, &upstream)?;
    for (id, placement) in &mut placements {
        placement["design_sha256"] = json!(a.designs.get(id));
    }
    for (id, run) in &mut runs {
        if run["status"] == "candidate"
            && let Some(reason) = a.invalid.get(id)
        {
            run["status"] = json!("unsupported");
            run["reason"] = json!(reason);
        }
    }
    let mut results = checks::calculate(&d, &members, &mut a)?;
    if d.checks.is_empty() {
        a.gap("project", "all", "no checks declared");
    }
    let assessments = evidence::assess(&d, &mut a, &files, &members, &mut results, &upstream);
    checks::support(&d, &mut results, &assessments, &mut a, &upstream);
    let lessons = library::match_lessons(&d, &mut a, &members, &results)?;
    let bill = bill::calculate(&d, &mut a)?;
    let report = json!({
        "lessons":lessons,"links":discovery.links,"candidates":discovery.candidates,"investigation":discovery.cue,
        "bill":bill, "runs":runs,"assessments":assessments,"installations":raw["installations"],
        "schema":"etra.engineering-report/1", "physical_credit":false,
        "occurrences":placements, "checks":results, "findings":a.findings,
        "uncovered":a.uncovered, "dependencies":a.consumers,
    });
    Ok((a, report, d))
}

/// Evaluate only the supplied checkpoint(s). See service/docs/engineering.md.
pub fn evaluate(input: &Value) -> Result<Value> {
    let (a, mut report, _) = analyze(input)?;
    let (impact, truncated) = match input.get("previous").filter(|p| !p.is_null()) {
        Some(prior) => a.impact(&analyze(prior).context("invalid previous selection")?.0),
        None => (vec![], false),
    };
    report["impact"] = Value::Array(impact);
    report["impact_truncated"] = json!(truncated);
    if truncated {
        report["findings"].as_array_mut().unwrap().push(json!({
            "severity":"warning","subject":"project","title":"Impact paths truncated",
            "reason":"All direct changes are listed. Compare smaller selections for omitted dependency paths."
        }));
    }
    Ok(report)
}
