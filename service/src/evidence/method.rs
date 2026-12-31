//! Comparison of recorded integer intervals in the method's exact units.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Bounds = [i64; 2];
const MAX_COMPARISONS: usize = 65_536;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Method {
    schema: String,
    scope: String,
    subject: String,
    specimen: String,
    inputs: Vec<String>,
    modes: Vec<String>,
    repeats: u32,
    conditions: String,
    tool: String,
    environment: String,
    settings: String,
    controls: Vec<Rule>,
    criteria: Vec<Rule>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<String>,
    signal: String,
    point: String,
    unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    lower: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    upper: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prediction: Option<Bounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtract: Option<Pair>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    signal: String,
    point: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    #[serde(skip)]
    pub(super) record: String,
    trial: String,
    specimen: String,
    at: String,
    mode: String,
    conditions: String,
    status: String,
    tool: String,
    environment: String,
    settings: String,
    inputs: Vec<Input>,
    unobserved: Vec<String>,
    readings: Vec<Reading>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    path: String,
    sha256: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reading {
    signal: String,
    point: String,
    unit: String,
    bounds: Bounds,
}

fn filled(values: &[&str]) -> bool {
    values.iter().all(|s| !s.trim().is_empty())
}

impl Run {
    pub(super) fn validate(&mut self) -> Result<()> {
        ensure!(filled(&[&self.trial, &self.mode]), "missing trial or mode");
        let mut points = BTreeSet::new();
        for r in &self.readings {
            ensure!(r.bounds[0] <= r.bounds[1], "reversed bounds");
            ensure!(points.insert((&r.signal, &r.point)), "duplicate reading");
        }
        let mut paths = BTreeSet::new();
        ensure!(
            self.inputs.iter().all(|i| paths.insert(&i.path)),
            "duplicate run input"
        );
        // A different trial label cannot make the same recorded sample independent.
        let mut sample = serde_json::to_value(&*self)?;
        sample["trial"] = Value::Null;
        self.record = crate::digest(&serde_json::to_vec(&sample)?);
        Ok(())
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        self.inputs.iter().map(|input| input.path.as_str())
    }

    fn reading(&self, signal: &str, point: &str, unit: &str) -> Option<Bounds> {
        self.readings
            .iter()
            .find(|r| r.signal == signal && r.point == point && r.unit == unit)
            .map(|r| r.bounds)
    }
}

// Group samples that share either a trial ID or a recording. Follow both
// links so reordering or renaming a copy cannot split one trial into two.
fn distinct_trials(samples: Vec<&Run>) -> usize {
    let mut trials = BTreeMap::<_, Vec<_>>::new();
    let mut records = BTreeMap::<_, Vec<_>>::new();
    for sample in samples {
        trials
            .entry(&sample.trial)
            .or_default()
            .push(&sample.record);
        records
            .entry(&sample.record)
            .or_default()
            .push(&sample.trial);
    }
    let mut count = 0;
    while let Some((_, mut pending)) = trials.pop_first() {
        count += 1;
        while let Some(record) = pending.pop() {
            for trial in records.remove(record).unwrap_or_default() {
                if let Some(other) = trials.remove(trial) {
                    pending.extend(other);
                }
            }
        }
    }
    count
}

impl Rule {
    fn applies(&self, mode: &str) -> bool {
        self.mode.as_deref().is_none_or(|m| m == mode)
    }

    fn bounds(&self, run: &Run) -> Option<Bounds> {
        let [lo, hi] = run.reading(&self.signal, &self.point, &self.unit)?;
        match &self.subtract {
            None => Some([lo, hi]),
            Some(pair) => {
                let [a, b] = run.reading(&pair.signal, &pair.point, &self.unit)?;
                Some([lo.checked_sub(b)?, hi.checked_sub(a)?])
            }
        }
    }

    fn compare(&self, run: &Run) -> Value {
        let bounds = self.bounds(run);
        let mut criterion = "inconclusive";
        let mut agreement = "unchecked";
        if let Some([lo, hi]) = bounds {
            if self.lower.is_some_and(|x| hi < x) || self.upper.is_some_and(|x| lo > x) {
                criterion = "violated";
            } else if self.lower.is_none_or(|x| lo >= x) && self.upper.is_none_or(|x| hi <= x) {
                criterion = "met";
            }
            if let Some([a, b]) = self.prediction {
                agreement = if hi < a || lo > b {
                    "contradicted"
                } else if lo >= a && hi <= b {
                    "agrees"
                } else {
                    "inconclusive"
                };
            }
        }
        json!({"bounds":bounds,"relative":self.subtract.is_some(),"criterion":criterion,"agreement":agreement})
    }
}

impl Method {
    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.subject.as_str()).chain(self.inputs.iter().map(String::as_str))
    }

    pub(super) fn validate(&self) -> Result<()> {
        ensure!(self.schema == "etra.method/1", "unknown method schema");
        ensure!(
            filled(&[
                &self.scope,
                &self.subject,
                &self.specimen,
                &self.conditions,
                &self.tool,
                &self.environment,
                &self.settings
            ]),
            "missing method context"
        );
        ensure!(
            !self.modes.is_empty() && self.repeats > 0 && !self.criteria.is_empty(),
            "empty obligation"
        );
        let mut modes = BTreeSet::new();
        ensure!(
            self.modes
                .iter()
                .all(|m| !m.trim().is_empty() && modes.insert(m)),
            "invalid or duplicate mode"
        );
        let mut paths = BTreeSet::new();
        ensure!(
            self.paths()
                .all(|p| !p.trim().is_empty() && paths.insert(p)),
            "invalid or duplicate input"
        );
        let covered: BTreeSet<_> = self
            .criteria
            .iter()
            .map(|rule| rule.mode.as_ref())
            .collect();
        ensure!(
            covered.contains(&None) || self.modes.iter().all(|m| covered.contains(&Some(m))),
            "mode without a criterion"
        );
        for rule in self.controls.iter().chain(&self.criteria) {
            ensure!(
                rule.mode.as_ref().is_none_or(|m| modes.contains(m)),
                "rule for an undeclared mode"
            );
            ensure!(
                filled(&[&rule.signal, &rule.point, &rule.unit]),
                "missing signal, point or unit"
            );
            ensure!(
                rule.lower.is_some() || rule.upper.is_some(),
                "unbounded criterion"
            );
            ensure!(
                rule.lower.zip(rule.upper).is_none_or(|(a, b)| a <= b)
                    && rule.prediction.is_none_or(|[a, b]| a <= b),
                "reversed limits"
            );
            if let Some(pair) = &rule.subtract {
                ensure!(
                    filled(&[&pair.signal, &pair.point])
                        && (pair.signal != rule.signal || pair.point != rule.point),
                    "invalid reference reading"
                );
            }
        }
        Ok(())
    }

    fn trial(&self, run: &Run, files: &BTreeMap<&str, &str>) -> Value {
        let compare = |rules: &[Rule]| {
            rules
                .iter()
                .enumerate()
                .filter(|(_, r)| r.applies(&run.mode))
                .map(|(index, rule)| {
                    let mut result = rule.compare(run);
                    result["rule"] = json!(index);
                    result
                })
                .collect::<Vec<_>>()
        };
        let controls = compare(&self.controls);
        let mut criteria = compare(&self.criteria);
        let matches = |required: &str, observed: &str| {
            required == observed && !observed.trim().eq_ignore_ascii_case("unknown")
        };
        let in_scope = self.modes.contains(&run.mode);
        let checks = [
            (in_scope, "mode"),
            (matches(&self.specimen, &run.specimen), "specimen"),
            (crate::engineering::timestamp(&run.at).is_ok(), "time"),
            (matches(&self.conditions, &run.conditions), "conditions"),
            (matches(&self.tool, &run.tool), "tool"),
            (matches(&self.settings, &run.settings), "settings"),
            (matches(&self.environment, &run.environment), "environment"),
            (run.status == "completed", "termination"),
            (run.unobserved.is_empty(), "unobserved inputs"),
            (
                files.len() == self.inputs.len() + 1
                    && files.len() == run.inputs.len()
                    && run
                        .inputs
                        .iter()
                        .all(|i| files.get(i.path.as_str()) == Some(&i.sha256.as_str())),
                "input bindings",
            ),
            (
                controls.iter().all(|r| r["criterion"] == "met"),
                "required controls",
            ),
            (
                criteria.iter().all(|r| !r["bounds"].is_null()),
                "reading, unit, point or range",
            ),
        ];
        let gaps: Vec<_> = checks
            .into_iter()
            .filter_map(|(ok, gap)| (!ok).then_some(gap))
            .collect();
        let (applicability, criterion, agreement) = if !in_scope {
            ("outside", "unchecked", "unchecked")
        } else if !gaps.is_empty() {
            ("unknown", "inconclusive", "unchecked")
        } else {
            let criterion = if criteria.iter().any(|r| r["criterion"] == "violated") {
                "violated"
            } else if criteria.iter().all(|r| r["criterion"] == "met") {
                "met"
            } else {
                "inconclusive"
            };
            let agreement = ["contradicted", "inconclusive", "agrees"]
                .into_iter()
                .find(|a| criteria.iter().any(|r| r["agreement"] == *a))
                .unwrap_or("unchecked");
            ("applicable", criterion, agreement)
        };
        if applicability != "applicable" {
            for result in &mut criteria {
                result["criterion"] = json!("unchecked");
                result["agreement"] = json!("unchecked");
            }
        }
        json!({"trial":run.trial,"mode":run.mode,"applicability":applicability,"agreement":agreement,
            "criterion":criterion,"gaps":gaps,"controls":controls,"criteria":criteria})
    }

    // A counterexample can disprove one criterion while leaving all the others untested.
    pub(super) fn counterexample_gaps(&self, counterexample: &Value) -> Result<Value> {
        ensure!(
            self.modes.len().saturating_mul(self.criteria.len()) <= MAX_COMPARISONS,
            "comparison too large"
        );
        let mut missing = BTreeMap::new();
        for mode in &self.modes {
            let rules = self
                .criteria
                .iter()
                .enumerate()
                .filter_map(|(i, rule)| rule.applies(mode).then_some(i))
                .collect::<BTreeSet<_>>();
            missing.insert(mode.as_str(), rules);
        }
        for run in counterexample["runs"].as_array().into_iter().flatten() {
            if run["applicability"] != "applicable" {
                continue;
            }
            if let Some(rules) = run["mode"].as_str().and_then(|mode| missing.get_mut(mode)) {
                for result in run["criteria"].as_array().into_iter().flatten() {
                    if result["criterion"] == "violated" {
                        let index = result["rule"].as_u64().context("missing rule index")?;
                        rules.remove(&(index as usize));
                    }
                }
            }
        }
        missing.retain(|_, rules| !rules.is_empty());
        Ok(json!(missing))
    }

    pub(super) fn evaluate(&self, raw: &[Run], files: &BTreeMap<&str, &str>) -> Result<Value> {
        ensure!(
            raw.len() * (self.controls.len() + self.criteria.len() + self.modes.len())
                <= MAX_COMPARISONS,
            "comparison too large"
        );
        let runs: Vec<_> = raw.iter().map(|r| self.trial(r, files)).collect();
        let outside_runs = runs
            .iter()
            .filter(|r| r["applicability"] == "outside")
            .count();
        let mut modes = BTreeMap::new();
        let mut conflict = false;
        for mode in &self.modes {
            let mut passing = Vec::new();
            let mut violation = false;
            let mut unresolved = false;
            for (sample, result) in raw.iter().zip(&runs).filter(|(r, _)| r.mode == *mode) {
                if result["criterion"] == "met" {
                    passing.push(sample);
                } else if result["criterion"] == "violated" {
                    violation = true;
                } else {
                    unresolved = true;
                }
            }
            let met = distinct_trials(passing);
            let criterion = if violation {
                conflict |= met > 0;
                "violated"
            } else if !unresolved && met == 0 {
                "unchecked"
            } else if unresolved || met < self.repeats as usize {
                "inconclusive"
            } else {
                "met"
            };
            modes.insert(
                mode,
                json!({"criterion":criterion,"distinct_met_trials":met}),
            );
        }
        let criterion = ["violated", "unchecked", "inconclusive", "met"]
            .into_iter()
            .find(|c| modes.values().any(|m| m["criterion"] == *c))
            .unwrap_or("unchecked");
        Ok(
            json!({"criterion":criterion,"conflict":conflict,"outside_runs":outside_runs,"modes":modes,"runs":runs}),
        )
    }
}
