//! Explicit investigations and coordination points, derived from existing records.
mod refs;
use crate::error::Result;
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins};
use crate::model::{DESIGNS, OBLIGATIONS, split_pin};
use crate::store::Store;
use clap::Args;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Args)]
pub struct Work {
    /// Limit shared inputs, consumers and checks to this selection.
    #[arg(long)]
    config: Option<String>,
    /// Compare local files and named commits against this common ancestor.
    #[arg(long, value_name = "COMMIT")]
    base: Option<String>,
    /// Include a local Git ref. Repeat to compare multiple branches. Never switches branches.
    #[arg(long, value_name = "REF")]
    with: Vec<String>,
}

fn id(pin: &str) -> &str {
    split_pin(pin).unwrap().0
}

pub(crate) fn investigations(store: &Store) -> impl Iterator<Item = &String> {
    store.working_heads().filter(|pin| {
        store.records[*pin]["state"] == "draft" && store.specs[*pin].get("investigator").is_some()
    })
}

fn investigation(g: &Graph, pin: &str) -> Value {
    let mut row = g.node(pin);
    let drafts: BTreeSet<_> = names(g.spec(pin), "changes")
        .filter_map(|p| crate::reasoning::pending_pin(g, p))
        .collect();
    row["target_drafts"] = json!(drafts);
    row
}

pub(crate) fn related(g: &Graph, relevant: &Pins) -> Vec<Value> {
    let ids: BTreeSet<_> = relevant.iter().map(|p| id(p)).collect();
    investigations(g.store)
        .filter(|p| names(g.spec(p), "changes").any(|x| ids.contains(id(x))))
        .map(|p| investigation(g, p))
        .collect()
}

fn questions(g: &Graph) -> Result<Vec<Value>> {
    let mut actors: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for pin in investigations(g.store) {
        let s = g.spec(pin);
        for target in names(s, "changes").chain([pin.as_str()]) {
            actors
                .entry(id(target))
                .or_default()
                .insert(text(s, "investigator"));
        }
    }
    let mut rows = Vec::new();
    let (check, _) = crate::checks::check_graph(g, vec![])?;
    for issue in items(&check, "challenges")
        .iter()
        .filter(|r| r["status"] != "resolved")
    {
        let mut row = issue.clone();
        row["investigators"] = json!(
            actors
                .get(id(text(issue, "target")))
                .cloned()
                .unwrap_or_default()
        );
        rows.push(row);
    }
    // Keep every affected pin, but ask once for the same failed trial
    // and earlier configuration. The check still lists each role.
    let mut trials = BTreeMap::new();
    for prompt in &g.trial_questions {
        let group = (
            text(prompt, "failure"),
            text(prompt, "other_subject"),
            text(prompt, "together_in"),
        );
        let (_, pins) = trials.entry(group).or_insert_with(|| (prompt, Pins::new()));
        pins.insert(text(prompt, "pin").to_owned());
    }
    for ((failure, other, _), (prompt, pins)) in trials {
        let mut row = prompt.clone();
        if pins.len() > 1 {
            row["subjects"] = json!(pins);
            row["question"] = json!(format!(
                "Does {failure} on {other} apply to any of these designs? Check each role before release."
            ));
        }
        let investigators: BTreeSet<_> = names(&row, "subjects")
            .chain([text(&row, "pin")])
            .filter_map(|p| actors.get(id(p)))
            .flatten()
            .collect();
        row["investigators"] = json!(investigators);
        rows.push(row);
    }
    let active: Pins = g.store.working_heads().chain(&g.active).cloned().collect();
    for pin in active {
        let spec = g.spec(&pin);
        if let Some(open) = spec.get("open") {
            rows.push(json!({"pin":pin,"title":spec["title"],"open":open,"state":g.store.records[&pin]["state"],
                "investigators":actors.get(id(&pin)).cloned().unwrap_or_default(),"next":["show",pin]}));
        }
    }
    Ok(rows)
}

#[derive(Default)]
struct Scope {
    name: String,
    ids: Pins,
    question_targets: Pins,
    predecessors: Pins,
    paths: Pins,
    inputs: Pins,
    joint_inputs: Pins,
    affected: Pins,
    unknown: Pins,
    unowned: Pins,
    revisions: BTreeMap<String, String>,
    approvals: Pins,
    withdrawals: Pins,
    policy_changed: bool,
}

impl Scope {
    fn collect_inputs(&mut self, g: &Graph, pin: &str) {
        let design = DESIGNS.contains(&text(g.spec(pin), "kind"));
        for input in g.upstream(pin) {
            let kind = text(g.spec(&input), "kind");
            if design && (kind == "interface" || g.spec(&input)["joint"] == true) {
                self.joint_inputs.insert(input.clone());
            }
            if OBLIGATIONS.contains(&kind)
                || matches!(kind, "assumption" | "interface" | "calculation")
            {
                self.inputs.insert(input);
            }
        }
    }

    fn trace(&mut self, g: &Graph) -> Result<()> {
        let mut found = Pins::new();
        for p in &g.active {
            if !self.ids.contains(id(p)) {
                continue;
            }
            found.insert(id(p).into());
            self.affected.extend(g.impact(p, None)?);
            self.collect_inputs(g, p);
        }
        // A new contributor has no consumers in the base. Its shared
        // limit can still identify an exact combined check to repeat.
        for limit in self.joint_inputs.intersection(&g.active) {
            for test in g.consumers[limit]
                .intersection(&g.active)
                .filter(|p| g.spec(p)["kind"] == "test")
            {
                self.affected.extend(
                    g.consumers[test]
                        .intersection(&g.active)
                        .filter(|p| g.spec(p)["test"] == *test)
                        .cloned(),
                );
            }
        }
        self.unknown.extend(self.ids.difference(&found).cloned());
        Ok(())
    }

    fn announce(&mut self, g: &Graph, pin: &str) {
        for target in names(g.spec(pin), "changes") {
            self.ids.insert(id(target).into());
            self.paths.extend(
                g.store.records[target]["hashes"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .cloned(),
            );
        }
    }

    fn compare(&self, other: &Self, g: &Graph) -> Value {
        let same_ids: Vec<_> = self.ids.intersection(&other.ids).collect();
        let questioned: BTreeSet<_> = [(self, other), (other, self)]
            .into_iter()
            .flat_map(|(questions, edits)| {
                questions
                    .question_targets
                    .iter()
                    .filter(|p| edits.ids.contains(*p) || edits.predecessors.contains(*p))
            })
            .collect();
        let same_files: Vec<_> = self.paths.intersection(&other.paths).collect();
        let divergent: Vec<_> = self
            .revisions
            .iter()
            .filter_map(|(pin, digest)| {
                other
                    .revisions
                    .get(pin)
                    .filter(|d| *d != digest)
                    .map(|_| pin)
            })
            .collect();
        let common_inputs: Vec<_> = self.inputs.intersection(&other.inputs).collect();
        let review_conflicts =
            &(&self.approvals & &other.withdrawals) | &(&self.withdrawals & &other.approvals);
        let mut repeat = Vec::new();
        let mut integration = Vec::new();
        let mut consumers = Vec::new();
        for p in self.affected.intersection(&other.affected) {
            let spec = g.spec(p);
            match text(spec, "kind") {
                "evidence" => {
                    repeat.push(json!({"pin":p,"test":spec["test"],"subjects":spec["subjects"]}))
                }
                "configuration" | "bom" | "assembly" => integration.push(p),
                _ => consumers.push(p),
            }
        }
        let relation = if !same_ids.is_empty() || !same_files.is_empty() || !questioned.is_empty() {
            "overlap"
        } else if !repeat.is_empty() {
            "combined-check"
        } else if !common_inputs.is_empty() || !consumers.is_empty() {
            "shared-work"
        } else if [self, other]
            .iter()
            .any(|s| !s.unknown.is_empty() || !s.unowned.is_empty() || s.policy_changed)
        {
            "unknown"
        } else {
            "no-known-overlap"
        };
        json!({"left":self.name,"right":other.name,"relation":relation,
            "same_ids":same_ids,"same_files":same_files,"questioned_ids":questioned,
            "divergent_pins":divergent,"review_conflicts":review_conflicts,"common_inputs":common_inputs,
            "common_consumers":consumers,"repeat_together":repeat,"integration":integration})
    }
}

fn comparisons(g: &Graph, scopes: &[Scope]) -> Vec<Value> {
    let mut rows = Vec::new();
    for (i, left) in scopes.iter().enumerate() {
        for right in &scopes[i + 1..] {
            rows.push(left.compare(right, g));
        }
    }
    rows
}

fn graph<'a>(store: &'a Store, config: Option<&str>) -> Result<Graph<'a>> {
    if config.is_some() {
        Graph::new(store, config)
    } else {
        Graph::working(store, &mut vec![])
    }
}

impl Work {
    pub fn read(&self, store: &Store) -> Result<Value> {
        if self.base.is_some() || !self.with.is_empty() {
            return refs::compare(self, store);
        }
        let g = graph(store, self.config.as_deref())?;
        let mut plans = Vec::new();
        let mut scopes = Vec::new();
        for pin in investigations(store) {
            let mut scope = Scope {
                name: pin.clone(),
                ..Scope::default()
            };
            scope.announce(&g, pin);
            scope.trace(&g)?;
            let mut row = investigation(&g, pin);
            row["unmapped"] = json!(scope.unknown);
            plans.push(row);
            scopes.push(scope);
        }
        Ok(
            json!({"configuration":g.config,"questions":questions(&g)?,"investigations":plans,
            "comparisons":comparisons(&g,&scopes),
            "visibility":"Local draft proposals only. No known overlap does not establish independence. Recheck the combined work."}),
        )
    }
}
