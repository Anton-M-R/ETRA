//! Explicit investigations and coordination points, derived from existing records.
use crate::error::Result;
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins};
use crate::model::{OBLIGATIONS, split_pin};
use crate::store::Store;
use clap::Args;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Args)]
pub struct Work {
    /// Limit shared inputs, consumers and checks to this selection.
    #[arg(long)]
    config: Option<String>,
}

fn id(pin: &str) -> &str {
    split_pin(pin).unwrap().0
}

pub(crate) fn investigations(store: &Store) -> impl Iterator<Item = &String> {
    store.working_heads().filter(|pin| {
        store.records[*pin]["state"] == "draft" && store.specs[*pin].get("investigator").is_some()
    })
}

pub(crate) fn related(g: &Graph, relevant: &Pins) -> Vec<Value> {
    let ids: BTreeSet<_> = relevant.iter().map(|p| id(p)).collect();
    investigations(g.store)
        .filter(|p| names(g.spec(p), "changes").any(|x| ids.contains(id(x))))
        .map(|p| g.node(p))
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
    paths: Pins,
    inputs: Pins,
    affected: Pins,
    unknown: Pins,
}

impl Scope {
    fn trace(&mut self, g: &Graph) -> Result<()> {
        let mut found = Pins::new();
        for p in &g.active {
            if !self.ids.contains(id(p)) {
                continue;
            }
            found.insert(id(p).into());
            self.affected.extend(g.impact(p, None)?);
            for input in g.upstream(p) {
                let kind = text(g.spec(&input), "kind");
                if OBLIGATIONS.contains(&kind)
                    || matches!(kind, "assumption" | "interface" | "calculation")
                {
                    self.inputs.insert(input);
                }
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
        let same_files: Vec<_> = self.paths.intersection(&other.paths).collect();
        let common_inputs: Vec<_> = self.inputs.intersection(&other.inputs).collect();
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
        let relation = if !same_ids.is_empty() || !same_files.is_empty() {
            "overlap"
        } else if !repeat.is_empty() {
            "combined-check"
        } else if !common_inputs.is_empty() || !consumers.is_empty() {
            "shared-work"
        } else if !self.unknown.is_empty() || !other.unknown.is_empty() {
            "unknown"
        } else {
            "no-known-overlap"
        };
        json!({"left":self.name,"right":other.name,"relation":relation,
            "same_ids":same_ids,"same_files":same_files,"common_inputs":common_inputs,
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

impl Work {
    pub fn read(&self, store: &Store) -> Result<Value> {
        let g = Graph::new(store, self.config.as_deref())?;
        let mut plans = Vec::new();
        let mut scopes = Vec::new();
        for pin in investigations(store) {
            let mut scope = Scope {
                name: pin.clone(),
                ..Scope::default()
            };
            scope.announce(&g, pin);
            scope.trace(&g)?;
            let mut row = g.node(pin);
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
