//! A self-contained, read-only view of the same selection, checks and bill as the CLI.

use crate::error::{Error, Result, ensure};
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins};
use crate::json::digest;
use crate::store::Store;
use crate::{activity, bill_for, bom, checks, electronics, repository};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use clap::Args;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct Report {
    /// Configuration ID or exact pin. Omit for a working coverage report.
    config: Option<String>,
    /// New HTML file or a previous export. Resolve relative to the caller.
    #[arg(long, value_name = "FILE")]
    output: PathBuf,
    /// Compare history and coverage policy with this trusted Git commit.
    #[arg(long)]
    base: Option<String>,
    /// Defer unchanged legacy gaps. Only for a working report.
    #[arg(long, requires = "base", conflicts_with = "config")]
    incremental: bool,
    /// Apply this stock observation to the selected bill.
    #[arg(long, requires = "config")]
    stock: Option<String>,
    /// Compare the bill with a build of this exact configuration.
    #[arg(long, requires = "config")]
    built: Option<String>,
    /// Include recent local check outcomes. Exclude actors, commands and output.
    #[arg(long)]
    activity: bool,
    /// Include recorded observations, command arguments, tool and reviewer names.
    #[arg(long, requires = "config")]
    evidence_details: bool,
}

const MARKER: &str = "<!doctype html>\n<!-- ETRA report -->\n";
const LEGACY_MARKER: &str = "<!doctype html>\n<!-- Engineering Trace report -->\n";
const TEMPLATE: &str = include_str!("page.html");
const STYLE: &str = include_str!("style.css");
const SCRIPT: &str = include_str!("view.js");

fn document(model: &Value) -> Result<(String, String)> {
    // All untrusted text enters through one inert JSON block. The browser only
    // permits the bundled script and stylesheet. No project markup is executed.
    let json = serde_json::to_string(model)?
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    let snapshot = digest(json.as_bytes());
    let hash = |asset: &str| STANDARD.encode(Sha256::digest(asset));
    let html = TEMPLATE
        .replace("{{script_hash}}", &hash(SCRIPT))
        .replace("{{style_hash}}", &hash(STYLE))
        .replace("{{snapshot}}", &snapshot)
        .replace("{{style}}", STYLE)
        .replace("{{script}}", SCRIPT)
        .replace("{{data}}", &json);
    Ok((snapshot, html))
}

fn destination(store: &Store, output: &Path) -> Result<(PathBuf, bool)> {
    let absolute = std::path::absolute(output)?;
    let parent = absolute
        .parent()
        .ok_or_else(|| Error::invalid("Expected an output file"))?
        .canonicalize()?;
    let name = absolute
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| Error::invalid("Expected a UTF-8 output filename"))?;
    let path = parent.join(name);
    ensure!(
        name.ends_with(".html") || name.ends_with(".htm"),
        "invalid",
        "Choose an .html or .htm file"
    );
    for component in absolute.components().chain(path.components()) {
        let part = component.as_os_str();
        ensure!(
            !part.eq_ignore_ascii_case(".git") && !part.eq_ignore_ascii_case(".engtrace"),
            "invalid",
            "Keep reports outside Git metadata and the trace register"
        );
    }
    let existing = match path.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.file_type().is_file(),
                "conflict",
                "Use a regular file for a report"
            );
            let mut prefix = [0; LEGACY_MARKER.len()];
            ensure!(
                fs::File::open(&path)?.read_exact(&mut prefix).is_ok()
                    && (prefix.starts_with(MARKER.as_bytes())
                        || prefix == LEGACY_MARKER.as_bytes()),
                "conflict",
                "This file is not an ETRA report"
            );
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    // On a case-insensitive volume a different final spelling can name
    // an existing controlled file. Check its actual path before replacing it.
    let target = existing.then(|| path.canonicalize()).transpose()?;
    if let Ok(relative) = target.as_ref().unwrap_or(&path).strip_prefix(&store.root) {
        let key = relative
            .to_str()
            .ok_or_else(|| Error::invalid("Expected a UTF-8 project path"))?;
        ensure!(
            !store.policy.controls(key)
                && !store
                    .records
                    .values()
                    .any(|r| r["hashes"].get(key).is_some()),
            "invalid",
            "Keep reports outside native inputs and controlled paths"
        );
    }
    Ok((path, existing))
}

fn write_file(path: &Path, existing: bool, html: &str) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    file.write_all(MARKER.as_bytes())?;
    file.write_all(html.as_bytes())?;
    file.as_file().sync_all()?;
    if existing {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|e| e.error)?;
    Ok(())
}

fn context(
    graph: &Graph,
    check: &Value,
    diagnostics: &[Value],
    bill: &Value,
    details: bool,
) -> Vec<Value> {
    let mut pins = Pins::new();
    // Keep purchasing and observation links out of the selected design graph.
    let built = &bill["built"];
    let parts: Pins = items(bill, "totals")
        .iter()
        .chain(items(built, "items"))
        .map(|r| text(r, "item"))
        .chain(
            items(bill, "lines")
                .iter()
                .flat_map(|r| names(r, "alternatives")),
        )
        .map(str::to_owned)
        .collect();
    pins.extend(built["pin"].as_str().map(str::to_owned));
    let offers: Pins = parts
        .iter()
        .flat_map(|p| [p.clone(), graph.price_basis(p).to_owned()])
        .collect();
    let mut counted = Vec::new();
    let mut equivalent = std::collections::BTreeMap::<_, Vec<_>>::new();
    if let Some(stock) = bill["stock"].as_str() {
        pins.insert(stock.into());
        let matches = bom::stock_matches(graph, &offers);
        for item in items(graph.spec(stock), "items") {
            let held = text(item, "item");
            let applicable = matches(item);
            if applicable.is_empty() {
                continue;
            }
            for part in applicable.into_iter().filter(|&p| p != held) {
                equivalent.entry(part).or_default().push(held);
            }
            pins.insert(held.into());
            counted.push(item);
        }
    }
    pins.extend(offers.iter().cloned());
    if let Some(config) = &graph.config {
        let selection = graph.spec(config);
        for pin in names(selection, "decisions") {
            pins.extend(names(graph.spec(pin), "options").map(str::to_owned));
        }
        if let Some(excluded) = selection["exclude"].as_object() {
            pins.extend(excluded.keys().cloned());
        }
    }
    for row in items(check, "challenges") {
        pins.insert(text(row, "pin").into());
        pins.insert(text(row, "target").into());
        for key in ["previous_selection", "previous_target"] {
            if let Some(pin) = row[key].as_str() {
                pins.insert(pin.into());
            }
        }
        pins.extend(names(row, "support").map(String::from));
    }
    for row in items(check, "pending_questions") {
        pins.insert(text(row, "pin").into());
    }
    for pin in &graph.active {
        if let Some(old) = graph.spec(pin)["replaces"].as_str() {
            pins.insert(old.into());
        }
    }
    for row in diagnostics
        .iter()
        .chain(items(check, "retests"))
        .chain(&graph.trial_questions)
    {
        pins.extend(names(row, "previous_targets").map(String::from));
        for key in [
            "pin",
            "current",
            "failure",
            "later_pass",
            "test",
            "other_subject",
            "together_in",
        ] {
            if let Some(pin) = row[key].as_str() {
                pins.insert(pin.into());
            }
        }
        for repeat in items(row, "rejected_retests") {
            if let Some(pin) = repeat["pin"].as_str() {
                pins.insert(pin.into());
            }
        }
    }
    // A repeat may change the procedure or the part number. Keep both
    // originals available for inspection outside the selection.
    let observed: Pins = pins
        .iter()
        .filter_map(|p| graph.store.specs.get(p))
        .filter(|s| s["kind"] == "evidence")
        .flat_map(|s| names(s, "subjects").chain(s["test"].as_str()))
        .map(str::to_owned)
        .collect();
    pins.extend(observed);
    pins.difference(&graph.active)
        .filter(|p| graph.store.records.contains_key(*p))
        .map(|p| {
            let mut node = if graph.spec(p)["kind"] == "part" {
                let mut offer = bom::offer(graph, p);
                let basis = graph.price_basis(p);
                if basis != p && parts.contains(p) {
                    offer["price_basis"] = json!(basis);
                }
                offer
            } else {
                graph.node(p)
            };
            if bill["stock"] == *p {
                node["items"] = json!(counted);
                if !equivalent.is_empty() {
                    node["equivalent_counts"] = json!(equivalent);
                }
            }
            if node["kind"] == "evidence" && graph.config.is_some() {
                node["evidence"] = graph.evidence_review(p, details);
            }
            node
        })
        .collect()
}

/// Keep the pinned order intact even if a newer offer cannot be priced.
fn repriced(graph: &Graph, bill: &Value) -> Value {
    let changed = items(bill, "totals").iter().any(|r| {
        let part = text(r, "item");
        graph.price_basis(part) != part
    });
    if !changed {
        return Value::Null;
    }
    bom::price_lines(graph, items(bill, "lines"), bill["stock"].as_str(), true)
        .unwrap_or_else(|e| json!({"error":e.diagnostic()}))
}

/// Preserve unmapped and omitted components, even when a bill cannot expand.
fn other_positions(graph: &Graph, bill: &Value) -> Value {
    let billed: std::collections::BTreeSet<_> = items(bill, "lines")
        .iter()
        .filter_map(|line| line["position"].as_str())
        .collect();
    let mut positions = json!({});
    for pin in &graph.active {
        if let Some(parts) = graph.spec(pin)["components"].as_object() {
            for (reference, component) in parts {
                let key = format!("{pin}:{reference}");
                if !billed.contains(key.as_str()) {
                    positions[&key] = electronics::position(graph, &key).unwrap_or_else(|_| {
                        json!({
                            "ref":reference,"pin":pin,"schematic":pin,"value":component["value"],
                            "pins":component["pins"],"title":null
                        })
                    });
                }
            }
        }
    }
    positions
}

impl Report {
    pub fn write(&self, store: &Store) -> Result<(Value, Vec<Value>)> {
        let (path, existing) = destination(store, &self.output)?;
        let mut findings = Vec::new();
        let mut graph = if self.config.is_some() {
            Graph::new(store, self.config.as_deref())?
        } else {
            Graph::working(store, &mut findings)?
        };
        let (mut check, mut diagnostics) = checks::check_graph(&graph, findings)?;
        if let Some(base) = &self.base {
            repository::history(store, base, &mut check, &mut diagnostics, self.incremental)?;
        }
        let mut branches = bom::Branches::new();
        let mut bill = Value::Null;
        let mut bill_error = Value::Null;
        let mut review = Value::Null;
        if let Some(pin) = &graph.config {
            review = graph.review_checked(self.evidence_details, &check)?;
            let requested = self.stock.is_some() || self.built.is_some();
            if requested || graph.active.iter().any(|p| graph.spec(p)["kind"] == "bom") {
                match bill_for(
                    &graph,
                    pin,
                    None,
                    self.stock.as_deref(),
                    self.built.as_deref(),
                    false,
                    Some(&mut branches),
                ) {
                    Ok(result) => bill = result,
                    Err(e) if !requested && !diagnostics.is_empty() => {
                        branches.clear();
                        bill_error = e.diagnostic();
                    }
                    Err(e) => return Err(e),
                }
            }
        } else {
            graph.active = names(&check, "pins").map(str::to_owned).collect();
        }
        let mut model = json!({
            "version":env!("CARGO_PKG_VERSION"),"project":store.policy.name,
            "configuration":graph.config,"graph":graph.query("graph",None)?,
            "related":context(&graph,&check,&diagnostics,&bill,self.evidence_details),"positions":other_positions(&graph,&bill),
            "check":check,"review":review,"diagnostics":diagnostics,
            "bill":bill,"branches":branches,"bill_error":bill_error,"repriced":repriced(&graph,&bill),
            "activity":self.activity.then(||activity::report(store)),
        });
        // The CLI retains the reviewer on each title correction. Omit the
        // field from every copy in a default export, including hidden data.
        if !self.evidence_details {
            for section in ["graph", "check", "review"] {
                if let Some(notes) = model[section]
                    .get_mut("clarifications")
                    .and_then(Value::as_array_mut)
                {
                    for note in notes {
                        note.as_object_mut().unwrap().remove("reviewer");
                    }
                }
            }
        }
        let (snapshot, html) = document(&model)?;
        write_file(&path, existing, &html)?;
        let data = json!({"path":self.output,"configuration":graph.config,"mode":check["mode"],
            "snapshot":snapshot,"records":graph.active.len(),"activity":self.activity,"evidence_details":self.evidence_details,
            "needs_review":items(&check,"needs_review").len(),"findings":diagnostics.len()});
        Ok((data, diagnostics))
    }
}
