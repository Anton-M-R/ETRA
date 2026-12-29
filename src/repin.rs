//! Move explicitly named consumers to new inputs. Only draft records can be created.

use crate::error::{Error, Result, ensure};
use crate::fields::text;
use crate::graph::{Graph, Pins};
use crate::model::{links, schema, split_pin};
use crate::sources;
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

pub fn repin(
    mut store: Store,
    pairs: &[String],
    targets: &[String],
    dry_run: bool,
) -> Result<Value> {
    let mut changes = Changes::new();
    let mut unused = Pins::new();
    for pair in pairs {
        let (old, new) = pair
            .split_once('=')
            .ok_or_else(|| Error::invalid("Use --replace id@old=id@new"))?;
        let (id, rev) = split_pin(old)?;
        let (next, n) = split_pin(new)?;
        ensure!(
            id == next && n > rev && unused.insert(old.into()),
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
        ensure!(
            !matches!(
                kind,
                "decision" | "compatibility" | "evidence" | "build" | "stock"
            ),
            "invalid",
            "Review {kind} {base} separately"
        );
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
        spec["base"] = json!(base);
        let draft = store.save(spec, None, None, None, true)?;
        ensure!(
            draft["hashes"] == record["hashes"],
            "changed",
            "Review changed sources of {base} with edit and save"
        );
        for (_, old) in links(&record["snapshot"], None) {
            ensure!(
                !inputs.contains_key(&old),
                "invalid",
                "Update the controlling source of {base} for {old}"
            );
        }
        for old in inputs.keys() {
            unused.remove(old);
        }
        let pin = text(&draft, "pin").to_owned();
        drafts.push(json!({"base":base,"pin":pin,"inputs":inputs}));
        changes.insert(base, pin.clone());
        store.specs.insert(pin.clone(), sources::effective(&draft)?);
        store.records.insert(pin, draft);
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
        for (i, draft) in drafts.iter().enumerate() {
            let pin = text(draft, "pin");
            store.publish_record(&store.records[pin]).map_err(|e| {
                Error::new(
                    &e.code,
                    format!(
                        "Published {i} drafts before {pin} failed. Inspect history. {}",
                        e.message
                    ),
                )
            })?;
        }
    }
    Ok(json!({"drafts":drafts,"unchanged_consumers":unchanged}))
}
