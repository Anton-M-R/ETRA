//! Discovery is limited to the caller's selection, including local copies.
//! A proposed relationship never supplies a computational premise.
use super::checks::{Basis, Selections};
use super::*;
use math::Unit;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    from: String,
    to: String,
    status: String,
    reason: String,
    refute: Option<String>,
    scope_sha256: Option<String>,
    #[serde(default)]
    premises: Ids,
}

pub(super) struct Discovery {
    pub links: Table<Value>,
    pub candidates: Vec<Value>,
    pub cue: Option<String>,
}

pub(super) fn discover(d: &Document, a: &mut Analysis) -> Result<Discovery> {
    let mut links = Table::new();
    let mut candidates = vec![];
    let mut classified = BTreeSet::new();
    let mut cue = None;
    for (id, link) in &d.links {
        ensure!(
            !link.reason.trim().is_empty() && link.from != link.to,
            "invalid link {id}"
        );
        let scope: Table<_> = link
            .premises
            .iter()
            .chain([&link.from, &link.to])
            .map(|key| (key.clone(), a.nodes.get(key)))
            .collect();
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&scope)?));
        let complete = scope.values().all(Option::is_some);
        let status = match link.status.as_str() {
            "declared" | "established" => {
                a.edge(&link.from, &link.to);
                for premise in &link.premises {
                    a.edge(premise, &link.to)
                }
                a.edge(id, &link.to);
                link.status.as_str()
            }
            "dismissed"
                if !link.premises.is_empty()
                    && complete
                    && link.scope_sha256.as_deref() == Some(&digest) =>
            {
                "dismissed"
            }
            "dismissed" => {
                a.finding(
                    "warning",
                    id,
                    "dismissal reopened",
                    "missing or changed premises, scope or fingerprint",
                );
                "reopened"
            }
            "hypothesis" => "hypothesis",
            _ => bail!("unsupported dependency status for {id}"),
        };
        if matches!(status, "hypothesis" | "reopened") {
            candidates.push(json!({"origin":"investigation","from":link.from,"to":link.to,"reason":link.reason,"refute":link.refute}));
        }
        if !complete {
            a.finding(
                "warning",
                id,
                "missing relationship endpoint or premise",
                &link.reason,
            )
        }
        ensure!(
            classified.insert((link.from.clone(), link.to.clone())),
            "competing dispositions for {} -> {}",
            link.from,
            link.to
        );
        links.insert(id.clone(),json!({"from":link.from,"to":link.to,"status":status,"reason":link.reason,"scope_sha256":digest}));
    }

    let mut shared = BTreeMap::<_, Vec<&String>>::new();
    for (id, record) in &d.records {
        for gap in &record.gaps {
            a.block(id, format!("observation gap: {gap}"));
        }
        for path in &record.reads {
            let from = format!("file:{path}");
            if !record.uses.contains(&from) && !classified.contains(&(from.clone(), id.clone())) {
                candidates.push(json!({"from":from,"to":id,"origin":"observed","reason":"undeclared file read"}));
                a.finding("warning", id, "undeclared input", path);
                a.edge(&from, id);
            }
            if !a.nodes.contains_key(&from) {
                a.block(id, format!("missing observed input {path}"))
            }
        }
        for (origin, names) in [
            ("interface", &record.interfaces),
            ("native_fact", &record.native_facts),
        ] {
            for name in names {
                shared.entry((origin, name)).or_default().push(id);
            }
        }
    }
    for ((origin, name), group) in shared {
        for (i, &from) in group.iter().enumerate() {
            for &to in &group[i + 1..] {
                if !classified.contains(&(from.clone(), to.clone()))
                    && !classified.contains(&(to.clone(), from.clone()))
                    && !d.records[to].uses.contains(from)
                    && !d.records[from].uses.contains(to)
                {
                    candidates.push(json!({"from":from,"to":to,"origin":origin,"reason":name}));
                }
            }
        }
    }
    if let Some(first) = candidates.first() {
        cue = Some(format!(
            "Investigate {} and {} because of {}. What observation would disprove the link?",
            first["from"], first["to"], first["reason"]
        ));
    }
    Ok(Discovery {
        links,
        candidates,
        cue,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lesson {
    source: String,
    revision: String,
    fork_of: Option<String>,
    status: String,
    question: String,
    counterexample: String,
    requires: String,
    roles: Ids,
    modes: Ids,
    #[serde(default)]
    versions: Ids,
    when: Option<Trigger>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trigger {
    kind: String,
    unit: String,
    above: String,
}

impl Lesson {
    fn applies(
        &self,
        d: &Document,
        a: &mut Analysis,
        id: &str,
        occ: &str,
        mode: &str,
    ) -> Result<(&'static str, String)> {
        let o = &d.occurrences[occ];
        let def = d
            .definitions
            .get(&o.definition)
            .context("unresolved definition")?;
        if !self.versions.is_empty() {
            let revision = def
                .revision
                .as_ref()
                .context("missing definition revision")?;
            if !self.versions.contains(revision) {
                return Ok((
                    "outside",
                    format!("version {revision} not in {:?}", self.versions),
                ));
            }
        }
        if !a.active(d, occ, mode) {
            return Ok(("outside", format!("{occ} excludes mode {mode}")));
        }
        let Some(trigger) = &self.when else {
            return Ok(("inside", "role and revision match".into()));
        };
        let matching: Vec<_> = d
            .quantities
            .iter()
            .filter(|(_, q)| {
                q.kind == trigger.kind
                    && q.mode == mode
                    && q.basis == Basis::Bound
                    && q.subject
                        .as_ref()
                        .is_some_and(|s| s == occ || s == &o.definition)
            })
            .collect();
        for (key, _) in &matching {
            a.edge(key, id)
        }
        ensure!(
            matching.len() == 1,
            "expected one {} bound, found {}",
            trigger.kind,
            matching.len()
        );
        let (key, q) = matching[0];
        a.usable(key)?;
        let unit = Unit::parse(&trigger.unit)?;
        unit.compatible(&q.unit)?;
        let mut range = q.interval()?;
        range.resolve();
        let applies = match range.compare(None, Some(unit.ticks(&trigger.above)?)) {
            "violated" => "inside",
            "met" => "outside",
            _ => "unknown",
        };
        Ok((
            applies,
            format!("{key} compared with {} {}", trigger.above, trigger.unit),
        ))
    }
}

pub(super) fn match_lessons(
    d: &Document,
    a: &mut Analysis,
    selectors: &Selections,
    checks: &Table<Value>,
) -> Result<Table<Value>> {
    let mut results = Table::new();
    for (id, l) in &d.lessons {
        ensure!(
            matches!(
                l.status.as_str(),
                "local" | "proposed" | "adopted" | "disputed" | "correction"
            ),
            "unknown lesson status for {id}"
        );
        ensure!(
            !l.roles.is_empty()
                && !l.modes.is_empty()
                && [
                    &l.source,
                    &l.revision,
                    &l.question,
                    &l.counterexample,
                    &l.requires
                ]
                .iter()
                .all(|s| !s.trim().is_empty()),
            "incomplete lesson {id}"
        );
        let mut matches = Table::<Table<Value>>::new();
        for occ in d.occurrences.keys() {
            if !l.roles.is_subset(&d.roles(occ))
                || a.paths[occ]
                    .iter()
                    .any(|key| d.occurrences[key].usage != bill::Usage::Fitted)
            {
                continue;
            }
            a.edge(occ, id);
            for mode in &l.modes {
                let (applicability, reason) = l
                    .applies(d, a, id, occ, mode)
                    .unwrap_or_else(|e| ("unknown", format!("{e:#}")));
                let applies = applicability != "outside";
                let check = &l.requires;
                let covers = selectors
                    .get(check)
                    .and_then(|s| s.get(mode))
                    .is_some_and(|s| s.subjects(d).contains(occ));
                if applies && l.status == "adopted" {
                    a.edge(id, check);
                    if !covers || applicability == "unknown" {
                        a.gap(
                            occ,
                            mode,
                            &format!("lesson {id} requires {check}: {} ({reason})", l.question),
                        );
                    }
                } else if applies && l.status == "correction" {
                    a.finding(
                        "warning",
                        occ,
                        "review local applicability of correction",
                        &format!("{id} in {mode}: {}", l.question),
                    );
                }
                let criterion = if covers {
                    &checks[check]["modes"][mode]["criterion"]
                } else {
                    &Value::Null
                };
                matches.entry(occ.clone()).or_default().insert(
                    mode.clone(),
                    json!({"applicability":applicability,"reason":reason,"criterion":criterion}),
                );
            }
        }
        results.insert(id.clone(),json!({"source":l.source,"revision":l.revision,"fork_of":l.fork_of,"status":l.status,"matches":matches,"question":l.question,"counterexample":l.counterexample,"requires":l.requires}));
    }
    Ok(results)
}
