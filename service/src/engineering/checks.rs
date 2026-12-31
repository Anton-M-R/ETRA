use super::math::{Interval, Unit, reciprocal};
use super::*;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Basis {
    Allocation,
    Estimate,
    Assumption,
    Bound,
    Measurement,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Quantity {
    pub kind: String,
    pub basis: Basis,
    pub subject: Option<String>,
    pub mode: String,
    pub unit: String,
    value: Option<String>,
    min: Option<String>,
    max: Option<String>,
    #[serde(default)]
    errors: Table<String>,
    pub reference: Option<String>,
    pub statistic: Option<String>,
    pub clock: Option<String>,
    #[serde(default)]
    pub conditions: Table<String>,
    #[serde(default)]
    uses: Ids,
}

impl Quantity {
    pub fn interval(&self) -> Result<Interval> {
        let unit = Unit::parse(&self.unit)?;
        let mut range = if let Some(value) = &self.value {
            ensure!(
                self.min.is_none() && self.max.is_none(),
                "both point and bounds supplied"
            );
            Interval::point(unit.ticks(value)?)
        } else {
            let min = self.min.as_deref().map(|n| unit.ticks(n)).transpose()?;
            let max = self.max.as_deref().map(|n| unit.ticks(n)).transpose()?;
            ensure!(min.is_some() || max.is_some(), "missing value or bound");
            ensure!(min.zip(max).is_none_or(|(a, b)| a <= b), "reversed bounds");
            Interval::bounds(min, max)
        };
        for (origin, coeff) in &self.errors {
            range.error(origin, unit.ticks(coeff)?)?;
        }
        Ok(range)
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Selector {
    root: Option<String>,
    roles: Ids,
    expected: Ids,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Op {
    Sum,
    Difference,
    Reciprocal,
    All,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    #[serde(default)]
    requires: Ids,
    #[serde(default)]
    include_kinds: Ids,
    #[serde(default)]
    schedule: Table<Schedule>,
    pub method: Option<String>,
    pub policy: Option<String>,
    pub kind: String,
    pub basis: Basis,
    pub modes: Ids,
    pub unit: String,
    pub reference: Option<String>,
    pub statistic: Option<String>,
    pub clock: Option<String>,
    #[serde(default)]
    pub conditions: Table<String>,
    op: Op,
    select: Option<Selector>,
    upper: Option<String>,
    lower: Option<String>,
    reserve: Option<String>,
    offset: Option<String>,
    product: Option<String>,
    domain: Option<[String; 2]>,
    #[serde(default)]
    inputs: Vec<String>,
    #[serde(default)]
    uses: Ids,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    unit: String,
    period: String,
    windows: Table<[String; 2]>,
}

impl Schedule {
    fn verify(&self, members: &Ids) -> Result<()> {
        let clock = Unit::parse(&self.unit)?;
        clock.compatible("s")?;
        let period = clock.ticks(&self.period)?;
        ensure!(
            !members.is_empty() && members.iter().eq(self.windows.keys()),
            "schedule does not cover the exact contributors"
        );
        let mut windows = Vec::new();
        for (key, [low, high]) in &self.windows {
            let start = clock.ticks(low)?;
            let end = clock.ticks(high)?;
            ensure!(
                0 <= start && start < end && end <= period,
                "invalid time window for {key}"
            );
            windows.push((start, end, key));
        }
        windows.sort();
        for pair in windows.windows(2) {
            ensure!(
                pair[0].1 <= pair[1].0,
                "overlapping windows for {} and {}",
                pair[0].2,
                pair[1].2
            );
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Membership {
    pub members: Ids,
    inputs: Vec<(String, Option<String>)>,
    pub missing: Vec<String>,
    pub evidence_gaps: Vec<String>,
}

impl Membership {
    pub fn subjects(&self, d: &Document) -> Ids {
        self.members
            .iter()
            .cloned()
            .chain(
                self.inputs
                    .iter()
                    .filter_map(|(_, s)| s.clone())
                    .filter(|s| d.occurrences.contains_key(s)),
            )
            .collect()
    }
}

pub(super) type Selections = Table<Table<Membership>>;

pub(super) fn dependencies(d: &Document, a: &mut Analysis) -> Result<Selections> {
    let mut by_subject = BTreeMap::<_, Vec<&String>>::new();
    for (id, q) in &d.quantities {
        for dep in &q.uses {
            a.edge(dep, id)
        }
        if let Some(subject) = &q.subject {
            a.edge(subject, id);
            by_subject.entry(subject).or_default().push(id);
        }
    }
    let mut selectors = Selections::new();
    for (id, c) in &d.checks {
        ensure!(
            !c.modes.is_empty() && c.modes.iter().all(|m| !m.is_empty()),
            "missing required modes on {id}"
        );
        for dep in c.uses.iter().chain(&c.inputs) {
            a.edge(dep, id)
        }
        for mode in &c.modes {
            let mut s = Membership::default();
            if let Some(query) = &c.select {
                if let Some(root) = &query.root {
                    a.edge(root, id);
                    if !d.occurrences.contains_key(root) {
                        s.missing.push(format!("missing root {root}"))
                    }
                }
                for (occurrence, o) in &d.occurrences {
                    if !a.active(d, occurrence, mode)
                        || query
                            .root
                            .as_ref()
                            .is_some_and(|root| !a.paths[occurrence].contains(root))
                        || !query.roles.is_subset(&d.roles(occurrence))
                    {
                        continue;
                    }
                    a.edge(occurrence, id);
                    s.members.insert(occurrence.clone());
                    let matching = |subject: &String| {
                        by_subject
                            .get(subject)
                            .into_iter()
                            .flatten()
                            .copied()
                            .filter(|key| {
                                let q = &d.quantities[*key];
                                q.kind == c.kind && q.basis == c.basis && q.mode == *mode
                            })
                            .collect::<Vec<_>>()
                    };
                    let mut matches = matching(occurrence);
                    if matches.is_empty() {
                        matches = matching(&o.definition)
                    }
                    for key in &matches {
                        if !c.uses.contains(*key) {
                            a.selected_inputs
                                .entry(id.clone())
                                .or_default()
                                .insert((*key).clone());
                        }
                        a.edge(key, id);
                    }
                    match matches.as_slice() {
                        [key] => s.inputs.push(((*key).clone(), Some(occurrence.clone()))),
                        [] => s
                            .missing
                            .push(format!("{occurrence}: missing {} contribution", c.kind)),
                        _ => s
                            .missing
                            .push(format!("{occurrence}: ambiguous contributions {matches:?}")),
                    }
                }
                for missing in query.expected.difference(&s.members) {
                    a.edge(missing, id);
                    s.missing.push(format!(
                        "{missing}: expected occurrence outside current membership"
                    ));
                }
                if s.members.is_empty() {
                    s.missing.push("selector has no contributors".into())
                }
            }
            // Explicit terms bypass the selector. They may contribute to a
            // calculation even when a physical trial cannot cover the sum.
            for key in &c.inputs {
                let subject = d.quantities.get(key).and_then(|q| q.subject.clone());
                match subject.as_ref().and_then(|id| a.paths.get(id)) {
                    None => s
                        .evidence_gaps
                        .push(format!("input {key} has no occurrence measurement point")),
                    Some(path) if c.op == Op::Sum => {
                        if let Some(root) = c.select.as_ref().and_then(|s| s.root.as_ref())
                            && !path.contains(root)
                        {
                            s.evidence_gaps.push(format!(
                                "input {key} at {} lies outside aggregate root {root}",
                                path.last().unwrap()
                            ));
                        }
                    }
                    Some(_) => (),
                }
                s.inputs.push((key.clone(), subject));
            }
            selectors
                .entry(id.clone())
                .or_default()
                .insert(mode.clone(), s);
        }
    }
    Ok(selectors)
}

impl Check {
    pub fn per_member(&self) -> bool {
        self.op == Op::All
    }

    pub fn measurement_scope(&self, point: &str, scope: &Membership, subjects: &Ids) -> Result<()> {
        if self.per_member() {
            ensure!(subjects.contains(point), "measurement point outside claim");
        } else {
            let aggregate = self.select.as_ref().and_then(|s| s.root.as_deref());
            ensure!(
                aggregate == Some(point) || (scope.inputs.len() == 1 && subjects.contains(point)),
                "need a joint measurement at the declared aggregate root"
            );
        }
        Ok(())
    }

    pub fn compatible(&self, q: &Quantity, mode: &str) -> Result<()> {
        Unit::parse(&self.unit)?.compatible(&q.unit)?;
        ensure!(
            q.mode == mode,
            "mode mismatch: expected {mode}, found {}",
            q.mode
        );
        ensure!(q.reference == self.reference, "reference mismatch");
        ensure!(q.statistic == self.statistic, "statistic mismatch");
        ensure!(q.clock == self.clock, "clock mismatch");
        ensure!(
            q.conditions == self.conditions,
            "operating conditions mismatch"
        );
        Ok(())
    }

    pub fn limits(&self) -> Result<(Option<i128>, Option<i128>)> {
        let unit = Unit::parse(&self.unit)?;
        let lower = self.lower.as_deref().map(|n| unit.ticks(n)).transpose()?;
        let mut upper = self.upper.as_deref().map(|n| unit.ticks(n)).transpose()?;
        ensure!(lower.is_some() || upper.is_some(), "missing criterion");
        if let Some(reserve) = &self.reserve {
            let n = unit.ticks(reserve)?;
            ensure!(n >= 0, "negative reserve");
            upper = Some(upper.context("reserve requires upper limit")? - n);
        }
        ensure!(
            lower.zip(upper).is_none_or(|(a, b)| a <= b),
            "empty criterion interval"
        );
        Ok((lower, upper))
    }

    fn solve(
        &self,
        d: &Document,
        a: &Analysis,
        mode: &str,
        s: &Membership,
        row: &mut Value,
    ) -> Result<&'static str> {
        ensure!(s.missing.is_empty(), "{}", s.missing.join(", "));
        let unit = Unit::parse(&self.unit)?;
        let (lower, upper) = self.limits()?;
        row["lower"] = json!(lower.map(|n| unit.display(n)));
        row["upper"] = json!(upper.map(|n| unit.display(n)));
        let mut total = Interval::point(0);
        let mut each = vec![];
        let schedule = self.schedule.get(mode);
        if let Some(windows) = schedule {
            ensure!(
                self.op == Op::Sum
                    && self.statistic.as_deref() == Some("peak")
                    && matches!(self.basis, Basis::Estimate | Basis::Allocation),
                "schedule requires a peak allocation or estimate sum"
            );
            windows.verify(&s.members)?;
        }
        if self.op == Op::Reciprocal {
            ensure!(
                s.inputs.is_empty() && self.unit == "1" && self.basis != Basis::Measurement,
                "reciprocal requires dimensionless model constants"
            );
            let roots = reciprocal(
                self.offset.as_deref().context("missing offset")?,
                self.product.as_deref().context("missing product")?,
                self.domain.as_ref().context("missing solution domain")?,
            )?;
            row["solutions"] = json!(roots.iter().map(|n| unit.display(*n)).collect::<Vec<_>>());
            each.extend(
                roots
                    .iter()
                    .map(|n| Interval::point(*n).compare(lower, upper)),
            );
            total = Interval::bounds(roots.first().copied(), roots.last().copied());
        } else {
            ensure!(
                self.offset.is_none() && self.product.is_none() && self.domain.is_none(),
                "model settings require reciprocal"
            );
            ensure!(!s.inputs.is_empty(), "missing contributors");
            ensure!(
                self.op != Op::Difference || (s.inputs.len() == 2 && self.select.is_none()),
                "difference needs two ordered inputs"
            );
            let mut charged = BTreeSet::new();
            let mut exclusive = vec![];
            let selected = s.inputs.len() - self.inputs.len();
            let selected_ids: BTreeSet<_> =
                s.inputs[..selected].iter().map(|(key, _)| key).collect();
            for (i, (key, subject)) in s.inputs.iter().enumerate() {
                a.usable(key)?;
                let q = d
                    .quantities
                    .get(key)
                    .with_context(|| format!("missing quantity {key}"))?;
                self.compatible(q, mode)
                    .with_context(|| format!("incompatible input {key}"))?;
                ensure!(q.basis == self.basis, "{key}: basis mismatch");
                ensure!(
                    q.kind == self.kind
                        || (self.op == Op::Sum && self.include_kinds.contains(&q.kind)),
                    "{key}: incompatible quantity kind {}",
                    q.kind
                );
                ensure!(
                    i < selected || !selected_ids.contains(key),
                    "duplicate selected input {key}"
                );
                if let Some(position) = subject {
                    if d.occurrences.contains_key(position) {
                        ensure!(
                            a.active(d, position, mode),
                            "{position} outside selected path or mode {mode}"
                        );
                    } else if self.op == Op::Sum && d.definitions.contains_key(position) {
                        bail!("use a selector to expand definition {position} in a sum");
                    }
                }
                let path = subject.as_deref().unwrap_or(key);
                ensure!(
                    self.op != Op::Sum || charged.insert((path, &q.kind)),
                    "duplicate contribution {path} {}",
                    q.kind
                );
                let mut value = q.interval().with_context(|| format!("quantity {key}"))?;
                if schedule.is_some() && i < selected {
                    exclusive.push(value);
                } else if self.op == Op::All {
                    value.resolve();
                    each.push(value.compare(lower, upper));
                    // Only one occurrence-bound input gives the mode a unique interval.
                    if s.inputs.len() == 1 && s.evidence_gaps.is_empty() {
                        row["min"] = json!(value.min.map(|n| unit.display(n)));
                        row["max"] = json!(value.max.map(|n| unit.display(n)));
                    }
                } else {
                    total.add(value, self.op == Op::Difference && i == 1);
                }
            }
            if !exclusive.is_empty() {
                // Add continuous loads inside each case before resolving shared error.
                // Include idle time in the peak. Negative contributions cannot reduce it.
                let mut peak = total.clone();
                peak.resolve();
                for mut case in exclusive {
                    case.add(total.clone(), false);
                    case.resolve();
                    peak.min = peak.min.max(case.min);
                    peak.max = peak.max.zip(case.max).map(|(a, b)| a.max(b));
                }
                total = peak;
                row["schedule"] = json!("nonoverlapping windows in declared period");
            }
            if self.op == Op::Sum {
                for (id, kind) in &charged {
                    if let Some(path) = a.paths.get(*id) {
                        for parent in path.iter().take(path.len() - 1) {
                            ensure!(
                                !charged.contains(&(parent.as_str(), kind)),
                                "subtree {parent} and child {id} both charge {kind}"
                            );
                        }
                    }
                }
                for kind in &self.include_kinds {
                    ensure!(
                        charged.iter().any(|(_, k)| *k == kind),
                        "missing required {kind} contribution in {mode}"
                    );
                }
            }
        }
        if self.op == Op::All {
            row["comparisons"] = json!(each);
            return Ok(combine(&each));
        }
        total.resolve();
        row["min"] = json!(total.min.map(|n| unit.display(n)));
        row["max"] = json!(total.max.map(|n| unit.display(n)));
        row["margin"] = json!(upper.zip(total.max).map(|(u, x)| unit.display(u - x)));
        if !each.is_empty() && each.iter().all(|&x| x == "violated") {
            return Ok("violated");
        }
        Ok(total.compare(lower, upper))
    }
}

pub(super) fn combine(rows: &[&str]) -> &'static str {
    if rows.contains(&"violated") {
        "violated"
    } else if rows.iter().all(|&x| x == "met") {
        "met"
    } else {
        "unresolved"
    }
}

pub(super) fn calculate(
    d: &Document,
    selectors: &Selections,
    a: &mut Analysis,
) -> Result<Table<Value>> {
    let mut results = Table::new();
    for (id, c) in &d.checks {
        let mut modes = Table::new();
        let mut decisions = vec![];
        for (mode, s) in &selectors[id] {
            let mut row = json!({"members":s.members,"contributors":s.inputs.iter().map(|(key,subject)|json!({"quantity":key,"subject":subject})).collect::<Vec<_>>()});
            let (criterion, reason) =
                match a.usable(id).and_then(|_| c.solve(d, a, mode, s, &mut row)) {
                    Ok(criterion) => {
                        let requirement = match (row["lower"].as_str(), row["upper"].as_str()) {
                            (Some(l), Some(u)) => format!("between {l} and {u}"),
                            (Some(l), None) => format!("at least {l}"),
                            (_, Some(u)) => format!("at most {u}"),
                            _ => unreachable!("validated criterion"),
                        };
                        let value = match (row["min"].as_str(), row["max"].as_str()) {
                            (Some(l), Some(u)) if l == u => format!("{l} {}", c.unit),
                            (Some(l), Some(u)) => format!("{l} to {u} {}", c.unit),
                            (Some(l), None) => format!("at least {l} {}", c.unit),
                            (None, Some(u)) => format!("at most {u} {}", c.unit),
                            _ if c.op == Op::All => "per-contributor comparison".to_owned(),
                            _ => "unbounded result".to_owned(),
                        };
                        (
                            criterion,
                            format!("{value}, requires {requirement} {}", c.unit),
                        )
                    }
                    Err(err) => ("unresolved", format!("{err:#}")),
                };
            match criterion {
                "violated" => a.finding(
                    "error",
                    id,
                    "criterion violated",
                    &format!("{mode}: {reason}"),
                ),
                "unresolved" => a.gap(id, mode, &reason),
                _ => (),
            }
            row["criterion"] = json!(criterion);
            row["reason"] = json!(reason);
            decisions.push(criterion);
            modes.insert(mode.clone(), row);
        }
        results.insert(
            id.clone(),
            json!({"basis":c.basis,"unit":c.unit,"criterion":combine(&decisions),"modes":modes}),
        );
    }
    Ok(results)
}

// Stop at the first check on each upstream path. Its own support already
// includes any earlier checks. Follow records and quantities iteratively.
pub(super) fn premises(d: &Document, upstream: &Table<Ids>, start: &str) -> Ids {
    let mut found = Ids::new();
    let mut visited = BTreeSet::new();
    let mut pending = vec![start];
    while let Some(node) = pending.pop() {
        for dep in upstream.get(node).into_iter().flatten() {
            if d.checks.contains_key(dep) {
                found.insert(dep.clone());
            } else if visited.insert(dep) {
                pending.push(dep);
            }
        }
    }
    found
}

// Keep the local calculation separate from coverage of the whole argument.
// Resolve child checks in dependency order, with no recursion through claims.
pub(super) fn support(
    d: &Document,
    results: &mut Table<Value>,
    assessments: &Table<Value>,
    a: &mut Analysis,
    upstream: &Table<Ids>,
) {
    let mut dependencies = Table::<Ids>::new();
    for (id, trial) in assessments {
        if trial["applicability"] == "applicable" {
            dependencies
                .entry(trial["check"].as_str().unwrap().into())
                .or_default()
                .extend(premises(d, upstream, id));
        }
    }
    let mut remaining = Table::new();
    let mut parents = Table::<Ids>::new();
    let mut ready = VecDeque::new();
    for (id, c) in &d.checks {
        let mut count = 0;
        let inputs = dependencies.entry(id.clone()).or_default();
        inputs.extend(premises(d, upstream, id));
        for child in &c.requires {
            a.edge(child, id);
        }
        for child in c.requires.union(inputs) {
            if d.checks.contains_key(child) {
                parents.entry(child.clone()).or_default().insert(id.clone());
                count += 1;
            }
        }
        if count == 0 {
            ready.push_back(id.clone())
        }
        remaining.insert(id.clone(), count);
    }
    while let Some(id) = ready.pop_front() {
        let c = &d.checks[&id];
        let mut all = vec![];
        for mode in &c.modes {
            let mut states = vec![verdict(&results[&id]["modes"][mode]["criterion"])];
            for child in &c.requires {
                let state = results.get(child).map(|r| &r["modes"][mode]["support"]);
                if state.is_none_or(Value::is_null) {
                    a.gap(&id, mode, &format!("missing child check {child} in {mode}"));
                }
                states.push(state.map(verdict).unwrap_or("unresolved"));
            }
            for dep in &dependencies[&id] {
                if results[dep]["modes"][mode]["support"] != "met" {
                    a.gap(
                        &id,
                        mode,
                        &format!("check premise {dep} lacks support in {mode}"),
                    );
                    states.push("unresolved");
                }
            }
            if let Some(evidence) = results[&id]["modes"][mode].get("evidence") {
                states.push(verdict(evidence));
            }
            let support = combine(&states);
            results.get_mut(&id).unwrap()["modes"][mode]["support"] = json!(support);
            all.push(support);
        }
        results.get_mut(&id).unwrap()["support"] = json!(combine(&all));
        for parent in parents.get(&id).into_iter().flatten() {
            let count = remaining.get_mut(parent).unwrap();
            *count -= 1;
            if *count == 0 {
                ready.push_back(parent.clone())
            }
        }
    }
    for (id, count) in remaining {
        if count > 0 {
            let r = results.get_mut(&id).unwrap();
            r["support"] = json!("unresolved");
            for mode in &d.checks[&id].modes {
                r["modes"][mode]["support"] = json!("unresolved");
                a.gap(&id, mode, "circular requirement support");
            }
        }
    }
}

fn verdict(value: &Value) -> &'static str {
    match value.as_str() {
        Some("met") => "met",
        Some("violated") => "violated",
        _ => "unresolved",
    }
}
