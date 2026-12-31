//! Task entry points. Project the same selection, checks and bill as the report.
//! A lookup never chooses a target, a configuration or an inventory count.
mod cost;
mod find;
pub use find::Find;

use crate::error::{Error, Result};
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins, revision};
use crate::store::Store;
use crate::{checks, electronics, model};
use clap::Args;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Args)]
pub struct Context {
    /// An ID, exact revision or SCHEMATIC[@REV]:REF. Use etra find for words and paths.
    key: String,
    /// ID or pin. Omit to list candidates without selecting one.
    #[arg(long)]
    config: Option<String>,
    /// Price related installed paths. See whole-order totals for their parts.
    #[arg(long)]
    cost: bool,
    /// Apply only this stock observation. Also requests the cost view.
    #[arg(long)]
    stock: Option<String>,
    /// Include observed values, uncertainties, reviewers and recorded commands. Can disclose private data.
    #[arg(long)]
    evidence_details: bool,
    /// Maximum rows per section. Increase this to read more.
    #[arg(long,default_value_t=12,value_parser=clap::value_parser!(u32).range(1..=1000))]
    limit: u32,
}

fn current_and_reviewed(graph: &Graph, kind: &str) -> Pins {
    let store = graph.store;
    let mut keys = Pins::new();
    for pin in store
        .working_heads()
        .filter(|p| graph.spec(p)["kind"] == kind)
    {
        keys.insert(pin.clone());
        // A working draft must not hide the last reviewed selection or count.
        if let Some(accepted) = graph.reviewed.get(text(graph.spec(pin), "id"))
            && store.records[accepted].get("retirement").is_none()
        {
            keys.insert(accepted.clone());
        }
    }
    keys
}

fn configurations(graph: &Graph) -> Pins {
    let mut keys = current_and_reviewed(graph, "configuration");
    // Locate released selections still in this checkout. Only verify reads their original Git inputs.
    for r in graph.store.releases.values() {
        let pin = text(r, "configuration");
        if graph
            .store
            .specs
            .get(pin)
            .is_some_and(|s| s["kind"] == "configuration")
        {
            keys.insert(pin.to_owned());
        }
    }
    keys
}

fn configuration(graph: &Graph, pin: &str) -> Value {
    let store = graph.store;
    let spec = graph.spec(pin);
    let id = text(spec, "id");
    let releases: Vec<_> = store
        .releases
        .iter()
        .filter(|(_, r)| r["configuration"] == pin)
        .map(|(name, _)| name)
        .collect();
    json!({"pin":pin,"title":spec["title"],"variant":spec["variant"],
        "state":store.records[pin]["state"],"latest":store.heads[id],"latest_reviewed":graph.reviewed.get(id),
        "releases":releases})
}

// Bound nested lists too. Never shorten revision keys, file names or numeric intervals.
fn bound(value: &mut Value, max: usize, path: &str, omitted: &mut Value) {
    match value {
        Value::Array(rows) => {
            if path.starts_with("next.")
                || path.ends_with(".next")
                || (path.starts_with("outside.configurations.") && path.ends_with(".impact"))
                || rows.iter().all(Value::is_number)
                || path.ends_with(".unit_cost")
                || path.starts_with("cost.installed_cost.")
            {
                return;
            }
            if rows.len() > max {
                omitted[path] = json!(rows.len() - max);
                rows.truncate(max);
            }
            for (i, row) in rows.iter_mut().enumerate() {
                bound(row, max, &format!("{path}.{i}"), omitted)
            }
        }
        Value::Object(map) => {
            if path.ends_with(".parameters") && map.len() > max {
                omitted[path] = json!(map.len() - max);
                let keys: Vec<_> = map.keys().skip(max).cloned().collect();
                for k in keys {
                    map.remove(&k);
                }
            }
            for (key, row) in map.iter_mut() {
                let key = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                bound(row, max, &key, omitted);
            }
        }
        _ => (),
    }
}

fn bounded(mut data: Value, max: u32, diagnostics: &mut Vec<Value>) -> Value {
    let mut omitted = json!({});
    bound(&mut data, max as usize, "", &mut omitted);
    let mut issues = Value::Array(std::mem::take(diagnostics));
    bound(&mut issues, max as usize, "diagnostics", &mut omitted);
    *diagnostics = std::mem::take(issues.as_array_mut().unwrap());
    data["omitted"] = omitted;
    data
}

fn locate(g: &Graph, config: &str, key: &str) -> Result<(String, String, Option<Value>)> {
    let mut position = key
        .contains(':')
        .then(|| electronics::position(g, key))
        .transpose()?;
    let (key, pin) = if let Some(role) = &position {
        (
            format!("{}:{}", text(role, "schematic"), text(role, "ref")),
            text(role, "pin").to_owned(),
        )
    } else {
        let pin = match g.resolve(key) {
            Ok(pin) => pin,
            Err(mut e) if e.candidates.is_empty() => {
                let options: Vec<_> = g
                    .other_options(config)
                    .into_keys()
                    .filter(|p| p == key || g.spec(p)["id"] == key)
                    .collect();
                if options.len() > 1 {
                    e.candidates = options;
                    return Err(e);
                }
                if let Some(p) = options.into_iter().next() {
                    p
                } else {
                    g.store.resolve(key).map_err(|_| {
                        Error::new(
                            "unknown",
                            format!(
                                "Unknown target {key:?}. Use etra find WORDS to list candidates."
                            ),
                        )
                    })?
                }
            }
            Err(e) => return Err(e),
        };
        if g.spec(&pin)["kind"] == "position" && g.active.contains(&pin) {
            let reference = text(g.spec(&pin), "ref");
            let owners: Vec<_> = g.consumers[&pin]
                .intersection(&g.active)
                .filter(|s| g.spec(s)["kind"] == "schematic")
                .map(|s| format!("{s}:{reference}"))
                .collect();
            if owners.len() > 1 {
                let mut error = Error::new("unknown", "Select a sheet with SCHEMATIC@REV:REF.");
                error.candidates = owners;
                return Err(error);
            }
            if let Some(location) = owners.first() {
                position = Some(electronics::position(g, location)?);
            }
            (
                owners.into_iter().next().unwrap_or_else(|| pin.clone()),
                pin,
            )
        } else {
            (pin.clone(), pin)
        }
    };
    Ok((key, pin, position))
}

struct Focus {
    key: String,
    pin: String,
    position: Option<Value>,
    coupled: Vec<Value>,
    alternative_for: Vec<Value>,
    placements: Value,
    why: Pins,
    affected: Pins,
    related: Pins,
    selection: &'static str,
}

impl Focus {
    // A part can have different functions and different limits at the same nominal value.
    fn placement_limits(&mut self, g: &Graph, limit: u32) {
        if g.spec(&self.pin)["kind"] != "part" {
            return;
        }
        for line in self
            .placements
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .take(limit as usize)
        {
            let Some(key) = line["position"].as_str() else {
                continue;
            };
            if let Ok(role) = electronics::position(g, key) {
                for field in [
                    "value",
                    "footprint",
                    "unit",
                    "critical",
                    "tolerance",
                    "limits",
                    "conditions",
                    "basis",
                    "coupled",
                    "open",
                ] {
                    if let Some(value) = role.get(field) {
                        line[field] = value.clone();
                    }
                }
            }
        }
    }

    fn new(g: &Graph, config: &str, key: &str, check: &Value) -> Result<Self> {
        let (key, pin, position) = locate(g, config, key)?;
        let selection = if !g.active.contains(&pin) {
            if !g.other_options(config).contains_key(&pin) {
                "outside"
            } else {
                "other-option"
            }
        } else if g.spec(&pin)["kind"] == "proposal" {
            if names(g.spec(config), "decisions").any(|d| g.spec(d)["choice"] == pin) {
                "chosen"
            } else {
                "unselected-proposal"
            }
        } else {
            "linked"
        };
        let mut alternative_for = Vec::new();
        if matches!(text(g.spec(&pin), "kind"), "part" | "bom") {
            for (source, line) in g.material_options(config) {
                if names(line, "alternatives").any(|option| option == pin) {
                    let mut row = line.clone();
                    row.as_object_mut().unwrap().remove("alternatives");
                    row["source"] = json!(source);
                    alternative_for.push(row);
                }
            }
        }
        let mut why = Pins::new();
        let mut placements = json!([]);
        let mut coupled = Vec::new();
        let mut affected = Pins::new();
        let mut related = Pins::new();
        if g.active.contains(&pin) {
            let mut reasons = g.query("why", Some(&key))?;
            if let Some(lines) = reasons.get_mut("placements") {
                placements = lines.take();
            }
            why.extend(
                items(&reasons, "nodes")
                    .iter()
                    .map(|n| text(n, "pin").to_owned()),
            );
            affected = g.impact(&pin, position.as_ref())?;
            // A decision selects a proposal. Drawings and tests depend on the
            // proposal itself. Editing the decision text need not change them.
            if let Some(choice) = g.spec(&pin)["choice"].as_str() {
                related.extend(g.impact(choice, None)?);
            }
            if let Some(role) = &position {
                let sheet = text(role, "schematic");
                for other in names(role, "coupled") {
                    let Ok(peer) = electronics::position(g, &format!("{sheet}:{other}")) else {
                        coupled.push(json!({"schematic":sheet,"ref":other,"missing":true}));
                        continue;
                    };
                    g.position_reasons(&peer, &mut related);
                    coupled.push(peer);
                }
            }
            // A joint fit names sides that are not direct dependencies of one another.
            for row in items(check, "matrix") {
                if why.contains(text(row, "requirement"))
                    || affected.contains(text(row, "requirement"))
                {
                    related.extend(names(row, "fit_subjects").map(str::to_owned));
                }
            }
            // Follow local requirements on a consumer. Do not descend into
            // all of its other subsystems just because they share a parent.
            let mut queue: Vec<_> = affected.iter().chain(&related).cloned().collect();
            while let Some(p) = queue.pop() {
                // Position-specific calculation links already came from why.
                // Only the schematic's shared inputs apply to the other roles.
                for q in names(g.spec(&p), "uses") {
                    let k = text(g.spec(q), "kind");
                    if (model::OBLIGATIONS.contains(&k)
                        || matches!(
                            k,
                            "assumption" | "preference" | "interface" | "proposal" | "calculation"
                        ))
                        && !why.contains(q)
                        && related.insert(q.into())
                    {
                        queue.push(q.into());
                    }
                }
            }
        }
        Ok(Self {
            key,
            pin,
            position,
            coupled,
            alternative_for,
            placements,
            why,
            affected,
            related,
            selection,
        })
    }

    fn includes(&self, p: &str) -> bool {
        self.why.contains(p) || self.affected.contains(p) || self.related.contains(p)
    }

    fn prioritize(&self, row: &mut Value, field: &str, max: u32) {
        let Some(members) = row.get_mut(field).and_then(Value::as_array_mut) else {
            return;
        };
        if members.len() > max as usize {
            members.sort_by_key(|member| {
                let p = member.as_str().unwrap_or_default();
                (p != self.pin, !self.why.contains(p), !self.includes(p))
            });
        }
    }

    fn evidence(
        &self,
        g: &Graph,
        review: &Value,
        needs: &BTreeSet<&str>,
        pins: &mut Pins,
        limit: u32,
    ) -> Vec<Value> {
        let mut results = Vec::new();
        for pass in items(review, "evidence") {
            let p = text(pass, "pin");
            if !self.includes(p)
                && !names(pass, "subjects")
                    .chain(names(pass, "subject_designs"))
                    .any(|s| self.includes(s))
            {
                continue;
            }
            let test = text(pass, "test");
            pins.insert(test.to_owned());
            pins.insert(p.to_owned());
            let mut result = pass.clone();
            self.prioritize(&mut result, "targets", limit);
            self.prioritize(&mut result, "subjects", limit);
            self.prioritize(&mut result, "subject_designs", limit);
            self.prioritize(&mut result, "credited_for", limit);
            result["repeat_on_change"] = json!(self.affected.contains(p));
            result["needs_review"] = json!(needs.contains(p));
            result["files"] = json!(
                [p, test]
                    .into_iter()
                    .flat_map(|k| g.store.records[k]["hashes"].as_object().unwrap().keys())
                    .collect::<BTreeSet<_>>()
            );
            results.push(result);
        }
        results.sort_by_key(|r| (r["needs_review"] != true, r["repeat_on_change"] != true));
        results
    }

    fn omissions<'a>(&self, g: &Graph, review: &'a Value) -> Vec<&'a Value> {
        items(review, "omissions")
            .iter()
            .chain(items(review, "native_omissions"))
            .filter(|row| {
                let location = text(row, "position");
                if self.position.is_some() {
                    return location == self.key;
                }
                if g.spec(&self.pin)["kind"] == "part" {
                    return false;
                }
                let (owner, _) = crate::materials::split_position(location);
                self.includes(owner)
                    || self.includes(text(row, "design"))
                    || row["source"] == self.pin
            })
            .collect()
    }
}

// Keep names of trials and other selections separate from the current check.
// They can explain a decision without supplying evidence to this selection.
fn outside(
    g: &Graph,
    focus: &Focus,
    results: &[Value],
    relevant: &Pins,
    details: bool,
) -> Result<Value> {
    let store = g.store;
    let id = |pin: &str| text(g.spec(pin), "id");
    let checks: Pins = results.iter().map(|r| text(r, "pin").to_owned()).collect();
    let retested: BTreeSet<_> = results.iter().flat_map(|r| names(r, "retests")).collect();
    let family: BTreeSet<_> = checks
        .iter()
        .chain([&focus.pin])
        .chain(
            focus
                .why
                .iter()
                .filter(|p| matches!(text(g.spec(p), "kind"), "interface" | "calculation")),
        )
        .map(|p| id(p))
        .collect();
    let mut subjects = BTreeMap::<_, BTreeSet<_>>::new();
    for pin in &checks {
        let spec = g.spec(pin);
        subjects
            .entry(id(text(spec, "test")))
            .or_default()
            .extend(names(spec, "subjects").map(id));
    }
    let another_trial = |p: &str| {
        let spec = g.spec(p);
        spec["kind"] == "evidence"
            && subjects
                .get(id(text(spec, "test")))
                .is_some_and(|earlier| names(spec, "subjects").any(|s| earlier.contains(id(s))))
    };
    let mut revisions: Vec<_> = store
        .specs
        .keys()
        .filter(|p| {
            !g.active.contains(*p)
                && *p != &focus.pin
                && (retested.contains(p.as_str()) || family.contains(id(p)) || another_trial(p))
        })
        .collect();
    revisions.sort_by_key(|p| {
        (
            !retested.contains(p.as_str()),
            g.spec(p)["outcome"] != "fail",
            store.records[*p]["state"] != "draft",
            std::cmp::Reverse(revision(p)),
        )
    });
    let history: Vec<_> = revisions
        .into_iter()
        .map(|pin| {
            let spec = g.spec(pin);
            let mut row =
                json!({"pin":pin,"title":spec["title"],"state":store.records[pin]["state"]});
            for k in [
                "reason",
                "outcome",
                "test",
                "subjects",
                "reopen",
                "open",
                "parameters",
            ] {
                if let Some(v) = spec.get(k) {
                    row[k] = v.clone()
                }
            }
            if details && spec["kind"] == "evidence" {
                row.as_object_mut()
                    .unwrap()
                    .extend(g.evidence_review(pin, true).as_object().unwrap().clone());
            }
            if let Some(v) = store.records[pin].get("retirement") {
                row["retirement"] = v.clone()
            }
            row
        })
        .collect();
    let mut others = Vec::new();
    for config in configurations(g) {
        if g.config.as_ref() == Some(&config) {
            continue;
        }
        let graph = Graph::new(store, Some(&config))?;
        for selected in graph.active.iter().filter(|p| id(p) == id(&focus.pin)) {
            let mut row = configuration(&graph, &config);
            row["selected"] = json!(selected);
            row["impact"] = json!(["impact", selected, "--config", config]);
            others.push(row);
        }
    }
    others.sort_by_key(|r| r["selected"] != focus.pin);
    let consumers: Vec<_> = g.consumers[&focus.pin]
        .difference(&g.active)
        .filter(|p| store.heads[id(p)] == **p && store.records[*p].get("retirement").is_none())
        .map(|p| g.node(p))
        .collect();
    // Saving another revision advances the head even when the caller
    // started from a release. Show pending work before an agent edits it.
    let mut drafts = Vec::new();
    for selected in g.config.iter().chain(
        relevant
            .intersection(&g.active)
            .filter(|p| Some(*p) != g.config.as_ref()),
    ) {
        if let Some(row) = crate::reasoning::pending(g, selected) {
            drafts.push(row);
        }
    }
    Ok(
        json!({"configurations":others,"revisions":history,"direct_consumers":consumers,"current_drafts":drafts,
            "investigations":crate::work::related(g,relevant)}),
    )
}

fn pin_in(row: &Value, pins: &Pins) -> bool {
    pins.contains(text(row, "pin"))
        || ["conflicts", "subjects", "targets"]
            .into_iter()
            .any(|k| names(row, k).any(|p| pins.contains(p)))
}

fn focused_findings(
    target: &Value,
    pins: &Pins,
    missing: &[Value],
    findings: &[Value],
) -> Vec<Value> {
    let mut diagnostics = Vec::new();
    if let Some(selected) = target.get("in_selection") {
        diagnostics.push(json!({"code":"outside-selection","pin":target["pin"],"in_selection":selected,
                "message":"This revision is outside the selection. No test credit or design approval follows."}));
    }
    let mut other = BTreeMap::new();
    for d in findings {
        if pin_in(d, pins) || missing.iter().any(|r| r["pin"] == d["pin"]) {
            diagnostics.push(d.clone());
        } else {
            *other.entry(text(d, "code")).or_insert(0usize) += 1;
        }
    }
    if !other.is_empty() {
        diagnostics.push(json!({"code":"other-findings","counts":other,
            "message":"Inspect the full configuration check. Unlinked work may still matter."}));
    }
    // A long stack of pending drafts must not bury a failed check or unresolved conflict.
    diagnostics.sort_by_key(|d| match text(d, "code") {
        "outside-selection" => 0,
        "conflicting-evidence" | "failed" | "challenge" => 1,
        "other-findings" => 2,
        "draft" => 4,
        _ => 3,
    });
    diagnostics
}

impl Context {
    pub fn read(&self, store: &Store) -> Result<(Value, Vec<Value>)> {
        let Some(key) = &self.config else {
            let hits = Find {
                words: vec![self.key.clone()],
                config: None,
                limit: self.limit,
            }
            .read(store)?;
            return Ok((
                hits,
                vec![
                    json!({"code":"choose-configuration","message":"Select a configuration with --config ID@REV. Lookup results do not select a design."}),
                ],
            ));
        };
        let g = Graph::new(store, Some(key))?;
        let config = g.config.as_deref().unwrap();

        let (check, findings) = checks::check_graph(&g, vec![])?;
        // A challenge is review history, not a design input. Enter through
        // the exact selected subject when the question has one clear match.
        let requested = store.resolve(&self.key).ok();
        let mut matching = items(&check, "challenges")
            .iter()
            .filter(|r| r["pin"].as_str() == requested.as_deref());
        let from_challenge = matching.next().filter(|_| matching.next().is_none());
        let key = from_challenge.map_or(self.key.as_str(), |r| {
            r["selected"]
                .as_str()
                .or_else(|| r["option"].as_str())
                .unwrap_or_else(|| text(r, "previous_target"))
        });
        let mut focus = Focus::new(&g, config, key, &check)?;
        focus.placement_limits(&g, self.limit);
        let review = g.review_checked(self.evidence_details, &check)?;
        let needs: BTreeSet<_> = names(&check, "needs_review").collect();
        let mut codes: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for row in &findings {
            codes
                .entry(text(row, "pin"))
                .or_default()
                .insert(text(row, "code"));
        }
        let matrix: BTreeMap<_, _> = items(&check, "matrix")
            .iter()
            .map(|r| (text(r, "requirement"), r))
            .collect();
        let node = |pin: &str| {
            let mut n = g.node(pin);
            let inputs: Vec<_> = g.inputs[pin].iter().filter(|p| focus.includes(p)).collect();
            if !inputs.is_empty() {
                n["inputs"] = json!(inputs);
            }
            if let Some(v) = codes.get(pin) {
                n["findings"] = json!(v);
            }
            if needs.contains(pin) {
                n["needs_review"] = json!(true);
            }
            if let Some(row) = matrix.get(pin) {
                for k in ["passes", "fit_subjects", "missing_subjects", "rejected"] {
                    if let Some(v) = row.get(k) {
                        n[k] = v.clone()
                    }
                }
                focus.prioritize(&mut n, "fit_subjects", self.limit);
                focus.prioritize(&mut n, "missing_subjects", self.limit);
            }
            n
        };
        let mut target = json!({"key":focus.key,"pin":focus.pin,"selection":focus.selection,
            "digest":store.records[&focus.pin]["digest"],"latest":store.heads[text(g.spec(&focus.pin),"id")],
            "latest_reviewed":g.reviewed.get(text(g.spec(&focus.pin),"id"))});
        target
            .as_object_mut()
            .unwrap()
            .extend(node(&focus.pin).as_object().unwrap().clone());
        let mut pins: Pins = focus
            .why
            .iter()
            .chain(&focus.related)
            .chain(&focus.affected)
            .cloned()
            .collect();
        pins.insert(focus.pin.clone());
        let mut decisions = Vec::new();
        for decision in items(&review, "decisions") {
            let pin = text(decision, "pin");
            if !["pin", "board", "choice", "previous", "replacement"]
                .iter()
                .any(|k| pins.contains(text(decision, k)))
                && !names(decision, "options").any(|p| p == focus.pin)
            {
                continue;
            }
            pins.insert(pin.into());
            let mut d = node(pin);
            if decision["choice"].is_string() {
                let options: Vec<_> = names(decision, "options")
                    .filter(|p| *p != text(decision, "choice"))
                    .map(|p| g.node(p))
                    .collect();
                d["other_options"] = json!(options);
            }
            decisions.push(d);
        }
        let results = focus.evidence(&g, &review, &needs, &mut pins, self.limit);
        let mut records: Vec<_> = pins.iter().collect();
        records.sort_by_key(|p| {
            (
                *p != &focus.pin,
                !needs.contains(p.as_str()),
                !focus.why.contains(*p),
            )
        });
        let rows = |kinds: &[&str]| {
            records
                .iter()
                .filter(|p| kinds.contains(&text(g.spec(p), "kind")))
                .map(|p| node(p))
                .collect::<Vec<_>>()
        };
        let mut affected: Vec<_> = focus
            .affected
            .iter()
            .filter(|p| {
                **p != focus.pin
                    && !matches!(
                        text(g.spec(p), "kind"),
                        "configuration" | "evidence" | "test"
                    )
            })
            .map(|p| {
                let mut n = node(p);
                n["direct"] = json!(g.inputs[p].contains(&focus.pin));
                n
            })
            .collect();
        affected.sort_by_key(|n| (n["direct"] != true, n["needs_review"] != true));
        let designs: Vec<_> = records
            .iter()
            .filter(|p| {
                model::DESIGNS.contains(&text(g.spec(p), "kind")) && !focus.affected.contains(**p)
            })
            .map(|p| node(p))
            .collect();
        let mut missing = Vec::new();
        for requirement in items(&review, "unallocated") {
            let p = text(requirement, "pin");
            if !g.inputs[p].is_disjoint(&pins) || p == focus.pin {
                missing.push(node(p));
            }
        }
        let mut excluded = Vec::new();
        for (p, reason) in review["exclude"].as_object().unwrap() {
            if !g.inputs[p].is_disjoint(&pins) || p == &focus.pin {
                let mut row = node(p);
                row["exclusion"] = reason.clone();
                excluded.push(row);
            }
        }
        if !g.active.contains(&focus.pin) {
            let selected: Vec<_> = g
                .active
                .iter()
                .filter(|p| g.spec(p)["id"] == g.spec(&focus.pin)["id"])
                .collect();
            target["in_selection"] = json!(selected);
        }
        let mut diagnostics = focused_findings(&target, &pins, &missing, &findings);
        let mut selected = configuration(&g, config);
        selected["digest"] = store.records[config]["digest"].clone();
        let relevant = |field: &str| {
            items(&check, field)
                .iter()
                .filter(|r| {
                    pins.contains(text(r, "pin"))
                        || names(r, "subjects").any(|p| pins.contains(p))
                        || names(r, "previous_targets").any(|p| pins.contains(p))
                })
                .collect::<Vec<_>>()
        };
        let challenges: Vec<_> = items(&check, "challenges")
            .iter()
            .filter(|r| {
                pins.contains(text(r, "selected"))
                    || pins.contains(text(r, "pin"))
                    || pins.contains(text(r, "option"))
                    || pins.contains(text(r, "previous_target"))
                    || names(r, "possible_replacements").any(|p| pins.contains(p))
                    || (focus.pin == config && r.get("previous_target").is_some())
                    || names(r, "via").any(|p| pins.contains(p))
            })
            .collect();
        let mut data = json!({
            "project":store.policy.name,"configuration":selected,"target":target,"questions":model::questions(),
            "prompts":relevant("prompts"),"challenges":challenges,
            "position":focus.position,"requirements":rows(&["need","function","quality","constraint","assumption","preference"]),
            "interfaces":rows(&["interface"]),"calculations":rows(&["calculation"]),"proposals":rows(&["proposal"]),
            "decisions":decisions,"designs":designs,"affected":affected,"checks":results,"unallocated":missing,
            "clarifications":g.clarifications(&pins),"excluded":excluded,"placements":focus.placements,
            "omissions":focus.omissions(&g,&review),"coupled_positions":focus.coupled,
            "alternative_for":focus.alternative_for,
            "outside":outside(&g,&focus,&results,&pins,self.evidence_details)?,"evidence_details":self.evidence_details,
            "coverage":{"configuration_findings":findings.len(),"uncovered":items(&check,"uncovered").len(),
               "other_edits":relevant("other_edits"),"export_reviews":relevant("export_reviews"),
               "physical_verification":false,"necessity_verified":false,"scope":"Recorded links and saved values only. Unlisted dependencies may exist. Release names are unverified."},
            "next":{"show":["show",focus.pin],"releases":["releases"],"working_impact":["impact",focus.pin],
               "check":["check","--config",config],"matrix":["matrix",config],"history":["history",focus.pin]}
        });
        if let Some(row) = from_challenge {
            data["from_challenge"] = json!({"pin":row["pin"],"target":row["target"]});
        }
        if !self.evidence_details
            && (!results.is_empty()
                || items(&data["outside"], "revisions")
                    .iter()
                    .any(|r| r.get("outcome").is_some()))
        {
            data["next"]["evidence_details"] = json!([
                "context",
                focus.key,
                "--config",
                config,
                "--evidence-details"
            ]);
        }
        if let Some(head) = data["configuration"]["latest"].as_str()
            && head != config
        {
            data["next"]["compare_configuration"] = json!(["diff", config, head]);
        }
        if g.active.contains(&focus.pin) {
            if let Some(choice) = g.spec(&focus.pin)["choice"].as_str() {
                data["next"]["choice"] = json!(["context", choice, "--config", config]);
            }
            data["next"]["why"] = json!(["why", focus.key, "--config", config]);
            data["next"]["impact"] = json!(["impact", focus.key, "--config", config]);
        }
        if self.cost || self.stock.is_some() {
            data["cost"] = cost::read(&g, config, &focus, self.stock.as_deref())?;
            let mut args = vec!["bom", config];
            if let Some(stock) = data["cost"]["stock"].as_str() {
                args.extend(["--stock", stock]);
            }
            data["next"]["bom"] = json!(args);
            if items(&data["cost"], "configuration_totals")
                .iter()
                .any(|r| r.get("newer_offer").is_some())
            {
                let mut reprice = data["next"]["bom"].clone();
                reprice.as_array_mut().unwrap().push(json!("--reprice"));
                data["next"]["reprice_bom"] = reprice;
            }
        }
        if let [line] = focus.alternative_for.as_slice() {
            let key = line["position"]
                .as_str()
                .filter(|k| electronics::position(&g, k).is_ok())
                .unwrap_or_else(|| text(line, "item"));
            let mut args = vec!["context", key, "--config", config, "--cost"];
            if let Some(stock) = data["cost"]["stock"].as_str() {
                args.extend(["--stock", stock]);
            }
            data["next"]["installed"] = json!(args);
        }
        Ok((bounded(data, self.limit, &mut diagnostics), diagnostics))
    }
}
