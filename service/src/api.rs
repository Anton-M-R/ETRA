use crate::Project;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn text<'a>(request: &'a Value, key: &str) -> Result<&'a str> {
    request[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("missing or empty {key}"))
}

pub(crate) fn fields(request: &Value, allowed: &[&str]) -> Result<()> {
    for key in request
        .as_object()
        .context("expected request object")?
        .keys()
    {
        ensure!(
            matches!(key.as_str(), "op" | "protocol" | "project")
                || allowed.contains(&key.as_str()),
            "unknown field: {key}"
        );
    }
    Ok(())
}

impl Project {
    /// Run one local owner operation. Never forward a worker request to this entry point.
    pub fn api(&mut self, request: &Value) -> Result<Value> {
        ensure!(request.is_object(), "expected request object");
        if let Some(version) = request.get("protocol") {
            ensure!(version == 1, "unsupported protocol");
        }
        if let Some(project) = request.get("project") {
            ensure!(project == self.id(), "project mismatch");
        }
        let mut response = match text(request, "op")? {
            "status" => {
                fields(request, &[])?;
                let mut status = self.status()?;
                status["evidence"] = self.evidence_status(&status)?;
                status
            }
            "overview" => {
                fields(request, &[])?;
                self.overview()?
            }
            "compare" => {
                fields(request, &["left", "right"])?;
                self.compare(text(request, "left")?, text(request, "right")?)?
            }
            "goal" | "select" | "pause" | "undo" | "observe" | "resolve" | "check" | "release" => {
                self.decide(request)?
            }
            op if op.starts_with("agent.") => self.agent_api(request)?,
            op if op.starts_with("evidence.") => self.evidence_api(request)?,
            op if op.starts_with("library.") => self.library_api(request)?,
            op if op.starts_with("manufacturing.") => self.manufacturing_api(request)?,
            op if op.starts_with("native.") => self.native_api(request)?,
            op if op.starts_with("recovery.") => self.recovery_api(request)?,
            "engineering" => self.assess_checkpoint(request)?,
            op => bail!("unsupported operation: {op}"),
        };
        response["project"] = json!(self.id());
        response["protocol"] = json!(1);
        Ok(response)
    }

    pub(crate) fn api_revision(&self) -> Result<i64> {
        if !self.db.table_exists(None, "api_clock")? {
            return Ok(0);
        }
        Ok(self.db.query_row(
            "SELECT coalesce(max(revision), 0) FROM api_clock",
            [],
            |r| r.get(0),
        )?)
    }

    /// Call inside the transaction that changes the state visible to a decision.
    pub(crate) fn bump_revision(&self) -> Result<()> {
        ensure!(!self.db.is_autocommit(), "revision requires a transaction");
        if !self.db.table_exists(None, "api_clock")? {
            self.db.execute_batch(include_str!("schema.sql"))?;
        }
        self.db.execute(
            "INSERT INTO api_clock VALUES (1, 1)
             ON CONFLICT(singleton) DO UPDATE SET revision=revision+1",
            [],
        )?;
        Ok(())
    }

    fn compare(&self, left: &str, right: &str) -> Result<Value> {
        let a = self.show(left)?;
        let b = self.show(right)?;
        let before = by_path(&a)?;
        let after = by_path(&b)?;
        let mut changes = Vec::new();
        for path in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
            let from = before.get(path);
            let to = after.get(path);
            let kind = match (from, to) {
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                _ if from == to => continue,
                _ => "modified",
            };
            changes.push(json!({"path":path, "kind":kind, "before":from, "after":to}));
        }
        Ok(json!({"revision":self.api_revision()?, "left":left, "right":right, "changes":changes}))
    }
}

pub(crate) fn by_path(manifest: &Value) -> Result<BTreeMap<&str, &Value>> {
    let mut index = BTreeMap::new();
    for entry in manifest["entries"].as_array().context("missing entries")? {
        let path = entry["path"].as_str().context("missing path")?;
        ensure!(
            index.insert(path, entry).is_none(),
            "duplicate manifest path"
        );
    }
    Ok(index)
}
