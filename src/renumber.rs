//! Infer continuity for failures and review leads. Never transfer an approval.
use crate::fields::{items, names, text};
use crate::graph::{Pins, revision};
use crate::model::DESIGNS;
use crate::store::Store;
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Objects in a shared parameter file can have different source selections.
fn binding<'a>(store: &'a Store, pin: &str) -> Option<(&'a Value, &'a Value, &'a Value)> {
    let hashes = &store.records[pin]["hashes"];
    let spec = &store.specs[pin];
    (!hashes.as_object()?.is_empty()).then_some((&spec["kind"], &spec["read"], hashes))
}

/// Index only when a subject has disappeared. One lookup serves all the
/// failed trials or all the earlier questions in this comparison.
pub(crate) struct Renumberings<'s> {
    store: &'s Store,
    format: Option<u64>,
    index: OnceCell<Index<'s>>,
}

#[derive(Default)]
struct Index<'s> {
    pins: HashMap<&'s str, Vec<&'s str>>,
    groups: HashMap<&'s str, HashSet<&'s str>>,
}

impl<'s> Index<'s> {
    fn new(store: &'s Store, legacy: bool) -> Self {
        let mut index = Self::default();
        for (pin, spec) in &store.specs {
            let kind = text(spec, "kind");
            index.pins.entry(kind).or_default().push(pin);
            if legacy
                || !matches!(kind, "assembly" | "configuration")
                || store.records[pin]["state"] != "reviewed"
            {
                continue;
            }
            if kind == "assembly" && items(spec, "uses").len() < 2 {
                continue;
            }
            index.record_group(store, pin, spec);
        }
        index
    }

    /// Separate parts can share a generator. Only follow members of a
    /// reviewed unit or selection, never background inputs of a test.
    fn record_group(&mut self, store: &'s Store, pin: &'s str, spec: &'s Value) {
        let config = spec["kind"] == "configuration";
        let variant = spec["variant"].as_str();
        let mut pending: Vec<_> = names(spec, if config { "roots" } else { "uses" }).collect();
        let mut seen = HashSet::new();
        while let Some(p) = pending.pop() {
            if !seen.insert(p) || store.records[p]["state"] != "reviewed" {
                continue;
            }
            let member = &store.specs[p];
            let kind = text(member, "kind");
            if DESIGNS.contains(&kind) {
                self.groups
                    .entry(text(member, "id"))
                    .or_default()
                    .insert(pin);
            }
            if kind == "assembly" {
                pending.extend(names(member, "uses"));
            }
            if config && kind == "bom" && crate::bom::offers(member, variant) {
                pending.extend(names(member, "uses"));
                for line in crate::materials::active(member, variant) {
                    let item = text(line, "item");
                    if store.specs[item]["kind"] == "bom" {
                        pending.push(item);
                    }
                    pending.extend(line["design"].as_str());
                    pending.extend(
                        crate::materials::positions(line)
                            .map(|k| crate::materials::split_position(k).0),
                    );
                }
            }
        }
    }

    fn together(&self, a: &str, b: &str) -> bool {
        a != b
            && self
                .groups
                .get(a)
                .zip(self.groups.get(b))
                .is_some_and(|(left, right)| !left.is_disjoint(right))
    }
}

impl<'s> Renumberings<'s> {
    pub(crate) fn new(store: &'s Store, format: Option<u64>) -> Self {
        Self {
            store,
            format,
            index: OnceCell::new(),
        }
    }

    /// Follow renumberings through identical bindings, then follow each ID
    /// forward to its selected revision. Never infer a pass from this path.
    pub(crate) fn replacements<'a>(
        &self,
        old: &str,
        candidates: impl Iterator<Item = &'a String>,
    ) -> Pins {
        let store = self.store;
        let Some(first) = binding(store, old) else {
            return Pins::new();
        };
        if self.format.is_some_and(|f| f < 16) {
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
        let legacy = self.format == Some(16);
        let index = self.index.get_or_init(|| Index::new(store, legacy));
        let endpoint = |p: &str| {
            p == old
                || selected.get(id(p)).is_some_and(|s| *s == p)
                || store.records[p]["state"] == "reviewed"
        };
        // Let an edit in a draft connect identical copies on either side of
        // a renumber. Borrowing another file in an abandoned experiment does
        // not turn it into the source of the accepted part.
        let source = |p: &str| {
            (
                id(p),
                &store.specs[p]["read"],
                store.records[p]["hashes"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .collect::<Vec<_>>(),
            )
        };
        let pins: Vec<_> = index.pins[text(&store.specs[old], "kind")]
            .iter()
            .copied()
            .filter(|p| {
                !index.together(id(old), id(p))
                    && selected
                        .get(id(p))
                        .is_none_or(|s| revision(p) <= revision(s))
            })
            .collect();
        let sources: HashSet<_> = pins
            .iter()
            .filter(|p| endpoint(p))
            .map(|p| source(p))
            .collect();
        let eligible = |p: &str| {
            endpoint(p)
                || if legacy {
                    selected.contains_key(id(p))
                } else {
                    sources.contains(&source(p))
                }
        };
        let mut aliases = HashMap::new();
        for pin in pins {
            if id(pin) != id(old)
                && eligible(pin)
                && let Some(key) = binding(store, pin)
            {
                aliases.entry(key).or_insert_with(Vec::new).push(pin);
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
            if eligible(pin)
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
}
