//! Single-owner local history. A Project holds the store lock until its connection closes.
mod agents;
mod api;
mod assessment;
mod decisions;
pub mod engineering;
mod evidence;
mod library;
mod manufacturing;
mod native;
mod paths;
mod recovery;
mod tree;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior, params};
use rustix::fs::{FlockOperation, Mode, OFlags, flock, open};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const DB: &str = "project.sqlite";
const OBJECTS: &str = "objects/sha256";
const STAGING: &str = "staging";
const APPLICATION_ID: i32 = i32::from_be_bytes(*b"ETRA");
const SCHEMA_VERSION: i32 = 1;

pub struct Project {
    id: String,
    root: PathBuf,
    db: Connection,
    _lock: File,
}

fn connect(root: &Path, create: bool) -> Result<Connection> {
    ensure!(
        rusqlite::version_number() == 3_053_002,
        "unexpected SQLite version"
    );
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    } else {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            match fs::symlink_metadata(root.join(format!("{DB}{suffix}"))) {
                Ok(m) => ensure!(
                    m.is_file() && m.nlink() == 1,
                    "unsafe store file: {DB}{suffix}"
                ),
                Err(e) if !suffix.is_empty() && e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        // SQLite can recover or remove sidecars even on a rejected open. Creation
        // writes the identity to the main database before switching to WAL.
        let mut header = [0; 72];
        File::from(open(
            root.join(DB),
            OFlags::RDONLY | OFlags::NOFOLLOW,
            Mode::empty(),
        )?)
        .read_exact(&mut header)
        .context("not an ETRA store")?;
        ensure!(
            &header[..16] == b"SQLite format 3\0" && header[68..72] == APPLICATION_ID.to_be_bytes(),
            "not an ETRA store"
        );
        ensure!(
            header[60..64] == SCHEMA_VERSION.to_be_bytes(),
            "unsupported store schema"
        );
    }
    let db = Connection::open_with_flags(root.join(DB), flags)?;
    db.pragma_update(None, "trusted_schema", false)?;
    db.execute_batch("PRAGMA fullfsync=ON; PRAGMA checkpoint_fullfsync=ON;")?;
    if create {
        db.pragma_update(None, "application_id", APPLICATION_ID)?;
        db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    } else {
        let application: i32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        ensure!(application == APPLICATION_ID, "not an ETRA store");
        let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version == SCHEMA_VERSION, "unsupported store schema");
    }
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
    let configured: bool = db.query_row(
        "SELECT journal_mode='wal' AND synchronous=2 AND foreign_keys=1
                AND fullfsync=1 AND checkpoint_fullfsync=1
         FROM pragma_journal_mode, pragma_synchronous, pragma_foreign_keys,
              pragma_fullfsync, pragma_checkpoint_fullfsync",
        [],
        |r| r.get(0),
    )?;
    ensure!(configured, "required SQLite settings unavailable");
    Ok(db)
}

#[derive(Serialize)]
enum Source<'a> {
    Capture {
        tree: PathBuf,
        expected: Option<&'a str>,
    },
    Branch {
        from: &'a str,
    },
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn check_head(db: &Connection, proposal: &str, expected: Option<&str>) -> Result<()> {
    let head: Option<String> = db
        .query_row(
            "SELECT checkpoint FROM draft WHERE proposal=? ORDER BY seq DESC LIMIT 1",
            [proposal],
            |r| r.get(0),
        )
        .optional()?;
    ensure!(head.as_deref() == expected, "head_changed");
    Ok(())
}

fn retain_manifest(db: &Connection, hash: &str, bytes: &[u8]) -> Result<()> {
    let inserted = db.execute(
        "INSERT INTO manifest VALUES (?, ?) ON CONFLICT(digest) DO NOTHING",
        params![hash, bytes],
    )?;
    if inserted == 0 {
        let matches: bool = db.query_row(
            "SELECT entries=? FROM manifest WHERE digest=?",
            params![bytes, hash],
            |r| r.get(0),
        )?;
        ensure!(matches, "manifest integrity failure");
    }
    Ok(())
}

fn receipt(row: &Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "seq": row.get::<_, i64>("seq")?,
        "checkpoint": row.get::<_, String>("checkpoint")?,
        "proposal": row.get::<_, String>("proposal")?,
        "parent": row.get::<_, Option<String>>("parent")?,
        "manifest": row.get::<_, String>("manifest")?,
        "request_id": row.get::<_, String>("request_id")?,
    }))
}

impl Project {
    pub fn create(store: &Path) -> Result<String> {
        paths::publish_directory(store, None, |root| {
            fs::create_dir_all(root.join(OBJECTS))?;
            fs::create_dir(root.join(STAGING))?;
            File::open(root.join("objects"))?.sync_all()?;
            let mut db = connect(root, true)?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(include_str!("schema.sql"))?;
            let id = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO project VALUES (1, ?)", [&id])?;
            tx.commit()?;
            db.close().map_err(|(_, e)| e)?;
            Ok(id)
        })
    }

    pub fn open(store: &Path) -> Result<Self> {
        let root = paths::directory(store).context("cannot open store")?;
        let lock = File::open(&root)?;
        flock(&lock, FlockOperation::NonBlockingLockExclusive).context("store busy")?;
        for dir in [OBJECTS, STAGING] {
            paths::directory(&root.join(dir)).context("invalid store")?;
        }
        let db = connect(&root, false).context("invalid store")?;
        let id: String =
            db.query_row("SELECT id FROM project WHERE singleton=1", [], |r| r.get(0))?;
        let project = Self {
            id: Uuid::parse_str(&id)?.to_string(),
            root,
            db,
            _lock: lock,
        };
        project.clear_abandoned_stage()?;
        Ok(project)
    }

    // The exclusive writer stages one object at a time.
    fn staging_name(&self) -> String {
        format!(".etrad-{}.part", self.id)
    }

    fn clear_abandoned_stage(&self) -> Result<()> {
        let dir = self.root.join(STAGING);
        let name = self.staging_name();
        let restore = self.restore_scratch_prefix();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            // A lookup by path can also match a different spelling on macOS.
            if entry.file_name().to_str().is_some_and(|name| {
                name == restore.trim_end_matches('-') || name.starts_with(&restore)
            }) {
                self.clear_abandoned_restore(&entry.path())?;
                continue;
            }
            if entry.file_name() != name.as_str() {
                continue;
            }
            let meta = entry.metadata()?;
            if meta.is_file()
                && meta.nlink() == 1
                && meta.uid() == rustix::process::geteuid().as_raw()
                && matches!(meta.mode() & 0o7777, 0o400 | 0o600)
            {
                fs::remove_file(entry.path())?;
                File::open(&dir)?.sync_all()?;
            }
        }
        Ok(())
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn list(&self) -> Result<Value> {
        let mut stmt = self.db.prepare(
            "SELECT *, seq = max(seq) OVER (PARTITION BY proposal) AS head FROM draft ORDER BY seq",
        )?;
        let drafts = stmt
            .query_map([], |row| {
                let mut item = receipt(row)?;
                item["head"] = json!(row.get::<_, bool>("head")?);
                Ok(item)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"drafts": drafts}))
    }

    fn manifest(&self, checkpoint: &str) -> Result<(String, Vec<tree::Entry>)> {
        let (hash, bytes): (String, Vec<u8>) = self
            .db
            .query_row(
                "SELECT digest, entries FROM draft JOIN manifest ON manifest.digest=draft.manifest
                 WHERE checkpoint=?",
                [checkpoint],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context("unknown_checkpoint")?;
        ensure!(digest(&bytes) == hash, "manifest integrity failure");
        Ok((hash, serde_json::from_slice(&bytes)?))
    }

    pub fn show(&self, checkpoint: &str) -> Result<Value> {
        let (manifest, entries) = self.manifest(checkpoint)?;
        Ok(json!({"checkpoint": checkpoint, "manifest": manifest, "entries": entries}))
    }

    pub fn restore(&self, checkpoint: &str, destination: &Path) -> Result<Value> {
        let (manifest, entries) = self.manifest(checkpoint)?;
        self.ensure_independent_destination(destination)?;
        paths::publish_directory(destination, Some(&self.root), |stage| {
            tree::materialize(&self.root, &entries, Some(stage))
        })?;
        Ok(json!({"checkpoint": checkpoint, "manifest": manifest}))
    }

    pub fn capture(
        &mut self,
        request_id: &str,
        proposal: &str,
        tree: &Path,
        expected: Option<&str>,
    ) -> Result<Value> {
        self.save(
            request_id,
            proposal,
            Source::Capture {
                tree: paths::absolute(tree)?,
                expected,
            },
        )
    }

    pub fn branch(&mut self, request_id: &str, proposal: &str, from: &str) -> Result<Value> {
        self.save(request_id, proposal, Source::Branch { from })
    }

    fn save(&mut self, request_id: &str, proposal: &str, source: Source<'_>) -> Result<Value> {
        ensure!(
            !request_id.trim().is_empty() && !proposal.trim().is_empty(),
            "empty request ID or proposal"
        );
        let request_hash = digest(&serde_json::to_vec(&(proposal, &source))?);
        let prior = self
            .db
            .query_row(
                "SELECT * FROM draft WHERE request_id=?",
                [request_id],
                |r| Ok((r.get::<_, String>("request_hash")?, receipt(r)?)),
            )
            .optional()?;
        if let Some((hash, result)) = prior {
            ensure!(hash == request_hash, "request_mismatch");
            return Ok(result);
        }
        ensure!(
            self.decision_receipt(request_id)?.is_none(),
            "request_mismatch"
        );

        native::ensure_unmanaged_proposal(&self.db, proposal)?;
        let expected = match source {
            Source::Capture { expected, .. } => expected,
            Source::Branch { .. } => None,
        };
        check_head(&self.db, proposal, expected)?;
        // The project lock serializes staging. Keep large files outside the SQL transaction.
        let (parent, manifest, new_manifest) = match source {
            Source::Capture { tree, .. } => {
                let tree = paths::directory(&tree)?;
                paths::ensure_outside(&tree, &self.root)?;
                paths::ensure_outside(&self.root, &tree)?;
                let bytes = serde_json::to_vec(&tree::capture(self, &tree)?)?;
                (expected, digest(&bytes), Some(bytes))
            }
            Source::Branch { from } => {
                let (hash, entries) = self.manifest(from)?;
                tree::materialize(&self.root, &entries, None)?;
                (Some(from), hash, None)
            }
        };
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_head(&tx, proposal, expected)?;
        if let Some(bytes) = new_manifest {
            retain_manifest(&tx, &manifest, &bytes)?;
        }
        let checkpoint = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO draft (checkpoint, proposal, parent, manifest, request_id, request_hash)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![
                checkpoint,
                proposal,
                parent,
                manifest,
                request_id,
                request_hash
            ],
        )?;
        let result = tx.query_row(
            "SELECT * FROM draft WHERE checkpoint=?",
            [checkpoint],
            receipt,
        )?;
        tx.commit()?;
        Ok(result)
    }
}
