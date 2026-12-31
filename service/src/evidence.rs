//! Read-only replay. A method file is a candidate, never a grant of authority.
mod method;

use crate::api::{fields, text};
use crate::{Project, tree};
use anyhow::{Context, Result, bail, ensure};
use method::{Method, Run};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Evidence = BTreeMap<&'static str, Vec<Run>>;

#[derive(Default)]
struct Concerns {
    direct: Vec<Value>,
    related: Vec<Value>,
    incomplete: bool,
}

impl Concerns {
    fn challenged(&self) -> bool {
        !self.direct.is_empty() || !self.related.is_empty()
    }
}

// Resolve project names exclusively against the verified manifest. Only the object
// reader opens a file. A project string is never appended to a host path.
struct Selection<'a> {
    project: &'a Project,
    checkpoint: &'a Value,
    files: BTreeMap<&'a str, &'a Value>,
}

impl<'a> Selection<'a> {
    fn new(project: &'a Project, checkpoint: &'a Value) -> Result<Self> {
        let mut files = crate::api::by_path(checkpoint)?;
        files.retain(|_, entry| entry["kind"] == "file");
        Ok(Self {
            project,
            checkpoint,
            files,
        })
    }

    fn read(&self, path: &str, output: impl std::io::Write) -> Result<()> {
        let entry = self
            .files
            .get(path)
            .with_context(|| format!("missing file {path:?}"))?;
        tree::read_object(
            &self.project.root,
            text(entry, "sha256")?,
            entry["size"].as_u64().context("missing size")?,
            output,
        )
        .with_context(|| format!("cannot verify {path:?}"))
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        if let Some(entry) = self.files.get(path) {
            ensure!(
                entry["size"].as_u64().is_some_and(|n| n <= 2 * 1024 * 1024),
                "evidence file too large"
            );
        }
        self.read(path, &mut data)?;
        Ok(data)
    }

    fn source(&self, prefix: &str) -> Result<String> {
        let source = String::from_utf8(self.bytes(&format!("{prefix}/source.txt"))?)?;
        ensure!(!source.trim().is_empty(), "empty controlling source");
        Ok(source)
    }

    fn samples(&self, prefix: &str) -> Result<(Evidence, Value)> {
        let mut raw = BTreeMap::new();
        let mut artifacts = json!({});
        for name in ["observations", "reference", "counterexample"] {
            let path = format!("{prefix}/{name}.json");
            if name != "observations" && !self.files.contains_key(path.as_str()) {
                continue;
            }
            let mut runs: Vec<Run> = serde_json::from_slice(&self.bytes(&path)?)
                .with_context(|| format!("invalid {path}"))?;
            for run in &mut runs {
                run.validate()?;
            }
            raw.insert(name, runs);
            artifacts[name] = self.files[path.as_str()].clone();
        }
        artifacts["source"] = self.files[format!("{prefix}/source.txt").as_str()].clone();
        Ok((raw, artifacts))
    }

    fn inputs<'b>(
        &self,
        paths: impl Iterator<Item = &'b str>,
    ) -> Result<BTreeMap<&'b str, &'a str>> {
        let mut files = BTreeMap::new();
        for path in paths {
            if let Some(entry) = self.files.get(path)
                && !files.contains_key(path)
            {
                self.read(path, std::io::sink())?;
                files.insert(path, text(entry, "sha256")?);
            }
        }
        Ok(files)
    }

    fn evaluate(&self, prefix: &str, basis: &Selection<'_>, raw: &Evidence) -> Result<Value> {
        let path = format!("{prefix}/method.json");
        let method: Method =
            serde_json::from_slice(&self.bytes(&path)?).context("invalid method")?;
        method.validate()?;
        let files = basis.inputs(method.paths())?;
        let mut report = json!({
            "checkpoint": self.checkpoint["checkpoint"], "manifest":self.checkpoint["manifest"],
            "artifact":self.files[path.as_str()], "method":method, "inputs":files,
            "source":self.files[format!("{prefix}/source.txt").as_str()],
            "tested_checkpoint":basis.checkpoint["checkpoint"]
        });
        for (name, runs) in raw {
            report[*name] = method.evaluate(runs, &files)?;
        }
        report["counterexample_gaps"] = method.counterexample_gaps(&report["counterexample"])?;
        Ok(report)
    }

    fn concerns(&self, status: &Value, claims: &[&str], blind: bool) -> Result<Concerns> {
        // Only compare like artifacts at the same claim path. Neither a shared
        // subject nor an identical file under another claim is a match.
        let mut artifacts = BTreeMap::new();
        for claim in claims {
            for name in ["observations.json", "method.json", "source.txt"] {
                let path = format!("evidence/{claim}/{name}");
                if let Some(entry) = self.files.get(path.as_str()) {
                    artifacts.insert(path, &entry["sha256"]);
                }
            }
        }
        let mut issues = Concerns::default();
        let mut matches = BTreeMap::new();
        for item in status["concerns"]
            .as_array()
            .context("missing owner concerns")?
        {
            let mut summary = json!({"id":item["id"],"pending":item["pending"]});
            let Some(manifest) = item["manifest"]
                .as_str()
                .filter(|m| *m != self.checkpoint["manifest"])
            else {
                if !blind {
                    for key in ["checkpoint", "text", "reason", "revision"] {
                        summary[key] = item[key].clone();
                    }
                }
                issues.direct.push(summary);
                continue;
            };
            if artifacts.is_empty() {
                continue;
            }
            // One lookup per distinct manifest, regardless of report count.
            let shared = matches.entry(manifest).or_insert_with(|| {
                let prior = self.project.show(item["checkpoint"].as_str()?).ok()?;
                if prior["manifest"] != manifest {
                    return None;
                }
                let files = crate::api::by_path(&prior).ok()?;
                Some(artifacts.iter().any(|(path, digest)| {
                    files
                        .get(path.as_str())
                        .is_some_and(|entry| entry["sha256"] == **digest)
                }))
            });
            match shared {
                Some(true) => issues.related.push(summary),
                Some(false) => (),
                None => issues.incomplete = true,
            }
        }
        Ok(issues)
    }
}

fn predictions<'a>(method: &'a Value, field: &str) -> Vec<(usize, &'a Value)> {
    method[field]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, rule)| rule.get("prediction").map(|p| (i, p)))
        .collect()
}

// A local replay can disqualify a method. It cannot establish independent
// authorship, control the collection of physical data, or adopt policy.
fn qualification(report: &Value, raw: &Evidence) -> Value {
    let mut reasons = vec!["independent review unavailable"];
    let mut seen = BTreeSet::new();
    let duplicate = raw.values().flatten().any(|run| !seen.insert(&run.record));
    if report["changes"]
        .as_array()
        .is_some_and(|fields| !fields.is_empty())
    {
        reasons.push("method or source changed");
        if ["controls", "criteria"].iter().any(|field| {
            predictions(&report["baseline"]["method"], field)
                != predictions(&report["proposed"]["method"], field)
        }) {
            reasons.push("prediction changed");
        }
    }
    if [report, &report["proposed"]].iter().any(|view| {
        view["related_concerns"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    }) {
        reasons.push("related concern");
    }
    if report["related_concerns_incomplete"] == true
        || report["proposed"]["related_concerns_incomplete"] == true
    {
        reasons.push("related concerns unavailable");
    }
    if ["baseline", "proposed"].iter().any(|view| {
        ["observations", "reference", "counterexample"]
            .iter()
            .any(|set| report[*view][*set]["outside_runs"].as_u64().unwrap_or(0) > 0)
    }) {
        reasons.push("runs outside declared modes");
    }
    if duplicate {
        reasons.push("duplicate evidence");
    }
    if !report["concerns"].as_array().is_some_and(Vec::is_empty) {
        reasons.push("open concern");
    }
    if report["proposed"]["concerns"]
        .as_array()
        .is_some_and(|items| !items.is_empty())
    {
        reasons.push("proposed method challenged");
    }
    for key in ["baseline", "proposed"] {
        let Some(result) = report.get(key) else {
            continue;
        };
        if result["reference"]["criterion"] != "met" {
            reasons.push(if key == "baseline" {
                "baseline reference not demonstrated"
            } else {
                "proposed reference not demonstrated"
            });
        }
        if result["counterexample"]["criterion"] != "violated" {
            reasons.push(if key == "baseline" {
                "baseline counterexample not detected"
            } else {
                "proposed counterexample not detected"
            });
        } else if result["counterexample_gaps"]
            .as_object()
            .is_some_and(|gaps| !gaps.is_empty())
        {
            reasons.push(if key == "baseline" {
                "baseline counterexample coverage incomplete"
            } else {
                "proposed counterexample coverage incomplete"
            });
        }
    }
    json!({
        "qualified":false, "reasons":reasons,
        "independence":{"authorship":"unverified","method":"same evaluator","evidence":if duplicate {"duplicate"} else {"unverified"}}
    })
}

impl Project {
    /// Add to owner status without evaluating project-controlled files on open.
    pub(crate) fn evidence_status(&self, status: &Value) -> Result<Value> {
        let Some(checkpoint) = status["intent"].as_str() else {
            return Ok(json!({"checkpoint":null,"claims":[],"physical_credit":false}));
        };
        Ok(self
            .selected_evidence(status, checkpoint)
            .unwrap_or_else(|error| {
                json!({"checkpoint":checkpoint, "verification":"unavailable",
                   "error":error.to_string(), "physical_credit":false})
            }))
    }

    fn selected_evidence(&self, status: &Value, checkpoint: &str) -> Result<Value> {
        let manifest = self.show(checkpoint)?;
        let selection = Selection::new(self, &manifest)?;
        let methods: BTreeMap<_, _> = selection
            .files
            .iter()
            .filter_map(|(path, entry)| {
                let id = path
                    .strip_prefix("evidence/")?
                    .strip_suffix("/method.json")?;
                (!id.contains('/')).then_some((id, &entry["sha256"]))
            })
            .collect();
        let claims: Vec<_> = methods.keys().copied().collect();
        let issues = selection.concerns(status, &claims, true)?;
        Ok(json!({
            "checkpoint":checkpoint, "claims":claims, "related_concerns":issues.related,
            "related_concerns_incomplete":issues.incomplete,
            "method_sha256":methods, "challenged":issues.challenged(), "physical_credit":false
        }))
    }

    pub(crate) fn evidence_api(&mut self, request: &Value) -> Result<Value> {
        let op = text(request, "op")?;
        match op {
            "evidence.assess" | "evidence.packet" => fields(request, &["checkpoint", "claim"])?,
            "evidence.compare" => fields(request, &["checkpoint", "claim", "proposed"])?,
            _ => bail!("unsupported evidence operation: {op}"),
        }
        let claim = text(request, "claim")?;
        ensure!(
            !claim.contains(['/', '\\', '\0']) && !matches!(claim, "." | ".."),
            "invalid claim"
        );
        let prefix = format!("evidence/{claim}");
        let checkpoint = text(request, "checkpoint")?;
        let manifest = self.show(checkpoint)?;
        let basis = Selection::new(self, &manifest)?;
        let source = basis.source(&prefix)?;
        let (raw, artifacts) = basis.samples(&prefix)?;
        let status = self.overview()?;
        let issues = basis.concerns(&status, &[claim], op == "evidence.packet")?;
        let reliance = if issues.challenged() {
            "challenged"
        } else if status["intent"].is_null() {
            "unselected"
        } else if status["intent"] != checkpoint {
            "stale"
        } else {
            "unqualified"
        };
        let mut report = json!({
            "checkpoint":checkpoint,"manifest":manifest["manifest"],"claim":claim,
            "revision":status["revision"],"concerns":issues.direct,
            "related_concerns":issues.related,"related_concerns_incomplete":issues.incomplete,
            "reliance":reliance,"policy":"etra.method/1","physical_credit":false,
            "source":source,"artifacts":artifacts,"raw":raw
        });
        if op == "evidence.packet" {
            report["retained_inputs"] =
                json!(basis.inputs(raw.values().flatten().flat_map(Run::paths))?);
            return Ok(report);
        }

        report["intent"] = status["intent"].clone();
        report["baseline"] = basis.evaluate(&prefix, &basis, &raw)?;
        if op == "evidence.compare" {
            let next = self.show(text(request, "proposed")?)?;
            let proposal = Selection::new(self, &next)?;
            report["proposed_source"] = json!(proposal.source(&prefix)?);
            report["proposed"] = proposal.evaluate(&prefix, &basis, &raw)?;
            let issues = proposal.concerns(&status, &[claim], false)?;
            report["proposed"]["concerns"] = Value::Array(issues.direct);
            report["proposed"]["related_concerns"] = Value::Array(issues.related);
            report["proposed"]["related_concerns_incomplete"] = json!(issues.incomplete);
            let before = &report["baseline"]["method"];
            let after = &report["proposed"]["method"];
            let mut changes: Vec<_> = before
                .as_object()
                .context("missing method")?
                .keys()
                .filter(|key| before[*key] != after[*key])
                .map(String::as_str)
                .collect();
            if report["source"] != report["proposed_source"] {
                changes.push("source");
            }
            report["changes"] = json!(changes);
        }
        report["qualification"] = qualification(&report, &raw);
        Ok(report)
    }
}
