//! Explicit grants and packages passed by value.
use super::entries::{Notice, Record};
use super::scope::{Match, Subject};
use super::*;
use serde::Serialize;

const FORMAT: &str = "etra.library-package/1";
const MAX_FILES: u64 = 16 << 20;
const MAX_REVISIONS: usize = 1000;

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Search,
    Transfer,
}

impl Access {
    fn name(self) -> &'static str {
        match self {
            Access::Search => "search",
            Access::Transfer => "transfer",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    destination: String,
    entry: String,
    access: Access,
    allow: bool,
    #[serde(default)]
    onward: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discover {
    destination: String,
    text: Option<String>,
    roles: Option<Names>,
    #[serde(default)]
    conditions: Facts,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    format: String,
    id: String,
    source: String,
    destination: String,
    exported_at: i64,
    root: String,
    revisions: Vec<Carried>,
    corrections: Vec<Notice>,
    artifacts: Vec<File>,
    missing: Vec<Value>,
}

/// Keep the record as text. A second JSON encoder could change its digest.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Carried {
    record: String,
    onward: bool,
    policy: i64,
}

/// policy counts the source's decisions about this entry and receiver. It gives packages
/// an order that clocks cannot, and discloses no decision about another entry or project.
struct Permit {
    onward: bool,
    policy: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    sha256: String,
    size: u64,
    #[serde(default)]
    hex: String,
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)].into());
        out.push(DIGITS[usize::from(b & 15)].into());
    }
    out
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    let digit = |c: u8| char::from(c).to_digit(16).context("invalid hex");
    ensure!(text.len().is_multiple_of(2), "invalid hex");
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|[high, low]| Ok((digit(*high)? * 16 + digit(*low)?) as u8))
        .collect()
}

impl Library<'_> {
    pub fn grant(&self, grant: &Grant) -> Result<Value> {
        uuid(&grant.destination)?;
        ensure!(
            grant.destination != self.id(),
            "a project needs no grant to itself"
        );
        ensure!(grant.allow || !grant.onward, "a refusal cannot be onward");
        if grant.entry != "*" {
            ensure!(
                self.head(&grant.entry)?.is_some(),
                "unknown_entry: {}",
                grant.entry
            );
        }
        let access = grant.access.name();
        self.tx.execute(
            "INSERT INTO library_grant
                (destination, entry, access, allow, onward, store, reason, recorded_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                grant.destination,
                grant.entry,
                access,
                grant.allow,
                grant.onward,
                self.location()?,
                self.reason,
                self.now
            ],
        )?;
        Ok(
            json!({"destination":grant.destination, "entry":grant.entry, "access":access,
            "allow":grant.allow, "onward":grant.onward}),
        )
    }

    /// The latest grant for each destination, entry and access. The owner also sees refusals.
    pub fn grants(&self) -> Result<Vec<Value>> {
        self.values(
            "SELECT json_object('destination', destination, 'entry', entry, 'access', access,
                'allow', json(iif(allow, 'true', 'false')), 'onward', json(iif(onward, 'true', 'false')),
                'active', json(iif(allow AND store<>?, 'false', 'true')), 'recorded_at', recorded_at)
             FROM library_grant WHERE seq IN
                (SELECT max(seq) FROM library_grant GROUP BY destination, entry, access)
             ORDER BY seq",
            [self.location()?],
        )
    }

    /// Return the terms under which the destination may have the entry, or None.
    fn permitted(&self, to: &str, record: &Record, access: Access) -> Result<Option<Permit>> {
        let mut entry = record.entry.clone();
        loop {
            // A copy keeps the restriction of its source, and so does each fork of it.
            let (project, origin): (String, Option<String>) = match self.tx.query_row(
                "SELECT project, json_extract(record, '$.origin.entry') FROM library_revision
                 WHERE entry=? LIMIT 1",
                [&entry],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ) {
                Ok(row) => row,
                Err(rusqlite::Error::QueryReturnedNoRows) => break,
                Err(e) => return Err(e.into()),
            };
            if project != self.id() {
                // Only a later grant of the same source lifts a refusal, in whatever order the
                // packages arrived. A copied source can repeat a policy number, so a tie refuses.
                let refusals: Option<i64> = self.one(
                    "SELECT count(*) FROM library_import AS a WHERE entry=? AND NOT onward
                     AND NOT EXISTS (SELECT 1 FROM library_import AS b WHERE b.entry=a.entry
                        AND b.source=a.source AND b.onward AND b.policy > a.policy
                        AND b.exported_at >= a.exported_at)",
                    [&entry],
                )?;
                if refusals != Some(0) {
                    return Ok(None);
                }
                // The source granted onward use of everything in its own fork.
                break;
            }
            match origin {
                Some(origin) => entry = origin,
                None => break,
            }
        }
        // A decision about the entry overrides one about the whole library.
        let decision: Option<(i64, bool, bool, String)> = self
            .tx
            .query_row(
                "SELECT seq, allow, onward, store FROM library_grant
                 WHERE destination=? AND access=? AND entry IN (?, '*')
                 ORDER BY entry='*', seq DESC LIMIT 1",
                params![to, access.name(), record.entry],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((seq, true, onward, store)) = decision else {
            return Ok(None);
        };
        if store != self.location()? {
            return Ok(None);
        }
        let policy: Option<i64> = self.one(
            "SELECT count(*) FROM library_grant
             WHERE destination=? AND access=? AND entry IN (?, '*') AND seq<=?",
            params![to, access.name(), record.entry, seq],
        )?;
        Ok(policy.map(|policy| Permit { onward, policy }))
    }

    /// Match only what the result discloses. An empty answer says nothing about hidden entries.
    pub fn discover(&self, query: &Discover) -> Result<Value> {
        uuid(&query.destination)?;
        query.conditions.values().try_for_each(Fact::validate)?;
        let context = query.roles.is_some() || !query.conditions.is_empty();
        let subject = Subject {
            roles: query.roles.clone().unwrap_or_default(),
            roles_complete: query.roles.is_some(),
            conditions: query.conditions.clone(),
        };
        let text = query.text.as_deref().unwrap_or_default().to_lowercase();
        let mut results = Vec::new();
        for r in self.entries()? {
            if self
                .permitted(&query.destination, &r, Access::Search)?
                .is_none()
            {
                continue;
            }
            let c = &r.content;
            let mut fields = c.applies_to.roles.iter().chain([&c.kind, &c.title]);
            if !fields.any(|f| f.to_lowercase().contains(&text)) {
                continue;
            }
            let (verdict, reasons) = c.applies_to.check(&subject, false);
            if context && verdict == Match::Outside {
                continue;
            }
            results.push(json!({
                "entry": r.entry, "revision": r.revision, "source": r.project, "kind": c.kind,
                "title": c.title, "applies_to": c.applies_to,
                "adopted": self.adopted(&r.entry)?.as_ref() == Some(&r.revision),
                "match": context.then_some(verdict), "reasons": if context { reasons } else { vec![] },
            }));
        }
        Ok(json!({"destination":query.destination, "as_of":self.now, "results":results}))
    }

    pub fn export(&self, destination: &str, revision: &str) -> Result<Value> {
        uuid(destination)?;
        let root = self.record(revision)?;
        let mut package = Package {
            format: FORMAT.into(),
            id: Uuid::new_v4().to_string(),
            source: self.id().into(),
            destination: destination.into(),
            exported_at: self.now,
            root: revision.into(),
            revisions: vec![],
            corrections: vec![],
            artifacts: vec![],
            missing: vec![],
        };
        ensure!(
            self.permitted(destination, &root, Access::Transfer)?
                .is_some(),
            "not_permitted"
        );
        let mut queue = std::collections::VecDeque::from([root]);
        let mut seen = Names::from([revision.to_owned()]);
        let mut entries = Names::new();
        let mut size = 0;
        while let Some(record) = queue.pop_front() {
            let permit = self
                .permitted(destination, &record, Access::Transfer)?
                .context("not_permitted")?;
            for (kind, r) in record.references() {
                if !seen.insert(r.revision.clone()) {
                    continue;
                }
                let target = match self.find(&r.revision)? {
                    Some(t) if self.permitted(destination, &t, Access::Transfer)?.is_some() => t,
                    // Do not tell the receiver whether this is absent or withheld.
                    _ => {
                        package
                            .missing
                            .push(json!({"kind":kind, "revision":r.revision,
                            "needed_by":record.revision, "reason":"unavailable"}));
                        continue;
                    }
                };
                queue.push_back(target);
            }
            for a in &record.content.artifacts {
                if package.artifacts.iter().any(|f| f.sha256 == a.sha256) {
                    continue;
                }
                let reason = if !self.available(a)? {
                    "unavailable"
                } else if a.size > MAX_FILES - size {
                    "size_limit"
                } else {
                    size += a.size;
                    package.artifacts.push(File {
                        sha256: a.sha256.clone(),
                        size: a.size,
                        hex: String::new(),
                    });
                    continue;
                };
                package
                    .missing
                    .push(json!({"kind":"artifact", "name":a.name,
                    "needed_by":record.revision, "reason":reason}));
            }
            if entries.insert(record.entry.clone()) {
                let notices = self.notices(&record.entry)?;
                let ids: Vec<_> = notices.iter().map(|n| &n.revision).collect();
                self.tx.execute(
                    "INSERT INTO library_export
                        (package, destination, entry, revision, corrections, recorded_at)
                     VALUES (?, ?, ?, ?, ?, ?)",
                    params![
                        package.id,
                        destination,
                        record.entry,
                        record.revision,
                        serde_json::to_string(&ids)?,
                        self.now
                    ],
                )?;
                package.corrections.extend(notices);
            }
            let text = self.one(
                "SELECT record FROM library_revision WHERE revision=?",
                [&record.revision],
            )?;
            package.revisions.push(Carried {
                record: text.context("missing record")?,
                onward: permit.onward,
                policy: permit.policy,
            });
            ensure!(
                package.revisions.len() <= MAX_REVISIONS,
                "package exceeds {MAX_REVISIONS} revisions"
            );
        }
        Ok(json!({"package":package}))
    }

    /// Add the file bytes and the digest that the stored receipt omits.
    pub fn deliver_package(
        &self,
        destination: &str,
        revision: &str,
        mut receipt: Value,
    ) -> Result<Value> {
        let mut package: Package = serde_json::from_value(receipt["package"].take())?;
        for carried in &package.revisions {
            let record: Record = serde_json::from_str(&carried.record)?;
            // The package is a new disclosure on its original terms.
            let permit = self.permitted(destination, &record, Access::Transfer)?;
            ensure!(
                permit.is_some_and(|p| p.onward || !carried.onward),
                "not_permitted"
            );
        }
        ensure!(package.root == revision, "package integrity failure");
        for file in &mut package.artifacts {
            file.hex = hex(&self.bytes(&entries::Artifact {
                name: file.sha256.clone(),
                sha256: file.sha256.clone(),
                size: file.size,
            })?);
        }
        let mut package = serde_json::to_value(&package)?;
        package["digest"] = json!(digest(&serde_json::to_vec(&package)?));
        receipt["package"] = package;
        Ok(receipt)
    }

    pub fn notices(&self, entry: &str) -> Result<Vec<Notice>> {
        self.values(
            "SELECT record FROM library_correction WHERE entry=? ORDER BY seq",
            [entry],
        )?
        .into_iter()
        .map(|n| Ok(serde_json::from_value(n)?))
        .collect()
    }

    pub fn import(&self, mut package: Value) -> Result<Value> {
        let claimed = package
            .as_object_mut()
            .and_then(|p| p.remove("digest"))
            .context("package_integrity: missing digest")?;
        ensure!(
            claimed == digest(&serde_json::to_vec(&package)?),
            "package_integrity"
        );
        ensure!(package["format"] == FORMAT, "unsupported package format");
        let package: Package = serde_json::from_value(package).context("invalid package")?;
        uuid(&package.source)?;
        uuid(&package.id)?;
        ensure!(
            package.destination == self.id() && package.source != self.id(),
            "wrong_destination"
        );
        ensure!(
            package.exported_at <= self.now,
            "the package is from the future"
        );

        let mut records = Vec::new();
        let mut wanted = BTreeMap::new();
        for carried in &package.revisions {
            let record: Record = serde_json::from_str(&carried.record).context("invalid record")?;
            record.validate()?;
            ensure!(carried.policy > 0, "invalid policy number");
            for a in &record.content.artifacts {
                wanted.insert(a.sha256.clone(), a.size);
            }
            records.push((record, carried));
        }
        ensure!(
            records.iter().any(|(r, _)| r.revision == package.root),
            "package lacks its root"
        );
        for file in &package.artifacts {
            let bytes = unhex(&file.hex)?;
            ensure!(
                wanted.get(&file.sha256) == Some(&file.size)
                    && bytes.len() as u64 == file.size
                    && digest(&bytes) == file.sha256,
                "package_integrity: artifact {}",
                file.sha256
            );
            self.tx.execute(
                "INSERT OR IGNORE INTO library_object VALUES (?, ?)",
                params![file.sha256, bytes],
            )?;
        }

        let (mut added, mut present) = (vec![], vec![]);
        for (record, carried) in &records {
            let prior: Option<String> = self.one(
                "SELECT record FROM library_revision WHERE revision=?",
                [&record.revision],
            )?;
            match prior {
                Some(prior) => {
                    ensure!(
                        prior == carried.record,
                        "revision_conflict: {}",
                        record.revision
                    );
                    present.push(&record.revision);
                }
                None => {
                    self.foreign(&record.entry, &record.project)?;
                    self.insert_record(record, &carried.record)?;
                    added.push(&record.revision);
                }
            }
            if record.project != self.id() {
                self.tx.execute(
                    "INSERT INTO library_import
                        (source, entry, onward, policy, exported_at, received_at)
                     VALUES (?, ?, ?, ?, ?, ?)",
                    params![
                        package.source,
                        record.entry,
                        carried.onward,
                        carried.policy,
                        package.exported_at,
                        self.now
                    ],
                )?;
            }
        }
        let mut corrections = vec![];
        for notice in &package.corrections {
            uuid(&notice.revision)?;
            nonempty(&notice.reason, "correction reason")?;
            notice.affects.validate()?;
            ensure!(
                records
                    .iter()
                    .any(|(r, _)| r.entry == notice.entry && r.project == notice.project),
                "a correction names an entry outside the package"
            );
            if self.insert_notice(notice)? {
                ensure!(
                    notice.project != self.id(),
                    "revision_conflict: {}",
                    notice.revision
                );
                corrections.push(&notice.revision);
            }
        }
        let mut missing = vec![];
        for (record, _) in &records {
            missing.extend(self.missing(record)?);
        }
        Ok(
            json!({"package":package.id, "source":package.source, "exported_at":package.exported_at, "root":package.root,
            "added":added, "present":present, "corrections":corrections, "missing":missing}),
        )
    }

    /// Another project can neither invent a local revision nor take over a known entry.
    fn foreign(&self, entry: &str, project: &str) -> Result<()> {
        let owner: Option<String> = self.one(
            "SELECT project FROM library_revision WHERE entry=? LIMIT 1",
            [entry],
        )?;
        ensure!(
            project != self.id() && owner.is_none_or(|o| o == project),
            "revision_conflict: entry {entry} has another owner or history"
        );
        Ok(())
    }

    /// Record that the receiver reported this package ID after its import.
    pub fn acknowledge(&self, destination: &str, package: &str) -> Result<Value> {
        let known: Option<i64> = self.one(
            "SELECT 1 FROM library_export WHERE destination=? AND package=? LIMIT 1",
            [destination, package],
        )?;
        ensure!(known.is_some(), "unknown_package");
        self.tx.execute(
            "INSERT OR IGNORE INTO library_acknowledged VALUES (?, ?)",
            params![package, self.now],
        )?;
        Ok(json!({"destination":destination, "package":package}))
    }

    /// Corrections that a known or permitted receiver has not acknowledged.
    pub fn pending(&self) -> Result<Value> {
        let destinations: Vec<String> = self.column(
            "SELECT destination FROM library_export UNION
             SELECT destination FROM library_grant WHERE access='transfer' AND allow",
            [],
        )?;
        let mut pending = Vec::new();
        for record in self.entries()? {
            let notices = self.notices(&record.entry)?;
            for to in &destinations {
                let received: Names = self
                    .column(
                        "SELECT value FROM library_export JOIN library_acknowledged USING (package),
                            json_each(corrections) WHERE destination=? AND entry=?",
                        [to, &record.entry],
                    )?
                    .into_iter()
                    .collect();
                let last: Option<String> = self.one(
                    "SELECT revision FROM library_export WHERE destination=? AND entry=? ORDER BY seq DESC LIMIT 1",
                    [to, &record.entry],
                )?;
                let new: Vec<_> = notices
                    .iter()
                    .map(|n| &n.revision)
                    .filter(|n| !received.contains(*n))
                    .collect();
                let allowed = self.permitted(to, &record, Access::Transfer)?.is_some();
                if new.is_empty() || *to == record.project || !allowed && last.is_none() {
                    continue;
                }
                pending.push(
                    json!({"destination":to, "entry":record.entry, "revision":record.revision,
                    "corrections":new, "last_exported":last, "allowed":allowed}),
                );
            }
        }
        Ok(json!({"as_of":self.now, "pending":pending}))
    }

    /// When each source last reached this project. Later corrections there are not visible here.
    pub fn sources(&self) -> Result<Vec<Value>> {
        self.values(
            "SELECT json_object('source', source, 'exported_at', max(exported_at), 'received_at', max(received_at))
             FROM library_import GROUP BY source ORDER BY source",
            [],
        )
    }
}
