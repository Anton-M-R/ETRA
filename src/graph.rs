//! Rebuild a dependency index in memory. All graph keys are exact revision pins.

use crate::electronics::{Role, component_changes, position, role_map};
use crate::error::{Error, Result, ensure};
use crate::fields::{items, names, text};
use crate::materials;
use crate::model::{self, links, split_pin};
use crate::store::Store;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub type Pins = BTreeSet<String>;
pub type Edges = BTreeMap<String, Pins>;

pub fn walk<'a>(edges: &Edges, seeds: impl IntoIterator<Item = &'a str>) -> Pins {
    walk_where(edges, seeds, |_| true)
}

pub(crate) fn walk_where<'a>(
    edges: &Edges,
    seeds: impl IntoIterator<Item = &'a str>,
    include: impl Fn(&str) -> bool,
) -> Pins {
    let mut visited = Pins::new();
    let mut pending: Vec<String> = seeds.into_iter().map(String::from).collect();
    while let Some(pin) = pending.pop() {
        if !visited.contains(&pin) {
            if let Some(targets) = edges.get(&pin) {
                pending.extend(targets.iter().filter(|p| include(p)).cloned());
            }
            visited.insert(pin);
        }
    }
    visited
}

pub struct Graph<'a> {
    pub store: &'a Store,
    pub config: Option<String>,
    pub inputs: Edges,
    pub consumers: Edges,
    pub reviewed: BTreeMap<String, String>,
    pub order: Vec<String>,
    pub active: Pins,
    pub(crate) adverse: Vec<crate::evidence::Adverse>,
    pub(crate) trial_questions: Vec<Value>,
    /// Only set when reproducing an older matrix or bill after current checks.
    pub(crate) historical_format: Option<u64>,
    pub(crate) roles: BTreeMap<&'a str, BTreeMap<&'a str, Role<'a>>>,
    relations: BTreeMap<String, Vec<(String, String)>>,
}

impl<'a> Graph<'a> {
    pub fn new(store: &'a Store, config: Option<&str>) -> Result<Self> {
        Self::at_format(store, config, None)
    }

    pub(crate) fn at_format(
        store: &'a Store,
        config: Option<&str>,
        format: Option<u64>,
    ) -> Result<Self> {
        let selected = config.map(|key| store.resolve(key)).transpose()?;
        let mut substitutions = BTreeMap::new();
        if let Some(pin) = &selected {
            let spec = &store.specs[pin];
            ensure!(
                spec["kind"] == "configuration",
                "invalid",
                "Not a configuration: {pin}"
            );
            for decision in names(spec, "compatibility") {
                let claim = &store.specs[decision];
                substitutions.insert(text(claim, "board"), claim);
            }
        }
        Self::index(store, selected, substitutions, format)
    }

    /// The working view follows a board reuse decision only if reviewed selections agree.
    pub fn working(store: &'a Store, findings: &mut Vec<Value>) -> Result<Self> {
        let mut substitutions = BTreeMap::new();
        let mut conflicts = Pins::new();
        let configs = store.working_heads().filter(|p| {
            store.specs[*p]["kind"] == "configuration" && store.records[*p]["state"] == "reviewed"
        });
        for config in configs.clone() {
            for pin in names(&store.specs[config], "compatibility") {
                if store.records[pin]["state"] != "reviewed" {
                    continue;
                }
                let claim = &store.specs[pin];
                let board = text(claim, "board");
                if let Some(other) = substitutions.insert(board, claim)
                    && other["replacement"] != claim["replacement"]
                {
                    conflicts.insert(board.to_owned());
                }
            }
        }
        substitutions.retain(|board, _| !conflicts.contains(*board));
        // A shared board can have a reuse decision for one variant only. Keep the
        // accepted pairing current and flag each selection that lacks a decision.
        for config in configs {
            let approved: BTreeSet<_> = names(&store.specs[config], "compatibility")
                .filter(|p| store.records[*p]["state"] == "reviewed")
                .map(|p| text(&store.specs[p], "board"))
                .collect();
            if substitutions.keys().all(|board| approved.contains(board)) {
                continue;
            }
            let selected = Self::new(store, Some(config))?;
            for (&board, claim) in &substitutions {
                if !approved.contains(board) && selected.active.contains(board) {
                    findings.push(json!({"code":"outdated","pin":config,"board":board,
                        "input":claim["previous"],"current":claim["replacement"],
                        "message":format!("Review the schematic used by {board} for {config}")}));
                }
            }
        }
        Self::index(store, None, substitutions, None)
    }

    fn index(
        store: &'a Store,
        config: Option<String>,
        substitutions: BTreeMap<&str, &Value>,
        historical_format: Option<u64>,
    ) -> Result<Self> {
        let variant = config
            .as_ref()
            .and_then(|p| store.specs[p]["variant"].as_str());
        let mut inputs = Edges::new();
        let mut consumers = Edges::new();
        let mut roles = BTreeMap::new();
        let mut relations = BTreeMap::new();
        let mut reviewed = BTreeMap::<String, String>::new();
        for (pin, spec) in &store.specs {
            if spec["kind"] == "schematic" {
                roles.insert(pin.as_str(), role_map(spec, &store.specs)?);
            }
            let mut rows = links(spec, variant);
            if let Some(claim) = substitutions.get(pin.as_str()) {
                for (rel, target) in &mut rows {
                    if *target == text(claim, "previous") {
                        *rel = "compatible".into();
                        *target = text(claim, "replacement").into();
                    }
                }
            }
            consumers.entry(pin.clone()).or_default();
            let deps = inputs.entry(pin.clone()).or_default();
            for (_, target) in &rows {
                deps.insert(target.clone());
                consumers
                    .entry(target.clone())
                    .or_default()
                    .insert(pin.clone());
            }
            relations.insert(pin.clone(), rows);
            if store.records[pin]["state"] == "reviewed" {
                let (id, rev) = split_pin(pin)?;
                if reviewed.get(id).is_none_or(|old| revision(old) < rev) {
                    reviewed.insert(id.into(), pin.clone());
                }
            }
        }
        let (mut adverse, mut trial_questions) = (Vec::new(), Vec::new());
        if let Some(key) = &config {
            (adverse, trial_questions) =
                crate::evidence::adverse(store, key, &inputs, &reviewed, historical_format);
            for pin in adverse.iter().filter_map(|a| a.retest.as_ref()) {
                if inputs.get_mut(key).unwrap().insert(pin.clone()) {
                    consumers.get_mut(pin).unwrap().insert(key.clone());
                    relations
                        .get_mut(key)
                        .unwrap()
                        .push(("retest".into(), pin.clone()));
                }
            }
        }
        // A selected compatibility edge can introduce a cycle even if each saved graph was acyclic.
        let mut remaining: BTreeMap<_, _> =
            inputs.iter().map(|(pin, deps)| (pin, deps.len())).collect();
        let mut queue: Vec<_> = inputs
            .iter()
            .filter(|(_, deps)| deps.is_empty())
            .map(|(pin, _)| pin)
            .collect();
        let mut order = Vec::new();
        while let Some(pin) = queue.pop() {
            order.push(pin.clone());
            for consumer in &consumers[pin] {
                let degree = remaining.get_mut(consumer).unwrap();
                *degree -= 1;
                if *degree == 0 {
                    queue.push(consumer);
                }
            }
        }
        ensure!(
            order.len() == inputs.len(),
            "cycle",
            "Circular inputs. Check the compatibility decisions and record history."
        );
        let active = if let Some(pin) = &config {
            walk(&inputs, [pin.as_str()])
        } else {
            walk(&inputs, store.working_heads().map(String::as_str))
        };
        Ok(Self {
            store,
            config,
            active,
            adverse,
            trial_questions,
            historical_format,
            inputs,
            consumers,
            reviewed,
            order,
            relations,
            roles,
        })
    }

    pub fn spec(&self, pin: &str) -> &Value {
        &self.store.specs[pin]
    }

    pub(crate) fn export_reviews(&self, pins: &Pins) -> Vec<&Value> {
        pins.iter()
            .filter_map(|p| self.store.records[p].get("export_review"))
            .collect()
    }
    pub fn upstream(&self, pin: &str) -> Pins {
        walk(&self.inputs, [pin])
    }

    pub(crate) fn variant(&self) -> Option<&str> {
        self.config
            .as_ref()
            .and_then(|p| self.spec(p)["variant"].as_str())
    }

    pub(crate) fn material_options(&self, config: &str) -> impl Iterator<Item = (&str, &Value)> {
        let variant = self.spec(config)["variant"].as_str();
        self.active
            .iter()
            .filter(|p| self.spec(p)["kind"] == "bom")
            .flat_map(move |p| {
                materials::active(self.spec(p), variant)
                    .filter(|row| row.get("alternatives").is_some())
                    .map(move |row| (p.as_str(), row))
            })
    }

    /// Keep a route back to the decision or bill without selecting the option.
    pub(crate) fn other_options(&self, config: &str) -> Edges {
        let mut via = Edges::new();
        for pin in names(self.spec(config), "decisions") {
            let d = self.spec(pin);
            for other in names(d, "options").filter(|o| *o != text(d, "choice")) {
                via.entry(other.into()).or_default().insert(pin.into());
            }
        }
        for (bill, line) in self.material_options(config) {
            for other in names(line, "alternatives") {
                via.entry(other.into()).or_default().insert(bill.into());
            }
        }
        via
    }

    /// Old writers could omit an inferred repeat. Never omit an explicit
    /// dependency or infer the contents of any record from the manifest.
    pub(crate) fn legacy_pins(&self, config: &str, records: &Value) -> Pins {
        let roots = self.relations[config]
            .iter()
            .filter(|(link, pin)| link != "retest" || records.get(pin).is_some())
            .map(|(_, pin)| pin.as_str());
        let mut pins = walk(&self.inputs, roots);
        pins.insert(config.into());
        pins
    }

    pub fn resolve(&self, key: &str) -> Result<String> {
        self.resolve_owner(key, None)
    }

    pub(crate) fn resolve_owner(&self, key: &str, reference: Option<&str>) -> Result<String> {
        if self.config.is_none() {
            return self.store.resolve(key);
        }
        if self.active.contains(key) {
            return Ok(key.to_owned());
        }
        let pins: Vec<_> = self
            .active
            .iter()
            .filter(|p| self.spec(p)["id"] == key)
            .collect();
        if let [pin] = pins.as_slice() {
            return Ok((*pin).clone());
        }
        let mut error = Error::new(
            "unknown",
            format!(
                "Expected one revision of {key} in the configuration. Use an exact pin or schematic@revision:reference."
            ),
        );
        error.candidates = if !pins.is_empty() && reference.is_none() {
            pins.into_iter().cloned().collect()
        } else {
            let part = reference.unwrap_or(key);
            self.roles
                .iter()
                .filter(|(p, roles)| {
                    self.active.contains(**p)
                        && roles.contains_key(part)
                        && (reference.is_none() || self.spec(p)["id"] == key)
                })
                .map(|(p, _)| format!("{p}:{part}"))
                .collect()
        };
        Err(error)
    }
    pub fn same_part(&self, a: &str, b: &str) -> bool {
        a == b
            || (materials::same_part(self.spec(a), self.spec(b))
                && self.store.records[a]["hashes"] == self.store.records[b]["hashes"])
    }
    pub(crate) fn equivalent(&self, a: &str, b: &str) -> bool {
        self.same_part(a, b)
            || self.store.before_clarifications(a) == self.store.before_clarifications(b)
    }
    fn newest<'b>(&'b self, pin: &'b str) -> &'b str {
        self.reviewed
            .get(text(self.spec(pin), "id"))
            .filter(|p| revision(p) > revision(pin))
            .map_or(pin, String::as_str)
    }
    pub fn price_basis<'b>(&'b self, pin: &'b str) -> &'b str {
        let newest = self.newest(pin);
        if self.same_part(pin, newest) && self.store.records[newest].get("retirement").is_none() {
            newest
        } else {
            pin
        }
    }
    pub fn latest<'b>(&'b self, pin: &'b str) -> &'b str {
        let newest = self.newest(pin);
        if self.equivalent(pin, newest) {
            pin
        } else {
            newest
        }
    }

    /// Show each intervening review when a design keeps an older requirement pin.
    pub fn clarifications(&self, pins: &Pins) -> Vec<Value> {
        let mut notes = BTreeMap::new();
        for pin in pins {
            if self.latest(pin) != pin
                || !model::OBLIGATIONS.contains(&text(self.spec(pin), "kind"))
            {
                continue;
            }
            let mut current = self.newest(pin);
            while current != pin {
                let record = &self.store.records[current];
                let note = &record["clarification"];
                notes.insert(current,json!({"pin":current,"base":note["base"],"title":self.spec(current)["title"],
                    "reason":note["reason"],"reviewer":record["reviewer"],"digest":record["digest"]}));
                current = text(note, "base");
            }
        }
        notes.into_values().collect()
    }
    pub fn node(&self, pin: &str) -> Value {
        let spec = self.spec(pin);
        let mut row = json!({"pin":pin,"state":self.store.records[pin]["state"]});
        if spec["kind"] == "compatibility" {
            row["component_changes"] = component_changes(
                self.spec(text(spec, "previous")),
                self.spec(text(spec, "replacement")),
            );
        }
        if let Some(retirement) = self.store.records[pin].get("retirement") {
            row["retirement"] = retirement.clone();
        }
        if let Some(note) = self.store.records[pin].get("clarification") {
            row["clarification"] = note.clone();
        }
        for key in [
            "kind",
            "title",
            "reason",
            "criterion",
            "origin",
            "conditions",
            "open",
            "choice",
            "options",
            "assessment",
            "target",
            "support",
            "support_mode",
            "answer",
            "investigator",
            "changes",
            "critical",
            "joint",
            "goal",
            "constraints",
            "reopen",
            "previous",
            "replacement",
            "replaces",
            "board",
            "verification",
            "variant",
            "outcome",
            "retests",
            "datum",
            "parameters",
            "envelope",
            "read",
            "sources",
            "outputs",
            "sku",
            "method",
        ] {
            if let Some(v) = spec.get(key) {
                row[key] = v.clone();
            }
        }
        row
    }
    fn peers(&self, pins: &Pins, role: Option<&Value>) -> Pins {
        let mut related = Pins::new();
        let mut include = |owner: &str, reference: &str| {
            let roles = &self.roles[owner];
            if let Some(entry) = roles.get(reference) {
                for other in entry.linked_refs() {
                    if let Some(peer) = roles.get(other).and_then(|r| r.pin) {
                        related.insert(peer.to_owned());
                    }
                }
            }
        };
        if let Some(role) = role {
            include(text(role, "schematic"), text(role, "ref"));
        }
        for pin in pins.iter().filter(|p| self.spec(p)["kind"] == "position") {
            for owner in self.consumers[pin]
                .intersection(&self.active)
                .filter(|p| self.spec(p)["kind"] == "schematic")
            {
                include(owner, text(self.spec(pin), "ref"));
            }
        }
        related
    }
    pub(crate) fn impact(&self, key: &str, role: Option<&Value>) -> Result<Pins> {
        let active = &self.active;
        let seeds = if self.store.records.contains_key(key) {
            Pins::from([key.into()])
        } else if self.store.heads.contains_key(key) {
            active
                .iter()
                .filter(|p| self.spec(p)["id"] == key)
                .cloned()
                .collect()
        } else {
            active
                .iter()
                .filter(|p| self.store.records[*p]["hashes"].get(key).is_some())
                .cloned()
                .collect()
        };
        ensure!(
            !seeds.is_empty() && (self.config.is_none() || seeds.is_subset(active)),
            "unknown",
            "No active record or source matches {key:?}"
        );
        let mut affected = walk(&self.consumers, seeds.iter().map(String::as_str));
        affected.retain(|p| active.contains(p));
        let peers = self.peers(&affected, role);
        affected.extend(
            walk(&self.consumers, peers.iter().map(String::as_str))
                .intersection(active)
                .cloned(),
        );
        affected.extend(seeds);
        Ok(affected)
    }
    pub(crate) fn position_reasons(&self, role: &Value, found: &mut Pins) {
        let owner = text(role, "schematic");
        let pin = text(role, "pin");
        if pin != owner {
            found.extend(self.upstream(pin));
        } else if let Some(basis) = role["basis"].as_str()
            && !found.contains(basis)
        {
            found.extend(self.upstream(basis));
        }
        // Include shared inputs once, even if a part has many placements.
        if found.insert(owner.into()) {
            let shared =
                names(self.spec(owner), "uses").filter(|&p| self.spec(p)["kind"] != "position");
            found.extend(walk(&self.inputs, shared));
        }
    }

    fn placement_reasons(&self, placements: &Value, found: &mut Pins) {
        let mut designs = Pins::new();
        for line in placements.as_array().unwrap() {
            let parent = text(line, "source");
            found.insert(parent.into());
            if let Some(design) = line["design"].as_str() {
                designs.insert(design.into());
            } else if let Some(key) = line["position"].as_str()
                && let Ok(role) = position(self, key)
            {
                self.position_reasons(&role, found);
                let owner = text(&role, "schematic");
                for pin in names(self.spec(parent), "uses") {
                    if self.spec(pin)["kind"] == "pcb"
                        && self.inputs[pin].contains(owner)
                        && found.insert(pin.into())
                    {
                        designs.extend(self.inputs[pin].iter().filter(|p| *p != owner).cloned());
                    }
                }
            } else if line["role"].is_string() {
                // Only an explicit shared role can inherit the assembly purpose.
                designs.extend(names(self.spec(parent), "uses").map(String::from));
            }
        }
        found.extend(walk(&self.inputs, designs.iter().map(String::as_str)));
    }

    pub fn query(&self, command: &str, key: Option<&str>) -> Result<Value> {
        let role = key
            .filter(|k| k.contains(':'))
            .map(|k| position(self, k))
            .transpose()?;
        let key = role.as_ref().map(|r| text(r, "pin")).or(key);
        if command != "impact"
            && let Some(key) = key
            && self.config.is_none()
            && self.spec(&self.store.resolve(key)?)["kind"] == "configuration"
        {
            return Self::new(self.store, Some(key))?.query(command, Some(key));
        }
        let active = &self.active;
        let mut placements = None;
        let mut pins = if command == "impact" {
            self.impact(
                key.ok_or_else(|| Error::invalid("Expected a query"))?,
                role.as_ref(),
            )?
        } else if command == "why"
            && let Some(role) = &role
        {
            let location = format!("{}:{}", text(role, "schematic"), text(role, "ref"));
            placements = Some(crate::bom::placements(self, active, &location));
            if role["pin"] != role["schematic"] && self.config.is_none() {
                self.upstream(text(role, "pin"))
            } else {
                let mut found = Pins::new();
                self.position_reasons(role, &mut found);
                found
            }
        } else if let Some(key) = key {
            let seed = self.resolve(key)?;
            let mut found = self.upstream(&seed);
            if command == "why" && self.spec(&seed)["kind"] == "part" {
                let lines = crate::bom::placements(self, active, &seed);
                self.placement_reasons(&lines, &mut found);
                placements = Some(lines);
            }
            found
        } else {
            active.clone()
        };
        if command != "impact"
            && let Some(config) = &self.config
        {
            for decision in names(self.spec(config), "decisions")
                .chain(names(self.spec(config), "compatibility"))
            {
                let spec = self.spec(decision);
                if pins.contains(text(spec, "choice")) || pins.contains(text(spec, "board")) {
                    pins.insert(decision.into());
                }
            }
        }
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for pin in &pins {
            nodes.push(self.node(pin));
            for (relation, target) in &self.relations[pin] {
                if pins.contains(target) {
                    edges.push(json!({"from":pin,"relation":relation,"to":target}));
                }
            }
        }
        let mut data = json!({"nodes":nodes,"edges":edges});
        if let Some(role) = role {
            data["position"] = role;
        }
        let notes = self.clarifications(&pins);
        if !notes.is_empty() {
            data["clarifications"] = json!(notes);
        }
        if let Some(lines) = placements {
            data["placements"] = lines;
        }
        Ok(data)
    }
    /// A need sets the project scope even when no implementation links back to it.
    /// Derived obligations apply where their parent work is selected.
    pub(crate) fn missing_requirements(&self, design: &Pins) -> Pins {
        let selected: BTreeSet<_> = design
            .iter()
            .map(|p| self.store.before_clarifications(p))
            .collect();
        let included = |p: &str| selected.contains(self.store.before_clarifications(p));
        self.reviewed
            .values()
            .filter(|pin| {
                let kind = text(self.spec(pin), "kind");
                !included(pin)
                    && (kind == "need"
                        || (model::OBLIGATIONS.contains(&kind)
                            && self.inputs[*pin].iter().any(|p| included(p))))
            })
            .cloned()
            .collect()
    }

    pub(crate) fn evidence_review(&self, pin: &str, details: bool) -> Value {
        let record = &self.store.records[pin];
        let spec = self.spec(pin);
        let test = self.spec(text(spec, "test"));
        let mut row = json!({
            "pin":pin,"state":record["state"],"test":spec["test"],"subjects":spec["subjects"],
            "mode":test["mode"],"method":test["method"],"conditions":spec["conditions"],
            "test_conditions":test["conditions"],"targets":test["uses"],
            "outcome":spec["outcome"],"recording":"attestation"
        });
        if let Some(run) = record.get("execution") {
            row["recording"] = json!("run");
            row["exit"] = run["exit"].clone();
            if details {
                row["tool"] = run["tool"].clone();
                row["argv"] = run["argv"].clone();
            }
        }
        if details {
            row["reviewer"] = record["reviewer"].clone();
            row["observed"] = spec["observed"].clone();
            if let Some(uncertainty) = spec.get("uncertainty") {
                row["uncertainty"] = uncertainty.clone();
            }
        }
        row
    }

    pub fn review(&self, evidence_details: bool) -> Result<Value> {
        let (check, _) = crate::checks::check_graph(self, vec![])?;
        self.review_checked(evidence_details, &check)
    }

    pub(crate) fn review_checked(&self, evidence_details: bool, check: &Value) -> Result<Value> {
        let config = self
            .config
            .as_ref()
            .ok_or_else(|| Error::invalid("Expected a configuration"))?;
        let selection = self.spec(config);
        let design = walk(&self.inputs, names(selection, "roots"));
        let unallocated: Vec<_> = self
            .missing_requirements(&design)
            .iter()
            .filter(|pin| selection["exclude"].get(*pin).is_none())
            .map(|pin| self.node(pin))
            .collect();
        let pins = &self.active;
        let rows = |kinds: &[&str]| {
            pins.iter()
                .filter(|p| kinds.contains(&text(self.spec(p), "kind")))
                .map(|p| self.node(p))
                .collect::<Vec<_>>()
        };
        let objectives: Vec<_> = pins
            .iter()
            .filter(|p| {
                model::OBJECTIVES
                    .iter()
                    .any(|k| self.spec(p).get(*k).is_some())
            })
            .map(|p| self.node(p))
            .collect();
        let implemented = crate::evidence::source_designs(self, &design);
        let mut credits = BTreeMap::<_, Vec<_>>::new();
        for row in items(check, "matrix") {
            for result in names(row, "passes") {
                credits
                    .entry(result)
                    .or_default()
                    .push(text(row, "requirement"));
            }
        }
        let mut retests = BTreeMap::<_, Vec<_>>::new();
        for pair in items(check, "retests") {
            retests
                .entry(text(pair, "repeat"))
                .or_default()
                .push(text(pair, "failure"));
        }
        let evidence: Vec<_> = pins
            .iter()
            .filter(|p| self.spec(p)["kind"] == "evidence")
            .map(|p| {
                let mut row = self.evidence_review(p, evidence_details);
                if let Some(failures) = retests.remove(p.as_str()) {
                    row["retests"] = json!(failures);
                }
                row["credited_for"] = json!(credits.remove(p.as_str()).unwrap_or_default());
                row["subject_designs"] = json!(crate::evidence::tested_designs(
                    self,
                    &design,
                    &implemented,
                    self.spec(p)
                ));
                row
            })
            .collect();
        Ok(
            json!({"questions":model::questions(),"clarifications":self.clarifications(pins),"exclude":selection.get("exclude").unwrap_or(&json!({})),
                  "prompts":check["prompts"],"pending_questions":check["pending_questions"],
                  "challenges":check["challenges"],
                  "evidence":evidence,"evidence_details":evidence_details,
                  "unallocated":unallocated, "export_reviews":self.export_reviews(pins),
                  "native_omissions":crate::bom::native_omissions(self, &design),
                  "omissions":crate::bom::review_omissions(self, &design, selection["variant"].as_str()),
                  "objectives":objectives,"necessity_verified":false,"decisions":rows(&["decision","compatibility"]),
                  "requirements":rows(&["need","function","quality","constraint","assumption","preference"])}),
        )
    }
}

pub(crate) fn revision(pin: &str) -> u32 {
    split_pin(pin).expect("stored revision").1
}

pub fn differences(store: &Store, before: &str, after: &str) -> Result<Value> {
    let before = store.resolve(before)?;
    let after = store.resolve(after)?;
    let a = &store.records[&before];
    let b = &store.records[&after];
    let configurations =
        a["spec"]["kind"] == "configuration" && b["spec"]["kind"] == "configuration";
    ensure!(
        configurations || a["spec"]["id"] == b["spec"]["id"],
        "invalid",
        "Compare two configurations or revisions of one ID"
    );
    let mut changes = json!({});
    if configurations {
        let selection = |pin: &str| -> Result<Pins> {
            let mut active = Graph::new(store, Some(pin))?.active;
            active.remove(pin);
            Ok(active)
        };
        let left = selection(&before)?;
        let right = selection(&after)?;
        if left != right {
            changes["selection"] = json!({"before":left.difference(&right).collect::<Vec<_>>(),
                "after":right.difference(&left).collect::<Vec<_>>()});
        }
    }
    // Compare the effective value once, even if its owner changed.
    for (prefix, left, right) in [
        ("", &store.specs[&before], &store.specs[&after]),
        ("source:", &a["hashes"], &b["hashes"]),
        ("execution:", &a["execution"], &b["execution"]),
    ] {
        let keys: BTreeSet<_> = [left, right]
            .iter()
            .filter_map(|r| r.as_object())
            .flat_map(|m| m.keys())
            .collect();
        for key in keys {
            if left.get(key) != right.get(key) {
                changes[format!("{prefix}{key}")] = json!({"before":left[key],"after":right[key]});
            }
        }
    }
    for key in ["state", "reviewer", "retirement", "clarification"] {
        if a[key] != b[key] {
            changes[key] = json!({"before":a[key],"after":b[key]});
        }
    }
    Ok(changes)
}
