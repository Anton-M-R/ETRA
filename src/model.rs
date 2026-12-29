//! Record vocabulary. Only operative links take part in the selected design.

use crate::error::{Error, Result, ensure};
use crate::fields::{fields, items, names, object, string, strings, text};
use crate::{electronics, materials, sources};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const OBLIGATIONS: &[&str] = &["need", "function", "quality", "constraint"];
pub const DESIGNS: &[&str] = &["schematic", "pcb", "mechanical", "assembly", "software"];
pub const MODES: &[&str] = &[
    "native",
    "inspection",
    "measurement",
    "calculation",
    "simulation",
];

pub fn questions() -> Value {
    json!({"without":"What fails if we remove this requirement or element?",
           "existing":"Does existing work already meet the need?",
           "simpler":"Could a simpler design remove this requirement or component?"})
}

const COMMON: &[&str] = &[
    "id",
    "kind",
    "title",
    "uses",
    "sources",
    "outputs",
    "reason",
    "origin",
    "conditions",
    "criterion",
    "open",
    "read",
];
const KINDS: &[(&str, &[&str], &[&str])] = &[
    ("need", &["verification", "assessment"], &[]),
    ("function", &["verification", "assessment"], &[]),
    ("quality", &["verification", "assessment"], &[]),
    ("constraint", &["verification", "assessment"], &[]),
    ("preference", &[], &[]),
    ("assumption", &[], &[]),
    (
        "interface",
        &["verification", "datum", "parameters", "envelope"],
        &[],
    ),
    ("calculation", &[], &[]),
    ("proposal", &["goal", "reopen"], &[]),
    ("schematic", &["components", "roles"], &[]),
    (
        "position",
        &[
            "ref",
            "unit",
            "critical",
            "limits",
            "basis",
            "coupled",
            "tolerance",
        ],
        &[],
    ),
    ("pcb", &["goal", "constraints"], &[]),
    ("mechanical", &["goal", "constraints"], &[]),
    ("assembly", &[], &[]),
    ("software", &[], &[]),
    (
        "decision",
        &["reopen", "assessment"],
        &["choice", "options", "reason"],
    ),
    ("test", &[], &["mode", "method", "conditions", "uses"]),
    (
        "evidence",
        &["uncertainty"],
        &["test", "subjects", "outcome", "observed", "conditions"],
    ),
    (
        "configuration",
        &["decisions", "evidence", "compatibility", "exclude"],
        &["roots", "variant"],
    ),
    (
        "compatibility",
        &[],
        &["board", "previous", "replacement", "reason", "conditions"],
    ),
    ("part", &["unit_cost", "currency", "pack"], &["sku"]),
    ("bom", &["variants", "omit"], &["uses", "lines"]),
    ("stock", &[], &["items", "origin"]),
    (
        "build",
        &[],
        &["items", "origin", "configuration", "serial"],
    ),
];
const NAMED: &[&str] = &[
    "decision",
    "configuration",
    "evidence",
    "compatibility",
    "stock",
    "build",
];
const RELATIONS: &[(&str, &[&str])] = &[
    ("configuration", &["configuration"]),
    (
        "roots",
        &[
            "assembly",
            "bom",
            "mechanical",
            "pcb",
            "schematic",
            "software",
        ],
    ),
    ("decisions", &["decision"]),
    ("evidence", &["evidence"]),
    ("basis", &["calculation"]),
    ("board", &["pcb"]),
    ("replacement", &["schematic"]),
    ("compatibility", &["compatibility"]),
    ("choice", &["proposal"]),
    ("test", &["test"]),
    (
        "subjects",
        &[
            "assembly",
            "calculation",
            "interface",
            "mechanical",
            "pcb",
            "schematic",
            "software",
        ],
    ),
];

pub fn identifier(id: &str) -> Result<&str> {
    ensure!(
        id.len() <= 63
            && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_')),
        "invalid",
        "Invalid ID {id:?}. Use a lowercase letter followed by up to 62 lowercase letters, digits, hyphens or underscores"
    );
    Ok(id)
}

pub fn split_pin(pin: &str) -> Result<(&str, u32)> {
    let (id, number) = pin
        .split_once('@')
        .ok_or_else(|| Error::invalid(format!("Expected id@revision: {pin}")))?;
    identifier(id)?;
    ensure!(
        (1..=9).contains(&number.len())
            && !number.starts_with('0')
            && number.bytes().all(|b| b.is_ascii_digit()),
        "invalid",
        "Invalid revision: {pin}"
    );
    Ok((id, number.parse().unwrap()))
}

fn keys(kind: &str) -> Result<(Vec<&'static str>, Vec<&'static str>)> {
    let (_, extra, required) = KINDS
        .iter()
        .find(|row| row.0 == kind)
        .ok_or_else(|| Error::invalid(format!("Unknown kind: {kind}")))?;
    let mut allowed = COMMON.to_vec();
    if NAMED.contains(&kind) {
        allowed.retain(|&s| s != "uses");
    }
    allowed.extend_from_slice(extra);
    allowed.extend_from_slice(required);
    let mut needed = vec!["id", "kind", "title"];
    needed.extend_from_slice(required);
    Ok((allowed, needed))
}

pub fn schema(kind: Option<&str>) -> Result<Value> {
    if let Some(kind) = kind {
        let (allowed, mut required) = keys(kind)?;
        let optional: BTreeSet<_> = allowed.iter().filter(|k| !required.contains(k)).collect();
        let relations: BTreeMap<_, _> = RELATIONS
            .iter()
            .filter(|(k, _)| allowed.contains(k))
            .copied()
            .collect();
        required.sort_unstable();
        Ok(json!({"kind":kind,"required":required,"optional":optional,"relations":relations}))
    } else {
        let mut kinds = json!({});
        for (kind, _, _) in KINDS {
            kinds[kind] = schema(Some(kind))?;
        }
        Ok(json!({"kinds":kinds,"modes":MODES,"questions":questions(),
            "revision":"For an update include base with the exact current id@revision.",
            "pins":"Every input is an existing id@revision. A new ID starts at revision 1."}))
    }
}

pub fn links(spec: &Value, variant: Option<&str>) -> Vec<(String, String)> {
    let mut out = materials::links(spec, variant);
    for pin in names(spec, "uses") {
        out.push(("uses".into(), pin.into()));
    }
    for role in items(spec, "roles") {
        if let Some(basis) = role["basis"].as_str() {
            out.push(("basis".into(), basis.into()));
        }
    }
    for &(key, _) in RELATIONS {
        if let Some(pin) = spec[key].as_str() {
            out.push((key.into(), pin.into()));
        }
        for pin in names(spec, key) {
            out.push((key.into(), pin.into()));
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn validate(spec: &Value) -> Result<()> {
    let kind = string(&spec["kind"], "kind")?;
    let (allowed, required) = keys(kind)?;
    fields(spec, &allowed, &required, "record")?;
    let id = identifier(string(&spec["id"], "id")?)?;
    for key in [
        "title",
        "reason",
        "origin",
        "conditions",
        "criterion",
        "goal",
        "reopen",
        "variant",
        "datum",
        "method",
        "observed",
        "uncertainty",
        "test",
        "choice",
        "basis",
        "board",
        "previous",
        "replacement",
        "envelope",
    ] {
        if let Some(v) = spec.get(key) {
            string(v, key)?;
        }
    }
    for key in [
        "uses",
        "open",
        "constraints",
        "subjects",
        "options",
        "roots",
        "decisions",
        "evidence",
        "compatibility",
    ] {
        if let Some(v) = spec.get(key) {
            strings(
                v,
                key,
                !matches!(key, "decisions" | "evidence" | "compatibility"),
            )?;
        }
    }
    for key in ["mode", "verification"] {
        if let Some(v) = spec.get(key) {
            ensure!(
                MODES.contains(&string(v, key)?),
                "invalid",
                "Unknown {key}. Choose from {MODES:?}"
            );
        }
    }
    if let Some(p) = spec.get("parameters") {
        let params = object(p, "parameters")?;
        ensure!(!params.is_empty(), "invalid", "Empty parameter table");
        for (name, row) in params {
            ensure!(!name.trim().is_empty(), "invalid", "Empty parameter name");
            fields(
                row,
                &["value", "unit", "tolerance"],
                &["value", "unit"],
                "parameter",
            )?;
            string(&row["unit"], "unit")?;
            ensure!(
                row["value"].is_number()
                    && row
                        .get("tolerance")
                        .is_none_or(|v| v.as_f64().is_some_and(|x| x >= 0.0)),
                "invalid",
                "Expected numeric {name} and nonnegative tolerance"
            );
        }
    }
    if let Some(assessment) = spec.get("assessment") {
        fields(
            assessment,
            &["without", "existing", "simpler"],
            &[],
            "assessment",
        )?;
        for (key, value) in object(assessment, "assessment")? {
            string(value, key)?;
        }
    }
    if let Some(map) = spec.get("exclude") {
        for (pin, reason) in object(map, "exclude")? {
            split_pin(pin)?;
            string(reason, "exclusion reason")?;
        }
    }
    if kind == "decision" {
        ensure!(
            names(spec, "options").any(|p| p == text(spec, "choice")),
            "invalid",
            "choice must be one of options"
        );
        for pin in names(spec, "options") {
            split_pin(pin)?;
        }
    }
    if kind == "evidence" {
        ensure!(
            matches!(text(spec, "outcome"), "pass" | "fail" | "inconclusive"),
            "invalid",
            "Invalid outcome"
        );
    }
    sources::files(spec)?;
    electronics::validate(spec)?;
    materials::validate(spec)?;
    for (rel, pin) in links(spec, None) {
        ensure!(
            split_pin(&pin)?.0 != id,
            "invalid",
            "Self reference in {rel}: {pin}"
        );
    }
    Ok(())
}

pub fn validate_links(spec: &Value, specs: &BTreeMap<String, Value>) -> Result<BTreeSet<String>> {
    let mut pins = BTreeSet::new();
    let mut include = |pin: &str, relation: &str, allowed: &[&str]| -> Result<()> {
        let input = specs
            .get(pin)
            .ok_or_else(|| Error::new("unknown", format!("Missing {relation} input: {pin}")))?;
        let kind = text(input, "kind");
        let ok = if relation == "uses" {
            !NAMED.contains(&kind) && kind != "test"
        } else {
            allowed.contains(&kind)
        };
        ensure!(ok, "invalid", "Unexpected {kind} for {relation}: {pin}");
        pins.insert(pin.to_owned());
        Ok(())
    };
    for (relation, pin) in links(spec, None) {
        let targets: &[&str] = match relation.as_str() {
            "contains" => &["part", "bom"],
            "observed" => &["part", "pcb", "mechanical", "assembly"],
            "places" => &["schematic"],
            "uses" => &[],
            _ => RELATIONS
                .iter()
                .find(|r| r.0 == relation)
                .map(|r| r.1)
                .ok_or_else(|| Error::invalid(format!("Unknown relation {relation}")))?,
        };
        include(&pin, &relation, targets)?;
    }
    for pin in names(spec, "options") {
        include(pin, "options", &["proposal"])?;
    }
    for row in items(spec, "lines") {
        let child = text(&specs[text(row, "item")], "kind");
        ensure!(
            child == "part" || (row.get("position").is_none() && row.get("positions").is_none()),
            "invalid",
            "A position needs a part"
        );
        for pin in names(row, "alternatives") {
            include(pin, "alternatives", &[child])?;
        }
    }
    if let Some(map) = spec["exclude"].as_object() {
        for pin in map.keys() {
            include(pin, "exclude", OBLIGATIONS)?;
        }
    }
    if spec["kind"] == "compatibility" {
        let prior = text(spec, "previous");
        let (old_id, old_rev) = split_pin(prior)?;
        let (new_id, new_rev) = split_pin(text(spec, "replacement"))?;
        include(prior, "previous", &["schematic"])?;
        ensure!(
            old_id == new_id && old_rev < new_rev,
            "invalid",
            "Expected a newer revision of the same schematic"
        );
        ensure!(
            names(&specs[text(spec, "board")], "uses").any(|p| p == prior),
            "invalid",
            "Board does not pin the previous schematic"
        );
    }
    let mut boards = BTreeSet::new();
    for pin in names(spec, "compatibility") {
        ensure!(
            boards.insert(text(&specs[pin], "board")),
            "invalid",
            "Conflicting compatibility decisions"
        );
    }
    if spec["kind"] == "schematic" {
        electronics::role_map(spec, specs)?;
    }
    Ok(pins)
}
