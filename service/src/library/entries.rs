//! Immutable library revisions, forks and local adoption.
use super::*;
use crate::{OBJECTS, tree};
use anyhow::bail;
use serde::Serialize;

const MAX_RECORD: usize = 1 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    entry: Option<String>,
    expected: Option<String>,
    /// The upstream revision that this edit of a fork now takes into account.
    base: Option<String>,
    pub correction: Option<Correction>,
    content: Draft,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    kind: String,
    title: String,
    #[serde(default)]
    applies_to: Scope,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    relations: Vec<DraftRelation>,
    #[serde(default)]
    artifacts: Vec<Source>,
    body: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftRelation {
    #[serde(rename = "type")]
    kind: String,
    revision: String,
}

/// Take a file from a retained checkpoint, or keep one from the previous revision.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    name: String,
    checkpoint: Option<String>,
    path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Correction {
    pub affects: Scope,
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub project: String,
    pub entry: String,
    pub revision: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Content {
    pub kind: String,
    pub title: String,
    pub applies_to: Scope,
    pub requires: Vec<Reference>,
    /// A type and its target. A view shows them as one object.
    pub relations: Vec<(String, Reference)>,
    pub artifacts: Vec<Artifact>,
    pub body: Value,
}

/// The portable part of a revision. The local reason for an edit is not in it.
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub revision: String,
    pub entry: String,
    pub project: String,
    pub number: i64,
    pub parent: Option<String>,
    pub origin: Option<Reference>,
    /// Corrections of this entry that this revision and its parents contain.
    pub corrections: Vec<String>,
    pub content: Content,
    pub recorded_at: i64,
}

/// What a consumer needs in order to judge a correction without the new revision.
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    pub revision: String,
    pub entry: String,
    pub project: String,
    pub affects: Scope,
    pub reason: String,
}

impl Record {
    pub fn reference(&self) -> Reference {
        Reference {
            project: self.project.clone(),
            entry: self.entry.clone(),
            revision: self.revision.clone(),
        }
    }

    pub fn references(&self) -> impl Iterator<Item = (&str, &Reference)> {
        let content = &self.content;
        let requires = content.requires.iter().map(|r| ("requires", r));
        requires.chain(content.relations.iter().map(|(_, r)| ("relation", r)))
    }

    pub fn validate(&self) -> Result<()> {
        let c = &self.content;
        nonempty(&c.kind, "kind")?;
        nonempty(&c.title, "title")?;
        c.applies_to.validate()?;
        ensure!(self.number > 0, "invalid revision number");
        let targets = self.references().map(|(_, r)| r).chain(&self.origin);
        for r in targets.chain([&self.reference()]) {
            [&r.project, &r.entry, &r.revision]
                .into_iter()
                .try_for_each(|id| uuid(id))?;
        }
        self.parent
            .iter()
            .chain(&self.corrections)
            .try_for_each(|id| uuid(id))?;
        let mut names = Names::new();
        for a in &c.artifacts {
            nonempty(&a.name, "artifact name")?;
            ensure!(names.insert(a.name.clone()), "duplicate artifact name");
            ensure!(
                a.sha256.len() == 64 && a.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
                "invalid artifact digest"
            );
        }
        Ok(())
    }
}

impl Library<'_> {
    pub fn find(&self, revision: &str) -> Result<Option<Record>> {
        let text: Option<String> = self.one(
            "SELECT record FROM library_revision WHERE revision=?",
            [revision],
        )?;
        text.map(|s| Ok(serde_json::from_str(&s)?)).transpose()
    }

    pub fn record(&self, revision: &str) -> Result<Record> {
        self.find(revision)?
            .with_context(|| format!("unknown_revision: {revision}"))
    }

    /// The latest revision. A clone of the source could have produced rivals with one number.
    pub fn head(&self, entry: &str) -> Result<Option<Record>> {
        let revision: Option<String> = self.one(
            "SELECT revision FROM library_revision WHERE entry=? ORDER BY number DESC, seq DESC LIMIT 1",
            [entry],
        )?;
        revision.map(|r| self.record(&r)).transpose()
    }

    pub fn entries(&self) -> Result<Vec<Record>> {
        let ids: Vec<String> = self.column(
            "SELECT entry FROM library_revision GROUP BY entry ORDER BY min(seq)",
            [],
        )?;
        ids.iter()
            .map(|id| self.head(id)?.context("missing head"))
            .collect()
    }

    pub fn adopted(&self, entry: &str) -> Result<Option<String>> {
        self.one(
            "SELECT revision FROM library_adoption WHERE entry=? ORDER BY seq DESC LIMIT 1",
            [entry],
        )
    }

    pub fn insert_record(&self, record: &Record, text: &str) -> Result<()> {
        ensure!(text.len() <= MAX_RECORD, "library record exceeds 1 MiB");
        self.tx.execute(
            "INSERT INTO library_revision (revision, entry, project, number, record) VALUES (?, ?, ?, ?, ?)",
            params![record.revision, record.entry, record.project, record.number, text],
        )?;
        Ok(())
    }

    pub fn insert_notice(&self, notice: &Notice) -> Result<bool> {
        let text = serde_json::to_string(notice)?;
        let prior: Option<String> = self.one(
            "SELECT record FROM library_correction WHERE revision=?",
            [&notice.revision],
        )?;
        if let Some(prior) = prior {
            ensure!(prior == text, "correction_conflict: {}", notice.revision);
            return Ok(false);
        }
        self.tx.execute(
            "INSERT INTO library_correction (revision, entry, record) VALUES (?, ?, ?)",
            params![notice.revision, notice.entry, text],
        )?;
        Ok(true)
    }

    pub fn available(&self, a: &Artifact) -> Result<bool> {
        let imported: Option<i64> =
            self.one("SELECT 1 FROM library_object WHERE sha256=?", [&a.sha256])?;
        Ok(imported.is_some() || self.project.root.join(OBJECTS).join(&a.sha256).is_file())
    }

    pub fn bytes(&self, a: &Artifact) -> Result<Vec<u8>> {
        let imported: Option<Vec<u8>> = self.one(
            "SELECT bytes FROM library_object WHERE sha256=?",
            [&a.sha256],
        )?;
        let Some(bytes) = imported else {
            let mut bytes = Vec::new();
            tree::read_object(&self.project.root, &a.sha256, a.size, &mut bytes)
                .with_context(|| format!("artifact unavailable: {}", a.name))?;
            return Ok(bytes);
        };
        ensure!(
            digest(&bytes) == a.sha256 && bytes.len() as u64 == a.size,
            "artifact integrity failure"
        );
        Ok(bytes)
    }

    /// Name what an entry refers to and this store cannot supply.
    pub fn missing(&self, record: &Record) -> Result<Vec<Value>> {
        let mut missing = Vec::new();
        for (kind, r) in record.references() {
            if self.find(&r.revision)?.is_none() {
                missing
                    .push(json!({"kind":kind, "revision":r.revision, "needed_by":record.revision}));
            }
        }
        for a in &record.content.artifacts {
            if !self.available(a)? {
                missing
                    .push(json!({"kind":"artifact", "name":a.name, "needed_by":record.revision}));
            }
        }
        Ok(missing)
    }

    fn reference(&self, revision: &str, previous: Option<&Record>) -> Result<Reference> {
        if let Some(record) = self.find(revision)? {
            return Ok(record.reference());
        }
        // An edit can keep a reference whose target never arrived.
        previous
            .and_then(|p| p.references().find(|(_, r)| r.revision == revision))
            .map(|(_, r)| r.clone())
            .with_context(|| format!("unknown_revision: {revision}"))
    }

    fn source(&self, source: Source, previous: Option<&Record>) -> Result<Artifact> {
        let Source {
            name,
            checkpoint,
            path,
        } = source;
        let (checkpoint, path) = match (checkpoint, path) {
            (Some(checkpoint), Some(path)) => (checkpoint, path),
            (None, None) => {
                return previous
                    .and_then(|p| p.content.artifacts.iter().find(|a| a.name == name))
                    .cloned()
                    .with_context(|| format!("unknown artifact: {name}"));
            }
            _ => bail!("an artifact needs both checkpoint and path"),
        };
        let manifest = self.project.show(&checkpoint)?;
        let entries = manifest["entries"].as_array().context("missing entries")?;
        let file = entries
            .iter()
            .find(|e| e["path"] == path.as_str() && e["kind"] == "file")
            .with_context(|| format!("no file {path:?} in the checkpoint"))?;
        Ok(Artifact {
            name,
            sha256: file["sha256"].as_str().context("missing digest")?.into(),
            size: file["size"].as_u64().context("missing size")?,
        })
    }

    pub fn save(&self, save: Save) -> Result<Value> {
        let previous = match &save.entry {
            Some(entry) => Some(
                self.head(entry)?
                    .with_context(|| format!("unknown_entry: {entry}"))?,
            ),
            None => None,
        };
        if let Some(previous) = &previous {
            ensure!(
                previous.project == self.id(),
                "foreign_entry: fork it before you edit it"
            );
        }
        let head = previous.as_ref().map(|p| p.revision.as_str());
        ensure!(head == save.expected.as_deref(), "head_changed");
        let mut origin = previous.as_ref().and_then(|p| p.origin.clone());
        if let Some(base) = &save.base {
            let base = self.record(base)?.reference();
            let current = origin.context("only a fork has a base")?;
            ensure!(
                current.entry == base.entry,
                "the base must be a revision of the forked entry"
            );
            origin = Some(base);
        }
        let draft = save.content;
        let content = Content {
            kind: draft.kind,
            title: draft.title,
            applies_to: draft.applies_to,
            requires: draft
                .requires
                .iter()
                .map(|r| self.reference(r, previous.as_ref()))
                .collect::<Result<_>>()?,
            relations: draft
                .relations
                .into_iter()
                .map(|r| {
                    nonempty(&r.kind, "relation type")?;
                    Ok((r.kind, self.reference(&r.revision, previous.as_ref())?))
                })
                .collect::<Result<_>>()?,
            artifacts: draft
                .artifacts
                .into_iter()
                .map(|a| self.source(a, previous.as_ref()))
                .collect::<Result<_>>()?,
            body: draft.body,
        };
        self.append(previous, origin, content, save.correction)
    }

    pub fn fork(&self, from: &str) -> Result<Value> {
        let source = self.record(from)?;
        let origin = Some(source.reference());
        self.append(None, origin, source.content, None)
    }

    fn append(
        &self,
        previous: Option<Record>,
        origin: Option<Reference>,
        content: Content,
        correction: Option<Correction>,
    ) -> Result<Value> {
        let revision = Uuid::new_v4().to_string();
        let mut record = Record {
            revision: revision.clone(),
            entry: Uuid::new_v4().to_string(),
            project: self.id().into(),
            number: 1,
            parent: None,
            origin,
            corrections: vec![],
            content,
            recorded_at: self.now,
        };
        let corrects = correction.is_some();
        ensure!(
            !corrects || previous.is_some(),
            "a correction needs an earlier revision"
        );
        if let Some(previous) = previous {
            record.entry = previous.entry;
            record.number = previous.number + 1;
            record.parent = Some(previous.revision);
            record.corrections = previous.corrections;
        }
        if let Some(Correction {
            mut affects,
            reason,
        }) = correction
        {
            nonempty(&reason, "correction reason")?;
            // Without roles, a condition alone would reach unrelated subjects.
            if affects.roles.is_empty() {
                affects.roles = record.content.applies_to.roles.clone();
            }
            affects.validate()?;
            record.corrections.push(revision.clone());
            self.insert_notice(&Notice {
                revision: revision.clone(),
                entry: record.entry.clone(),
                project: record.project.clone(),
                affects,
                reason,
            })?;
        }
        record.validate()?;
        self.insert_record(&record, &serde_json::to_string(&record)?)?;
        Ok(json!({
            "entry": record.entry, "revision": revision, "number": record.number,
            "parent": record.parent, "origin": record.origin, "correction": corrects,
            "missing": self.missing(&record)?,
        }))
    }

    pub fn adopt(
        &self,
        entry: &str,
        revision: Option<&str>,
        expected: Option<&str>,
    ) -> Result<Value> {
        let mut missing = vec![];
        ensure!(self.head(entry)?.is_some(), "unknown_entry: {entry}");
        if let Some(revision) = revision {
            let record = self.record(revision)?;
            ensure!(
                record.entry == entry,
                "the revision belongs to another entry"
            );
            ensure!(
                !record.content.applies_to.is_unbounded(),
                "scope_required: an adopted rule needs a role or condition"
            );
            missing = self.missing(&record)?;
        }
        ensure!(
            self.adopted(entry)?.as_deref() == expected,
            "adoption_changed"
        );
        self.tx.execute(
            "INSERT INTO library_adoption (entry, revision, reason, recorded_at) VALUES (?, ?, ?, ?)",
            params![entry, revision, self.reason, self.now],
        )?;
        Ok(json!({"entry":entry, "revision":revision, "previous":expected, "missing":missing}))
    }

    fn view(&self, record: &Record) -> Result<Value> {
        let mut view = serde_json::to_value(record)?;
        let relations = record.content.relations.iter();
        view["content"]["relations"] = relations
            .map(|(kind, r)| {
                json!({"type":kind, "project":r.project, "entry":r.entry, "revision":r.revision})
            })
            .collect();
        let head = self.head(&record.entry)?.context("missing head")?;
        view["head"] = json!(head.revision == record.revision);
        view["local"] = json!(record.project == self.id());
        view["adopted"] = json!(self.adopted(&record.entry)?.as_ref() == Some(&record.revision));
        view["missing"] = json!(self.missing(record)?);
        view["correction"] = self
            .values(
                "SELECT record FROM library_correction WHERE revision=?",
                [&record.revision],
            )?
            .pop()
            .unwrap_or_default();
        Ok(view)
    }

    pub fn show(&self, revision: &str) -> Result<Value> {
        let mut view = self.view(&self.record(revision)?)?;
        let mut related = Vec::new();
        for other in self.entries()? {
            for (kind, target) in &other.content.relations {
                if target.revision == revision {
                    related.push(json!({"type":kind, "entry":other.entry,
                        "revision":other.revision, "title":other.content.title}));
                }
            }
        }
        view["related_from"] = json!(related);
        Ok(view)
    }

    pub fn history(&self, entry: &str) -> Result<Value> {
        let ids: Vec<String> = self.column(
            "SELECT revision FROM library_revision WHERE entry=? ORDER BY number, seq",
            [entry],
        )?;
        ensure!(!ids.is_empty(), "unknown_entry: {entry}");
        let revisions = ids
            .iter()
            .map(|id| self.view(&self.record(id)?))
            .collect::<Result<Vec<_>>>()?;
        let adoptions = self.values(
            "SELECT json_object('revision', revision, 'reason', reason, 'recorded_at', recorded_at)
             FROM library_adoption WHERE entry=? ORDER BY seq",
            [entry],
        )?;
        Ok(json!({"entry":entry, "revisions":revisions, "adoptions":adoptions}))
    }

    pub fn compare(&self, left: &str, right: &str) -> Result<Value> {
        let content = |id| -> Result<Value> { Ok(self.view(&self.record(id)?)?["content"].take()) };
        let (before, after) = (content(left)?, content(right)?);
        let mut changes = json!({});
        for (field, before) in before.as_object().context("content")? {
            if *before != after[field] {
                changes[field] = json!({"before":before, "after":after[field]});
            }
        }
        Ok(json!({"left":left, "right":right, "changes":changes}))
    }

    pub fn artifact(&self, revision: &str, name: &str) -> Result<Value> {
        let record = self.record(revision)?;
        let mut artifacts = record.content.artifacts.iter();
        let artifact = artifacts
            .find(|a| a.name == name)
            .with_context(|| format!("unknown artifact: {name}"))?;
        let hex = share::hex(&self.bytes(artifact)?);
        Ok(json!({"name":name, "sha256":artifact.sha256, "size":artifact.size, "hex":hex}))
    }

    pub fn status(&self) -> Result<Value> {
        let mut entries = Vec::new();
        for r in self.entries()? {
            // A copied source store can issue two revisions with one number.
            let rivals: Option<i64> = self.one(
                "SELECT count(*) FROM library_revision WHERE entry=? AND number=?",
                params![r.entry, r.number],
            )?;
            entries.push(json!({
                "entry": r.entry, "head": r.revision, "number": r.number, "source": r.project,
                "local": r.project == self.id(), "origin": r.origin, "kind": r.content.kind,
                "title": r.content.title, "applies_to": r.content.applies_to,
                "adopted": self.adopted(&r.entry)?, "missing": self.missing(&r)?,
                "conflict": rivals > Some(1),
            }));
        }
        let bindings: Vec<Value> = self
            .bindings()?
            .iter()
            .map(|b| b.view())
            .collect::<Result<_>>()?;
        Ok(json!({
            "entries": entries, "bindings": bindings, "grants": self.grants()?,
            "sources": self.sources()?,
        }))
    }
}
