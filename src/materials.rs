//! Purchased parts, quantities, dated estimates and physical observations.

use crate::error::{Error, Result, ensure};
use crate::fields::{Shape, array, items, string, strings, text};
use crate::model::split_pin;
use rust_decimal::Decimal;
use serde_json::Value;
use std::collections::BTreeSet;

pub const LINE: Shape = Shape {
    allowed: &[
        "item",
        "qty",
        "slot",
        "position",
        "positions",
        "design",
        "variants",
        "role",
        "alternatives",
    ],
    required: &["item", "slot"],
};
pub const OMIT: Shape = Shape {
    allowed: &["position", "design", "reason", "variants"],
    required: &["reason"],
};
pub const STOCK_ITEM: Shape = Shape {
    allowed: &["item", "qty", "lot", "note"],
    required: &["item", "qty"],
};
pub const BUILD_ITEM: Shape = Shape {
    allowed: &["item", "qty", "lot", "note", "path"],
    required: &["item", "qty", "path"],
};
/// A new revision with only these fields changed is the same physical part.
const OFFER: &[&str] = &["unit_cost", "currency", "pack", "origin"];

fn bounds(value: &Value) -> Result<[&Value; 2]> {
    match value.as_array().map(Vec::as_slice) {
        None => Ok([value, value]),
        Some([low, high]) => Ok([low, high]),
        Some(_) => Err(Error::invalid("A range needs two endpoints")),
    }
}

/// The installed count of one line. A missing quantity is one.
pub(crate) fn quantity(line: &Value) -> Result<[u64; 2]> {
    let Some(value) = line.get("qty") else {
        return Ok([1, 1]);
    };
    counts(value)
}

pub(crate) fn counts(value: &Value) -> Result<[u64; 2]> {
    match bounds(value)?.map(|bound| bound.as_u64().filter(|&count| count > 0)) {
        [Some(low), Some(high)] if low <= high => Ok([low, high]),
        [Some(_), Some(_)] => Err(Error::invalid("Inverted range")),
        _ => Err(Error::invalid("Use positive integer quantities")),
    }
}

pub(crate) fn cost(value: &Value) -> Result<[Decimal; 2]> {
    let digits = |part: &str, most| {
        (1..=most).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
    };
    let mut prices = [Decimal::ZERO; 2];
    for (price, bound) in prices.iter_mut().zip(bounds(value)?) {
        let raw = string(bound, "unit_cost")?;
        let (whole, fraction) = raw.split_once('.').unwrap_or((raw, "0"));
        let parsed = raw
            .parse()
            .ok()
            .filter(|_| digits(whole, 14) && digits(fraction, 12));
        let message = "Use a nonnegative decimal string for each unit cost";
        *price = parsed.ok_or_else(|| Error::invalid(message))?;
    }
    ensure!(prices[0] <= prices[1], "invalid", "Inverted range");
    Ok(prices)
}

/// Without a selection, keep the dependencies of every variant.
fn applicable<'a>(
    bom: &'a Value,
    key: &str,
    variant: Option<&str>,
) -> impl Iterator<Item = &'a Value> {
    let chosen = move |line: &Value| match (variant, line["variants"].as_array()) {
        (Some(variant), Some(allowed)) => allowed.iter().any(|name| name == variant),
        _ => true,
    };
    items(bom, key).iter().filter(move |line| chosen(line))
}

pub(crate) fn active<'a>(bom: &'a Value, variant: Option<&str>) -> impl Iterator<Item = &'a Value> {
    applicable(bom, "lines", variant)
}

pub(crate) fn omitted<'a>(
    bom: &'a Value,
    variant: Option<&str>,
) -> impl Iterator<Item = &'a Value> {
    applicable(bom, "omit", variant)
}

/// Every `SCHEMATIC@REV:REF` that a line installs or an omission leaves empty.
pub(crate) fn positions(row: &Value) -> impl Iterator<Item = &str> {
    let keys = row
        .get("position")
        .into_iter()
        .chain(items(row, "positions"));
    keys.filter_map(Value::as_str)
}

pub(crate) fn split_position(key: &str) -> (&str, &str) {
    key.split_once(':').unwrap_or((key, ""))
}

/// Operative material edges. An inactive variant line and an alternative are not inputs.
pub fn links(spec: &Value, variant: Option<&str>) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut link = |relation: &str, pin: &str| found.push((relation.to_owned(), pin.to_owned()));
    for row in active(spec, variant).chain(omitted(spec, variant)) {
        if let Some(item) = row["item"].as_str() {
            link("contains", item);
        }
        if let Some(design) = row["design"].as_str() {
            link("design", design);
        }
        positions(row).for_each(|key| link("places", split_position(key).0));
    }
    for row in items(spec, "items") {
        link("observed", text(row, "item"));
    }
    found
}

/// Two revisions name one physical part when only the commercial offer differs.
pub fn same_part(left: &Value, right: &Value) -> bool {
    fn physical(spec: &Value) -> impl Iterator<Item = (&String, &Value)> {
        let fields = spec.as_object().into_iter().flatten();
        fields.filter(|(key, _)| !OFFER.contains(&key.as_str()))
    }
    left["kind"] == "part" && physical(left).eq(physical(right))
}

/// Unique nonempty strings, or nothing when the key is absent.
fn listed<'a>(row: &'a Value, key: &str, nonempty: bool) -> Result<Vec<&'a str>> {
    row.get(key)
        .map_or(Ok(Vec::new()), |list| strings(list, key, nonempty))
}

fn placement(value: &Value) -> Result<&str> {
    let (schematic, reference) = split_position(string(value, "position")?);
    split_pin(schematic)?;
    ensure!(
        !reference.trim().is_empty(),
        "invalid",
        "reference must be a nonempty string"
    );
    Ok(reference)
}

fn part(spec: &Value) -> Result<()> {
    string(&spec["sku"], "sku")?;
    let pack = spec
        .get("pack")
        .is_none_or(|pack| pack.as_u64().is_some_and(|n| n > 0));
    ensure!(pack, "invalid", "Invalid pack size");
    if let Some(price) = spec.get("unit_cost") {
        cost(price)?;
        let currency = string(&spec["currency"], "currency")?;
        let code = currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase());
        ensure!(code, "invalid", "Use a three-letter currency code");
        string(&spec["origin"], "price origin")?;
    }
    Ok(())
}

fn bom(spec: &Value) -> Result<()> {
    let variants = listed(spec, "variants", false)?;
    let check_variants = |row: &Value, label: &str| -> Result<()> {
        let known = listed(row, "variants", true)?
            .iter()
            .all(|v| variants.contains(v));
        ensure!(known, "invalid", "Undeclared variant at {label}");
        Ok(())
    };
    let mut slots = BTreeSet::new();
    let lines = array(&spec["lines"], "lines")?;
    ensure!(
        !lines.is_empty(),
        "invalid",
        "lines must have at least one entry"
    );
    for row in lines {
        LINE.check(row, "line")?;
        let item = string(&row["item"], "item")?;
        split_pin(item)?;
        let slot = string(&row["slot"], "slot")?;
        let fresh = !slot.contains('/') && slots.insert(slot);
        ensure!(fresh, "invalid", "Invalid or duplicate slot: {slot}");
        quantity(row)?;
        check_variants(row, slot)?;
        if let Some(role) = row.get("role") {
            string(role, "role")?;
        }
        let grouped = !listed(row, "positions", true)?.is_empty();
        let single = row.get("position");
        if let Some(pin) = row.get("design") {
            split_pin(string(pin, "design")?)?;
            ensure!(
                !grouped && single.is_none(),
                "invalid",
                "Use a design or positions at {slot}"
            );
        }
        ensure!(
            !grouped || single.is_none(),
            "invalid",
            "Use position or positions at {slot}"
        );
        // A reference names its installed path, so it is unique on the line.
        let mut references = BTreeSet::new();
        for key in single.into_iter().chain(items(row, "positions")) {
            let unique = references.insert(placement(key)?);
            ensure!(unique, "invalid", "Duplicate reference at {slot}: {key}");
        }
        let one = row.get("qty").is_none_or(|qty| qty.as_u64() == Some(1));
        ensure!(
            one || references.is_empty(),
            "invalid",
            "Use a board quantity for repeated positions"
        );
        for pin in listed(row, "alternatives", false)? {
            split_pin(pin)?;
            ensure!(
                pin != item,
                "invalid",
                "An alternative cannot be the selected item"
            );
        }
    }
    for entry in spec
        .get("omit")
        .map_or(Ok(&[][..]), |list| array(list, "omit"))?
    {
        OMIT.check(entry, "omission")?;
        check_variants(entry, "omission")?;
        if let Some(pin) = entry.get("design") {
            split_pin(string(pin, "design")?)?;
            ensure!(
                entry.get("position").is_none(),
                "invalid",
                "Omit one design or position"
            );
        } else {
            placement(&entry["position"])?;
        }
        string(&entry["reason"], "reason")?;
    }
    Ok(())
}

fn observation(spec: &Value, build: bool) -> Result<()> {
    ensure!(
        spec.get("uses").is_none(),
        "invalid",
        "Physical observations use items"
    );
    let shape = if build { &BUILD_ITEM } else { &STOCK_ITEM };
    if build {
        string(&spec["serial"], "serial")?;
        split_pin(string(&spec["configuration"], "configuration")?)?;
    }
    let mut paths = BTreeSet::new();
    let rows = array(&spec["items"], "items")?;
    ensure!(
        !rows.is_empty(),
        "invalid",
        "items must have at least one entry"
    );
    for entry in rows {
        shape.check(entry, "observation")?;
        split_pin(string(&entry["item"], "item")?)?;
        ensure!(
            entry["qty"].is_u64(),
            "invalid",
            "Use a nonnegative integer for the observed quantity"
        );
        for key in ["lot", "note"] {
            if let Some(value) = entry.get(key) {
                string(value, key)?;
            }
        }
        if build {
            let path = string(&entry["path"], "path")?;
            ensure!(
                paths.insert(path),
                "invalid",
                "Duplicate built path: {path}"
            );
        }
    }
    Ok(())
}

/// Check the nested structure of a material record. Other kinds pass unchanged.
pub fn validate(spec: &Value) -> Result<()> {
    match spec["kind"].as_str() {
        Some("part") => part(spec),
        Some("bom") => bom(spec),
        Some(kind @ ("stock" | "build")) => observation(spec, kind == "build"),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with(mut base: Value, extra: &Value) -> Value {
        let fields = extra.as_object().unwrap().clone();
        base.as_object_mut().unwrap().extend(fields);
        base
    }

    /// Merge each case into a valid record. Expect the `good` cases to pass and the `bad` to fail.
    fn cases(record: impl Fn(&Value) -> Value, good: Value, bad: Value) {
        for (expected, list) in [(true, good), (false, bad)] {
            for case in list.as_array().unwrap() {
                assert_eq!(validate(&record(case)).is_ok(), expected, "{case}");
            }
        }
    }

    fn line(extra: &Value) -> Value {
        let row = with(json!({"slot": "a", "item": "screw@1"}), extra);
        json!({"kind": "bom", "variants": ["plain"], "lines": [row]})
    }

    #[test]
    fn a_line_takes_a_positive_quantity_or_an_ordered_range() {
        let good = json!([{}, {"qty": 3}, {"qty": [1, 2]}, {"qty": [2, 2]}]);
        let bad = json!([{"qty": 0}, {"qty": -1}, {"qty": true}, {"qty": 2.5}, {"qty": "2"},
            {"qty": [3, 2]}, {"qty": [1, 2, 3]}, {"qty": null}]);
        cases(line, good, bad);
    }

    #[test]
    fn grouped_positions_replace_one_position_at_quantity_one() {
        let good = json!([
            {"positions": ["circuit@2:R1", "circuit@2:R2"]},
            {"positions": ["circuit@2:R1", "other@1:R2"], "qty": 1},
            {"position": "circuit@2:R1"},
        ]);
        let bad = json!([
            {"positions": []},
            {"positions": "circuit@2:R1"},
            {"positions": ["circuit@2:R1", "circuit@2:R1"]},
            {"positions": ["circuit@2:R1", "other@1:R1"]},
            {"positions": ["circuit@2:R1"], "position": "circuit@2:R2"},
            {"positions": ["circuit@2:R1", "circuit@2:R2"], "qty": 2},
            {"positions": ["circuit:R1"]},
            {"positions": ["circuit@2"]},
            {"position": "circuit@2:R1", "qty": [1, 1]},
            {"position": "circuit@2:"},
        ]);
        cases(line, good, bad);
    }

    #[test]
    fn nested_line_and_omission_fields_are_closed() {
        let good = json!([{"variants": ["plain"], "role": "Hold", "alternatives": ["bolt@1"]}]);
        let bad = json!([{"note": "x"}, {"slot": "a/b"}, {"item": "screw"}, {"variants": ["blue"]},
            {"variants": []}, {"role": " "}, {"alternatives": ["screw@1"]}, {"alternatives": ["bolt"]}]);
        cases(line, good, bad);
        let row = json!({"slot": "a", "item": "screw@1"});
        let bom = |extra: &Value| with(json!({"kind": "bom", "lines": [row]}), extra);
        let good = json!([
            {"omit": [{"position": "circuit@1:J1", "reason": "Debug only"}]},
            {"omit": [{"design":"plate@1","reason":"Supplied test fixture"}]}
        ]);
        let bad = json!([
            {"lines": []},
            {"lines": [row, row]},
            {"variants": ["plain", "plain"]},
            {"omit": [{"position": "circuit@1:J1"}]},
            {"omit": [{"position": "circuit@1", "reason": "x"}]},
            {"omit": [{"position": "circuit@1:J1", "reason": "x", "qty": 1}]},
            {"omit": [{"reason":"x"}]},
            {"omit": [{"design":"board@1","position":"circuit@1:J1","reason":"x"}]},
        ]);
        cases(bom, good, bad);
    }

    #[test]
    fn a_price_needs_decimal_text_a_currency_and_an_origin() {
        let part = |extra: &Value| with(json!({"kind": "part", "sku": "S-01"}), extra);
        let offer = json!({"unit_cost": "1", "currency": "EUR", "origin": "Quote"});
        let priced = |extra: &Value| with(part(&offer), extra);
        let good = json!([{}, {"unit_cost": "0.11"}, {"unit_cost": ["1.00", "2.50"]},
            {"unit_cost": "12345678901234.123456789012"}]);
        let bad = json!([{"unit_cost": 0.11}, {"unit_cost": "1."}, {"unit_cost": ".5"},
            {"unit_cost": "-1"}, {"unit_cost": "1e3"}, {"unit_cost": ["2", "1"]},
            {"unit_cost": "123456789012345"}, {"unit_cost": "1.1234567890123"},
            {"currency": "eur"}, {"currency": "EURO"}, {"currency": null}, {"origin": ""}]);
        cases(priced, good, bad);
        let bad = json!([{"sku": ""}, {"pack": 0}, {"pack": 1.5}, {"unit_cost": "1"}]);
        cases(part, json!([{}, {"pack": 5}]), bad);
    }

    #[test]
    fn observations_count_exact_items_and_a_build_names_each_path_once() {
        let entry = json!({"item": "screw@1", "qty": 6});
        let stock = |extra: &Value| with(json!({"kind": "stock", "items": [entry]}), extra);
        let good = json!([{}, {"items": [{"item": "screw@1", "qty": 6, "lot": "batch-1"}]},
            {"items": [{"item": "screw@1", "qty": 0}]}]);
        let bad = json!([
            {"uses": []},
            {"items": []},
            {"items": [{"item": "screw@1"}]},
            {"items": [{"item": "screw", "qty": 1}]},
            {"items": [{"item": "screw@1", "qty": -1}]},
            {"items": [{"item": "screw@1", "qty": 0.5}]},
            {"items": [{"item": "screw@1", "qty": 1, "lot": ""}]},
            {"items": [{"item": "screw@1", "qty": 1, "path": "base"}]},
        ]);
        cases(stock, good, bad);
        let placed = json!({"item": "screw@1", "qty": 4, "path": "base", "note": "Hand tight"});
        let unit = json!({"kind": "build", "serial": "001", "configuration": "kit@1"});
        let build = |extra: &Value| with(with(unit.clone(), &json!({"items": [placed]})), extra);
        let bad = json!([{"items": [placed, placed]}, {"items": [entry]}, {"configuration": "kit"},
            {"serial": ""}]);
        cases(build, json!([{}]), bad);
        assert!(validate(&json!({"kind": "need", "lines": 5})).is_ok());
    }

    #[test]
    fn links_follow_active_lines_and_never_an_alternative() {
        let bom = json!({"kind": "bom", "variants": ["plain", "blue"], "lines": [
            {"slot": "a", "item": "screw@1", "alternatives": ["bolt@1"], "position": "main@1:H1"},
            {"slot": "b", "item": "res@1", "positions": ["circuit@2:R1", "circuit@2:R2"]},
            {"slot": "c", "item": "coat@1", "variants": ["blue"]},
        ], "omit": [{"position": "debug@3:J1", "reason": "Debug only"}]});
        let found = |spec: &Value, variant| -> BTreeSet<String> {
            let edges = links(spec, variant).into_iter();
            edges
                .map(|(relation, pin)| format!("{relation} {pin}"))
                .collect()
        };
        let set = |edges: &[&str]| edges.iter().map(|edge| edge.to_string()).collect();
        let fixed = [
            "contains res@1",
            "contains screw@1",
            "places circuit@2",
            "places debug@3",
        ];
        let plain = [&fixed[..], &["places main@1"]].concat();
        let all = [&plain[..], &["contains coat@1"]].concat();
        assert_eq!(found(&bom, Some("plain")), set(&plain));
        assert_eq!(found(&bom, Some("blue")), set(&all));
        assert_eq!(found(&bom, None), set(&all));
        let stock = json!({"kind": "stock", "items": [{"item": "screw@1", "qty": 6}]});
        assert_eq!(found(&stock, Some("plain")), set(&["observed screw@1"]));
    }

    #[test]
    fn a_new_offer_keeps_the_part_but_a_new_sku_does_not() {
        let part = json!({"kind": "part", "id": "screw", "title": "Short fastener", "sku": "S-01",
            "unit_cost": "0.11", "currency": "EUR", "origin": "May quotation", "pack": 5});
        let offer =
            json!({"unit_cost": ["0.14", "0.20"], "currency": "USD", "origin": "July", "pack": 2});
        assert!(same_part(&part, &with(part.clone(), &offer)));
        let bare = json!({"kind": "part", "id": "screw", "title": "Short fastener", "sku": "S-01"});
        assert!(same_part(&part, &bare) && same_part(&bare, &part));
        let changes = json!([{"sku": "S-NEW"}, {"id": "bolt"}, {"title": "Long fastener"},
            {"sources": ["a.pdf"]}, {"kind": "assembly"}]);
        for change in changes.as_array().unwrap() {
            assert!(!same_part(&part, &with(part.clone(), change)), "{change}");
        }
        let assembly = json!({"kind": "assembly", "id": "box", "title": "Box"});
        assert!(!same_part(&assembly, &assembly));
    }
}
