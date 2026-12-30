//! Inspect trace consistency without executing project code.

use crate::error::{Error, Result, ensure};
use crate::fields::{names, text};
use crate::graph::{Graph, Pins, walk};
use crate::json::inspect_file;
use crate::model::{ACCEPTANCE_FIELDS, DESIGNS, OBLIGATIONS};
use crate::store::Store;
use crate::{bom, electronics, evidence, sources};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

fn issue(code: &str, pin: &str, message: &str) -> Value {
    json!({"code":code,"pin":pin,"message":message})
}

fn purposes(graph: &Graph, active: &Pins, out: &mut Vec<Value>) {
    let mut justified = Pins::new();
    for pin in &graph.order {
        let kind = text(graph.spec(pin), "kind");
        if kind == "need"
            || (!matches!(kind, "preference" | "assumption")
                && !graph.inputs[pin].is_disjoint(&justified))
        {
            justified.insert(pin.clone());
        } else if active.contains(pin)
            && (DESIGNS.contains(&kind)
                || OBLIGATIONS.contains(&kind)
                || matches!(
                    kind,
                    "proposal" | "position" | "calculation" | "interface" | "bom"
                ))
        {
            out.push(issue(
                "no-purpose",
                pin,
                "No path to a need without relying on a preference or assumption",
            ));
        }
    }
}

/// A selected JSON object may be unchanged when another object in the same file changes.
fn sources_current(
    graph: &Graph,
    active: &Pins,
    other_edits: &mut Vec<Value>,
    out: &mut Vec<Value>,
) -> Result<()> {
    let mut actual = BTreeMap::new();
    for pin in active {
        let record = &graph.store.records[pin];
        let read = &record["spec"]["read"];
        for (name, saved) in record["hashes"].as_object().unwrap() {
            let path = sources::path(&graph.store.root, name)?;
            if !actual.contains_key(name) {
                let current = if path.is_file() {
                    Some(inspect_file(&path)?)
                } else {
                    None
                };
                actual.insert(name.clone(), current);
            }
            let Some((current, blank)) = &actual[name] else {
                out.push(
                    json!({"code":"missing","pin":pin,"path":name,"message":"Source is missing"}),
                );
                continue;
            };
            if graph.config.is_some() && *blank {
                out.push(json!({"code":"empty-source","pin":pin,"path":name,"message":"The linked file is empty"}));
            }
            if read["path"] == *name {
                if sources::selection(&fs::read(path)?, read).is_ok_and(|s| s == record["snapshot"])
                {
                    if saved != current {
                        other_edits.push(json!({"pin":pin,"path":name}));
                    }
                    continue;
                }
            } else if saved == current {
                continue;
            }
            out.push(json!({"code":"changed","pin":pin,"path":name,"message":"Source no longer matches this revision"}));
        }
    }
    Ok(())
}

pub(crate) fn require_current(graph: &Graph, pins: &Pins) -> Result<()> {
    for pin in pins {
        ensure!(
            graph.store.records[pin].get("retirement").is_none(),
            "retired",
            "Retired input {pin}"
        );
        ensure!(
            graph.latest(pin) == pin,
            "stale",
            "Review superseded input {pin}"
        );
    }
    let mut findings = Vec::new();
    sources_current(graph, pins, &mut Vec::new(), &mut findings)?;
    if let Some(first) = findings.first() {
        return Err(Error::new(
            "stale",
            format!(
                "Check input {} at {}",
                text(first, "pin"),
                text(first, "path")
            ),
        ));
    }
    Ok(())
}

pub fn execution_inputs(graph: &Graph, test: &str, subjects: &[&str]) -> Value {
    let pins = walk(
        &graph.inputs,
        std::iter::once(test).chain(subjects.iter().copied()),
    );
    let mut inputs = json!({});
    for p in pins {
        inputs[&p] = graph.store.records[&p]["digest"].clone();
    }
    inputs
}

/// A read can keep its credit when an unrelated object in the file changes.
/// A process that receives the file directly can use all of its bytes.
pub(crate) fn full_file_input(
    store: &Store,
    pins: &serde_json::Map<String, Value>,
    name: &str,
) -> bool {
    pins.keys().any(|p| {
        store.records[p]["hashes"].get(name).is_some() && store.specs[p]["read"]["path"] != name
    })
}

/// Older runs could omit the direct binding. The file hash at design time
/// cannot establish which bytes the command received later.
fn unbound_arguments(graph: &Graph, record: &Value, out: &mut Vec<Value>) {
    let exec = &record["execution"];
    let pins = exec["inputs"].as_object().unwrap();
    let reads: BTreeSet<_> = pins
        .keys()
        .filter_map(|p| graph.spec(p)["read"]["path"].as_str())
        .collect();
    for path in reads {
        if record["hashes"].get(path).is_some() || full_file_input(graph.store, pins, path) {
            continue;
        }
        if names(exec, "argv").enumerate().any(|(i, arg)| {
            let file = std::path::Path::new(arg);
            let relative = file.strip_prefix(&graph.store.root).unwrap_or(file);
            // Path comparison preserves a leading "./" on relative arguments.
            let relative = if graph.historical_format.is_none_or(|f| f >= 25) {
                relative.strip_prefix(".").unwrap_or(relative)
            } else {
                relative
            };
            (i > 0 || arg.contains(std::path::is_separator))
                && relative == std::path::Path::new(path)
        }) {
            out.push(json!({"code":"execution-inputs","pin":record["pin"],"path":path,
                "message":"Repeat the run. The command received this file, but the result only pins a selected object."}));
        }
    }
}

fn inspect(graph: &Graph, pin: &str, out: &mut Vec<Value>) {
    let spec = graph.spec(pin);
    let kind = text(spec, "kind");
    let record = &graph.store.records[pin];
    if let Some(retirement) = record.get("retirement") {
        out.push(issue("retired", pin, text(retirement, "reason")));
    }
    if !matches!(kind, "need" | "part" | "challenge") && graph.inputs[pin].is_empty() {
        out.push(issue("orphan", pin, "No path to a need"));
    }
    if graph.config.is_some() {
        if record["state"] != "reviewed" {
            out.push(issue("draft", pin, "A reviewed revision is required"));
        }
        if graph.store.unbound.contains(pin) {
            out.push(issue(
                "pin-content",
                pin,
                "Re-save the revision against fingerprinted inputs",
            ));
        }
        if let Some(limits) = spec.get("open") {
            out.push(json!({"code":"open","pin":pin,"limits":limits,"message":"Resolve open limits before release"}));
        }
        if OBLIGATIONS.contains(&kind) {
            if spec["critical"] == true {
                crate::reasoning::assessment(graph, pin, out);
            }
            for k in ACCEPTANCE_FIELDS {
                if spec.get(k).is_none() {
                    out.push(json!({"code":"incomplete","pin":pin,"field":k,"message":format!("Missing {k}")}));
                }
            }
        }
        if crate::model::SOURCE_REQUIRED.contains(&kind)
            && record["hashes"] == json!({})
            && record.get("execution").is_none()
        {
            out.push(issue("no-source", pin, "Link the native source or report"));
        }
    }
    if kind == "evidence" {
        if spec["outcome"] != "pass" {
            out.push(issue("failed", pin, "Evidence does not report a pass"));
        }
        if let Some(exec) = record.get("execution") {
            let subjects: Vec<_> = names(spec, "subjects").collect();
            let expected = execution_inputs(graph, text(spec, "test"), &subjects);
            if exec["inputs"] != expected {
                out.push(issue(
                    "execution-inputs",
                    pin,
                    "The recorded run used different inputs",
                ));
            } else if graph.historical_format.is_none_or(|f| f >= 23) {
                unbound_arguments(graph, record, out);
            }
        }
    }
    if !matches!(kind, "stock" | "build") {
        for target in &graph.inputs[pin] {
            let latest = graph.latest(target);
            if latest != target {
                out.push(json!({"code":"outdated","pin":pin,"input":target,"current":latest,"message":format!("Review {target} against {latest}")}));
            }
        }
    }
}

pub fn check(store: &Store, config: Option<&str>) -> Result<(Value, Vec<Value>)> {
    let mut out = Vec::new();
    let graph = if config.is_some() {
        Graph::new(store, config)?
    } else {
        Graph::working(store, &mut out)?
    };
    check_graph(&graph, out)
}

fn scope(graph: &Graph) -> (Pins, Pins) {
    let heads = graph.store.working_heads().cloned().collect::<Pins>();
    let active = if graph.config.is_none() {
        // A build or stock count describes the past. It must not reactivate retired designs.
        let current = heads
            .iter()
            .filter(|p| !matches!(text(graph.spec(p), "kind"), "stock" | "build"));
        let mut active = walk(&graph.inputs, current.map(String::as_str));
        active.extend(heads.iter().cloned());
        active
    } else {
        graph.active.clone()
    };
    (heads, active)
}

fn owned(store: &Store, heads: &Pins, active: &Pins) -> BTreeSet<String> {
    heads
        .union(active)
        .flat_map(|p| {
            store.records[p]["hashes"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
        })
        .collect()
}

pub(crate) fn working_owners(store: &Store) -> Result<BTreeSet<String>> {
    let (heads, active) = scope(&Graph::working(store, &mut vec![])?);
    Ok(owned(store, &heads, &active))
}

/// All pins that can own files, including working heads outside a selection.
pub(crate) fn owner_pins(graph: &Graph) -> Pins {
    let (heads, mut active) = scope(graph);
    active.extend(heads);
    active
}

pub(crate) fn check_graph(graph: &Graph, mut out: Vec<Value>) -> Result<(Value, Vec<Value>)> {
    let store = graph.store;
    let (heads, active) = scope(graph);
    let gaps: Vec<_> = store
        .policy
        .inventory(&store.root)?
        .difference(&owned(store, &heads, &active))
        .cloned()
        .collect();
    if heads.is_empty() {
        out.push(json!({"code":"empty","message":"No records"}));
    }
    out.extend(electronics::check(graph, &active, graph.config.is_some())?);
    purposes(graph, &active, &mut out);
    let mut drafts = Vec::new();
    let mut assumptions = Vec::new();
    for pin in &active {
        if store.records[pin]["state"] == "draft" {
            drafts.push(pin);
        }
        if graph.spec(pin)["kind"] == "assumption" {
            assumptions.push(graph.node(pin));
        }
        if graph.config.is_none() && graph.spec(pin)["kind"] == "bom" && heads.contains(pin) {
            bom::check_placements(pin, graph.spec(pin), &mut out);
        }
        inspect(graph, pin, &mut out);
    }
    let mut other_edits = Vec::new();
    sources_current(graph, &active, &mut other_edits, &mut out)?;
    let mut issues = BTreeMap::<&str, BTreeSet<&str>>::new();
    for row in &out {
        if let Some(pin) = row["pin"].as_str() {
            issues.entry(pin).or_default().insert(text(row, "code"));
        }
    }
    let mut review = walk(&graph.consumers, issues.keys().copied());
    review.retain(|p| active.contains(p));
    let mut stale = Vec::new();
    for pin in review
        .iter()
        .filter(|p| graph.spec(p)["kind"] == "evidence")
    {
        let mut causes = Vec::new();
        for input in graph.upstream(pin) {
            if let Some(codes) = issues.get(input.as_str()) {
                for &code in codes {
                    if input != *pin || code != "failed" {
                        causes.push(json!({"pin":input,"code":code}));
                    }
                }
            }
        }
        if !causes.is_empty() {
            stale.push(json!({"code":"stale","pin":pin,"causes":causes,
                "message":"Resolve the listed findings before using this result"}));
        }
    }
    out.extend(stale);
    let mut matrix = Vec::new();
    let mut critical_omissions = Vec::new();
    let mode = if let Some(config) = &graph.config {
        let selection = graph.spec(config);
        let design = walk(&graph.inputs, names(selection, "roots"));
        out.extend(bom::check(graph, &design));
        critical_omissions = bom::review_omissions(graph, &design, selection["variant"].as_str())
            .into_iter()
            .filter(|row| row["critical"] == true)
            .collect();
        matrix = evidence::evaluate(graph, config, &design, &mut review, &mut out);
        review.extend(
            out.iter()
                .filter_map(|row| row["pin"].as_str())
                .map(String::from),
        );
        "configuration"
    } else {
        review.retain(|p| heads.contains(p));
        "working"
    };
    let retests: Vec<_> = graph.adverse.iter().filter_map(|a| {
        let repeat = a.retest.as_ref().filter(|p| !review.contains(*p))?;
        Some(json!({"failure":a.pin,"failure_digest":store.records[&a.pin]["digest"],"repeat":repeat}))
    }).collect();
    let challenges = crate::challenges::evaluate(graph, &active, &matrix, &mut review, &mut out);
    // Keep design findings visible ahead of a long legacy inventory.
    out.extend(
        gaps.iter()
            .map(|name| json!({"code":"uncovered","path":name,"message":"No owner"})),
    );
    let pending: Vec<_> = active
        .iter()
        .filter_map(|p| crate::reasoning::pending(graph, p))
        .filter(|r| r.get("open").is_some())
        .collect();
    Ok((
        json!({"needs_review":review,"other_edits":other_edits,"uncovered":gaps,"drafts":drafts,
        "export_reviews":graph.export_reviews(&active),"critical_omissions":critical_omissions,"retests":retests,
        "prompts":crate::reasoning::prompts(graph,&active,&matrix),"pending_questions":pending,"challenges":challenges,
        "pins":active,"clarifications":graph.clarifications(&active),"mode":mode,"matrix":matrix,"assumptions":assumptions,
        "physical_verification":false,"necessity_verified":false}),
        out,
    ))
}
