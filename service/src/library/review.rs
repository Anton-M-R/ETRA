//! Local bindings, and what adopted rules and corrections ask of them.
use super::entries::{Notice, Record};
use super::scope::{Match, Subject};
use super::*;
use crate::tree;
use serde::Serialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bind {
    subject: String,
    expected: Option<String>,
    #[serde(default)]
    active: Option<bool>,
    roles: Option<Names>,
    #[serde(default)]
    conditions: Facts,
    #[serde(default)]
    uses: Names,
    #[serde(default)]
    notes: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dispose {
    correction: String,
    subject: String,
    action: Action,
    #[serde(default)]
    premises: Names,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Accept,
    Adapt,
    Dispute,
    Defer,
    Dismiss,
}

/// How one local subject uses the library. Imported assumptions never fill it in.
#[derive(Serialize, Deserialize, Clone)]
pub struct Binding {
    binding: String,
    subject: String,
    active: bool,
    roles: Option<Names>,
    conditions: Facts,
    uses: Names,
    notes: Value,
}

impl Binding {
    pub fn view(&self) -> Result<Value> {
        Ok(serde_json::to_value(self)?)
    }

    fn facts(&self) -> Subject {
        Subject {
            roles: self.roles.clone().unwrap_or_default(),
            roles_complete: self.roles.is_some(),
            conditions: self.conditions.clone(),
        }
    }
}

struct Local {
    subject: Subject,
    uses: Names,
    binding: Option<String>,
}

impl Local {
    /// The facts a disposition rests on. A difference in any of them reopens it.
    fn grounds(&self, premises: &Names) -> Value {
        let s = &self.subject;
        let cited = s
            .conditions
            .iter()
            .filter(|(name, _)| premises.is_empty() || premises.contains(*name));
        json!({"roles":s.roles, "roles_complete":s.roles_complete, "uses":self.uses,
            "conditions":cited.collect::<BTreeMap<_, _>>()})
    }
}

impl Library<'_> {
    /// The current binding of each subject, including retired subjects.
    pub fn bindings(&self) -> Result<Vec<Binding>> {
        let rows = self.values(
            "SELECT record FROM library_binding
             WHERE seq IN (SELECT max(seq) FROM library_binding GROUP BY subject) ORDER BY subject",
            [],
        )?;
        rows.into_iter()
            .map(|row| Ok(serde_json::from_value(row)?))
            .collect()
    }

    pub fn bind(&self, bind: Bind) -> Result<Value> {
        nonempty(&bind.subject, "subject")?;
        let head: Option<String> = self.one(
            "SELECT binding FROM library_binding WHERE subject=? ORDER BY seq DESC LIMIT 1",
            [&bind.subject],
        )?;
        ensure!(head == bind.expected, "binding_changed");
        for (name, fact) in &bind.conditions {
            fact.validate()
                .with_context(|| format!("invalid condition {name}"))?;
        }
        let mut missing = vec![];
        for revision in &bind.uses {
            missing.extend(self.missing(&self.record(revision)?)?);
        }
        let binding = Binding {
            binding: Uuid::new_v4().to_string(),
            subject: bind.subject,
            active: bind.active.unwrap_or(true),
            roles: bind.roles,
            conditions: bind.conditions,
            uses: bind.uses,
            notes: bind.notes,
        };
        self.tx.execute(
            "INSERT INTO library_binding (binding, subject, record, reason, recorded_at) VALUES (?, ?, ?, ?, ?)",
            params![
                binding.binding,
                binding.subject,
                serde_json::to_string(&binding)?,
                self.reason,
                self.now
            ],
        )?;
        let mut view = binding.view()?;
        view["missing"] = json!(missing);
        Ok(view)
    }

    pub fn dispose(&self, dispose: &Dispose) -> Result<Value> {
        let known: Option<i64> = self.one(
            "SELECT 1 FROM library_correction WHERE revision=?",
            [&dispose.correction],
        )?;
        ensure!(known.is_some(), "unknown_correction");
        let bindings = self.bindings()?;
        let binding = bindings
            .iter()
            .find(|b| b.active && b.subject == dispose.subject)
            .context("unknown_subject: bind it first")?;
        for premise in &dispose.premises {
            ensure!(
                binding.conditions.contains_key(premise),
                "premise not recorded for this subject: {premise}"
            );
        }
        ensure!(
            dispose.action != Action::Dismiss || !dispose.premises.is_empty(),
            "a dismissal needs a recorded premise"
        );
        let local = Local {
            subject: binding.facts(),
            uses: binding.uses.clone(),
            binding: None,
        };
        let action = json!(dispose.action);
        self.tx.execute(
            "INSERT INTO library_disposition
                (correction, subject, action, premises, grounds, reason, recorded_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                dispose.correction,
                dispose.subject,
                action.as_str(),
                serde_json::to_string(&dispose.premises)?,
                local.grounds(&dispose.premises).to_string(),
                self.reason,
                self.now
            ],
        )?;
        Ok(
            json!({"correction":dispose.correction, "subject":dispose.subject, "action":action,
            "premises":dispose.premises, "binding":binding.binding}),
        )
    }

    /// Everything a subject relies on, through forks and required entries. The
    /// value holds the corrections that each retained revision already contains.
    fn lineage(&self, uses: &Names) -> Result<Vec<(String, Vec<String>)>> {
        let mut queue: Vec<String> = uses.iter().cloned().collect();
        let mut seen = uses.clone();
        let mut lineage = Vec::new();
        while let Some(id) = queue.pop() {
            let Some(record) = self.find(&id)? else {
                continue;
            };
            for r in record.content.requires.iter().chain(&record.origin) {
                if seen.insert(r.revision.clone()) {
                    queue.push(r.revision.clone());
                    if self.find(&r.revision)?.is_none() {
                        lineage.push((r.entry.clone(), vec![]));
                    }
                }
            }
            lineage.push((record.entry, record.corrections));
        }
        Ok(lineage)
    }

    pub fn review(&self, checkpoint: Option<&str>) -> Result<Value> {
        let mut locals: BTreeMap<String, Local> = BTreeMap::new();
        for b in self.bindings()?.into_iter().filter(|b| b.active) {
            locals.insert(
                b.subject.clone(),
                Local {
                    subject: b.facts(),
                    uses: b.uses,
                    binding: Some(b.binding),
                },
            );
        }
        if let Some(checkpoint) = checkpoint {
            for (id, roles, complete) in self.occurrences(checkpoint)? {
                let local = locals.entry(id).or_insert_with(|| Local {
                    subject: Subject {
                        roles_complete: true,
                        ..Subject::default()
                    },
                    uses: Names::new(),
                    binding: None,
                });
                local.subject.roles.extend(roles);
                local.subject.roles_complete &= complete;
            }
        }
        let mut candidates = Vec::new();
        for head in self.entries()? {
            let adopted = self.adopted(&head.entry)?;
            if adopted.as_ref() != Some(&head.revision) {
                candidates.push((head, false));
            }
            if let Some(adopted) = adopted {
                candidates.push((self.record(&adopted)?, true));
            }
        }
        let mut notices = Vec::new();
        for text in self.values("SELECT record FROM library_correction ORDER BY seq", [])? {
            notices.push(serde_json::from_value::<Notice>(text)?);
        }
        let mut subjects = Vec::new();
        for (name, local) in &locals {
            let rules: Vec<Value> = candidates
                .iter()
                .filter_map(|(record, adopted)| rule(record, local, *adopted))
                .collect();
            let lineage = self.lineage(&local.uses)?;
            let corrections = notices
                .iter()
                .map(|n| self.correction(n, name, local, &lineage))
                .collect::<Result<Vec<_>>>()?;
            subjects.push(
                json!({"subject":name, "binding":local.binding, "uses":local.uses,
                "rules":rules, "corrections":corrections}),
            );
        }
        Ok(
            json!({"checkpoint":checkpoint, "as_of":self.now, "subjects":subjects,
            "coverage":{"scope":"this project", "sources":self.sources()?}}),
        )
    }

    fn correction(
        &self,
        notice: &Notice,
        subject: &str,
        local: &Local,
        lineage: &[(String, Vec<String>)],
    ) -> Result<Value> {
        let links: Vec<_> = lineage.iter().filter(|(e, _)| *e == notice.entry).collect();
        let linked = !links.is_empty();
        let (verdict, reasons) = notice.affects.check(&local.subject, linked);
        let disposition = self
            .values(
                "SELECT json_object('action', action, 'premises', json(premises), 'grounds', json(grounds),
                    'reason', reason, 'recorded_at', recorded_at)
                 FROM library_disposition WHERE correction=? AND subject=? ORDER BY seq DESC LIMIT 1",
                [notice.revision.as_str(), subject],
            )?
            .pop();
        let mut current = false;
        if let Some(d) = &disposition {
            let premises: Names = serde_json::from_value(d["premises"].clone())?;
            current = d["grounds"] == local.grounds(&premises);
        }
        let incorporated = linked && links.iter().all(|(_, has)| has.contains(&notice.revision));
        let effect = if incorporated {
            "incorporated"
        } else if let Some(d) = disposition.as_ref().filter(|_| current) {
            if d["action"] == "defer" {
                "deferred"
            } else {
                "settled"
            }
        } else {
            match verdict {
                Match::Inside => "assess",
                Match::Unknown => "question",
                Match::Outside => "excluded",
            }
        };
        Ok(
            json!({"revision":notice.revision, "entry":notice.entry, "source":notice.project,
            "reason":notice.reason, "linked":linked, "match":verdict, "reasons":reasons,
            "effect":effect, "reopened":disposition.is_some() && !current, "disposition":disposition}),
        )
    }

    /// Read roles from a retained etra.json. An unresolved definition leaves them open.
    fn occurrences(&self, checkpoint: &str) -> Result<Vec<(String, Names, bool)>> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            definition: String,
            roles: Names,
        }
        #[derive(Deserialize)]
        struct Design {
            schema: String,
            #[serde(default)]
            definitions: BTreeMap<String, Item>,
            #[serde(default)]
            occurrences: BTreeMap<String, Item>,
        }
        let manifest = self.project.show(checkpoint)?;
        let file = manifest["entries"]
            .as_array()
            .and_then(|e| e.iter().find(|e| e["path"] == "etra.json"))
            .context("the checkpoint has no etra.json")?;
        let sha256 = file["sha256"].as_str().context("etra.json is not a file")?;
        let size = file["size"].as_u64().context("missing size")?;
        let mut bytes = Vec::new();
        tree::read_object(&self.project.root, sha256, size, &mut bytes)?;
        let design: Design = serde_json::from_slice(&bytes).context("invalid etra.json")?;
        ensure!(
            design.schema == "etra.engineering/1",
            "unsupported etra.json schema"
        );
        Ok(design
            .occurrences
            .into_iter()
            .map(|(id, mut item)| {
                let definition = design.definitions.get(&item.definition);
                item.roles
                    .extend(definition.map(|d| d.roles.clone()).unwrap_or_default());
                (id, item.roles, definition.is_some())
            })
            .collect())
    }
}

/// Omit an entry that is out of scope, unless the project adopted it.
fn rule(record: &Record, local: &Local, adopted: bool) -> Option<Value> {
    let (verdict, reasons) = record.content.applies_to.check(&local.subject, false);
    let effect = match (adopted, verdict) {
        (true, Match::Inside) => "obligation",
        (true, Match::Unknown) => "question",
        (true, Match::Outside) => "excluded",
        (false, Match::Outside) => return None,
        (false, _) => "lead",
    };
    Some(
        json!({"entry":record.entry, "revision":record.revision, "kind":record.content.kind,
        "title":record.content.title, "match":verdict, "reasons":reasons, "effect":effect}),
    )
}
