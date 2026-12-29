//! Match installed paths before reporting the full selection's order quantities.
use super::Focus;
use crate::error::{Result, ensure};
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins};
use crate::{bill_for, bom};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn offer(g: &Graph, pin: &str) -> Value {
    let mut entry = g.node(pin);
    for k in ["currency", "unit_cost", "pack"] {
        if let Some(v) = g.spec(pin).get(k) {
            entry[k] = v.clone()
        }
    }
    entry
}

fn newer_offer(g: &Graph, row: &mut Value, field: &str) {
    let pin = text(row, field);
    let newer = g.price_basis(pin);
    if newer != pin {
        row["newer_offer"] = offer(g, newer);
    }
}

fn counts(g: &Graph, parts: &Pins, stock: Option<&str>, installed: bool) -> Vec<Value> {
    if parts.is_empty() {
        return Vec::new();
    }
    let mut ids = BTreeMap::new();
    for pin in parts {
        ids.entry(text(g.spec(pin), "id"))
            .or_insert_with(Vec::new)
            .push(pin);
    }
    let mut keys = super::current_and_reviewed(g, "stock");
    if let Some(key) = stock {
        keys.insert(key.into());
    }
    let mut rows = Vec::new();
    for pin in keys {
        let used = installed && stock == Some(pin.as_str());
        let matches: Vec<_> = items(g.spec(&pin), "items")
            .iter()
            .filter(|row| {
                let item = text(row, "item");
                ids.get(text(g.spec(item), "id"))
                    .is_some_and(|group| group.iter().any(|p| g.same_part(p, item)))
            })
            .collect();
        if used || !matches.is_empty() {
            let mut row = g.node(&pin);
            row["items"] = json!(matches);
            row["applied"] = json!(used);
            rows.push(row);
        }
    }
    rows.sort_by_key(|r| r["pin"].as_str() != stock);
    rows
}

pub(super) fn read(g: &Graph, config: &str, f: &Focus, stock: Option<&str>) -> Result<Value> {
    if let Some(key) = stock {
        ensure!(
            g.spec(&g.store.resolve(key)?)["kind"] == "stock",
            "invalid",
            "Expected a stock observation"
        );
    }
    if !names(g.spec(config), "roots").any(|r| g.spec(r)["kind"] == "bom") {
        return Ok(json!({"status":"no-bill"}));
    }
    let kind = text(g.spec(&f.pin), "kind");
    let mut branches = bom::Branches::new();
    let nested = (kind == "bom" && !names(g.spec(config), "roots").any(|p| p == f.pin))
        .then_some(&mut branches);
    let mut bill = match bill_for(g, config, None, stock, None, false, nested) {
        Ok(v) => v,
        Err(e) => return Ok(json!({"status":"unavailable","error":e.diagnostic()})),
    };
    let paths: Vec<_> = branches
        .iter()
        .filter(|(_, r)| r["pin"] == f.pin)
        .map(|(p, _)| format!("{p}/"))
        .collect();
    let applies = |row: &Value| {
        let location = text(row, "position");
        if f.position.is_some() {
            return location == f.key;
        }
        let (owner, _) = crate::materials::split_position(location);
        let design = text(row, "design");
        let source = text(row, "source");
        match kind {
            "part" => row["item"] == f.pin,
            "position" => row["details"]["pin"] == f.pin,
            "configuration" => f.pin == config,
            "bom" => bill["bom"] == f.pin || paths.iter().any(|p| text(row, "path").starts_with(p)),
            "mechanical" => design == f.pin,
            "schematic" => owner == f.pin,
            "pcb" | "assembly" => {
                f.why.contains(design)
                    || f.why.contains(owner)
                    || (location.is_empty()
                        && design.is_empty()
                        && row["role"].is_string()
                        && names(g.spec(source), "uses").any(|d| f.why.contains(d)))
            }
            "calculation" if !location.is_empty() => row["details"]["basis"] == f.pin,
            _ => f.affected.contains(owner) || f.affected.contains(design),
        }
    };
    let lines: Vec<_> = items(&bill, "lines")
        .iter()
        .filter(|r| applies(r))
        .map(|r| {
            let mut line = r.clone();
            line.as_object_mut().unwrap().remove("details");
            line
        })
        .collect();
    let omissions: Vec<_> = items(&bill, "omissions")
        .iter()
        .chain(items(&bill, "native_omissions"))
        .filter(|r| applies(r))
        .cloned()
        .collect();
    let parts: Pins = lines.iter().map(|r| text(r, "item").to_owned()).collect();
    let mut options: Pins = lines
        .iter()
        .flat_map(|r| names(r, "alternatives"))
        .map(str::to_owned)
        .collect();
    if kind == "part" && !f.alternative_for.is_empty() {
        options.insert(f.pin.clone());
    }
    let other: Vec<_> = options
        .iter()
        .map(|p| {
            let mut row = offer(g, p);
            newer_offer(g, &mut row, "pin");
            row
        })
        .collect();
    let mut totals: Vec<_> = items(&bill, "totals")
        .iter()
        .filter(|r| parts.contains(text(r, "item")))
        .cloned()
        .collect();
    for row in &mut totals {
        newer_offer(g, row, "item");
    }
    let mut subtotal = bom::subtotal(g, &lines)?;
    let status = if !lines.is_empty() {
        "matched"
    } else if !f.alternative_for.is_empty() {
        "alternative"
    } else if omissions.is_empty() {
        "no-match"
    } else {
        "omitted"
    };
    let alternative_counts = counts(g, &options, bill["stock"].as_str(), false);
    let counts = counts(g, &parts, bill["stock"].as_str(), true);
    let stock_state = bill["stock"].as_str().map(|p| &g.store.records[p]["state"]);
    Ok(
        json!({"status":status,"bill":bill["bom"],"variant":bill["variant"],
        "lines":lines,"installed_cost":subtotal["installed_cost"].take(),"estimated":subtotal["estimated"],
        "unpriced":subtotal["unpriced"],"omissions":omissions,"alternatives":other,
        "configuration_totals":totals,"counts":counts,"stock":bill["stock"].take(),"stock_state":stock_state,"alternative_counts":alternative_counts,
        "scope":"Installed subtotal for matched paths. Order quantities include all uses of these items in the configuration. A stock count makes no reservation. Alternatives have no effect on totals."}),
    )
}
