//! Read format 1 without loading or running the original project.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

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

/// A state without its proper reviewer field proves neither a review nor a draft.
pub(super) fn recorded_state(record: &Value) -> Option<&'static str> {
    match (record["state"].as_str(), &record["reviewer"]) {
        (Some("draft"), Value::Null) => Some("draft"),
        (Some("reviewed"), Value::String(name)) if !name.trim().is_empty() => Some("reviewed"),
        _ => None,
    }
}

/// One review file: its path, register root and content.
pub(super) struct Review<'a> {
    pub path: &'a str,
    pub root: &'a str,
    pub data: Value,
}

/// Match store::apply_review and store::can_retire. An invalid review changes no state.
pub(super) fn apply_reviews<'a>(
    reviews: &[Review<'a>],
    items: &mut [(&'a str, &'a String, Value, bool)],
    mut invalid: impl FnMut(&str, &str),
) {
    let mut pins = BTreeMap::<(&str, String), Vec<usize>>::new();
    for (index, (root, _, item, _)) in items.iter().enumerate() {
        if let Some(pin) = item["pin"].as_str() {
            pins.entry((*root, pin.to_owned())).or_default().push(index);
        }
    }
    // A merge can bring a withdrawal and an approval in either order.
    for action in ["reviewer", "retire"] {
        for review in reviews {
            let data = &review.data;
            let retire = data.get("retire").is_some();
            if retire != (action == "retire") {
                continue;
            }
            let name = review.path.rsplit('/').next().unwrap_or("");
            let records = data["records"].as_object().filter(|r| !r.is_empty());
            let valid = data.as_object().is_some_and(|d| d.len() == 3)
                && data["digest"].as_str() == name.strip_suffix(".json")
                && data[action].as_str().is_some_and(|v| !v.trim().is_empty());
            let Some(records) = records.filter(|_| valid) else {
                invalid(review.path, "this review file is not valid");
                continue;
            };
            for (pin, digest) in records {
                let Some(found) = pins.get(&(review.root, pin.clone())) else {
                    invalid(review.path, &format!("{pin} is absent"));
                    continue;
                };
                let mut matched = false;
                for index in found {
                    let item = &mut items[*index].2;
                    if !digest.is_string() || item["digest"] != *digest {
                        continue;
                    }
                    matched = true;
                    let state = item["effective_state"].as_str();
                    if state.is_none() {
                        continue;
                    }
                    if !retire {
                        item["effective_state"] = "reviewed".into();
                    } else if state != Some("draft")
                        && matches!(
                            item["spec"]["kind"].as_str(),
                            Some("challenge" | "need" | "function" | "quality" | "constraint")
                        )
                    {
                        invalid(
                            review.path,
                            &format!("a withdrawal cannot close reviewed {pin}"),
                        );
                    } else {
                        item["effective_state"] = "retired".into();
                    }
                }
                if !matched {
                    invalid(
                        review.path,
                        &format!("the review of {pin} has another digest"),
                    );
                }
            }
        }
    }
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
