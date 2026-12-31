mod cad;
mod kicad;
mod readers;
mod trace;
use super::scan::Scan;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn format(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if path.split('/').any(|p| p == ".engtrace") {
        return "trace";
    }
    if matches!(
        name.as_str(),
        "platformio.ini"
            | "cmakelists.txt"
            | "makefile"
            | "cargo.toml"
            | "cargo.lock"
            | "sdkconfig"
            | "requirements-freeze.txt"
    ) {
        return "build";
    }
    match name.rsplit('.').next().unwrap_or("") {
        "kicad_pcb" => "board",
        "kicad_sch" => "schematic",
        "kicad_pro" | "kicad_mod" | "kicad_sym" => "kicad-library",
        "step" | "stp" | "iges" | "igs" => "neutral",
        "stl" | "obj" | "3mf" => "mesh",
        "fcstd" | "sldprt" | "sldasm" | "f3d" | "catpart" | "catproduct" | "ipt" | "iam" => {
            "native-cad"
        }
        "py" | "scad" | "js" | "sh" => "script",
        "c" | "cc" | "cpp" | "h" | "hpp" | "ino" | "rs" | "s" | "ld" => "firmware",
        "bin" | "hex" | "elf" | "uf2" => "firmware-image",
        "cir" | "sp" | "spice" | "net" | "asc" | "v" | "sv" | "vhd" | "m" | "fes" => "simulation",
        "raw" | "vcd" | "h5" | "wav" => "raw",
        "csv" | "tsv" | "log" | "jsonl" => "observations",
        "json" => "json",
        "txt" | "md" | "rst" | "toml" | "ini" | "yml" | "yaml" => "text",
        _ => "unknown",
    }
}

pub(super) fn generated(path: &str) -> bool {
    matches!(format(path), "neutral" | "mesh" | "firmware-image" | "raw")
        || path
            .split('/')
            .any(|s| matches!(s, "out" | "build" | "reports" | "export" | "generated"))
        || path.ends_with("_envelope.json")
}

#[derive(Default)]
struct Report {
    facts: Vec<Value>,
    dependencies: Vec<Value>,
    records: Vec<Value>,
    missing: Vec<Value>,
    gaps: Vec<String>,
}

fn legacy(scan: &Scan, report: &mut Report) {
    let mut pins = BTreeMap::new();
    let mut policies = BTreeMap::new();
    let mut records = Vec::new();
    let mut reviews = Vec::new();
    for (path, text) in &scan.texts {
        let Some((root, name)) = path.split_once(".engtrace/") else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            report
                .gaps
                .push(format!("{path}: unsupported trace record"));
            continue;
        };
        if name == "project.json" && value["format"] == 1 {
            policies.insert(root, value.clone());
        }
        if let Some(pin) = value["pin"].as_str()
            && pins
                .insert((root, pin.to_owned()), (path, value["digest"].clone()))
                .is_some()
        {
            report.gaps.push(format!("{path}: pin collision {pin}"));
        }
        let mut item = json!({"path":path,"root":root,"authority":"historical","sha256":scan.entries[path]["sha256"],"pin":value["pin"],"digest":value["digest"],"state":value["state"],"spec":value["spec"],"inputs":value["inputs"],"hashes":value["hashes"]});
        let valid = trace::merge_snapshot(&mut item["spec"], value.get("snapshot"));
        if !valid {
            report.gaps.push(format!("{path}: invalid trace snapshot"));
        }
        if value["pin"].is_string() {
            let state = trace::recorded_state(&value);
            if state.is_none() {
                report.gaps.push(format!(
                    "{path}: invalid review state: the state and reviewer do not agree"
                ));
            }
            item["effective_state"] = json!(state);
        }
        if name == "project.json" {
            item["policy"] = value;
        } else if name.starts_with("reviews/") {
            reviews.push(trace::Review {
                path,
                root,
                data: value,
            });
        }
        records.push((root, path, item, valid));
    }
    trace::apply_reviews(&reviews, &mut records, |path, reason| {
        report
            .gaps
            .push(format!("{path}: invalid review state: {reason}"));
    });
    for (root, path, mut item, valid) in records {
        if let Some(policy) = policies.get(root) {
            item["source_project"] = policy["name"].clone();
        }
        let spec = &item["spec"];
        if spec["kind"] == "configuration"
            && (spec["variant"].is_string()
                || spec["compatibility"]
                    .as_array()
                    .is_some_and(|c| !c.is_empty()))
        {
            report.gaps.push(format!("{path}: selected_inputs do not apply variant filters or board compatibility substitutions"));
        }
        let selected = trace::selection(spec, &item["inputs"], |key, target, pin| {
            if let Some((from, _)) = pins.get(&(root, pin.to_owned())) {
                report.dependencies.push(json!({"from":from,"to":path,"basis":key,"target":target,"confidence":"historical"}));
            } else {
                report
                    .missing
                    .push(json!({"path":path,"target":target,"basis":key}));
            }
        });
        if valid
            && item["pin"].is_string()
            && let Some(selected) = selected
        {
            item["selected_inputs"] = json!(selected);
        }
        for field in ["inputs", "hashes"] {
            for (target, expected) in item[field].as_object().into_iter().flatten() {
                let full = format!("{root}{target}");
                let actual = if field == "inputs" {
                    pins.get(&(root, target.clone())).map(|(p, d)| (*p, d))
                } else {
                    scan.entries.get(&full).map(|v| (&full, &v["sha256"]))
                };
                if let Some((path, digest)) = actual {
                    if digest != expected {
                        report
                            .gaps
                            .push(format!("{}: changed {target}", item["path"]));
                    }
                    report.dependencies.push(json!({"from":path,"to":item["path"],"basis":field,"expected":expected,"actual":digest}));
                } else {
                    report
                        .missing
                        .push(json!({"path":item["path"],"target":target,"expected":expected}));
                }
            }
        }
        report.records.push(item);
    }
}

pub(super) fn legacy_selection(scan: &Scan, selected: &BTreeMap<String, Value>) -> Value {
    let mut report = Report::default();
    legacy(scan, &mut report);
    report.records.retain(|record| {
        record["path"]
            .as_str()
            .is_some_and(|p| selected.contains_key(p))
    });
    json!({"records":report.records})
}

pub(super) fn pins(report: &Value) -> impl Iterator<Item = (&str, &str, &str)> {
    report["records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|record| {
            Some((
                record["source_project"].as_str()?,
                record["pin"].as_str()?,
                record["sha256"].as_str()?,
            ))
        })
}

pub(super) fn inspect(scan: &Scan) -> Value {
    let mut report = Report {
        gaps: scan.gaps.clone(),
        ..Report::default()
    };
    let mut files = Vec::new();
    let mut unknown = BTreeSet::new();
    let mut bytes = 0;
    for (path, entry) in &scan.entries {
        if entry["kind"] != "file" {
            continue;
        }
        let mut file = entry.clone();
        let kind = format(path);
        if kind == "unknown" {
            unknown.insert(path);
        }
        bytes += entry["size"].as_u64().unwrap();
        file["format"] = json!(kind);
        file["reader_scope"] = json!(match kind {
            "native-cad" | "mesh" | "unknown" | "firmware-image" | "raw" => "bytes only",
            "neutral" => "STEP declarations only",
            "trace" => "historical fields",
            _ => "partial text inspection",
        });
        file["generated"] = json!(generated(path));
        file["extension"] = json!(Path::new(path).extension().and_then(|v| v.to_str()));
        files.push(file);
    }
    legacy(scan, &mut report);
    readers::read(scan, &mut report);
    kicad::associate(scan, &mut report);
    json!({"files":files,"bytes":bytes,"unknown":unknown,"records":report.records,"facts":report.facts,
        "dependencies":report.dependencies,"missing":report.missing,"gaps":report.gaps,"impact":[],
        "coverage":"partial","reader":"etrad.native/1","physical_credit":false})
}

pub(super) fn impact(before: &Value, after: &Value) -> Value {
    let mut impact = Vec::new();
    let mut touched = BTreeSet::new();
    for change in after["changes"].as_array().unwrap() {
        let path = change["path"].as_str().unwrap();
        touched.insert(path);
        impact.push(json!({"path":path,"reason":if generated(path){"generated bytes changed, retain before regeneration"}else{"file selection changed"}}));
    }
    let changed = touched.clone();
    let mut downstream = BTreeMap::<&str, Vec<&Value>>::new();
    for selection in [after, before] {
        for edge in selection["dependencies"].as_array().unwrap() {
            if let Some(from) = edge["from"].as_str() {
                downstream.entry(from).or_default().push(edge);
            }
        }
    }
    let mut queue = std::collections::VecDeque::from_iter(touched.iter().copied());
    while let Some(from) = queue.pop_front() {
        for edge in downstream.get(from).into_iter().flatten() {
            let Some(to) = edge["to"].as_str() else {
                continue;
            };
            if touched.insert(to) {
                let reason = if edge["basis"] == "board export" && changed.contains(from) {
                    "source changed without a new export"
                } else {
                    "review dependent input"
                };
                impact.push(json!({"path":to,"from":from,"basis":edge["basis"],"reason":reason}));
                queue.push_back(to);
            }
        }
    }
    json!(impact)
}

pub(super) fn interfaces(before: &Value, after: &Value) -> Value {
    fn index(report: &Value) -> BTreeMap<(&str, &str), Option<&Value>> {
        let mut map = BTreeMap::new();
        for fact in report["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["kind"] == "board" || v["kind"] == "schematic" || v["kind"] == "assembly")
        {
            let assembly = fact["kind"] == "assembly";
            let data = if assembly { &fact["declaration"] } else { fact };
            for part in data["occurrences"].as_array().into_iter().flatten() {
                let key = (
                    fact["path"].as_str().unwrap(),
                    part[if assembly { "id" } else { "uuid" }]
                        .as_str()
                        .unwrap_or(""),
                );
                map.entry(key)
                    .and_modify(|previous| *previous = None)
                    .or_insert((!key.1.is_empty()).then_some(part));
            }
        }
        map
    }
    let old = index(before);
    let new = index(after);
    let mut changes = Vec::new();
    for key in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        let a = old.get(key).copied().flatten();
        let b = new.get(key).copied().flatten();
        if let (Some(a), Some(b)) = (a, b) {
            if a == b {
                continue;
            }
            // The digest records the revision of the entire schematic sheet.
            if key.0.ends_with(".kicad_pcb") && a["symbol"]["sha256"] != b["symbol"]["sha256"] {
                let mut previous = a.clone();
                previous["symbol"]["sha256"] = b["symbol"]["sha256"].clone();
                if previous == *b {
                    continue;
                }
            }
        }
        let kind = match (a, b) {
            (Some(a), Some(b))
                if a["at_mm"] != b["at_mm"]
                    || a["angle_deg"] != b["angle_deg"]
                    || a["placement"] != b["placement"] =>
            {
                "placement"
            }
            (Some(a), Some(b)) if a["pads"] != b["pads"] => "pads",
            (Some(_), Some(_)) => "occurrence",
            _ => "identity unresolved",
        };
        let id = if a.or(b).is_some_and(|v| v.get("id").is_some()) {
            "occurrence"
        } else {
            "uuid"
        };
        changes.push(json!({"path":key.0,(id):key.1,"kind":kind,"before":a,"after":b}));
    }
    json!(changes)
}
