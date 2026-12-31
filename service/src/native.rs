//! One managed directory per proposal. All writes go through the locked owner channel.
mod analysis;
mod brief;
mod git;
mod scan;

use crate::{Project, check_head, digest, paths, receipt, retain_manifest, tree};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use scan::Scan;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::api::{fields, text as field};

pub(crate) fn ensure_unmanaged_proposal(db: &Connection, proposal: &str) -> Result<()> {
    if db.table_exists(None, "native_workspace")? {
        let managed: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM native_workspace WHERE proposal=?)",
            [proposal],
            |r| r.get(0),
        )?;
        ensure!(
            !managed,
            "managed proposal: use native.rescan or choose a new proposal"
        );
    }
    Ok(())
}

fn identity(root: &Path) -> Result<String> {
    let metadata = fs::metadata(root)?;
    // APFS can renumber a device at every mount. Creation time survives both
    // renames and remounts. Some Linux filesystems expose no creation time.
    if let Ok(created) = metadata.created()
        && let Ok(since_epoch) = created.duration_since(std::time::UNIX_EPOCH)
    {
        return Ok(format!(
            "birth:{}:{}",
            metadata.ino(),
            since_epoch.as_nanos()
        ));
    }
    Ok(format!("{}:{}", metadata.dev(), metadata.ino()))
}

fn same_directory(root: &Path, expected: &str) -> Result<bool> {
    if expected.starts_with("birth:") {
        return Ok(identity(root)? == expected);
    }
    // Older stores and filesystems without a birth timestamp use the original pair.
    let metadata = fs::metadata(root)?;
    Ok(format!("{}:{}", metadata.dev(), metadata.ino()) == expected)
}

fn draft(
    tx: &Transaction<'_>,
    proposal: &str,
    parent: Option<&str>,
    entries: &[tree::Entry],
    id: &str,
    hash: &str,
) -> Result<Value> {
    let bytes = serde_json::to_vec(entries)?;
    let manifest = digest(&bytes);
    retain_manifest(tx, &manifest, &bytes)?;
    let checkpoint = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO draft (checkpoint, proposal, parent, manifest, request_id, request_hash)
        VALUES (?, ?, ?, ?, ?, ?)",
        params![checkpoint, proposal, parent, manifest, id, hash],
    )?;
    Ok(tx.query_row(
        "SELECT * FROM draft WHERE checkpoint=?",
        [checkpoint],
        receipt,
    )?)
}

fn changes(old: &BTreeMap<String, Value>, new: &BTreeMap<String, Value>) -> Vec<Value> {
    old.keys()
        .chain(new.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|p| old.get(*p) != new.get(*p))
        .map(|path| {
            let kind = if !old.contains_key(path) {
                "added"
            } else if !new.contains_key(path) {
                "removed"
            } else {
                "modified"
            };
            json!({"path":path,"kind":kind,"generated":analysis::generated(path),"actor":"unknown"})
        })
        .collect()
}

enum Capture<'a> {
    Publish(&'a Path, &'a BTreeMap<String, Value>),
    Rescan(&'a BTreeMap<String, Value>),
}

enum Destination<'a> {
    Check,
    Publish(Option<&'a Path>),
}

fn verified_capture(
    project: &Project,
    scan: &Scan,
    source: &Path,
    capture: Capture<'_>,
) -> Result<Vec<tree::Entry>> {
    let (entries, previous) = match capture {
        Capture::Publish(stage, selected) => {
            Scan::copy(source, stage, selected, true)?;
            let entries = tree::capture(project, stage)?;
            ensure!(
                serde_json::to_value(&entries)? == json!(selected.values().collect::<Vec<_>>()),
                "selection changed during copy"
            );
            (entries, None)
        }
        Capture::Rescan(previous) => {
            let entries = scan
                .entries
                .values()
                .map(tree::Entry::deserialize)
                .collect::<Result<Vec<_>, _>>()?;
            tree::stage_selection(project, &entries, |name| scan::regular(source, name))?;
            (entries, Some(previous))
        }
    };
    ensure!(
        Scan::read(project, source, previous)?.token()? == scan.token()?,
        "source changed during copy"
    );
    Ok(entries)
}

impl Project {
    pub(crate) fn native_api(&mut self, request: &Value) -> Result<Value> {
        let op = field(request, "op")?;
        if op == "native.check_path" {
            fields(request, &["path"])?;
            let path = Path::new(field(request, "path")?);
            ensure!(path.is_absolute(), "expected absolute path");
            self.native_destination(path, Destination::Check)?;
            return Ok(json!({"allowed":true}));
        }
        if matches!(op, "native.list" | "native.sync") {
            fields(request, &[])?;
            let mut workspaces = Vec::new();
            if self.db.table_exists(None, "native_workspace")? {
                let proposals = self
                    .db
                    .prepare("SELECT proposal FROM native_workspace ORDER BY proposal")?
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                for proposal in proposals {
                    workspaces.push(self.reconcile(&proposal, op, false)?);
                }
            }
            return Ok(json!({"workspaces":workspaces}));
        }
        self.db.execute_batch("CREATE TABLE IF NOT EXISTS native_workspace (
            proposal TEXT PRIMARY KEY, destination TEXT UNIQUE NOT NULL, identity TEXT NOT NULL,
            original TEXT NOT NULL REFERENCES draft(checkpoint), head TEXT NOT NULL REFERENCES draft(checkpoint),
            source TEXT, published INTEGER NOT NULL
        ) STRICT;
        CREATE TABLE IF NOT EXISTS intake_receipt (
            checkpoint TEXT PRIMARY KEY REFERENCES draft(checkpoint), origin TEXT NOT NULL
        ) STRICT;
        CREATE TABLE IF NOT EXISTS native_pin (
            source TEXT NOT NULL, pin TEXT NOT NULL, sha256 TEXT NOT NULL, original TEXT NOT NULL REFERENCES draft(checkpoint),
            PRIMARY KEY(source, pin)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS native_detachment (
            request_id TEXT PRIMARY KEY, request_hash TEXT NOT NULL, checkpoint TEXT NOT NULL REFERENCES draft(checkpoint)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS native_interruption (
            checkpoint TEXT PRIMARY KEY REFERENCES draft(checkpoint)
        ) STRICT;")?;
        fields(
            request,
            match op {
                "native.inventory" => &["source"],
                "native.adopt" => &[
                    "source",
                    "include",
                    "inventory",
                    "proposal",
                    "destination",
                    "request_id",
                ],
                "native.fork" => &[
                    "checkpoint",
                    "proposal",
                    "destination",
                    "request_id",
                    "auto_sync",
                ],
                "native.status" => &["proposal"],
                "native.rescan" => &["proposal", "interrupted"],
                "native.detach" => &["proposal", "expected", "request_id"],
                "native.inspect" => &["checkpoint", "previous"],
                "native.brief" => &["checkpoint", "previous", "query"],
                _ => bail!("unknown native operation"),
            },
        )?;
        match op {
            "native.inventory" => {
                let source = paths::directory(Path::new(field(request, "source")?))?;
                let scan = Scan::read(self, &source, None)?;
                let mut result = analysis::inspect(&scan);
                result["collisions"] = self.pin_collisions(&result)?;
                result["source"] = json!(source);
                result["inventory"] = json!(scan.token()?);
                result["excluded"] = json!(scan.excluded);
                result["repositories"] = json!(scan.repositories);
                Ok(result)
            }
            "native.adopt" | "native.fork" => self.start_native(request),
            "native.status" | "native.rescan" => {
                let interrupted = request
                    .get("interrupted")
                    .map(|v| v.as_bool().context("expected boolean interrupted"))
                    .transpose()?
                    .unwrap_or(false);
                self.reconcile(field(request, "proposal")?, op, interrupted)
            }
            "native.detach" => self.detach_native(request),
            "native.brief" => self.native_brief(request),
            "native.inspect" => {
                let checkpoint = field(request, "checkpoint")?;
                let scan = Scan::checkpoint(self, checkpoint)?;
                let mut report = analysis::inspect(&scan);
                report["collisions"] = self.pin_collisions(&report)?;
                report["interface_changes"] = json!([]);
                report["checkpoint"] = json!(checkpoint);
                report["provenance"] = self.native_origin(checkpoint)?;
                report["interrupted"] = json!(self.interrupted(checkpoint)?);
                if let Some(previous) = request.get("previous") {
                    let previous = previous.as_str().context("expected previous checkpoint")?;
                    let older = Scan::checkpoint(self, previous)?;
                    report["previous"] = json!(previous);
                    report["changes"] = json!(changes(&older.entries, &scan.entries));
                    let before = analysis::inspect(&older);
                    report["interface_changes"] = analysis::interfaces(&before, &report);
                    report["impact"] = analysis::impact(&before, &report);
                }
                Ok(report)
            }
            _ => bail!("unknown native operation"),
        }
    }

    fn pin_collisions(&self, report: &Value) -> Result<Value> {
        // A single intake can contain several registers with the same project name.
        // Show each distinct variant before adoption can index the first one.
        let mut incoming = BTreeMap::<_, BTreeMap<_, _>>::new();
        for record in report["records"].as_array().into_iter().flatten() {
            if let (Some(project), Some(pin)) =
                (record["source_project"].as_str(), record["pin"].as_str())
            {
                incoming
                    .entry((project, pin))
                    .or_default()
                    .entry(field(record, "sha256")?)
                    .or_insert(field(record, "path")?);
            }
        }
        let mut collisions = Vec::new();
        let mut prior = self
            .db
            .prepare("SELECT sha256,original FROM native_pin WHERE source=? AND pin=?")?;
        for ((project, pin), variants) in incoming {
            let (first, first_path) = variants.first_key_value().unwrap();
            for (sha, path) in variants.iter().skip(1) {
                collisions.push(json!({
                    "source":project, "pin":pin, "path":path, "sha256":sha,
                    "previous_path":first_path, "previous_sha256":first
                }));
            }
            // A stored variant already in this group adds no new conflict.
            if let Some((old, original)) = prior
                .query_row(params![project, pin], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .optional()?
                && !variants.contains_key(old.as_str())
            {
                for (sha, path) in variants {
                    collisions.push(json!({
                        "source":project, "pin":pin, "path":path, "sha256":sha,
                        "original":original, "previous_sha256":old
                    }));
                }
            }
        }
        Ok(json!(collisions))
    }

    fn interrupted(&self, checkpoint: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM native_interruption WHERE checkpoint=?)",
            [checkpoint],
            |r| r.get(0),
        )?)
    }

    fn native_origin(&self, checkpoint: &str) -> Result<Value> {
        let origin = self
            .db
            .query_row(
                "WITH RECURSIVE lineage(id) AS (
                    SELECT ? UNION SELECT parent FROM draft JOIN lineage ON checkpoint=id WHERE parent IS NOT NULL
                 )
                 SELECT origin FROM intake_receipt JOIN lineage ON checkpoint=id",
                [checkpoint],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(match origin {
            Some(s) => serde_json::from_str(&s)?,
            None => Value::Null,
        })
    }

    pub(crate) fn ensure_independent_destination(&self, path: &Path) -> Result<()> {
        self.native_destination(path, Destination::Publish(None))
            .map(|_| ())
    }

    fn native_destination(&self, requested: &Path, use_as: Destination<'_>) -> Result<PathBuf> {
        let path = paths::absolute(requested)?;
        let parent = paths::directory(path.parent().context("missing parent")?)?;
        let dest = parent.join(path.file_name().context("missing name")?);
        // A preflight can name an existing folder. Include it in the identity checks.
        let mut directory = parent.as_path();
        match use_as {
            Destination::Check => match fs::symlink_metadata(&dest) {
                Ok(m) if m.is_dir() => directory = &dest,
                Ok(m) => {
                    ensure!(!m.is_symlink(), "unsafe symlink: {}", dest.display());
                    ensure!(m.is_file() && m.nlink() == 1, "expected independent file");
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            },
            Destination::Publish(Some(source)) => paths::ensure_outside(directory, source)?,
            Destination::Publish(None) => (),
        }
        paths::ensure_outside(directory, &self.root)?;
        // Keep the original root protected after detach without retaining its host path.
        if self.db.table_exists(None, "intake_receipt")? {
            let mut ancestors = dest
                .ancestors()
                .map(|a| digest(a.as_os_str().as_encoded_bytes()))
                .collect::<BTreeSet<_>>();
            // Also protect the directory under another mount alias or after a rename.
            for path in directory.ancestors() {
                ancestors.insert(digest(identity(path)?.as_bytes()));
            }
            let mut stmt = self.db.prepare(
                "SELECT json_extract(origin,'$.source_id'), json_extract(origin,'$.source_directory_id')
                 FROM intake_receipt",
            )?;
            for row in stmt.query_map([], |r| Ok([r.get::<_, Option<String>>(0)?, r.get(1)?]))? {
                ensure!(
                    !row?.iter().flatten().any(|id| ancestors.contains(id)),
                    "overlapping original source"
                );
            }
        }
        if !self.db.table_exists(None, "native_workspace")? {
            return Ok(dest);
        }
        let mut stmt = self
            .db
            .prepare("SELECT destination,source,published FROM native_workspace")?;
        for entry in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })? {
            let (destination, source, published) = entry?;
            ensure!(
                (!published && matches!(use_as, Destination::Publish(_)))
                    || dest != Path::new(&destination),
                "destination already managed: use native.detach before reuse"
            );
            for other in [Some(destination.as_str()), source.as_deref()]
                .into_iter()
                .flatten()
            {
                let other = Path::new(other);
                ensure!(
                    !directory.starts_with(other),
                    "overlapping working copies or source"
                );
                if other.try_exists()? {
                    paths::ensure_outside(directory, other)?;
                }
            }
        }
        Ok(dest)
    }

    fn detach_native(&mut self, request: &Value) -> Result<Value> {
        let id = field(request, "request_id")?;
        let proposal = field(request, "proposal")?;
        let expected = field(request, "expected")?;
        let hash = digest(&serde_json::to_vec(request)?);
        let receipt =
            json!({"detached":true,"proposal":proposal,"request_id":id,"checkpoint":expected});
        if let Some(old) = self
            .db
            .query_row(
                "SELECT request_hash FROM native_detachment WHERE request_id=?",
                [id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            ensure!(old == hash, "request_mismatch");
            return Ok(receipt);
        }
        let used: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM draft WHERE request_id=?)",
            [id],
            |r| r.get(0),
        )?;
        ensure!(
            !used && self.decision_receipt(id)?.is_none(),
            "request_mismatch"
        );
        let view = self.reconcile(proposal, "native.status", false)?;
        ensure!(view["checkpoint"] == expected, "head_changed");
        let folder = Path::new(field(&view, "destination")?);
        match fs::symlink_metadata(folder) {
            Ok(_) => ensure!(
                view["unsettled"] == 0 && view["excluded"].as_array().is_some_and(Vec::is_empty),
                "unsaved or unreadable files: check the folder and use native.rescan before detaching"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        let tx = self.db.transaction()?;
        ensure!(
            tx.execute(
                "DELETE FROM native_workspace WHERE proposal=? AND head=?",
                params![proposal, expected]
            )? == 1,
            "head_changed"
        );
        tx.execute(
            "INSERT INTO native_detachment VALUES(?,?,?)",
            params![id, hash, expected],
        )?;
        tx.commit()?;
        Ok(receipt)
    }

    fn start_native(&mut self, request: &Value) -> Result<Value> {
        let proposal = field(request, "proposal")?;
        let id = field(request, "request_id")?;
        let auto_sync = request
            .get("auto_sync")
            .map(|v| v.as_bool().context("expected boolean auto_sync"))
            .transpose()?
            .unwrap_or(true);
        let already_detached: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM native_detachment WHERE request_id=?)",
            [id],
            |r| r.get(0),
        )?;
        ensure!(
            !already_detached && self.decision_receipt(id)?.is_none(),
            "request_mismatch"
        );
        let mut body = request.clone();
        let requested = paths::absolute(Path::new(field(request, "destination")?))?;
        body["destination"] = json!(requested);
        let source = if request["op"] == "native.adopt" {
            let source = paths::absolute(Path::new(field(request, "source")?))?;
            body["source"] = json!(source);
            Some(source)
        } else {
            None
        };
        let hash = digest(&serde_json::to_vec(&body)?);
        if let Some((old,mut prior,dest,published))=self.db.query_row(
            "SELECT d.*,w.destination,w.published FROM draft d LEFT JOIN native_workspace w ON d.checkpoint=w.original WHERE request_id=?",[id],
            |r|Ok((r.get::<_,String>("request_hash")?,receipt(r)?,r.get::<_,Option<String>>("destination")?,r.get::<_,Option<bool>>("published")?))).optional()?{
            ensure!(old==hash,"request_mismatch");
            let destination=dest.context("request_mismatch")?;
            prior["destination"]=json!(destination);
            if published!=Some(true){
                // A crash between the SQL commit and the exclusive rename leaves a retained draft.
                // Never replace an unrelated directory or a surviving writer's edits.
                let path=Path::new(&destination);
                if !path.try_exists()?{
                    self.restore(field(&prior,"checkpoint")?,path)?;
                    self.db.execute("UPDATE native_workspace SET identity=? WHERE proposal=?",params![identity(path)?,proposal])?;
                }
                self.mark_published(proposal,path)?;
            }
            return Ok(prior)
        }
        check_head(&self.db, proposal, None)?;
        let source = source.as_deref().map(paths::directory).transpose()?;
        let destination =
            self.native_destination(&requested, Destination::Publish(source.as_deref()))?;
        let reserved: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM native_workspace WHERE destination=?)",
            [destination.to_str()],
            |r| r.get(0),
        )?;
        ensure!(
            !reserved,
            "publication pending: retry the original request or use native.detach"
        );
        let store = self.root.clone();
        let mut result = paths::publish_directory(&destination, Some(&store), |stage| {
            let mut selected_records = Value::Null;
            let (entries, parent, mut origin) = if let Some(source) = source.as_deref() {
                let include: Vec<String> = serde_json::from_value(request["include"].clone())
                    .context("expected include array")?;
                let scan = Scan::read(self, source, None)?;
                let inventory = scan.token()?;
                ensure!(
                    request.get("inventory").is_none_or(|v| v == &inventory),
                    "inventory_changed"
                );
                let selected = scan.select(&include)?;
                let entries =
                    verified_capture(self, &scan, source, Capture::Publish(stage, &selected))?;
                selected_records = analysis::legacy_selection(&scan, &selected);
                let omitted = scan
                    .entries
                    .keys()
                    .filter(|k| !selected.contains_key(*k))
                    .collect::<Vec<_>>();
                let origin = json!({"source_id":digest(source.as_os_str().as_encoded_bytes()),
                    "source_directory_id":digest(identity(source)?.as_bytes()),"inventory":inventory,"include":include,"omitted":omitted,
                    "repositories":scan.repositories,"excluded":scan.excluded,"coverage":"partial"});
                (entries, None, origin)
            } else {
                let base = field(request, "checkpoint")?;
                let (_, entries) = self.manifest(base)?;
                tree::materialize(&self.root, &entries, Some(stage))?;
                (entries, Some(base), Value::Null)
            };
            let tx = self.db.transaction()?;
            let receipt = draft(&tx, proposal, parent, &entries, id, &hash)?;
            let checkpoint = field(&receipt, "checkpoint")?;
            if parent.is_none() {
                origin["adopted_at"] = json!(checkpoint);
                tx.execute(
                    "INSERT INTO intake_receipt VALUES(?,?)",
                    params![checkpoint, origin.to_string()],
                )?;
            }
            for (project, pin, sha) in analysis::pins(&selected_records) {
                tx.execute(
                    "INSERT INTO native_pin VALUES(?,?,?,?) ON CONFLICT(source,pin) DO NOTHING",
                    params![project, pin, sha, checkpoint],
                )?;
            }
            if let Some(parent) = parent {
                tx.execute("INSERT INTO native_interruption SELECT ? FROM native_interruption WHERE checkpoint=?",params![checkpoint,parent])?;
            }
            tx.execute(
                "INSERT INTO native_workspace VALUES(?,?,?,?,?,?,0)",
                params![
                    proposal,
                    destination.to_str(),
                    identity(stage)?,
                    checkpoint,
                    checkpoint,
                    source.as_deref().and_then(Path::to_str)
                ],
            )?;
            if !auto_sync {
                tx.execute_batch("CREATE TABLE IF NOT EXISTS native_manual_sync (
                    proposal TEXT PRIMARY KEY REFERENCES native_workspace(proposal) ON DELETE CASCADE
                ) STRICT;")?;
                tx.execute("INSERT INTO native_manual_sync VALUES(?)", [proposal])?;
            }
            tx.commit()?;
            Ok(receipt)
        })?;
        self.mark_published(proposal, &destination)?;
        result["destination"] = json!(destination);
        Ok(result)
    }

    fn mark_published(&self, proposal: &str, destination: &Path) -> Result<()> {
        let dir = paths::directory(destination)?;
        ensure!(
            self.db.execute(
                "UPDATE native_workspace SET published=1 WHERE proposal=? AND identity=?",
                params![proposal, identity(&dir)?]
            )? == 1,
            "working directory changed"
        );
        Ok(())
    }

    fn reconcile(&mut self, proposal: &str, op: &str, interrupted: bool) -> Result<Value> {
        let (dest,expected,published,mut response)=self.db.query_row(
            "SELECT d.*,w.destination,w.identity,w.published FROM native_workspace w JOIN draft d ON d.checkpoint=w.head WHERE w.proposal=?",[proposal],
            |r|Ok((r.get::<_,String>("destination")?,r.get::<_,String>("identity")?,r.get::<_,bool>("published")?,receipt(r)?))).optional()?.context("unknown workspace")?;
        let auto_sync = !self.db.table_exists(None, "native_manual_sync")?
            || self.db.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM native_manual_sync WHERE proposal=?)",
                [proposal],
                |r| r.get::<_, bool>(0),
            )?;
        let save = op == "native.rescan" || (op == "native.sync" && auto_sync);
        response["auto_sync"] = json!(auto_sync);
        response["destination"] = json!(dest);
        response["published"] = json!(published);
        response["saved"] = json!(false);
        response["changes"] = json!([]);
        let checkpoint = field(&response, "checkpoint")?.to_owned();
        let mut gaps = Vec::new();
        let result = (|| -> Result<()> {
            ensure!(
                published,
                "publication interrupted, retry the original request"
            );
            let root = paths::directory(Path::new(&dest))?;
            ensure!(
                same_directory(&root, &expected)?,
                "working directory changed"
            );
            check_head(&self.db, proposal, Some(&checkpoint))?;
            let prior = self.show(&checkpoint)?;
            let old = prior["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| (e["path"].as_str().unwrap().to_owned(), e.clone()))
                .collect();
            let scan = Scan::read(self, &root, Some(&old))?;
            response["excluded"] = json!(scan.excluded);
            for item in &scan.excluded {
                let excluded = field(item, "path")?;
                if let Some(retained) = old.keys().find(|p| Path::new(p).starts_with(excluded)) {
                    bail!(
                        "cannot read retained path {retained}: {}",
                        field(item, "reason")?
                    );
                }
            }
            let delta = changes(&old, &scan.entries);
            response["unsettled"] = json!(delta.len());
            response["changes"] = json!(delta);
            if !scan.excluded.is_empty() {
                gaps.push("Excluded paths were not captured".to_owned());
            }
            let report = analysis::inspect(&scan);
            response["missing"] = report["missing"].clone();
            if report["missing"].as_array().is_some_and(|m| !m.is_empty()) {
                gaps.push("Missing inputs".to_owned());
            }
            gaps.extend(
                report["gaps"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(str::to_owned)),
            );
            if save && !delta.is_empty() {
                let is_file = |entry: &Value| entry["kind"] == "file";
                if !auto_sync && old.values().any(is_file) {
                    ensure!(
                        scan.entries.iter().any(|(path, entry)| {
                            is_file(entry) && old.get(path).is_some_and(is_file)
                        }),
                        "every saved file is gone"
                    );
                }
                let entries = verified_capture(self, &scan, &root, Capture::Rescan(&old))?;
                // A symlink to the moved writer would still have the expected identity.
                ensure!(
                    same_directory(&paths::directory(Path::new(&dest))?, &expected)?,
                    "working directory changed"
                );
                let id = Uuid::new_v4().to_string();
                let tx = self.db.transaction()?;
                let saved = draft(
                    &tx,
                    proposal,
                    Some(&checkpoint),
                    &entries,
                    &id,
                    &digest(id.as_bytes()),
                )?;
                let next = field(&saved, "checkpoint")?;
                tx.execute(
                    "UPDATE native_workspace SET head=? WHERE proposal=?",
                    params![next, proposal],
                )?;
                if interrupted {
                    tx.execute("INSERT INTO native_interruption VALUES(?)", [next])?;
                }
                tx.commit()?;
                response
                    .as_object_mut()
                    .unwrap()
                    .extend(saved.as_object().unwrap().clone());
                response["saved"] = json!(true);
                response["unsettled"] = json!(0);
            } else if save && auto_sync && interrupted {
                self.db.execute(
                    "INSERT OR IGNORE INTO native_interruption VALUES(?)",
                    [&checkpoint],
                )?;
            }
            if self.interrupted(field(&response, "checkpoint")?)? {
                gaps.push("Interrupted save".to_owned());
            }
            Ok(())
        })();
        if let Err(e) = result {
            gaps.push(format!("Capture unavailable: {e:#}"));
            response["unsettled"] = Value::Null;
        }
        response["state"] = json!(
            if !save && response["unsettled"].as_u64().is_some_and(|n| n > 0) {
                "editing"
            } else if !gaps.is_empty() {
                "partial"
            } else {
                "captured"
            }
        );
        response["gaps"] = json!(gaps);
        Ok(response)
    }
}
