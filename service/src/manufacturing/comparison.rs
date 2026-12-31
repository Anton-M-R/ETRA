use super::*;

fn under(report: &Value, id: &str, root: &str) -> bool {
    report["occurrences"][id]["path"]
        .as_array()
        .is_some_and(|path| path.iter().any(|v| v == root))
}

impl Unit {
    pub(super) fn from_plan(report: &Value, root: &str, serial: &str) -> Result<Self> {
        if let Some(installations) = report["installations"].as_object() {
            for entry in installations.values() {
                if entry["unit"] == serial && entry["ended"].is_null() {
                    ensure!(
                        under(report, text(entry, "occurrence")?, root),
                        "active installation for {serial} is outside {root}"
                    );
                }
            }
        }
        let bill = &report["bill"];
        let excluded: BTreeSet<_> = bill["excluded"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["path"].as_array()?.last()?.as_str())
            .collect();
        for (id, occurrence) in report["occurrences"].as_object().unwrap() {
            if under(report, id, root) && !excluded.contains(id.as_str()) {
                ensure!(
                    occurrence["design_sha256"].is_string(),
                    "unresolved design at {id}"
                );
            }
        }

        // A grouped line does not identify which physical position was observed.
        let mut positions = BTreeMap::new();
        for (item, line) in bill["lines"].as_object().unwrap() {
            for entry in line["paths"].as_array().unwrap() {
                let position = entry["path"]
                    .as_array()
                    .unwrap()
                    .last()
                    .unwrap()
                    .as_str()
                    .unwrap();
                if under(report, position, root) {
                    let row = json!({"planned":item,"state":"unobserved","actual":null,"lot":null});
                    ensure!(
                        entry["quantity"] == 1
                            && positions.insert(position.to_owned(), row).is_none(),
                        "need one item per position at {position}"
                    );
                }
            }
        }
        ensure!(!positions.is_empty(), "no fitted positions at {root}");
        Ok(Self {
            root: root.to_owned(),
            positions,
        })
    }

    fn review<'a>(&'a self, report: &'a Value) -> Review<'a> {
        let mut review = Review::default();
        for (position, row) in &self.positions {
            let checks = linked_checks(report, &self.root, position);
            if row["state"] != "matched" {
                for &check in &checks {
                    review
                        .affected_checks
                        .entry(check)
                        .or_default()
                        .insert(position);
                }
            }
            review.links.insert(position, checks);
        }
        review
    }
}

#[derive(Default)]
struct Review<'a> {
    links: BTreeMap<&'a str, BTreeSet<&'a str>>,
    affected_checks: BTreeMap<&'a str, BTreeSet<&'a str>>,
    evidence: BTreeMap<&'a str, Value>,
}

fn consumers<'a>(report: &'a Value, node: &str) -> impl Iterator<Item = &'a str> {
    report["dependencies"][node]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn linked_checks<'a>(report: &'a Value, root: &str, position: &'a str) -> BTreeSet<&'a str> {
    let mut queue = vec![position];
    // An assembly can affect a check through a quantity or other premise.
    // Skip only its containment edges so siblings stay independent.
    let path = report["occurrences"][position]["path"].as_array().unwrap();
    for ancestor in path
        .iter()
        .filter_map(Value::as_str)
        .skip_while(|id| *id != root)
        .take_while(|id| *id != position)
    {
        queue.extend(consumers(report, ancestor).filter(|id| {
            let parent = report["occurrences"][*id]["path"]
                .as_array()
                .and_then(|path| path.iter().rev().nth(1));
            parent.is_none_or(|parent| parent != ancestor)
        }));
    }
    let mut seen = BTreeSet::new();
    while let Some(node) = queue.pop() {
        if seen.insert(node) {
            queue.extend(consumers(report, node));
        }
    }
    seen.retain(|node| report["checks"].get(*node).is_some());
    seen
}

impl Batch {
    pub(super) fn compare(&self, batch: &str) -> Value {
        let mut reviews: BTreeMap<_, _> = self
            .units
            .iter()
            .map(|(serial, unit)| (serial.as_str(), unit.review(&self.report)))
            .collect();
        // A shared check alone cannot identify a tested unit. A joint trial
        // needs each of its named subjects, including those on other units.
        for (id, trial) in self.report["assessments"].as_object().unwrap() {
            let mut serials = BTreeSet::new();
            let mut positions = BTreeSet::new();
            let mut after_trial = BTreeSet::new();
            let mut missing = Vec::new();
            let check = trial["check"].as_str().unwrap();
            let captured = trial["captured_at"]
                .as_str()
                .and_then(|at| engineering::timestamp(at).ok());
            for (subject, pin) in trial["subjects"].as_object().unwrap() {
                let serial = pin["unit"].as_str().unwrap();
                let Some(unit) = self
                    .units
                    .get(serial)
                    .filter(|unit| under(&self.report, subject, &unit.root))
                else {
                    missing.push(subject);
                    continue;
                };
                serials.insert(serial);
                let review = reviews.get_mut(serial).unwrap();
                for (pos, row) in &unit.positions {
                    if !(under(&self.report, pos, subject)
                        || under(&self.report, subject, pos)
                        || review.links[pos.as_str()].contains(check))
                    {
                        continue;
                    }
                    // A later matching observation cannot establish what was
                    // installed during the trial, even after a swap back.
                    let recorded = row["at"]
                        .as_str()
                        .and_then(|at| engineering::timestamp(at).ok());
                    if matches!((recorded, captured), (Some(r), Some(c)) if r > c) {
                        after_trial.insert(pos);
                    } else if row["state"] == "matched" {
                        continue;
                    }
                    positions.insert(pos);
                    if self.report["checks"].get(check).is_some() {
                        review.affected_checks.entry(check).or_default().insert(pos);
                    }
                }
            }
            let applicability = if positions.is_empty()
                && missing.is_empty()
                && trial["applicability"] == "applicable"
            {
                "unchanged"
            } else {
                "unresolved"
            };
            let row = json!({
                "check":check,"checkpoint_applicability":trial["applicability"],
                "applicability":applicability,"positions":positions,"missing_subjects":missing,
                "captured_at":trial["captured_at"],"after_trial":after_trial
            });
            for serial in serials {
                reviews
                    .get_mut(serial)
                    .unwrap()
                    .evidence
                    .insert(id, row.clone());
            }
        }
        let mut units = BTreeMap::new();
        for (serial, review) in reviews {
            let unit = &self.units[serial];
            let applicability = if !review.evidence.is_empty()
                && unit.positions.values().all(|row| row["state"] == "matched")
                && review
                    .evidence
                    .values()
                    .all(|trial| trial["applicability"] == "unchanged")
            {
                "unchanged"
            } else {
                "unresolved"
            };
            units.insert(
                serial,
                json!({"root":unit.root,"positions":unit.positions,
                "affected_checks":review.affected_checks,"evidence":review.evidence,
                "applicability":applicability}),
            );
        }
        json!({"batch":batch,"version":self.version,"checkpoint":self.checkpoint,
            "manifest":self.manifest,"units":units,"physical_credit":false})
    }
}
