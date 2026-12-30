//! Rank literal matches. Never turn a text match into an implicit selection.
use super::{bounded, configuration, configurations};
use crate::electronics;
use crate::error::{Result, ensure};
use crate::fields::text;
use crate::graph::{Graph, Pins};
use crate::store::Store;
use clap::Args;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Args)]
pub struct Find {
    /// Match any word. Exact identifiers and more matched words rank first.
    #[arg(required = true)]
    pub(super) words: Vec<String>,
    /// Search this selection and its other proposed options.
    #[arg(long)]
    pub(super) config: Option<String>,
    /// Maximum results per list. Omitted counts are reported.
    #[arg(long,default_value_t=12,value_parser=clap::value_parser!(u32).range(1..=1000))]
    pub(super) limit: u32,
}

struct Selection {
    pin: String,
    active: Pins,
    others: Pins,
    challenges: Pins,
    previous: BTreeMap<String, crate::challenges::Previous>,
}

fn selection(graph: Graph) -> Selection {
    let pin = graph.config.as_deref().expect("selected graph");
    let mut others: Pins = graph.other_options(pin).into_keys().collect();
    let outside = crate::challenges::applicable(&graph, &others)
        .into_iter()
        .map(|(p, _)| p.to_owned())
        .collect::<Pins>();
    others.extend(outside);
    let challenges: Pins = crate::challenges::applicable(&graph, &graph.active)
        .into_iter()
        .map(|(p, _)| p.to_owned())
        .collect();
    let previous = crate::challenges::previous(&graph, &(&challenges | &others));
    Selection {
        pin: pin.to_owned(),
        active: graph.active,
        others,
        challenges,
        previous,
    }
}

impl Find {
    pub fn read(&self, store: &Store) -> Result<Value> {
        let terms: BTreeSet<_> = self
            .words
            .iter()
            .flat_map(|s| s.split_whitespace())
            .map(str::to_lowercase)
            .collect();
        ensure!(
            !terms.is_empty(),
            "invalid",
            "Supply a word, ID, path or reference"
        );
        let graph = Graph::new(store, None)?;
        let mut candidates = Pins::new();
        let configs = if let Some(key) = &self.config {
            Pins::from([store.resolve(key)?])
        } else {
            candidates.extend(store.working_heads().cloned());
            configurations(&graph)
        };
        let mut selections = Vec::new();
        for pin in configs {
            let selected = selection(Graph::new(store, Some(&pin))?);
            candidates.extend(selected.active.union(&selected.others).cloned());
            candidates.extend(selected.challenges.iter().cloned());
            candidates.extend(selected.previous.keys().cloned());
            selections.push(selected);
        }
        let mut path = Value::Null;
        if let [file] = self.words.as_slice()
            && crate::sources::relative(file).is_ok()
        {
            let bound = |pin: &&String| store.records[*pin]["hashes"].get(file).is_some();
            let owners: Vec<_> = candidates.iter().filter(bound).cloned().collect();
            if !owners.is_empty() || file.contains(['/', '.']) {
                let status = if !owners.is_empty() {
                    "bound"
                } else if store.working_heads().any(|p| bound(&p)) {
                    "outside-selection"
                } else if !store.policy.controls(file) {
                    "outside-control"
                } else if store.policy.inventory(&store.root)?.contains(file) {
                    "uncovered"
                } else {
                    "not-found"
                };
                path = json!({"name":file,"owners":owners,"status":status});
            }
        }
        let mut hits = Vec::new();
        for pin in candidates {
            let spec = graph.spec(&pin);
            let mut fields = vec![pin.as_str()];
            for name in [
                "id",
                "title",
                "sku",
                "criterion",
                "goal",
                "reason",
                "answer",
                "target",
                "datum",
                "envelope",
                "method",
            ] {
                if let Some(v) = spec[name].as_str() {
                    fields.push(v);
                }
            }
            if let Some(params) = spec["parameters"].as_object() {
                fields.extend(params.keys().map(String::as_str));
            }
            fields.extend(
                store.records[&pin]["hashes"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str),
            );
            let mut consider = |key: &str,
                                owner: &str,
                                kind: &str,
                                title: &str,
                                fields: &[&str]| {
                let words = fields.join("\n").to_lowercase();
                let matched: Vec<_> = terms
                    .iter()
                    .filter(|term| words.contains(term.as_str()))
                    .collect();
                if matched.is_empty() {
                    return;
                }
                let exact = fields
                    .iter()
                    .any(|field| terms.contains(&field.to_lowercase()));
                let mut inside = Vec::new();
                let mut other = Vec::new();
                for s in &selections {
                    if s.active.contains(&pin) {
                        inside.push(&s.pin)
                    }
                    if s.others.contains(&pin) {
                        other.push(&s.pin)
                    }
                }
                let rank = (Reverse(matched.len()), Reverse(exact), key.to_owned());
                let mut row = json!({"key":key,"kind":kind,"title":title,"state":store.records[owner]["state"],
                    "matched":matched,"in_configurations":inside,"other_option_in":other});
                if kind == "challenge" {
                    row["target"] = spec["target"].clone();
                    let prior: BTreeSet<_> = selections
                        .iter()
                        .filter_map(|s| s.previous.get(&pin)?.selection.as_ref())
                        .collect();
                    if !prior.is_empty() {
                        row["previous_selection"] = json!(prior);
                    }
                    let linked: Vec<_> = selections
                        .iter()
                        .filter(|s| s.previous.get(&pin).is_some_and(|p| p.selection.is_none()))
                        .map(|s| &s.pin)
                        .collect();
                    if !linked.is_empty() {
                        row["predecessor_in"] = json!(linked);
                    }
                    row["challenge_in"] = json!(
                        selections
                            .iter()
                            .filter(|s| s.challenges.contains(&pin))
                            .map(|s| &s.pin)
                            .collect::<Vec<_>>()
                    );
                }
                hits.push((rank, row));
            };
            consider(&pin, &pin, text(spec, "kind"), text(spec, "title"), &fields);
            if let Some(roles) = graph.roles.get(pin.as_str()) {
                for reference in roles.keys() {
                    let key = format!("{pin}:{reference}");
                    let role = electronics::position(&graph, &key)?;
                    let title = text(&role, "title");
                    let short = format!("{}:{reference}", text(spec, "id"));
                    let mut fields = vec![
                        short.as_str(),
                        key.as_str(),
                        reference,
                        title,
                        text(&role, "value"),
                        text(&role, "footprint"),
                    ];
                    if let Some(pins) = role["pins"].as_object() {
                        fields.extend(pins.values().filter_map(Value::as_str));
                    }
                    consider(&key, text(&role, "pin"), "position", title, &fields);
                }
            }
        }
        if path["status"] == "outside-control"
            && !text(&path, "name").contains('/')
            && !hits.is_empty()
        {
            // A dotted net or reference can be a search term, not a file.
            path = Value::Null;
        }
        hits.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let matches: Vec<_> = hits.into_iter().map(|(_, m)| m).collect();
        let configs: Vec<_> = selections
            .iter()
            .map(|s| configuration(&graph, &s.pin))
            .collect();
        Ok(bounded(
            json!({"matches":matches,"configurations":configs,"path":path,
            "next":"Choose an exact key and configuration. Use engtrace context KEY --config ID@REV for linked work or engtrace show ID@REV for an option."}),
            self.limit,
            &mut Vec::new(),
        ))
    }
}
