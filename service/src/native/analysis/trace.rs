//! Read format 1 without loading or running the original project.
use serde_json::Value;
use std::collections::BTreeSet;

/// Apply the CLI's sources::effective rules to the report copy only.
pub(super) fn merge_snapshot(spec: &mut Value, snapshot: Option<&Value>) -> bool {
    if spec.get("read").is_none() {
        return snapshot.is_none();
    }
    let Some(fields) = snapshot.and_then(Value::as_object) else {
        return false;
    };
    if fields.keys().any(|key| {
        spec.get(key).is_some()
            || matches!(
                key.as_str(),
                "id" | "kind" | "base" | "read" | "sources" | "outputs"
            )
    }) {
        return false;
    }
    spec.as_object_mut().unwrap().extend(fields.clone());
    true
}

fn fields<'a>(
    row: &'a Value,
    keys: &'static [&'static str],
) -> impl Iterator<Item = (&'static str, &'a str)> {
    keys.iter().flat_map(move |&key| {
        let value = &row[key];
        value
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(value))
            .iter()
            .filter_map(move |v| Some((key, v.as_str()?)))
    })
}

/// Match model::links(spec, None). A pin can be both an option and a choice.
/// Older records can name pins without binding their digests in `inputs`.
pub(super) fn selection<'a>(
    spec: &'a Value,
    inputs: &Value,
    mut unbound: impl FnMut(&str, &str, &str),
) -> Option<BTreeSet<&'a str>> {
    let rows = |key: &str| spec[key].as_array().into_iter().flatten();
    let links = fields(
        spec,
        &[
            "uses",
            "roots",
            "choice",
            "test",
            "subjects",
            "decisions",
            "evidence",
            "configuration",
            "basis",
            "replacement",
            "board",
            "compatibility",
        ],
    )
    .chain(rows("roles").flat_map(|r| fields(r, &["basis"])))
    .chain(rows("items").flat_map(|r| fields(r, &["item"])))
    .chain(
        rows("lines")
            .chain(rows("omit"))
            .flat_map(|r| fields(r, &["item", "design", "position", "positions"])),
    );
    let history = fields(
        spec,
        &[
            "options", "target", "previous", "changes", "replaces", "support", "retests",
        ],
    )
    .chain(rows("lines").flat_map(|r| fields(r, &["alternatives"])))
    .chain(
        spec["exclude"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(pin, _)| ("exclude", pin.as_str())),
    );

    let mut selected = BTreeSet::new();
    let mut declared = false;
    for (active, (key, target)) in links.map(|l| (true, l)).chain(history.map(|l| (false, l))) {
        let pin = target.split(':').next().unwrap();
        if !pin
            .split_once('@')
            .is_some_and(|(_, rev)| rev.parse::<u64>().is_ok())
        {
            continue;
        }
        declared = true;
        if active {
            selected.insert(pin);
        }
        if inputs.get(pin).is_none() {
            unbound(key, target, pin);
        }
    }
    // A partial record with only an input map does not identify the selected links.
    let unknown = !declared && inputs.as_object().is_some_and(|map| !map.is_empty());
    (spec["kind"].is_string() && !unknown).then_some(selected)
}
