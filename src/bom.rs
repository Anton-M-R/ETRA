//! Explode a selected design and keep every installed path before grouping for purchase.

use crate::electronics::position;
use crate::error::{Error, Result, ensure};
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins, walk};
use crate::materials::{active, cost, omitted, positions, quantity, split_position};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// One installed path. `view` is its public form.
struct Line {
    path: String,
    item: String,
    quantity: [u64; 2],
    view: Value,
}

impl Line {
    fn amount(&self) -> (&str, [u64; 2]) {
        (&self.item, self.quantity)
    }
}

fn compact<T: PartialEq + Into<Value>>([low, high]: [T; 2]) -> Value {
    if low == high {
        low.into()
    } else {
        json!([low.into(), high.into()])
    }
}

fn overflow() -> Error {
    Error::invalid("A quantity or cost is too large to total")
}

/// A BOM without declared variants fits any selection.
pub(crate) fn offers(spec: &Value, variant: Option<&str>) -> bool {
    items(spec, "variants").is_empty() || names(spec, "variants").any(|name| Some(name) == variant)
}

fn describe_design(graph: &Graph, row: &Value, view: &mut Value) {
    if let Some(design) = row["design"].as_str() {
        view["design"] = json!(design);
        if view["role"].is_null() {
            view["role"] = graph.spec(design)["title"].clone();
        }
    }
}

struct Expansion {
    lines: Vec<Line>,
    omissions: Vec<Value>,
    designs: Pins,
}

pub(crate) type Branches = BTreeMap<String, Value>;

fn flatten(
    graph: &Graph,
    root: &str,
    variant: Option<&str>,
    mut branches: Option<&mut Branches>,
) -> Result<Expansion> {
    let mut pending = vec![(root.to_owned(), String::new(), [1u64, 1])];
    let (mut lines, mut omissions) = (Vec::new(), Vec::new());
    let mut designs = Pins::new();
    while let Some((source, prefix, multiple)) = pending.pop() {
        let spec = graph.spec(&source);
        designs.extend(names(spec, "uses").map(String::from));
        let declared = &spec["variants"];
        ensure!(
            offers(spec, variant),
            "invalid",
            "Choose a variant for {source}: {declared}"
        );
        for omission in omitted(spec, variant) {
            let mut entry = omission.clone();
            entry["source"] = json!(source);
            entry["path"] = json!(prefix);
            omissions.push(entry);
        }
        for row in active(spec, variant) {
            let slot = format!("{prefix}{}", text(row, "slot"));
            let each = quantity(row)?;
            let scaled = |i: usize| multiple[i].checked_mul(each[i]).ok_or_else(overflow);
            let quantity = [scaled(0)?, scaled(1)?];
            let item = text(row, "item");
            let part = graph.spec(item);
            if part["kind"] == "bom" {
                if let Some(tree) = branches.as_mut() {
                    tree.insert(
                        slot.clone(),
                        json!({"pin":item,"each":compact(each),"quantity":compact(quantity)}),
                    );
                }
                pending.push((item.to_owned(), slot + "/", quantity));
                continue;
            }
            let mut placed: Vec<_> = positions(row).map(Some).collect();
            if placed.is_empty() {
                placed.push(None);
            }
            for key in placed {
                let mut path = slot.clone();
                let mut view = json!({
                    "source": source,
                    "item": item,
                    "sku": part["sku"],
                    "quantity": compact(quantity),
                    "alternatives": items(row, "alternatives"),
                    "role": row["role"],
                    "origin": part["origin"],
                });
                describe_design(graph, row, &mut view);
                if let Some(key) = key {
                    // Each reference of a group is its own path and keeps its own role.
                    if row.get("positions").is_some() {
                        path = format!("{slot}/{}", split_position(key).1);
                    }
                    let role = position(graph, key)?;
                    view["position"] = json!(key);
                    view["role"] = role["title"].clone();
                    view["details"] = role;
                }
                view["path"] = json!(path);
                lines.push(Line {
                    path,
                    item: item.to_owned(),
                    quantity,
                    view,
                });
            }
        }
    }
    ensure!(
        !lines.is_empty(),
        "empty-bom",
        "No material lines apply to this variant"
    );
    lines.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Expansion {
        lines,
        omissions,
        designs,
    })
}

fn skipped(part: &Value) -> bool {
    part["dnp"] == true || part["exclude_from_bom"] == true
}

fn describe_omission(entry: &mut Value, role: &Value) {
    entry["role"] = role["title"].clone();
    entry["critical"] = json!(role["critical"] == true);
    entry["coupled"] = json!(items(role, "coupled"));
}

/// Show each choice once at the bill that makes it, including incomplete designs.
pub(crate) fn review_omissions(graph: &Graph, design: &Pins, variant: Option<&str>) -> Vec<Value> {
    let mut entries = Vec::new();
    for pin in design.iter().filter(|p| graph.spec(p)["kind"] == "bom") {
        for row in omitted(graph.spec(pin), variant) {
            let mut entry = row.clone();
            entry["source"] = json!(pin);
            if let Some(key) = row["position"].as_str() {
                let role = position(graph, key).unwrap_or_default();
                describe_omission(&mut entry, &role);
                if let Some(basis) = role.get("basis") {
                    entry["basis"] = basis.clone();
                }
            } else {
                describe_design(graph, row, &mut entry);
            }
            entries.push(entry);
        }
    }
    entries
}

/// Keep source flags separate from purchasing decisions and installed counts.
pub(crate) fn native_omissions(graph: &Graph, design: &Pins) -> Vec<Value> {
    let mut entries = Vec::new();
    for pin in design {
        let Some(components) = graph.spec(pin)["components"].as_object() else {
            continue;
        };
        for (reference, part) in components.iter().filter(|(_, c)| skipped(c)) {
            let key = format!("{pin}:{reference}");
            let role = position(graph, &key).unwrap_or_default();
            let mut entry = json!({
                "position":key, "dnp":part["dnp"] == true,
                "exclude_from_bom":part["exclude_from_bom"] == true
            });
            describe_omission(&mut entry, &role);
            entries.push(entry);
        }
    }
    entries
}

fn money(costs: BTreeMap<&str, [Decimal; 2]>) -> Value {
    let text = |pair: [Decimal; 2]| compact(pair.map(|amount| amount.to_string()));
    costs
        .into_iter()
        .map(|(currency, pair)| (currency.to_owned(), text(pair)))
        .collect()
}

/// Total each offer before rounding to packs. Each stock unit serves only one item.
fn rollup<'a>(
    graph: &Graph,
    lines: impl IntoIterator<Item = (&'a str, [u64; 2])>,
    stock: Option<&str>,
    reprice: bool,
) -> Result<Value> {
    let mut amounts: BTreeMap<&str, [u64; 2]> = BTreeMap::new();
    let mut originals: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for (item, quantity) in lines {
        let basis = if reprice {
            let basis = graph.price_basis(item);
            originals.entry(basis).or_default().insert(item);
            basis
        } else {
            item
        };
        let amount = amounts.entry(basis).or_default();
        for i in 0..2 {
            amount[i] = amount[i].checked_add(quantity[i]).ok_or_else(overflow)?;
        }
    }
    // Each entry keeps one remainder for the low and one for the high estimate.
    let counted = stock.map_or(&[][..], |pin| items(graph.spec(pin), "items"));
    // Only revisions of the same ID can describe an unchanged physical part.
    let mut shelf = BTreeMap::new();
    for entry in counted {
        let held = text(entry, "item");
        let remaining = [entry["qty"].as_u64().unwrap_or(0); 2];
        shelf
            .entry(text(graph.spec(held), "id"))
            .or_insert_with(Vec::new)
            .push((held, remaining));
    }
    let (mut installed, mut purchase) = (BTreeMap::new(), BTreeMap::new());
    let (mut totals, mut unpriced, mut estimated) = (Vec::new(), Vec::new(), false);
    for (basis, amount) in amounts {
        // Keep the original item for a single revision. A consolidated
        // order names the common offer and lists its contributing pins.
        let contributors = originals.get(basis);
        let item = match contributors {
            Some(pins) if pins.len() == 1 => *pins.first().unwrap(),
            _ => basis,
        };
        let offer = graph.spec(basis);
        let pack = offer["pack"].as_u64().unwrap_or(1);
        let (mut on_hand, mut need, mut order) = ([0u64; 2], amount, [0u64; 2]);
        let mut counted = false;
        for (_, left) in shelf
            .get_mut(text(offer, "id"))
            .into_iter()
            .flatten()
            .filter(|(held, _)| graph.same_part(held, item))
        {
            counted = true;
            for i in 0..2 {
                on_hand[i] = on_hand[i].checked_add(left[i]).ok_or_else(overflow)?;
                let used = need[i].min(left[i]);
                left[i] -= used;
                need[i] -= used;
            }
        }
        for i in 0..2 {
            order[i] = need[i]
                .div_ceil(pack)
                .checked_mul(pack)
                .ok_or_else(overflow)?;
        }
        let mut total = json!({
            "item": item,
            "sku": graph.spec(item)["sku"],
            "installed": compact(amount),
            "on_hand": stock.map(|_| compact([on_hand[1], on_hand[0]])),
            "to_buy": compact(order),
            "pack": pack,
        });
        if stock.is_some() && !counted {
            total["stock_assumed"] = json!(true);
        }
        if let Some(pins) = contributors {
            total["price_basis"] = json!(basis);
            if pins.len() > 1 {
                total["design_items"] = json!(pins);
            }
        }
        if let Some(price) = offer.get("unit_cost") {
            let prices = cost(price)?;
            for (sums, counts) in [(&mut installed, amount), (&mut purchase, order)] {
                let sum: &mut [Decimal; 2] = sums.entry(text(offer, "currency")).or_default();
                for i in 0..2 {
                    // checked_mul and checked_add can drop decimal places before overflowing.
                    let price = prices[i];
                    let value = price
                        .mantissa()
                        .checked_mul(i128::from(counts[i]))
                        .and_then(|n| Decimal::try_from_i128_with_scale(n, price.scale()).ok())
                        .ok_or_else(overflow)?;
                    let scale = sum[i].scale().max(value.scale());
                    sum[i] = sum[i]
                        .checked_add(value)
                        .filter(|v| v.scale() >= scale)
                        .ok_or_else(overflow)?;
                }
            }
            for key in ["unit_cost", "currency"] {
                total[key] = offer[key].clone();
            }
            estimated |= prices[0] != prices[1];
        } else {
            unpriced.push(basis);
        }
        if let Some(origin) = offer.get("origin")
            && (offer.get("unit_cost").is_some() || graph.historical_format.is_none_or(|f| f >= 26))
        {
            total["origin"] = origin.clone();
        }
        estimated |= amount[0] != amount[1];
        totals.push(total);
    }
    Ok(json!({
        "totals": totals,
        "installed_cost": money(installed),
        "purchase_cost": money(purchase),
        "estimated": estimated || !unpriced.is_empty(),
        "unpriced": unpriced,
    }))
}

/// Price already expanded paths. Apply stock only for a complete order.
pub(crate) fn price_lines(
    graph: &Graph,
    lines: &[Value],
    stock: Option<&str>,
    reprice: bool,
) -> Result<Value> {
    let rows: Vec<_> = lines
        .iter()
        .map(|line| {
            Ok((
                text(line, "item"),
                crate::materials::counts(&line["quantity"])?,
            ))
        })
        .collect::<Result<_>>()?;
    rollup(graph, rows, stock, reprice)
}

pub(crate) fn offer(g: &Graph, pin: &str) -> Value {
    let mut entry = g.node(pin);
    for k in ["currency", "unit_cost", "pack"] {
        if let Some(v) = g.spec(pin).get(k) {
            entry[k] = v.clone()
        }
    }
    entry
}

/// One stock observation can include items unrelated to the requested work.
pub(crate) fn stock_matches<'a>(
    g: &'a Graph,
    parts: &'a Pins,
) -> impl Fn(&Value) -> Vec<&'a str> + 'a {
    let mut ids = BTreeMap::new();
    for pin in parts {
        ids.entry(text(g.spec(pin), "id"))
            .or_insert_with(Vec::new)
            .push(pin.as_str());
    }
    move |row| {
        let item = text(row, "item");
        ids.get(text(g.spec(item), "id"))
            .into_iter()
            .flatten()
            .copied()
            .filter(|p| g.same_part(p, item))
            .collect()
    }
}

/// Compare one unit with its plan. Another offer for the planned part is not a deviation.
fn observed(graph: &Graph, lines: &[Line], pin: &str) -> Result<Value> {
    let build = graph.spec(pin);
    let config = graph.config.as_deref();
    let exact = config.is_some() && build["configuration"].as_str() == config;
    ensure!(
        exact,
        "invalid",
        "The build must refer to this configuration revision"
    );
    let planned: BTreeMap<_, _> = lines
        .iter()
        .map(|line| (line.path.as_str(), line))
        .collect();
    let rows = items(build, "items").iter();
    let recorded: BTreeMap<_, _> = rows.map(|row| (text(row, "path"), row)).collect();
    let mut deviations = Vec::new();
    for (path, row) in &recorded {
        let Some(line) = planned.get(path) else {
            continue;
        };
        let (item, count) = (text(row, "item"), row["qty"].as_u64().unwrap_or(0));
        let fits = (line.quantity[0]..=line.quantity[1]).contains(&count);
        if !fits || !graph.same_part(&line.item, item) {
            deviations.push(json!({
                "path": path,
                "planned_item": line.item,
                "planned_qty": compact(line.quantity),
                "actual_item": item,
                "actual_qty": count,
            }));
        }
    }
    let unrecorded: Vec<_> = planned
        .keys()
        .filter(|path| !recorded.contains_key(*path))
        .collect();
    let extra: Vec<_> = recorded
        .keys()
        .filter(|path| !planned.contains_key(*path))
        .collect();
    Ok(json!({
        "pin": pin,
        "state": graph.store.records[pin]["state"],
        "origin": build["origin"],
        "serial": build["serial"],
        "items": build["items"],
        "unrecorded": unrecorded,
        "extra": extra,
        "deviations": deviations,
    }))
}

pub(crate) fn bill(
    graph: &Graph,
    root: &str,
    variant: Option<&str>,
    stock: Option<&str>,
    built: Option<&str>,
    reprice: bool,
    mut branches: Option<&mut Branches>,
) -> Result<Value> {
    let Expansion {
        lines,
        omissions,
        designs,
    } = flatten(graph, root, variant, branches.as_deref_mut())?;
    let mut result = rollup(graph, lines.iter().map(Line::amount), stock, reprice)?;
    // Branches are a display aid only. Stock and order packs apply once at the root.
    if let Some(tree) = branches {
        let mut contents = BTreeMap::<&str, Vec<&Line>>::new();
        for line in &lines {
            for (end, _) in line.path.match_indices('/') {
                contents.entry(&line.path[..end]).or_default().push(line);
            }
        }
        for (path, branch) in tree {
            let mut subtotal = rollup(
                graph,
                contents
                    .remove(path.as_str())
                    .unwrap_or_default()
                    .into_iter()
                    .map(Line::amount),
                None,
                reprice,
            )?;
            for key in ["installed_cost", "unpriced"] {
                branch[key] = subtotal[key].take();
            }
        }
    }
    if let Some(pin) = built {
        result["built"] = observed(graph, &lines, pin)?;
    }
    result["bom"] = json!(root);
    result["configuration"] = json!(graph.config);
    result["variant"] = json!(variant);
    result["stock"] = json!(stock);
    if let Some(pin) = stock {
        result["stock_state"] = graph.store.records[pin]["state"].clone();
        result["stock_origin"] = graph.spec(pin)["origin"].clone();
    }
    result["omissions"] = json!(omissions);
    let inputs = match &graph.config {
        Some(config) => walk(&graph.inputs, names(graph.spec(config), "roots")),
        None => walk(&graph.inputs, designs.iter().map(String::as_str)),
    };
    result["native_omissions"] = json!(native_omissions(graph, &inputs));
    result["lines"] = lines.into_iter().map(|line| line.view).collect();
    Ok(result)
}

fn issue(code: &str, pin: &str, message: &str) -> Value {
    json!({"code": code, "pin": pin, "message": message})
}

fn account_positions<'a>(
    pin: &str,
    spec: &'a Value,
    variant: Option<&str>,
    seen: &mut BTreeSet<&'a str>,
    out: &mut Vec<Value>,
) {
    for key in active(spec, variant)
        .chain(omitted(spec, variant))
        .flat_map(positions)
    {
        if !seen.insert(key) {
            let mut finding = issue("duplicate-position", pin, &format!("Count {key} only once"));
            if let Some(name) = variant {
                finding["variant"] = json!(name);
            }
            out.push(finding);
        }
    }
}

/// Before selection, compare placements only within the same bill and variant.
pub(crate) fn check_placements(pin: &str, spec: &Value, out: &mut Vec<Value>) {
    if items(spec, "variants").is_empty() {
        account_positions(pin, spec, None, &mut BTreeSet::new(), out);
    } else {
        for variant in names(spec, "variants") {
            account_positions(pin, spec, Some(variant), &mut BTreeSet::new(), out);
        }
    }
}

/// Account for each reference once in the selected design, before multiplying a subassembly.
pub fn check(graph: &Graph, design: &BTreeSet<String>) -> Vec<Value> {
    let mut found = Vec::new();
    let Some(config) = graph.config.as_deref() else {
        return found;
    };
    let variant = graph.spec(config)["variant"].as_str();
    let kind = |pin: &str| text(graph.spec(pin), "kind");
    let pins = |wanted: &str| -> Vec<&str> {
        design
            .iter()
            .map(String::as_str)
            .filter(|pin| kind(pin) == wanted)
            .collect()
    };
    let (boms, schematics) = (pins("bom"), pins("schematic"));
    // The dependency graph retains all variants before selection. Comparing
    // placements at this point would count mutually exclusive lines together.
    for &pin in &boms {
        let spec = graph.spec(pin);
        if !offers(spec, variant) {
            found.push(
                json!({"code":"variant","pin":pin,"candidates":spec["variants"],
                "message":"Select a supported BOM variant in the configuration"}),
            );
        }
    }
    if !found.is_empty() {
        return found;
    }
    let mut pending: Vec<_> = names(graph.spec(config), "roots")
        .filter(|pin| kind(pin) == "bom")
        .collect();
    let roots = pending.len();
    let mut billed = BTreeSet::new();
    while let Some(pin) = pending.pop() {
        if billed.insert(pin) {
            pending.extend(
                active(graph.spec(pin), variant)
                    .map(|row| text(row, "item"))
                    .filter(|p| kind(p) == "bom"),
            );
        }
    }
    if roots > 1 || (roots == 0 && !schematics.is_empty()) || billed.len() != boms.len() {
        let message = "Select a single root BOM for the configured hardware";
        found.push(issue("bom-root", config, message));
    }
    let mut accounted = BTreeSet::new();
    let mut fabricated = BTreeMap::new();
    for pin in boms {
        let spec = graph.spec(pin);
        let rows: Vec<_> = active(spec, variant).collect();
        if rows.is_empty() {
            found.push(issue("empty-bom", pin, "No lines for this variant"));
        }
        for row in &rows {
            let mut at_slot = |code: &str, message: &str| {
                let mut entry = issue(code, pin, message);
                entry["slot"] = row["slot"].clone();
                found.push(entry);
            };
            if row["qty"].is_array() {
                at_slot("estimate", "Resolve the installed quantity");
            }
            let bound = positions(row).next().is_some()
                || row.get("role").is_some()
                || row.get("design").is_some();
            if !bound && kind(text(row, "item")) == "part" {
                at_slot("no-role", "Give the line a role or bind a position");
            }
        }
        let owned: BTreeSet<_> = names(spec, "uses")
            .flat_map(|input| graph.upstream(input))
            .collect();
        account_positions(pin, spec, variant, &mut accounted, &mut found);
        for row in rows.into_iter().chain(omitted(spec, variant)) {
            if let Some(target) = row["design"].as_str() {
                let installed = row.get("item").is_some();
                if !owned.contains(target) {
                    found.push(issue(
                        "unknown-design",
                        pin,
                        &format!("{target} is outside this BOM's design"),
                    ));
                } else if fabricated
                    .insert(target, installed)
                    .is_some_and(|prior| !installed || !prior)
                {
                    found.push(issue(
                        "conflicting-material",
                        pin,
                        &format!("Check the omission of {target} against other BOM lines"),
                    ));
                }
            }
            for key in positions(row) {
                let (schematic, reference) = split_position(key);
                let native = graph.spec(schematic)["components"].get(reference);
                let fitted = |flag: &str| {
                    row.get("item").is_some() && native.is_some_and(|c| c[flag] == true)
                };
                let (code, message) = if native.is_none() || !owned.contains(schematic) {
                    (
                        "unknown-position",
                        format!("{key} is not in this BOM's design"),
                    )
                } else if fitted("dnp") {
                    ("dnp", format!("Do not install {key}"))
                } else if fitted("exclude_from_bom") {
                    (
                        "excluded-position",
                        format!("{key} is excluded from the BOM in its source"),
                    )
                } else {
                    continue;
                };
                found.push(issue(code, pin, &message));
            }
        }
    }
    if roots == 1 {
        for pin in design {
            if matches!(kind(pin), "pcb" | "mechanical") && !fabricated.contains_key(pin.as_str()) {
                found.push(issue(
                    "missing-material",
                    pin,
                    "Link the design to its BOM line or explain its omission",
                ));
            }
        }
    }
    for pin in schematics {
        for (reference, part) in graph.spec(pin)["components"]
            .as_object()
            .into_iter()
            .flatten()
        {
            let key = format!("{pin}:{reference}");
            if accounted.contains(key.as_str()) {
                continue;
            }
            let mut entry = if !skipped(part) {
                issue(
                    "missing-line",
                    pin,
                    &format!("Install or explicitly exclude {reference}"),
                )
            } else if position(graph, &key).is_ok_and(|r| r["critical"] == true) {
                issue(
                    "critical-omission",
                    pin,
                    &format!("Explain the native exclusion of {key} in the BOM omit list"),
                )
            } else {
                continue;
            };
            entry["ref"] = json!(reference);
            found.push(entry);
        }
    }
    found
}

/// Explain each distinct use at its owning BOM. A parent quantity is applied only by bill().
pub fn placements(graph: &Graph, selected: &BTreeSet<String>, key: &str) -> Value {
    let variant = graph.variant();
    let mut found = Vec::new();
    for pin in selected.iter().filter(|p| graph.spec(p)["kind"] == "bom") {
        for line in active(graph.spec(pin), variant) {
            let item = text(line, "item");
            let mut entry = json!({"source":pin,"slot":line["slot"],"item":item,"role":line["role"],
                "per_assembly":line.get("qty").unwrap_or(&json!(1))});
            describe_design(graph, line, &mut entry);
            if positions(line).next().is_none() {
                if item == key {
                    found.push(entry);
                }
                continue;
            }
            for location in positions(line).filter(|p| item == key || *p == key) {
                entry["position"] = json!(location);
                if let Ok(role) = position(graph, location) {
                    entry["role"] = role["title"].clone();
                    entry["pins"] = role["pins"].clone();
                } else {
                    entry["role"] = Value::Null;
                    entry["pins"] = Value::Null;
                }
                found.push(entry.clone());
            }
        }
    }
    Value::Array(found)
}
