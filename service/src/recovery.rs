mod authority;
mod backup;
mod exchange;
mod fs_io;
mod merge;
mod model;

use crate::Project;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

fn require_str<'a>(request: &'a Value, key: &str) -> Result<&'a str> {
    request
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("missing or empty {key}"))
}

fn optional_str<'a>(request: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match request.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(s.as_str())),
        Some(_) => bail!("invalid {key}"),
    }
}

fn optional_bool(request: &Value, key: &str, default: bool) -> Result<bool> {
    match request.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => bail!("invalid {key}"),
    }
}

fn check_allowed_fields(request: &Value, allowed: &[&str]) -> Result<()> {
    let obj = request.as_object().context("expected request object")?;
    for key in obj.keys() {
        ensure!(
            matches!(
                key.as_str(),
                "op" | "protocol"
                    | "project"
                    | "expected_authority_id"
                    | "expected_authority_generation"
            ) || allowed.contains(&key.as_str()),
            "unknown field: {key}"
        );
    }
    Ok(())
}

impl Project {
    #[allow(dead_code)]
    pub(crate) fn recovery_authority_info(&self) -> Result<Value> {
        authority::status_payload(&self.db)
    }

    pub(crate) fn recovery_api(&mut self, request: &Value) -> Result<Value> {
        ensure!(request.is_object(), "expected request object");
        if let Some(version) = request.get("protocol") {
            ensure!(version == 1, "unsupported protocol");
        }
        if let Some(project) = request.get("project") {
            ensure!(project == self.id(), "project mismatch");
        }
        authority::check_expected_authority(&self.db, request)?;

        let op = require_str(request, "op")?;
        match op {
            "recovery.status" => {
                check_allowed_fields(request, &[])?;
                authority::status_payload(&self.db)
            }
            "recovery.backup" => {
                check_allowed_fields(request, &["destination"])?;
                let destination = Path::new(require_str(request, "destination")?);
                backup::run_backup(self, destination)
            }
            "recovery.verify" => {
                check_allowed_fields(request, &["backup"])?;
                let target = optional_str(request, "backup")?.map(Path::new);
                backup::run_verify(self, target)
            }
            "recovery.restore" => {
                check_allowed_fields(request, &["backup", "destination"])?;
                let backup_dir = Path::new(require_str(request, "backup")?);
                let destination = Path::new(require_str(request, "destination")?);
                backup::run_restore(self, backup_dir, destination)
            }
            "recovery.export" => {
                check_allowed_fields(
                    request,
                    &[
                        "destination",
                        "checkpoint",
                        "proposal",
                        "checkpoints",
                        "include_ancestors",
                    ],
                )?;
                let destination = Path::new(require_str(request, "destination")?);
                let include_ancestors = optional_bool(request, "include_ancestors", true)?;
                let checkpoint = optional_str(request, "checkpoint")?;
                let proposal = optional_str(request, "proposal")?;
                let checkpoints = match request.get("checkpoints") {
                    None | Some(Value::Null) => None,
                    Some(Value::Array(items)) => {
                        let mut list = Vec::with_capacity(items.len());
                        for item in items {
                            let s = item
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .context("invalid checkpoint in checkpoints array")?;
                            list.push(s);
                        }
                        Some(list)
                    }
                    Some(_) => bail!("invalid checkpoints"),
                };
                let selector = match (checkpoint, proposal, checkpoints) {
                    (Some(cp), None, None) => exchange::ExportSelector::Checkpoint(cp),
                    (None, Some(prop), None) => exchange::ExportSelector::Proposal(prop),
                    (None, None, Some(list)) => exchange::ExportSelector::Checkpoints(list),
                    (None, None, None) => {
                        bail!("specify exactly one of checkpoint, proposal or checkpoints")
                    }
                    _ => bail!("specify only one of checkpoint, proposal or checkpoints"),
                };
                exchange::run_export(self, destination, selector, include_ancestors)
            }
            "recovery.import" => {
                check_allowed_fields(
                    request,
                    &[
                        "package",
                        "proposal",
                        "request_id",
                        "expected",
                        "checkpoint",
                        "base",
                    ],
                )?;
                let params = exchange::ImportParams {
                    package: Path::new(require_str(request, "package")?),
                    proposal: require_str(request, "proposal")?,
                    request_id: require_str(request, "request_id")?,
                    expected: optional_str(request, "expected")?,
                    checkpoint: optional_str(request, "checkpoint")?,
                    base: optional_str(request, "base")?,
                };
                exchange::run_import(self, params)
            }
            "recovery.merge" => {
                check_allowed_fields(
                    request,
                    &[
                        "base",
                        "ours",
                        "theirs",
                        "proposal",
                        "request_id",
                        "expected",
                        "dry_run",
                        "resolutions",
                    ],
                )?;
                let mut resolutions = BTreeMap::new();
                if let Some(val) = request.get("resolutions")
                    && !val.is_null()
                {
                    let map = val
                        .as_object()
                        .context("resolutions must be an object mapping path to choice")?;
                    for (path, choice_val) in map {
                        let choice_str = choice_val
                            .as_str()
                            .with_context(|| format!("invalid resolution choice for {path}"))?;
                        resolutions
                            .insert(path.clone(), merge::ResolutionChoice::parse(choice_str)?);
                    }
                }
                let params = merge::MergeParams {
                    base: optional_str(request, "base")?,
                    ours: require_str(request, "ours")?,
                    theirs: require_str(request, "theirs")?,
                    proposal: optional_str(request, "proposal")?,
                    request_id: optional_str(request, "request_id")?,
                    expected: optional_str(request, "expected")?,
                    dry_run: optional_bool(request, "dry_run", false)?,
                    resolutions,
                };
                merge::run_merge(self, params)
            }
            _ => bail!("unsupported recovery operation: {op}"),
        }
    }
}
