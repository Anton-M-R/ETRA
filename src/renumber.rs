//! Infer continuity for failures and review leads. Never transfer an approval.
use crate::fields::{items, names, text};
use crate::graph::{Pins, revision};
use crate::model::DESIGNS;
use crate::store::Store;
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Reader<'a> {
    Original(&'a Value),
    Json(&'a str, &'a str),
}

fn reader(spec: &Value, format: Option<u64>) -> Reader<'_> {
    let read = &spec["read"];
    if format.is_none_or(|f| f >= 23) && read.is_object() && read["format"] != "kicad" {
        Reader::Json(text(read, "path"), text(read, "pointer"))
    } else {
        Reader::Original(read)
    }
}

type Binding<'a> = (&'a Value, Reader<'a>, Vec<(&'a str, &'a Value)>);

#[derive(Default)]
pub(crate) struct Successors {
    pub matched: Pins,
    /// Other outputs from the same source, set aside by an explicit link.
    pub siblings: Pins,
}

/// Objects in a shared parameter file can have different source selections.
fn binding<'a>(store: &'a Store, pin: &str, format: Option<u64>) -> Option<Binding<'a>> {
    let record = &store.records[pin];
    let hashes = record["hashes"].as_object()?;
    if hashes.is_empty() {
        return None;
    }
    let spec = &store.specs[pin];
    let read = reader(spec, format);
    // Compare the selected JSON object just as the source check does.
    // Keep the pointer as part of the identity even for identical values.
    let files = hashes
        .iter()
        .map(|(name, hash)| {
            let value = match read {
                Reader::Json(path, _) if path == name => &record["snapshot"],
                _ => hash,
            };
            (name.as_str(), value)
        })
        .collect();
    Some((&spec["kind"], read, files))
}

/// Within one bill slot the source can move or change content.
fn source_keys<'a>(
    store: &'a Store,
    pin: &str,
    read: Reader<'a>,
) -> [(Reader<'a>, bool, Vec<&'a str>); 2] {
    let hashes = &store.records[pin]["hashes"];
    let mut digests: Vec<_> = hashes
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_str().unwrap())
        .collect();
    digests.sort_unstable();
    let paths = hashes
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    [(read, false, digests), (read, true, paths)]
}

/// Index only when a subject has disappeared. One lookup serves all the
/// failed trials or all the earlier questions in this comparison.
pub(crate) struct Renumberings<'s> {
    store: &'s Store,
    format: Option<u64>,
    selection: &'s Pins,
    config: &'s str,
    index: OnceCell<Index<'s>>,
}

#[derive(Default)]
struct Index<'s> {
    pins: HashMap<&'s str, Vec<&'s str>>,
    groups: HashMap<&'s str, HashSet<(&'s str, Option<Binding<'s>>)>>,
    roles: Option<HashSet<(&'s str, &'s str)>>,
    assemblies: HashMap<&'s str, HashSet<&'s str>>,
    predecessors: HashMap<&'s str, HashMap<&'s str, &'s str>>,
    declared: HashMap<&'s str, HashSet<&'s str>>,
    successors: HashMap<&'s str, Vec<&'s str>>,
}

impl<'s> Index<'s> {
    fn new(lookup: &Renumberings<'s>) -> Self {
        let store = lookup.store;
        let mut index = Self {
            roles: lookup.format.is_none_or(|f| f >= 20).then(HashSet::new),
            ..Self::default()
        };
        let current = &store.specs[lookup.config];
        let local = lookup.format.is_none_or(|f| f >= 19);
        let mut linked = HashSet::new();
        for (pin, spec) in &store.specs {
            let kind = text(spec, "kind");
            index.pins.entry(kind).or_default().push(pin);
            // Format 16 had no shared-role check. Format 17 grouped by
            // ID alone, including assemblies outside any configuration.
            if lookup.format == Some(16) {
                continue;
            }
            let legacy = lookup.format == Some(17);
            if !legacy && kind == "bom" && lookup.selection.contains(pin) {
                index.record_slots(store, pin, spec, current["variant"].as_str(), local);
            }
            if local
                && spec.get("replaces").is_some()
                && (store.records[pin]["state"] == "reviewed" || lookup.selection.contains(pin))
            {
                // A reviewed number can explicitly continue an intermediate
                // draft. Only follow the exact links, never unrelated drafts.
                let mut next = pin.as_str();
                while let Some(previous) = store.specs[next]["replaces"].as_str()
                    && linked.insert(next)
                {
                    index.successors.entry(previous).or_default().push(next);
                    if lookup.format.is_some_and(|f| f < 22) {
                        break;
                    }
                    next = previous;
                }
            }
            if (kind == "configuration"
                || (legacy && kind == "assembly" && items(spec, "uses").len() >= 2))
                && (!local
                    || (spec["id"] == current["id"] && revision(pin) < revision(lookup.config)))
                && store.records[pin]["state"] == "reviewed"
            {
                index.record_group(store, pin, spec, lookup.format);
            }
        }
        if lookup.format == Some(19) {
            // Format 19 considered the first appearance of each number
            // sufficient even on a list of unused spares.
            for uses in index.groups.values_mut() {
                let first = uses.iter().map(|(p, _)| revision(p)).min().unwrap();
                uses.retain(|(p, source)| revision(p) == first && source.is_some());
            }
        }
        if local {
            index.record_replacements(store, lookup.selection, &linked);
        }
        index
    }

    /// An exact predecessor names one output of a shared generator. Follow
    /// its own earlier names without making them design inputs.
    fn record_replacements(
        &mut self,
        store: &'s Store,
        selection: &'s Pins,
        linked: &HashSet<&str>,
    ) {
        if self.successors.is_empty() {
            return;
        }
        for pin in selection {
            let spec = &store.specs[pin];
            if !DESIGNS.contains(&text(spec, "kind")) {
                continue;
            }
            let id = text(spec, "id");
            let mut pending = vec![pin.as_str()];
            let mut seen = HashSet::new();
            while let Some(p) = pending.pop() {
                if !seen.insert(p) {
                    continue;
                }
                let prior = &store.specs[p];
                if let Some(old) = prior["replaces"].as_str()
                    && linked.contains(p)
                {
                    self.declared.entry(pin).or_default().insert(old);
                    self.record_predecessor(store, id, old);
                    pending.push(old);
                }
                if revision(p) > 1 {
                    let previous = format!("{}@{}", text(prior, "id"), revision(p) - 1);
                    pending.push(store.specs.get_key_value(&previous).unwrap().0.as_str());
                }
            }
        }
    }

    fn record_predecessor(&mut self, store: &'s Store, id: &'s str, prior: &'s str) {
        let last = self
            .predecessors
            .entry(id)
            .or_default()
            .entry(text(&store.specs[prior], "id"))
            .or_insert(prior);
        if revision(prior) > revision(last) {
            *last = prior;
        }
    }

    /// Keep a link to the earlier occupant of each selected fabrication slot.
    /// A similarly named slot on a different bill is unrelated.
    fn record_slots(
        &mut self,
        store: &'s Store,
        pin: &str,
        bill: &'s Value,
        variant: Option<&str>,
        keep_renamed: bool,
    ) {
        if revision(pin) == 1 || !crate::bom::offers(bill, variant) {
            return;
        }
        let designs = |spec: &'s Value| {
            crate::materials::active(spec, variant).filter_map(|line| {
                let design = line["design"].as_str()?;
                Some((text(line, "slot"), design))
            })
        };
        let id = |design: &str| text(&store.specs[design], "id");
        let current: HashSet<_> = designs(bill).map(|(_, design)| id(design)).collect();
        if current.is_empty() {
            return;
        }
        let mut history: HashMap<_, HashSet<_>> = HashMap::new();
        for n in 1..=revision(pin) {
            let key = format!("{}@{n}", text(bill, "id"));
            let before = &store.specs[&key];
            if key != pin
                && (store.records[&key]["state"] != "reviewed"
                    || !crate::bom::offers(before, variant))
            {
                continue;
            }
            for (slot, design) in designs(before) {
                let earlier = history.entry(slot).or_default();
                if (keep_renamed || key == pin) && current.contains(id(design)) {
                    for &prior in earlier.iter() {
                        self.record_predecessor(store, id(design), prior);
                    }
                }
                earlier.insert(design);
            }
        }
    }

    /// Separate parts can share a generator. Only follow members of a
    /// reviewed unit or selection, never background inputs of a test.
    fn record_group(
        &mut self,
        store: &'s Store,
        pin: &'s str,
        spec: &'s Value,
        format: Option<u64>,
    ) {
        let config = spec["kind"] == "configuration";
        let variant = spec["variant"].as_str();
        let mut pending: Vec<_> = names(spec, if config { "roots" } else { "uses" }).collect();
        // A list of spare numbers alone tells us nothing about their
        // roles. Look for actual members or the subjects of selected
        // observations. Evidence cannot add a design to the selection.
        let mut members = HashSet::new();
        for result in names(spec, "evidence").filter(|p| store.records[*p]["state"] == "reviewed") {
            members.extend(names(&store.specs[result], "subjects"));
        }
        let mut seen = HashSet::new();
        while let Some(p) = pending.pop() {
            if !seen.insert(p) || store.records[p]["state"] != "reviewed" {
                continue;
            }
            let member = &store.specs[p];
            let kind = text(member, "kind");
            if DESIGNS.contains(&kind) {
                self.groups.entry(text(member, "id")).or_default().insert((
                    pin,
                    if format == Some(17) {
                        None
                    } else {
                        binding(store, p, format)
                    },
                ));
            }
            let start = pending.len();
            if kind == "assembly" {
                if format.is_none_or(|f| f >= 23) {
                    self.assemblies.entry(p).or_default().insert(pin);
                }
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
            members.extend(pending[start..].iter().copied());
        }
        if let Some(roles) = &mut self.roles {
            for p in members.intersection(&seen) {
                roles.insert((pin, text(&store.specs[*p], "id")));
            }
        }
    }

    fn together(&self, a: &str, b: &str) -> Option<&'s str> {
        if a == b {
            return None;
        }
        let (left, right) = (self.groups.get(a)?, self.groups.get(b)?);
        if self.roles.is_some() {
            // The retained part must already have been there when the
            // removed one entered use. Adding a replacement later cannot
            // settle a failure, even if both numbers appeared during a transition.
            let first = left.iter().min_by_key(|(pin, _)| revision(pin))?.0;
            if !right.iter().any(|(pin, _)| *pin == first) {
                return None;
            }
        }
        left.intersection(right)
            .filter(|(pin, source)| {
                self.roles
                    .as_ref()
                    .is_none_or(|roles| source.is_some() && roles.contains(&(*pin, b)))
            })
            .map(|(pin, _)| *pin)
            .min()
    }

    fn separate(&self, a: &str, b: &str) -> Option<&'s str> {
        let earlier = self.predecessors.get(b);
        if earlier.is_some_and(|ids| ids.contains_key(a)) {
            return None;
        }
        std::iter::once(b)
            .chain(earlier.into_iter().flat_map(|ids| ids.keys().copied()))
            .filter_map(|other| self.together(a, other))
            .min()
    }
}

impl<'s> Renumberings<'s> {
    pub(crate) fn new(
        store: &'s Store,
        format: Option<u64>,
        selection: &'s Pins,
        config: &'s str,
    ) -> Self {
        Self {
            store,
            format,
            selection,
            config,
            index: OnceCell::new(),
        }
    }

    /// Only an unchanged assembly already used alongside this exact unit can
    /// explain the shared member. Adding one during a repair is not enough.
    pub(crate) fn existing_assembly(&self, unit: &str, other: &str) -> Option<&'s str> {
        let index = self.index.get_or_init(|| Index::new(self));
        let &first = index
            .assemblies
            .get(unit)?
            .iter()
            .min_by_key(|pin| revision(pin))?;
        let other_id = text(&self.store.specs[other], "id");
        (index.assemblies.get(other)?.contains(first)
            && index.roles.as_ref()?.contains(&(first, other_id)))
        .then_some(first)
    }

    /// Name each output set aside by earlier joint use. Older manifests
    /// recorded only the first example, in selection order.
    pub(crate) fn separate_roles(&self, old: &str, matched: Option<&Pins>) -> Vec<(&str, &str)> {
        let Some(index) = self.index.get() else {
            return Vec::new();
        };
        let id = |pin: &str| text(&self.store.specs[pin], "id");
        // If both roles have continuing bill slots or explicit predecessors,
        // the earlier grouping is not what distinguished the two parts.
        let traced = matched.is_some_and(|pins| {
            pins.iter().any(|p| {
                index
                    .predecessors
                    .get(id(p))
                    .is_some_and(|prior| prior.contains_key(id(old)))
            })
        });
        let limit = if self.format.is_some_and(|f| f < 22) {
            1
        } else {
            usize::MAX
        };
        self.selection
            .iter()
            .filter(|pin| !traced || !index.predecessors.contains_key(id(pin)))
            .filter_map(|pin| {
                index
                    .separate(id(old), id(pin))
                    .map(|group| (pin.as_str(), group))
            })
            .take(limit)
            .collect()
    }

    /// Do not treat an input from a later trial as a predecessor.
    pub(crate) fn declared_replacements(&self, old: &str) -> Pins {
        if self.format.is_some_and(|f| f < 20) {
            return Pins::new();
        }
        let index = self.index.get_or_init(|| Index::new(self));
        let id = &self.store.specs[old]["id"];
        index
            .declared
            .iter()
            .filter(|(_, prior)| {
                prior
                    .iter()
                    .any(|p| self.store.specs[*p]["id"] == *id && revision(p) >= revision(old))
            })
            .map(|(pin, _)| (*pin).to_owned())
            .collect()
    }

    fn same_design(&self, a: &str, b: &str) -> bool {
        self.store.specs[a]["uses"] == self.store.specs[b]["uses"]
            && binding(self.store, a, self.format) == binding(self.store, b, self.format)
    }

    pub(crate) fn unchanged_role(&self, old: &str, current: &Pins) -> bool {
        current.len() == 1
            && current.first().is_some_and(|pin| {
                pin == old
                    || (self.store.specs[pin]["replaces"] == old && self.same_design(old, pin))
            })
    }

    /// A kit can retain the original number, reissue it unchanged and
    /// include a modified successor. Evaluate each continuation separately.
    pub(crate) fn trial_successors(&self, old: &str) -> Successors {
        let store = self.store;
        let id = &store.specs[old]["id"];
        let mut current = self.replacements(
            old,
            self.selection
                .iter()
                .filter(|p| store.specs[*p]["id"] != *id),
        );
        if revision(old) > 1 && store.records[old]["state"] == "draft" {
            let index = self.index.get_or_init(|| Index::new(self));
            for (&pin, prior) in &index.declared {
                if prior.iter().any(|p| {
                    store.specs[*p]["id"] == *id
                        && revision(p) < revision(old)
                        && !self.same_design(p, pin)
                }) {
                    current.matched.insert(pin.to_owned());
                }
            }
        }
        current
    }

    /// Only an explicit, unchanged reissue can stand in for the reviewed
    /// revision before a failed prototype. A different file is not enough.
    pub(crate) fn earlier_reissues(&self, trial: &str) -> Pins {
        let store = self.store;
        if self.format.is_some_and(|f| f < 26)
            || revision(trial) == 1
            || store.records[trial]["state"] != "draft"
        {
            return Pins::new();
        }
        self.selection
            .iter()
            .filter(|pin| {
                let Some(prior) = store.specs[*pin]["replaces"].as_str() else {
                    return false;
                };
                store.specs[prior]["id"] == store.specs[trial]["id"]
                    && revision(prior) < revision(trial)
                    && store.records[prior]["state"] == "reviewed"
                    && self.same_design(prior, pin)
                    && !self.same_design(prior, trial)
            })
            .cloned()
            .collect()
    }

    /// Follow renumberings through identical bindings, then follow each ID
    /// forward to its selected revision. Never infer a pass from this path.
    pub(crate) fn replacements<'a>(
        &self,
        old: &str,
        candidates: impl Iterator<Item = &'a String>,
    ) -> Successors {
        let store = self.store;
        if self.format.is_some_and(|f| f < 16) {
            let Some(first) = binding(store, old, self.format) else {
                return Successors::default();
            };
            let matched = candidates
                .filter(|p| binding(store, p, self.format).as_ref() == Some(&first))
                .cloned()
                .collect();
            return Successors {
                matched,
                ..Default::default()
            };
        }
        if self.format.is_some_and(|f| f < 19) && binding(store, old, self.format).is_none() {
            return Successors::default();
        }
        let id = |pin: &str| text(&store.specs[pin], "id");
        let kind = &store.specs[old]["kind"];
        let selected: BTreeMap<_, _> = candidates
            .filter(|p| &store.specs[*p]["kind"] == kind)
            .map(|p| (id(p), p))
            .collect();
        if selected.is_empty() {
            return Successors::default();
        }
        let legacy = self.format == Some(16);
        let index = self.index.get_or_init(|| Index::new(self));
        let endpoint = |p: &str| {
            p == old
                || selected.get(id(p)).is_some_and(|s| *s == p)
                || store.records[p]["state"] == "reviewed"
        };
        // Let an edit in a draft connect identical copies on either side of
        // a renumber. Borrowing another file in an abandoned experiment does
        // not turn it into the source of the accepted part.
        let source = |p: &str| (id(p), reader(&store.specs[p], self.format));
        let paths = |p: &str| store.records[p]["hashes"].as_object().unwrap();
        let pins: Vec<_> = index.pins[text(&store.specs[old], "kind")]
            .iter()
            .copied()
            .filter(|p| {
                index.separate(id(old), id(p)).is_none()
                    && selected
                        .get(id(p))
                        .is_none_or(|s| revision(p) <= revision(s))
            })
            .collect();
        let mut sources = HashMap::new();
        for &p in pins.iter().filter(|p| endpoint(p)) {
            sources
                .entry(source(p))
                .or_insert_with(Vec::new)
                .push(paths(p));
        }
        let eligible = |p: &str| {
            if endpoint(p) {
                return true;
            }
            if legacy {
                return selected.contains_key(id(p));
            }
            let files = paths(p);
            sources.get(&source(p)).is_some_and(|known| {
                known.iter().any(|anchor| {
                    if self.format == Some(17) {
                        return files.keys().eq(anchor.keys());
                    }
                    !anchor.is_empty() && anchor.keys().all(|path| files.contains_key(path))
                })
            })
        };
        let mut aliases = HashMap::new();
        let mut moves = HashMap::new();
        for pin in pins {
            if id(pin) != id(old)
                && eligible(pin)
                && let Some(key) = binding(store, pin, self.format)
            {
                let read = key.1;
                aliases.entry(key).or_insert_with(Vec::new).push(pin);
                if let Some(before) = index.predecessors.get(id(pin)) {
                    for location in source_keys(store, pin, read) {
                        if self.format == Some(18) && location.1 {
                            continue;
                        }
                        for (&prior, &last) in before {
                            // Reissuing the earlier drawing unchanged does not
                            // import a later experiment on the same path. An
                            // exact copy of the experiment still matches above.
                            if self.format.is_none_or(|f| f >= 23)
                                && prior == id(old)
                                && revision(last) < revision(old)
                                && binding(store, last, self.format)
                                    == binding(store, pin, self.format)
                            {
                                continue;
                            }
                            moves
                                .entry((prior, location.clone()))
                                .or_insert_with(Vec::new)
                                .push(pin);
                        }
                    }
                }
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
            if let Some(next) = index.successors.get(pin) {
                pending.extend(next);
            }
            if eligible(pin)
                && let Some(key) = binding(store, pin, self.format)
            {
                if let Some(matches) = aliases.remove(&key) {
                    pending.extend(matches.into_iter().filter(|p| id(p) != id(pin)));
                }
                if !moves.is_empty() {
                    for location in source_keys(store, pin, key.1) {
                        if let Some(moved) = moves.remove(&(id(pin), location)) {
                            pending.extend(moved);
                        }
                    }
                }
            }
            let next = format!("{}@{}", id(pin), revision(pin) + 1);
            if let Some((next, _)) = store.specs.get_key_value(&next) {
                pending.push(next);
            }
        }
        // The source walk stops at a selected model. A kit can also include
        // a later model that explicitly continues the same failed design.
        let declared = self.declared_replacements(old);
        if self.format.is_none_or(|f| f >= 25) {
            found.extend(declared.iter().cloned());
        }
        // A named successor distinguishes one output of a shared generator.
        // Keep every claim on the old number, including conflicting bill slots.
        let mut siblings = Pins::new();
        if found.len() > 1 && !found.is_disjoint(&declared) {
            found.retain(|p| {
                if index
                    .predecessors
                    .get(id(p))
                    .is_some_and(|ids| ids.contains_key(id(old)))
                {
                    return true;
                }
                if !index.declared.contains_key(p.as_str()) {
                    if self.format == Some(20) {
                        return true;
                    }
                    siblings.insert(p.clone());
                }
                false
            });
        }
        Successors {
            matched: found,
            siblings,
        }
    }
}
