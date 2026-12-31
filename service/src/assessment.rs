//! Adapt exact retained selections to the pure engineering evaluator.
use crate::api::{by_path, fields, text};
use crate::{Project, engineering, tree};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

const MODEL: &str = "etra.json";
const MAX_MODEL_SIZE: u64 = 2 * 1024 * 1024;

impl Project {
    /// Compare a retained bill with a separate stock authority chosen by the owner.
    pub fn current_bill(&self, checkpoint: &str, stock: &Project) -> Result<Value> {
        let selection = self.show(checkpoint)?;
        let input = self
            .engineering_input(&selection)?
            .context("missing etra.json")?;
        let mut report = stock.reconcile_bill(self.id(), &input)?;
        report["project"] = json!(self.id());
        report["checkpoint"] = selection["checkpoint"].clone();
        report["manifest"] = selection["manifest"].clone();
        Ok(report)
    }

    pub(crate) fn assess_checkpoint(&self, request: &Value) -> Result<Value> {
        fields(request, &["checkpoint", "previous"])?;
        let current = self.show(text(request, "checkpoint")?)?;
        let previous = request
            .get("previous")
            .map(|_| self.show(text(request, "previous")?))
            .transpose()?;

        let mut missing = Vec::new();
        let mut report = if let Some(mut input) = self.engineering_input(&current)? {
            if let Some(prior) = &previous {
                if let Some(snapshot) = self.engineering_input(prior)? {
                    input["previous"] = snapshot;
                } else {
                    missing.push(&prior["checkpoint"]);
                }
            }
            engineering::evaluate(&input)?
        } else {
            missing.push(&current["checkpoint"]);
            json!({"schema":"etra.engineering-report/1", "physical_credit":false,
                "findings":[], "uncovered":[], "checks":{}, "impact":[]})
        };

        report["checkpoint"] = current["checkpoint"].clone();
        report["manifest"] = current["manifest"].clone();
        report["previous"] = request["previous"].clone();
        report["previous_manifest"] = json!(previous.as_ref().map(|p| &p["manifest"]));
        report["revision"] = json!(self.api_revision()?);
        report["coverage"] = json!(if missing.is_empty() {
            "advisory"
        } else {
            "missing_input"
        });
        for checkpoint in missing {
            let reason = format!(
                "Missing root etra.json at checkpoint {checkpoint}. No model comparison is available."
            );
            report["uncovered"].as_array_mut().context("missing coverage")?.push(
                json!({"subject": "file:etra.json","mode":"all","reason":reason,"checkpoint":checkpoint}));
            report["findings"].as_array_mut().context("missing findings")?.push(
                json!({"severity":"warning","subject":"file:etra.json","title":"Missing etra.json","reason":reason}));
        }
        Ok(report)
    }

    pub(crate) fn engineering_input(&self, selection: &Value) -> Result<Option<Value>> {
        let entries = by_path(selection)?;
        let Some(model) = entries.get(MODEL).filter(|e| e["kind"] == "file") else {
            return Ok(None);
        };
        let size = model["size"].as_u64().context("missing etra.json size")?;
        ensure!(
            size <= MAX_MODEL_SIZE,
            "etra.json too large (maximum 2 MiB)"
        );
        let mut bytes = Vec::new();
        tree::read_object(&self.root, text(model, "sha256")?, size, &mut bytes)
            .context("cannot verify etra.json")?;
        let document: Value = serde_json::from_slice(&bytes).context("invalid etra.json")?;
        // A Value has already lost duplicate project IDs. Check the original JSON as well.
        let ambiguous: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM json_tree(?) WHERE typeof(key)='text'
             GROUP BY parent, key HAVING count(*) > 1)",
            [std::str::from_utf8(&bytes)?],
            |row| row.get(0),
        )?;
        ensure!(!ambiguous, "duplicate key in etra.json");

        let mut files = serde_json::Map::new();
        for (path, entry) in entries {
            if entry["kind"] != "file" {
                continue;
            }
            if path != MODEL {
                tree::read_object(
                    &self.root,
                    text(entry, "sha256")?,
                    entry["size"].as_u64().context("missing size")?,
                    std::io::sink(),
                )
                .with_context(|| format!("cannot verify {path:?}"))?;
            }
            files.insert(path.to_owned(), entry["sha256"].clone());
        }
        Ok(Some(json!({"document":document,"files":files})))
    }
}
