//! Small validation helpers shared by authored and imported data.

use crate::error::{Error, Result, ensure};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

pub fn object<'a>(v: &'a Value, label: &str) -> Result<&'a Map<String, Value>> {
    v.as_object()
        .ok_or_else(|| Error::invalid(format!("{label} must be an object")))
}

pub fn fields(v: &Value, allowed: &[&str], required: &[&str], label: &str) -> Result<()> {
    let o = object(v, label)?;
    for key in o.keys() {
        ensure!(
            allowed.contains(&key.as_str()),
            "invalid",
            "Unknown {label} field: {key}"
        );
    }
    for key in required {
        ensure!(
            o.contains_key(*key),
            "invalid",
            "Missing {label} field: {key}"
        );
    }
    Ok(())
}

pub fn string<'a>(v: &'a Value, label: &str) -> Result<&'a str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Error::invalid(format!("{label} must be a nonempty string")))
}

pub fn array<'a>(v: &'a Value, label: &str) -> Result<&'a [Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| Error::invalid(format!("{label} must be an array")))
}

pub fn strings<'a>(v: &'a Value, label: &str, nonempty: bool) -> Result<Vec<&'a str>> {
    let mut keys = BTreeSet::new();
    let mut out = Vec::new();
    for x in array(v, label)? {
        let s = string(x, label)?;
        ensure!(keys.insert(s), "invalid", "Duplicate {label}: {s}");
        out.push(s);
    }
    ensure!(!nonempty || !out.is_empty(), "invalid", "Empty {label}");
    Ok(out)
}

// For validated records only. Use string and array at the input boundary.
pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
pub fn items<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}
pub fn names<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    items(v, key).iter().filter_map(Value::as_str)
}

/// Shared by the input validator and the CLI's description of nested objects.
pub struct Shape {
    pub allowed: &'static [&'static str],
    pub required: &'static [&'static str],
}
impl Shape {
    pub fn check(&self, value: &Value, label: &str) -> Result<()> {
        fields(value, self.allowed, self.required, label)
    }
    pub fn describe(&self) -> Value {
        let optional: BTreeSet<_> = self
            .allowed
            .iter()
            .filter(|k| !self.required.contains(k))
            .collect();
        serde_json::json!({"required":self.required,"optional":optional})
    }
}
