//! Move explicitly named consumers to new inputs. Only draft records can be created.

use crate::error::{Error, Result, ensure};
use crate::fields::text;
use crate::graph::{Graph, Pins};
use crate::model::{links, schema, split_pin};
use crate::store::Store;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Changes = BTreeMap<String, String>;

/// Follow only active link fields in the record vocabulary. Text, alternatives,
/// exclusions and native snapshots must never be rewritten as input pins.
fn update(value: &mut Value, path: &str, changes: &Changes) {
    if let Some((list, field)) = path.split_once("[].") {
        if let Some(rows) = value.get_mut(list).and_then(Value::as_array_mut) {
            for row in rows {
                update(row, field, changes);
            }
        }
        return;
    }
    let Some(link) = value.get_mut(path) else {
        return;
    };
    let replace = |field: &mut Value| {
        let Some(reference) = field.as_str() else {
            return;
        };
        let pin = reference.split_once(':').map_or(reference, |(p, _)| p);
        if let Some(next) = changes.get(pin) {
            *field = json!(format!("{next}{}", &reference[pin.len()..]));
        }
    };
    if let Some(links) = link.as_array_mut() {
        links.iter_mut().for_each(replace);
    } else {
        replace(link);
    }
}

fn replacements(store: &Store, pairs: &[String]) -> Result<Changes> {
    let mut changes = Changes::new();
    for pair in pairs {
        let (old, new) = pair
            .split_once('=')
            .ok_or_else(|| Error::invalid("Use --replace id@old=id@new"))?;
        let (id, rev) = split_pin(old)?;
        let (next, n) = split_pin(new)?;
        ensure!(
            id == next && n > rev && !changes.contains_key(old),
            "invalid",
            "Replace each pin once with a later revision of the same ID: {pair}"
        );
        store.resolve(old)?;
        store.resolve(new)?;
        ensure!(
            store.records[new].get("retirement").is_none(),
            "retired",
            "Retired input {new}"
        );
        changes.insert(old.into(), new.into());
    }
    Ok(changes)
}

fn manual(kind: &str) -> bool {
    matches!(
        kind,
        "decision" | "compatibility" | "evidence" | "build" | "stock"
    )
}

/// Suggest explicit pins without modifying the selection or taking over a
/// later draft. A consumer behind a review step must wait for that decision.
pub fn preview(store: Store, pairs: &[String], config: &str) -> Result<Value> {
    let mut changes = replacements(&store, pairs)?;
    let graph = Graph::new(&store, Some(config))?;
    let selected = graph.config.as_ref().unwrap().clone();
    let mut affected: Pins = changes.keys().cloned().collect();
    for old in &affected {
        ensure!(
            graph.active.contains(old),
            "outside-selection",
            "{old} is outside {selected}"
        );
    }
    let mut separate = BTreeMap::new();
    let mut targets = Vec::new();
    let mut used = Pins::new();
    for pin in graph.order.iter().filter(|p| graph.active.contains(*p)) {
        let inputs = &graph.inputs[pin];
        if changes.contains_key(pin) || inputs.is_disjoint(&affected) {
            continue;
        }
        let spec = graph.spec(pin);
        let kind = text(spec, "kind");
        let record = &store.records[pin];
        let edits: Pins = inputs.intersection(&affected).cloned().collect();
        let reason = if store.heads[text(spec, "id")] != *pin {
            "newer-revision"
        } else if record.get("retirement").is_some() {
            "retired"
        } else if manual(kind) || kind == "configuration" {
            kind
        } else if edits.iter().any(|p| separate.contains_key(p)) {
            "manual-input"
        } else if links(&record["snapshot"], None)
            .iter()
            .any(|(_, p)| edits.contains(p))
        {
            "source-owned"
        } else if !edits.is_subset(
            &links(&record["spec"], None)
                .into_iter()
                .map(|(_, p)| p)
                .collect(),
        ) {
            "indirect"
        } else if !record["hashes"].as_object().unwrap().is_empty()
            && !crate::sources::capture(&store.root, &record["spec"])
                .is_ok_and(|now| now["hashes"] == record["hashes"])
        {
            "changed-source"
        } else {
            affected.insert(pin.clone());
            used.extend(edits);
            targets.push(pin.clone());
            continue;
        };
        separate.insert(pin.clone(), reason.to_owned());
        affected.insert(pin.clone());
    }
    changes.retain(|p, _| used.contains(p));
    let mut args = vec!["repin".to_owned()];
    for (old, new) in &changes {
        args.extend(["--replace".into(), format!("{old}={new}")]);
    }
    args.extend(targets.iter().cloned());
    let mut result = draft(store, changes, &targets, true)?;
    result["configuration"] = json!(selected);
    result["manual"] = json!(separate);
    if !targets.is_empty() {
        result["apply"] = json!(args);
    }
    Ok(result)
}

pub fn repin(store: Store, pairs: &[String], targets: &[String], dry_run: bool) -> Result<Value> {
    let changes = replacements(&store, pairs)?;
    draft(store, changes, targets, dry_run)
}

fn draft(
    mut store: Store,
    mut changes: Changes,
    targets: &[String],
    dry_run: bool,
) -> Result<Value> {
    let mut unused: Pins = changes.keys().cloned().collect();
    let mut requested = Pins::new();
    for base in targets {
        let (id, _) = split_pin(base)?;
        ensure!(
            store.heads.get(id) == Some(base) && requested.insert(base.clone()),
            "conflict",
            "Name each current consumer once: {base}"
        );
        ensure!(
            store.records[base].get("retirement").is_none(),
            "retired",
            "Retired consumer {base}"
        );
        let kind = text(&store.specs[base], "kind");
        ensure!(!manual(kind), "invalid", "Review {kind} {base} separately");
    }
    // Stage and validate the entire chain in memory before publishing any file.
    let mut drafts = Vec::new();
    let Graph {
        order, consumers, ..
    } = Graph::new(&store, None)?;
    for base in order.into_iter().filter(|p| requested.contains(p)) {
        let record = &store.records[&base];
        let mut spec = record["spec"].clone();
        let kind = text(&spec, "kind");
        let inputs: Changes = links(&store.specs[&base], None)
            .into_iter()
            .filter_map(|(_, p)| changes.get(&p).map(|new| (p, new.clone())))
            .collect();
        ensure!(
            !inputs.is_empty(),
            "invalid",
            "No selected input changes for {base}"
        );
        for key in schema(Some(kind))?["relations"].as_object().unwrap().keys() {
            update(&mut spec, key, &inputs);
        }
        for (_, old) in links(&record["snapshot"], None) {
            ensure!(
                !inputs.contains_key(&old),
                "invalid",
                "Update the controlling source of {base} for {old}"
            );
        }
        spec["base"] = json!(base);
        let draft = store.save(spec, None, None, None, true)?;
        ensure!(
            draft["hashes"] == record["hashes"],
            "changed",
            "Review changed sources of {base} with edit and save"
        );
        for old in inputs.keys() {
            unused.remove(old);
        }
        let pin = text(&draft, "pin").to_owned();
        let mut row = json!({"base":base,"pin":pin,"inputs":inputs});
        for key in ["reason", "replaces"] {
            if let Some(value) = record["spec"].get(key) {
                row["copied"][key] = value.clone();
            }
        }
        drafts.push(row);
        changes.insert(base, pin.clone());
        store.stage(draft)?;
    }
    ensure!(
        unused.is_empty(),
        "invalid",
        "No consumer selected for {unused:?}"
    );
    // Include the other direct consumers of each input and each new draft's
    // predecessor. A historical count or build is never a candidate for repin.
    let other: Pins = store
        .working_heads()
        .filter(|p| {
            !requested.contains(*p) && !matches!(text(&store.specs[*p], "kind"), "stock" | "build")
        })
        .cloned()
        .collect();
    let mut unchanged = json!({});
    for pin in changes.keys() {
        let remaining: Vec<_> = consumers[pin].intersection(&other).collect();
        if !remaining.is_empty() {
            unchanged[pin] = json!(remaining);
        }
    }
    if !dry_run {
        store.publish_drafts(&drafts)?;
    }
    Ok(json!({"drafts":drafts,"unchanged_consumers":unchanged}))
}
