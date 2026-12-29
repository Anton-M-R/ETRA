//! Native positions own nominal values and connections. Roles add function and limits.

use crate::error::{Error, Result, ensure};
use crate::fields::{Shape, array, items, names, object, string, strings, text};
use crate::graph::Graph;
use crate::model::OBJECTIVES;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const LIMITS: Shape = Shape {
    allowed: &["min", "max"],
    required: &[],
};
pub const ROLE: Shape = Shape {
    allowed: &[
        "refs",
        "title",
        "unit",
        "critical",
        "limits",
        "tolerance",
        "basis",
        "conditions",
        "coupled",
    ],
    required: &["refs"],
};
pub const COMPONENT: Shape = Shape {
    allowed: &[
        "ref",
        "pins",
        "fields",
        "footprint",
        "value",
        "dnp",
        "exclude_from_bom",
    ],
    required: &["pins", "value"],
};

/// Summarize the two saved inventories. The reviewer still judges board reuse.
pub(crate) fn component_changes(previous: &Value, replacement: &Value) -> Value {
    let (Some(a), Some(b)) = (
        previous["components"].as_object(),
        replacement["components"].as_object(),
    ) else {
        return Value::Null;
    };
    let added: Vec<_> = b.keys().filter(|r| !a.contains_key(*r)).collect();
    let removed: Vec<_> = a.keys().filter(|r| !b.contains_key(*r)).collect();
    let mut changed = json!({});
    for (reference, before) in a {
        if let Some(after) = b.get(reference)
            && before != after
        {
            let keys: BTreeSet<_> = COMPONENT
                .allowed
                .iter()
                .filter(|&&key| before.get(key) != after.get(key))
                .collect();
            changed[reference] = json!(keys);
        }
    }
    json!({"added":added, "removed":removed, "changed":changed})
}

fn number(raw: &str, power: i16) -> Result<Decimal> {
    let bad = || Error::invalid(format!("Unsupported numeric value {raw:?}"));
    let (base, exponent) = if let Some((base, e)) = raw.split_once(['e', 'E']) {
        (
            base,
            e.parse::<i16>()
                .map_err(|_| bad())?
                .checked_add(power)
                .ok_or_else(bad)?,
        )
    } else {
        (raw, power)
    };
    ensure!(
        !base.contains('_'),
        "invalid",
        "Unsupported numeric value {raw:?}"
    );
    let value = Decimal::from_str_exact(base).map_err(|_| bad())?;
    if exponent == 0 {
        return Ok(value);
    }
    Decimal::from_scientific(&format!("{base}e{exponent}")).map_err(|_| bad())
}

/// Read a scale as a suffix (100nF) or a decimal marker (4k7).
/// Only remove a unit when it agrees with the position.
fn native_value(raw: &str, unit: &str) -> Result<Decimal> {
    let ohms = matches!(unit, "ohm" | "Ohm" | "Ω" | "Ω");
    let value = raw.trim();
    let stripped = if ohms {
        ["ohm", "Ohm", "Ω", "Ω"]
            .iter()
            .find_map(|s| value.strip_suffix(s))
    } else {
        value.strip_suffix(unit)
    };
    let value = stripped.unwrap_or(value).trim_end();
    for (offset, marker) in value.char_indices() {
        let power = match marker {
            'p' => -12,
            'n' => -9,
            'µ' | 'μ' | 'u' => -6,
            'm' => -3,
            'R' if ohms => 0,
            'k' | 'K' => 3,
            'M' => 6,
            'G' => 9,
            _ => continue,
        };
        let whole = value[..offset].trim_end();
        let fraction = &value[offset + marker.len_utf8()..];
        if fraction.is_empty() {
            return number(whole, power);
        }
        ensure!(
            whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit()),
            "invalid",
            "Unsupported component value {raw:?}"
        );
        return number(&format!("{whole}.{fraction}"), power);
    }
    number(value, 0)
}

fn decimal(v: &Value) -> Result<Decimal> {
    ensure!(v.is_number(), "invalid", "Expected a number");
    number(&v.to_string(), 0)
}

fn tolerance(raw: &str) -> Result<(Decimal, bool)> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix('±')
        .or_else(|| raw.strip_prefix("+/-"))
        .unwrap_or(raw)
        .trim_start();
    let percent = raw.strip_suffix('%');
    let t = number(percent.unwrap_or(raw).trim_end(), 0)?;
    ensure!(t >= Decimal::ZERO, "invalid", "Negative tolerance");
    Ok((t, percent.is_some()))
}

fn validate_role(role: &Value, refs: &[&str], inline: bool) -> Result<()> {
    for k in ["unit", "title", "conditions", "basis"] {
        if let Some(v) = role.get(k) {
            string(v, k)?;
        }
    }
    if let Some(v) = role.get("critical") {
        ensure!(v.is_boolean(), "invalid", "critical must be boolean");
    }
    if let Some(v) = role.get("coupled") {
        if v == true && inline {
            ensure!(refs.len() > 1, "invalid", "Couple at least two positions");
        } else {
            for peer in strings(v, "coupled", false)? {
                ensure!(
                    !refs.contains(&peer),
                    "invalid",
                    "A position cannot be coupled to itself"
                );
            }
        }
    }
    if let Some(t) = role.get("tolerance") {
        if let Some(s) = t.as_str() {
            ensure!(
                tolerance(s)?.1,
                "invalid",
                "Use a number or a percentage for tolerance"
            );
        } else {
            ensure!(
                decimal(t)? >= Decimal::ZERO,
                "invalid",
                "Negative tolerance"
            );
        }
    }
    if let Some(limits) = role.get("limits") {
        string(&role["unit"], "unit")?;
        LIMITS.check(limits, "limits")?;
        let bounds = object(limits, "limits")?;
        ensure!(
            !bounds.is_empty(),
            "invalid",
            "Omit an unbounded side. Use null for an unknown limit."
        );
        for v in bounds.values().filter(|v| !v.is_null()) {
            decimal(v)?;
        }
        if !limits["min"].is_null() && !limits["max"].is_null() {
            ensure!(
                decimal(&limits["min"])? <= decimal(&limits["max"])?,
                "invalid",
                "Inverted limits"
            );
        }
    }
    Ok(())
}

pub fn validate(spec: &Value) -> Result<()> {
    if spec["kind"] == "position" {
        let reference = spec.get("ref").map(|v| string(v, "ref")).transpose()?;
        validate_role(spec, reference.as_slice(), false)?;
    }
    if let Some(roles) = spec.get("roles") {
        for role in array(roles, "roles")? {
            ROLE.check(role, "role")?;
            validate_role(role, &strings(&role["refs"], "refs", true)?, true)?;
        }
    }
    let Some(components) = spec.get("components") else {
        return Ok(());
    };
    let components = object(components, "components")?;
    ensure!(!components.is_empty(), "invalid", "Empty component map");
    for (reference, c) in components {
        COMPONENT.check(c, "component")?;
        ensure!(
            !reference.trim().is_empty() && c.get("ref").is_none_or(|v| v == reference),
            "invalid",
            "Invalid reference: {reference:?}"
        );
        ensure!(
            c["value"].is_string() && c.get("footprint").is_none_or(Value::is_string),
            "invalid",
            "Invalid value or footprint on {reference}"
        );
        for flag in ["dnp", "exclude_from_bom"] {
            ensure!(
                c.get(flag).is_none_or(Value::is_boolean),
                "invalid",
                "Invalid {flag} on {reference}"
            );
        }
        for key in ["pins", "fields"] {
            if let Some(v) = c.get(key) {
                for (k, name) in object(v, key)? {
                    ensure!(
                        !k.trim().is_empty()
                            && name
                                .as_str()
                                .is_some_and(|s| key == "fields" || !s.trim().is_empty()),
                        "invalid",
                        "Invalid {key} on {reference}"
                    );
                }
            }
        }
    }
    Ok(())
}

pub struct Role<'a> {
    pub pin: Option<&'a str>,
    spec: &'a Value,
    incoming: Vec<&'a str>,
}

pub fn role_map<'a>(
    circuit: &'a Value,
    specs: &'a BTreeMap<String, Value>,
) -> Result<BTreeMap<&'a str, Role<'a>>> {
    ensure!(
        circuit["kind"] == "schematic",
        "invalid",
        "Expected a schematic"
    );
    let mut roles = BTreeMap::new();
    let mut incoming = BTreeMap::<_, Vec<_>>::new();
    let mut insert = |reference: &'a str, pin: Option<&'a str>, spec: &'a Value| -> Result<()> {
        let role = Role {
            pin,
            spec,
            incoming: Vec::new(),
        };
        ensure!(
            roles.insert(reference, role).is_none(),
            "invalid",
            "Two roles for {reference}"
        );
        let tolerance = text(&circuit["components"][reference]["fields"], "Tolerance");
        ensure!(
            tolerance.is_empty() || spec.get("tolerance").is_none(),
            "invalid",
            "Two tolerance sources for {reference}"
        );
        for peer in names(spec, "coupled") {
            incoming.entry(peer).or_default().push(reference);
        }
        Ok(())
    };
    for pin in names(circuit, "uses") {
        let s = &specs[pin];
        if s["kind"] == "position"
            && let Some(reference) = s["ref"].as_str()
        {
            insert(reference, Some(pin), s)?;
        }
    }
    for role in items(circuit, "roles") {
        for r in names(role, "refs") {
            insert(r, None, role)?;
        }
    }
    if let Some(native) = circuit["components"].as_object() {
        for (reference, c) in native {
            if !text(&c["fields"], "Role").trim().is_empty() {
                roles.entry(reference.as_str()).or_insert(Role {
                    pin: None,
                    spec: &Value::Null,
                    incoming: Vec::new(),
                });
            }
        }
    }
    // Coupling is local to one schematic revision. A role from the native
    // source can be the other end of a link without a separate record.
    for (peer, refs) in incoming {
        if let Some(role) = roles.get_mut(peer) {
            role.incoming = refs;
        }
    }
    Ok(roles)
}

impl Role<'_> {
    pub(crate) fn linked_refs(&self) -> impl Iterator<Item = &str> {
        names(self.spec, "coupled").chain(self.incoming.iter().copied())
    }

    fn join(&self, schematic: &str, reference: &str, native: &Value, reciprocal: bool) -> Value {
        let mut data = json!({"title":native["fields"]["Role"],"ref":reference,"pin":self.pin.unwrap_or(schematic),"schematic":schematic});
        for fields in [self.spec, native].into_iter().filter_map(Value::as_object) {
            data.as_object_mut().unwrap().extend(fields.clone());
        }
        if self.spec["coupled"] == true {
            data["coupled"] = json!(
                names(self.spec, "refs")
                    .filter(|r| *r != reference)
                    .collect::<Vec<_>>()
            );
        }
        if reciprocal && !self.incoming.is_empty() {
            let peers = names(&data, "coupled")
                .chain(self.incoming.iter().copied())
                .collect::<BTreeSet<_>>();
            data["coupled"] = json!(peers);
        }
        let tolerance = text(&native["fields"], "Tolerance");
        if !tolerance.is_empty() {
            data["tolerance"] = json!(tolerance);
        }
        data
    }
}

pub fn position(graph: &Graph, key: &str) -> Result<Value> {
    let (owner, reference) = key
        .split_once(':')
        .filter(|(_, r)| !r.is_empty())
        .ok_or_else(|| Error::invalid("Expected schematic[@revision]:reference"))?;
    let pin = graph.resolve_owner(owner, Some(reference))?;
    let spec = graph.spec(&pin);
    let roles = graph
        .roles
        .get(pin.as_str())
        .ok_or_else(|| Error::invalid(format!("Not a schematic: {pin}")))?;
    let role = roles
        .get(reference)
        .ok_or_else(|| Error::new("unknown", format!("No role for {reference} in {pin}")))?;
    Ok(role.join(
        &pin,
        reference,
        &spec["components"][reference],
        graph.historical_format.is_none_or(|format| format >= 10),
    ))
}

pub fn screen(
    role: &Value,
    nominal: &str,
    unit: &str,
    spread: &str,
    native: bool,
) -> Result<Value> {
    let limits = &role["limits"];
    ensure!(
        limits.is_object(),
        "open-limit",
        "No substitution limits are defined for this position"
    );
    ensure!(
        !object(limits, "limits")?.values().any(Value::is_null),
        "open-limit",
        "A substitution limit is unresolved"
    );
    ensure!(
        role["unit"] == unit,
        "unit",
        "Expected unit {}",
        text(role, "unit")
    );
    let value = if native {
        native_value(nominal, unit)?
    } else {
        number(nominal, 0)?
    };
    let (amount, percent) = tolerance(spread)?;
    let overflow = || Error::invalid("Tolerance interval exceeds decimal precision");
    let delta = if percent {
        let product = value.abs().checked_mul(amount).ok_or_else(overflow)?;
        let d = product
            .checked_div(Decimal::ONE_HUNDRED)
            .ok_or_else(overflow)?;
        ensure!(
            value.is_zero() || amount.is_zero() || !d.is_zero(),
            "invalid",
            "Tolerance is too small"
        );
        d
    } else {
        amount
    };
    let low = value.checked_sub(delta).ok_or_else(overflow)?;
    let high = value.checked_add(delta).ok_or_else(overflow)?;
    let inside = limits
        .get("min")
        .map(decimal)
        .transpose()?
        .is_none_or(|v| low >= v)
        && limits
            .get("max")
            .map(decimal)
            .transpose()?
            .is_none_or(|v| high <= v);
    Ok(
        json!({"minimum":low.to_string(),"maximum":high.to_string(),"unit":unit,"limits":limits,
        "within_limits":inside,"coupled":items(role,"coupled")}),
    )
}

fn native_range(role: &Value) -> Result<Value> {
    ensure!(
        !object(&role["limits"], "limits")?
            .values()
            .any(Value::is_null),
        "open-limit",
        "Unresolved limit"
    );
    ensure!(
        role.get("tolerance").is_some() && role.get("conditions").is_some(),
        "incomplete",
        "Define tolerance and operating conditions"
    );
    let tolerance = &role["tolerance"];
    let display = tolerance.to_string();
    screen(
        role,
        text(role, "value"),
        text(role, "unit"),
        tolerance.as_str().unwrap_or(&display),
        true,
    )
}

pub fn check(graph: &Graph, active: &BTreeSet<String>, selected: bool) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    let mut owned = BTreeSet::new();
    for pin in active {
        let spec = graph.spec(pin);
        let kind = text(spec, "kind");
        if kind == "pcb"
            && graph.inputs[pin]
                .iter()
                .filter(|p| graph.spec(p)["kind"] == "schematic")
                .count()
                != 1
        {
            result.push(
                json!({"code":"schematic","pin":pin,"message":"A PCB needs one exact schematic"}),
            );
        }
        if kind == "pcb" && OBJECTIVES.iter().any(|k| spec.get(*k).is_none()) {
            result
                .push(json!({"code":"objective","pin":pin,"message":"Set a goal and constraints"}));
        }
        if kind != "schematic" {
            continue;
        }
        if !graph.inputs[pin]
            .iter()
            .any(|p| graph.spec(p)["kind"] == "proposal")
        {
            result.push(json!({"code":"concept","pin":pin,"message":"Pin the circuit proposal"}));
        }
        let roles = &graph.roles[pin.as_str()];
        if spec.get("components").is_none()
            || (selected
                && graph.store.records[pin]["snapshot"]
                    .get("components")
                    .is_none())
        {
            result.push(json!({"code":"inventory","pin":pin,"message":"Bind components to an exported netlist or generator"}));
        }
        if let Some(components) = spec["components"].as_object() {
            for name in components
                .keys()
                .filter(|r| !roles.contains_key(r.as_str()))
            {
                result.push(json!({"code":"untraced-position","pin":pin,"ref":name,"message":format!("No role for {name}")}));
            }
        }
        for (&reference, entry) in roles {
            let owner = entry.pin.unwrap_or(pin);
            owned.insert(owner);
            let native = &spec["components"][reference];
            let role = entry.join(pin, reference, native, true);
            let mut issue = |code: &str, message: &str| {
                result.push(json!({"code":code,"pin":owner,"ref":reference,"message":message}))
            };
            if text(&role, "title").trim().is_empty() {
                issue("no-role", "State the position's function");
            }
            if native.is_null() {
                issue("missing-position", "Position is absent from the source");
            }
            if entry.pin.is_some()
                && !graph.inputs[owner]
                    .iter()
                    .any(|p| graph.spec(p)["kind"] == "function")
            {
                issue("no-function", "Pin the function of this position");
            }
            if role["critical"] == true {
                if role.get("basis").is_none() {
                    issue("no-basis", "Pin the calculation for this critical limit");
                }
                if role.get("limits").is_none() {
                    issue("open-limit", "Define the critical range");
                }
            }
            for peer in names(&role, "coupled") {
                if !roles.contains_key(peer) {
                    issue("coupled", &format!("Unknown coupled position: {peer}"));
                }
            }
            if role.get("limits").is_some() {
                match native_range(&role) {
                    Err(e) => issue(&e.code, &e.message),
                    Ok(mut interval) if interval["within_limits"] == false => {
                        interval["code"] = json!("range");
                        interval["pin"] = json!(owner);
                        interval["ref"] = json!(reference);
                        interval["message"] = json!("Tolerance interval exceeds the allowed range");
                        result.push(interval);
                    }
                    _ => (),
                }
            }
        }
    }
    for pin in active {
        if graph.spec(pin)["kind"] == "position" && !owned.contains(pin.as_str()) {
            result.push(
                json!({"code":"unplaced","pin":pin,"message":"No schematic owns this position"}),
            );
        }
    }
    Ok(result)
}
