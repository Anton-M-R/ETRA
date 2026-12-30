//! Record vocabulary. Only operative links take part in the selected design.

use crate::error::{Error, Result, ensure};
use crate::fields::{Shape, fields, items, names, object, string, strings, text};
use crate::{electronics, materials, sources};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const OBLIGATIONS: &[&str] = &["need", "function", "quality", "constraint"];
pub const ACCEPTANCE_FIELDS: [&str; 4] = ["criterion", "conditions", "origin", "verification"];
pub const OBJECTIVES: [&str; 2] = ["goal", "constraints"];
pub const DESIGNS: &[&str] = &["schematic", "pcb", "mechanical", "assembly", "software"];
pub(crate) const SOURCE_REQUIRED: &[&str] = &[
    "software",
    "mechanical",
    "schematic",
    "pcb",
    "calculation",
    "evidence",
];
pub const RUN_MODES: &[&str] = &["native", "calculation", "simulation"];
const OUTCOMES: &[&str] = &["pass", "fail", "inconclusive"];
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
const REQUIREMENT: &[&str] = &[
    "verification",
    "assessment",
    "critical",
    "joint",
    "reopen",
    "parameters",
];
const KINDS: &[(&str, &[&str], &[&str])] = &[
    ("need", REQUIREMENT, &[]),
    ("function", REQUIREMENT, &[]),
    ("quality", REQUIREMENT, &[]),
    ("constraint", REQUIREMENT, &[]),
    ("preference", &[], &[]),
    ("assumption", &[], &[]),
    (
        "interface",
        &["verification", "datum", "parameters", "envelope"],
        &[],
    ),
    ("calculation", &[], &[]),
    (
        "challenge",
        &["answer", "support", "support_mode"],
        &["target"],
    ),
    (
        "proposal",
        &["goal", "reopen", "investigator", "changes"],
        &[],
    ),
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
    ("pcb", &OBJECTIVES, &[]),
    ("mechanical", &OBJECTIVES, &[]),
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
        &["uncertainty", "retests"],
        &["test", "subjects", "outcome", "observed", "conditions"],
    ),
    (
        "configuration",
        &[
            "variant",
            "decisions",
            "evidence",
            "compatibility",
            "exclude",
        ],
        &["roots"],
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
    "challenge",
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
    if kind == "challenge" {
        allowed.retain(|s| matches!(*s, "id" | "kind" | "title" | "reason"));
    }
    if DESIGNS.contains(&kind) {
        allowed.push("replaces");
    }
    allowed.extend_from_slice(extra);
    allowed.extend_from_slice(required);
    let mut needed = vec!["id", "kind", "title"];
    needed.extend_from_slice(required);
    Ok((allowed, needed))
}

const PARAMETER: Shape = Shape {
    allowed: &["value", "unit", "tolerance"],
    required: &["value", "unit"],
};
const ASSESSMENT: Shape = Shape {
    allowed: &["without", "existing", "simpler"],
    required: &[],
};
const PHYSICAL: &[&str] = &["part", "pcb", "mechanical", "assembly"];
const FABRICATED: &[&str] = &["pcb", "mechanical"];
const MATERIAL: &[&str] = &["part", "bom"];

fn can_use(kind: &str) -> bool {
    !NAMED.contains(&kind) && kind != "test"
}

fn field_type(name: &str) -> Value {
    match name {
        "read" | "parameters" | "components" | "limits" | "assessment" | "exclude" => {
            json!("object")
        }
        "sources" | "outputs" | "uses" | "open" | "roles" | "coupled" | "constraints"
        | "options" | "subjects" | "support" | "changes" | "retests" | "roots" | "decisions"
        | "evidence" | "compatibility" | "variants" | "omit" | "lines" | "items" => json!("array"),
        "critical" | "joint" => json!("boolean"),
        "pack" => json!("integer"),
        "unit_cost" => json!(["string", "array"]),
        "tolerance" => json!(["number", "string"]),
        _ => json!("string"),
    }
}

pub fn schema(kind: Option<&str>) -> Result<Value> {
    let Some(kind) = kind else {
        let mut kinds = json!({});
        for (kind, _, _) in KINDS {
            kinds[kind] = schema(Some(kind))?;
        }
        return Ok(json!({"kinds":kinds,"modes":MODES,"questions":questions(),
            "revision":"For an update include base with the exact current id@revision.",
            "pins":"Every input is an existing id@revision. A new ID starts at revision 1.",
            "relations":"Active links are design inputs. References preserve context without selecting it."}));
    };
    let (allowed, mut required) = keys(kind)?;
    required.sort_unstable();
    let optional: BTreeSet<_> = allowed.iter().filter(|k| !required.contains(k)).collect();
    let mut relations = json!({});
    let mut references = json!({});
    let mut nested = json!({});
    let mut types = json!({});
    for key in &allowed {
        types[key] = field_type(key);
        if let Some((_, targets)) = RELATIONS.iter().find(|r| r.0 == *key) {
            relations[key] = json!(targets);
        }
        let shape = match *key {
            "read" => Some(sources::READ.describe()),
            "roles" => Some(electronics::ROLE.describe()),
            "components" => Some(electronics::COMPONENT.describe()),
            "limits" => Some(electronics::LIMITS.describe()),
            "assessment" => Some(ASSESSMENT.describe()),
            "parameters" => Some(PARAMETER.describe()),
            "lines" => Some(materials::LINE.describe()),
            "omit" => Some(materials::OMIT.describe()),
            "items" if kind == "build" => Some(materials::BUILD_ITEM.describe()),
            "items" => Some(materials::STOCK_ITEM.describe()),
            _ => None,
        };
        if let Some(description) = shape {
            nested[key] = description;
        }
    }
    if allowed.contains(&"replaces") {
        references["replaces"] = json!([kind]);
    }
    if allowed.contains(&"uses") {
        relations["uses"] = json!(
            KINDS
                .iter()
                .map(|r| r.0)
                .filter(|k| can_use(k))
                .collect::<Vec<_>>()
        );
    }
    match kind {
        "proposal" => references["changes"] = json!(KINDS.iter().map(|r| r.0).collect::<Vec<_>>()),
        "challenge" => {
            references["target"] = json!(crate::challenges::TARGETS);
            references["support"] = json!(["evidence"]);
        }
        "configuration" => references["exclude"] = json!(OBLIGATIONS),
        "decision" => references["options"] = json!(["proposal"]),
        "evidence" => references["retests"] = json!(["evidence"]),
        "compatibility" => references["previous"] = json!(["schematic"]),
        "schematic" => {
            relations["roles[].basis"] = json!(["calculation"]);
            nested["roles[].limits"] = electronics::LIMITS.describe();
        }
        "stock" | "build" => relations["items[].item"] = json!(PHYSICAL),
        "bom" => {
            relations["lines[].item"] = json!(MATERIAL);
            relations["lines[].design"] = json!(FABRICATED);
            relations["omit[].design"] = json!(FABRICATED);
            for k in ["lines[].position", "lines[].positions", "omit[].position"] {
                relations[k] = json!(["schematic"]);
            }
            references["lines[].alternatives"] = json!(MATERIAL);
        }
        _ => (),
    }
    let mut values = json!({"read.format": sources::formats(kind)});
    for field in ["mode", "verification"] {
        if allowed.contains(&field) {
            values[field] = json!(MODES);
        }
    }
    if kind == "evidence" {
        values["outcome"] = json!(OUTCOMES);
    }
    if kind == "challenge" {
        values["support_mode"] = json!(["all", "any"]);
    }
    let selection_fields = match kind {
        k if OBLIGATIONS.contains(&k) => json!(ACCEPTANCE_FIELDS),
        "pcb" => json!(OBJECTIVES),
        "schematic" => json!(["read"]),
        "decision" => json!(
            ASSESSMENT
                .allowed
                .iter()
                .map(|k| format!("assessment.{k}"))
                .collect::<Vec<_>>()
        ),
        _ => json!([]),
    };
    let mut schema = json!({
        "kind":kind, "required":required, "optional":optional, "types":types,
        "nested":nested, "relations":relations, "references":references,
        "values":values, "selection_fields":selection_fields,
    });
    if kind == "test" {
        schema["run_modes"] = json!(RUN_MODES);
    }
    if SOURCE_REQUIRED.contains(&kind) {
        schema["when_selected"]["source"] = if kind == "evidence" {
            json!(
                "For an attestation, bind the report with sources, read or outputs. A result recorded by run already binds its execution."
            )
        } else {
            json!("Bind at least one native file with sources, read or outputs.")
        };
    }
    if OBLIGATIONS.contains(&kind) {
        schema["when_selected"] = json!({
            "critical":"Require assessment, reopen, numeric parameters and a bound source or calculation. A directly linked interface can supply the parameters and source.",
            "joint":"With multiple implementations, require a single passing result naming all sides."
        });
    }
    Ok(schema)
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
    if let Some(value) = spec.get("replaces") {
        let (old, _) = split_pin(string(value, "replaces")?)?;
        ensure!(
            old != id,
            "invalid",
            "Use base for another revision of {id}"
        );
    }
    for key in ["critical", "joint"] {
        if let Some(v) = spec.get(key) {
            ensure!(v.is_boolean(), "invalid", "{key} must be boolean");
        }
    }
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
        "answer",
        "target",
        "investigator",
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
        "support",
        "changes",
        "retests",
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
            PARAMETER.check(row, "parameter")?;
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
        ASSESSMENT.check(assessment, "assessment")?;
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
    if kind == "proposal" {
        ensure!(
            spec.get("investigator").is_some() == spec.get("changes").is_some(),
            "invalid",
            "Announce the investigator and exact proposed changes together"
        );
        for pin in names(spec, "changes") {
            ensure!(
                split_pin(pin)?.0 != id,
                "invalid",
                "A proposal cannot announce a change to itself"
            );
        }
    }
    if kind == "challenge" {
        split_pin(text(spec, "target"))?;
        ensure!(
            spec.get("answer").is_some() == spec.get("support").is_some(),
            "invalid",
            "Give the answer and its supporting evidence together"
        );
        if let Some(mode) = spec.get("support_mode") {
            ensure!(
                spec.get("support").is_some() && (mode == "all" || mode == "any"),
                "invalid",
                "Use support_mode all or any with an answer and its evidence"
            );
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
            OUTCOMES.contains(&text(spec, "outcome")),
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

pub(crate) fn same_test(specs: &BTreeMap<String, Value>, before: &Value, after: &Value) -> bool {
    let a = text(before, "test");
    let b = text(after, "test");
    let (Some(first), Some(next)) = (specs.get(a), specs.get(b)) else {
        return false;
    };
    first["mode"] == next["mode"]
        && matches!((split_pin(a), split_pin(b)), (Ok((id, n)), Ok((other, m))) if id == other && n <= m)
}

pub fn validate_links(spec: &Value, specs: &BTreeMap<String, Value>) -> Result<BTreeSet<String>> {
    let mut pins = BTreeSet::new();
    let mut include = |pin: &str, relation: &str, allowed: &[&str]| -> Result<()> {
        let input = specs
            .get(pin)
            .ok_or_else(|| Error::new("unknown", format!("Missing {relation} input: {pin}")))?;
        let kind = text(input, "kind");
        let ok = if relation == "uses" {
            can_use(kind)
        } else {
            relation == "changes" || allowed.contains(&kind)
        };
        ensure!(ok, "invalid", "Unexpected {kind} for {relation}: {pin}");
        pins.insert(pin.to_owned());
        Ok(())
    };
    for (relation, pin) in links(spec, None) {
        let targets: &[&str] = match relation.as_str() {
            "contains" => MATERIAL,
            "observed" => PHYSICAL,
            "design" => FABRICATED,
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
    for pin in names(spec, "changes") {
        include(pin, "changes", &[])?;
    }
    if let Some(pin) = spec["replaces"].as_str() {
        include(pin, "replaces", &[text(spec, "kind")])?;
    }
    if spec["kind"] == "challenge" {
        include(text(spec, "target"), "target", crate::challenges::TARGETS)?;
        for pin in names(spec, "support") {
            include(pin, "support", &["evidence"])?;
        }
    }
    for pin in names(spec, "retests") {
        include(pin, "retests", &["evidence"])?;
        let earlier = &specs[pin];
        ensure!(
            earlier["outcome"] != "pass" && same_test(specs, earlier, spec),
            "invalid",
            "Repeat a non-passing result with the same test ID and mode at the same or a later revision: {pin}"
        );
    }
    for row in items(spec, "lines") {
        let child = text(&specs[text(row, "item")], "kind");
        ensure!(
            child == "part"
                || (row.get("position").is_none()
                    && row.get("positions").is_none()
                    && row.get("design").is_none()),
            "invalid",
            "A position or fabricated design needs a part"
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
