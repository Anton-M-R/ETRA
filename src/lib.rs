//! Engineering Trace record format and project operations.

pub mod activity;
pub mod bom;
pub mod checks;
pub mod electronics;
pub mod error;
pub mod evidence;
pub mod fields;
pub mod graph;
pub mod json;
pub mod kicad;
pub mod materials;
pub mod model;
pub mod repin;
pub mod repository;
pub mod sources;
pub mod store;

use crate::error::{Error, Result, ensure};
use crate::fields::{names, text};
use crate::graph::Graph;
use crate::store::Store;
use serde_json::Value;

/// Expand a BOM or a configuration with exactly one BOM root.
pub fn bill(
    store: &Store,
    key: &str,
    variant: Option<&str>,
    stock: Option<&str>,
    built: Option<&str>,
    reprice: bool,
) -> Result<Value> {
    let pin = store.resolve(key)?;
    let spec = &store.specs[&pin];
    let (config, root, variant) = match text(spec, "kind") {
        "bom" => (None, pin.as_str(), variant),
        "configuration" => {
            ensure!(
                variant.is_none(),
                "invalid",
                "The configuration selects the variant"
            );
            let roots: Vec<_> = names(spec, "roots")
                .filter(|p| store.specs[*p]["kind"] == "bom")
                .collect();
            ensure!(
                roots.len() == 1,
                "bom-root",
                "Select one root BOM in the configuration"
            );
            (Some(pin.as_str()), roots[0], spec["variant"].as_str())
        }
        _ => return Err(Error::invalid("Choose a BOM or configuration")),
    };
    let observation = |key: &str, kind: &str| -> Result<String> {
        let pin = store.resolve(key)?;
        ensure!(
            store.specs[&pin]["kind"] == kind,
            "invalid",
            "Expected a {kind} observation"
        );
        Ok(pin)
    };
    let stock = stock.map(|s| observation(s, "stock")).transpose()?;
    let built = built.map(|s| observation(s, "build")).transpose()?;
    let graph = Graph::new(store, config)?;
    bom::bill(
        &graph,
        root,
        variant,
        stock.as_deref(),
        built.as_deref(),
        reprice,
    )
}

pub mod releases;
pub mod runner;
