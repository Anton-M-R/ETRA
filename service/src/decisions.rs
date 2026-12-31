use crate::api::{fields, text};
use crate::{Project, STAGING, digest, tree};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Permissions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

// Replay only reversible owner choices. An undo never removes a fact or a publication.
#[derive(Default)]
struct History<'a> {
    choices: Vec<&'a Value>,
    observations: Vec<&'a Value>,
    resolved: HashSet<&'a str>,
    authority_revision: i64,
}

impl<'a> History<'a> {
    fn replay(decisions: &'a [Value]) -> Result<Self> {
        let mut history = Self::default();
        for row in decisions {
            match text(row, "op")? {
                "goal" | "select" | "pause" => history.choices.push(row),
                "undo" => history.choices.retain(|d| d["id"] != row["target"]),
                "observe" => {
                    history.observations.push(row);
                    continue;
                }
                "resolve" => {
                    history.resolved.insert(text(row, "observation")?);
                    continue;
                }
                "check" | "release" => continue,
                _ => bail!("unsupported decision history"),
            }
            history.authority_revision = row["revision"].as_i64().context("missing revision")?;
        }
        Ok(history)
    }

    fn latest(&self, op: &str) -> Option<&'a Value> {
        self.choices.iter().rev().copied().find(|d| d["op"] == op)
    }

    fn intent(&self) -> Option<&'a Value> {
        self.latest("select").map(|d| &d["checkpoint"])
    }

    fn paused(&self) -> Result<bool> {
        match self.latest("pause") {
            Some(d) => d["paused"].as_bool().context("missing pause state"),
            None => Ok(false),
        }
    }

    fn open(&self) -> impl Iterator<Item = &'a Value> + '_ {
        self.observations.iter().copied().filter(|d| {
            !d["id"]
                .as_str()
                .is_some_and(|id| self.resolved.contains(id))
        })
    }

    fn undo_target(&self, request: &Value) -> Result<&'a Value> {
        let Some(target) = request.get("target") else {
            return self.choices.last().copied().context("nothing_to_undo");
        };
        let row = self
            .choices
            .iter()
            .copied()
            .find(|d| d["id"] == *target)
            .context("nothing_to_undo")?;
        ensure!(self.latest(text(row, "op")?) == Some(row), "undo_conflict");
        Ok(row)
    }

    // Closing a report permits another check. It cannot retroactively qualify an old one.
    fn invalidations(&self, decision: &Value) -> Vec<&'a Value> {
        self.observations
            .iter()
            .filter(|o| {
                o["revision"].as_i64() > decision["revision"].as_i64()
                    && applies(o, &decision["manifest"])
            })
            .map(|o| &o["id"])
            .collect()
    }
}

// A different name or a new branch of an identical manifest cannot evade a report.
fn applies(observation: &Value, manifest: &Value) -> bool {
    observation["manifest"].is_null() || observation["manifest"] == *manifest
}

fn write_fields(request: &Value, extra: &[&str]) -> Result<()> {
    let mut keys = vec!["request_id", "expected_revision", "reason"];
    keys.extend(extra);
    fields(request, &keys)
}

// A Linux setgid parent passes the group ID bit to private children.
fn private_identity(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_dir()
            && meta.uid() == rustix::process::geteuid().as_raw()
            && matches!(meta.mode() & 0o7777, 0o700 | 0o2700),
        "unsafe restore scratch"
    );
    Ok(format!("{}-{}", meta.dev(), meta.ino()))
}

impl Project {
    pub(crate) fn restore_scratch_prefix(&self) -> String {
        format!(".etrad-{}.restore-", self.id())
    }

    fn marker_prefix(&self, scratch: &Path) -> Result<String> {
        Ok(format!(
            ".owner-{}-{}-",
            self.id(),
            private_identity(scratch)?
        ))
    }

    // Only the marker for this exact private container and tree permits recursive removal.
    pub(crate) fn clear_abandoned_restore(&self, scratch: &Path) -> Result<()> {
        let Ok(prefix) = self.marker_prefix(scratch) else {
            return Ok(());
        };
        let tree = scratch.join("tree");
        let removed = tree
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let marker = if removed {
            // A kill after deleting the tree can leave just the original marker.
            let mut entries = fs::read_dir(scratch)?;
            let Some(entry) = entries.next().transpose()? else {
                return Ok(());
            };
            let valid = entry
                .file_name()
                .to_str()
                .and_then(|s| s.strip_prefix(&prefix))
                .and_then(|s| s.split_once('-'))
                .is_some_and(|(dev, ino)| dev.parse::<u64>().is_ok() && ino.parse::<u64>().is_ok());
            if !valid || entries.next().is_some() {
                return Ok(());
            }
            entry.path()
        } else {
            let Ok(identity) = private_identity(&tree) else {
                return Ok(());
            };
            scratch.join(format!("{prefix}{identity}"))
        };
        if !fs::symlink_metadata(&marker).is_ok_and(|m| {
            m.is_file()
                && m.nlink() == 1
                && m.len() == 0
                && m.uid() == rustix::process::geteuid().as_raw()
        }) {
            return Ok(());
        }
        if !removed {
            fs::remove_dir_all(tree)?;
            File::open(scratch)?.sync_all()?;
        }
        fs::remove_file(marker)?;
        if fs::read_dir(scratch)?.next().is_none() {
            fs::remove_dir(scratch)?;
        }
        File::open(self.root.join(STAGING))?.sync_all()?;
        Ok(())
    }

    pub(crate) fn decision_receipt(&self, id: &str) -> Result<Option<(String, String)>> {
        if !self.db.table_exists(None, "decision")? {
            return Ok(None);
        }
        Ok(self
            .db
            .query_row(
                "SELECT request_hash, receipt FROM decision WHERE request_id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    fn decisions(&self) -> Result<Vec<Value>> {
        if !self.db.table_exists(None, "decision")? {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .db
            .prepare("SELECT receipt FROM decision ORDER BY revision")?;
        stmt.query_map([], |r| r.get::<_, String>(0))?
            .map(|row| Ok(serde_json::from_str(&row?)?))
            .collect()
    }

    pub(crate) fn status(&self) -> Result<Value> {
        self.decision_view(true)
    }

    /// Authority and known challenges only. This view grants no current file credit.
    pub(crate) fn overview(&self) -> Result<Value> {
        self.decision_view(false)
    }

    fn decision_view(&self, verify_files: bool) -> Result<Value> {
        let decisions = self.decisions()?;
        let history = History::replay(&decisions)?;
        let mut checks = Vec::new();
        let mut releases = Vec::new();
        let mut availability = HashMap::new();
        for row in &decisions {
            let list = match text(row, "op")? {
                "check" => &mut checks,
                "release" => &mut releases,
                _ => continue,
            };
            let checkpoint = text(row, "checkpoint")?;
            let manifest = text(row, "manifest")?;
            let available = verify_files.then(|| {
                *availability
                    .entry(checkpoint)
                    .or_insert_with(|| self.verify_inputs(checkpoint, manifest, false).is_ok())
            });
            let mut assessment = row.clone();
            let later = history.invalidations(row);
            assessment["current"] = json!(available == Some(true) && later.is_empty());
            assessment["available"] = json!(available);
            assessment["verification"] = json!(match available {
                None => "pending",
                Some(true) => "verified",
                Some(false) => "unavailable",
            });
            assessment["invalidated_by"] = json!(later);
            list.push(assessment);
        }
        let mut status = self.list()?;
        status["revision"] = json!(self.api_revision()?);
        status["authority_revision"] = json!(history.authority_revision);
        status["intent"] = json!(history.intent());
        status["goal"] = history
            .latest("goal")
            .map_or(json!(""), |d| d["text"].clone());
        status["paused"] = json!(history.paused()?);
        status["concerns"] = json!(history.open().collect::<Vec<_>>());
        status["undo_target"] = json!(history.choices.last().map(|d| &d["id"]));
        status["decisions"] = Value::Array(decisions);
        status["checks"] = Value::Array(checks);
        status["releases"] = Value::Array(releases);
        Ok(status)
    }

    pub(crate) fn decide(&self, request: &Value) -> Result<Value> {
        let request_id = text(request, "request_id")?;
        // The envelope was validated at dispatch. Bind retries to the action and its basis.
        let mut receipt = request.clone();
        let body = receipt.as_object_mut().context("expected request object")?;
        body.remove("project");
        body.remove("protocol");
        let hash = digest(&serde_json::to_vec(&body)?);
        body.remove("expected_revision");
        if let Some((prior, receipt)) = self.decision_receipt(request_id)? {
            ensure!(hash == prior, "request_mismatch");
            return Ok(serde_json::from_str(&receipt)?);
        }
        let used: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM draft WHERE request_id=?)",
            [request_id],
            |r| r.get(0),
        )?;
        ensure!(!used, "request_mismatch");
        text(request, "reason")?;
        let expected = request["expected_revision"]
            .as_i64()
            .context("missing integer expected_revision")?;
        ensure!(expected == self.api_revision()?, "refresh_required");

        // The Project lock spans the read, potentially long byte verification and commit.
        let decisions = self.decisions()?;
        let history = History::replay(&decisions)?;
        match text(request, "op")? {
            "goal" => {
                write_fields(request, &["text"])?;
                ensure!(request["text"].is_string(), "missing goal text");
            }
            "select" => {
                write_fields(request, &["checkpoint"])?;
                receipt["manifest"] = json!(self.manifest(text(request, "checkpoint")?)?.0);
            }
            "pause" => {
                write_fields(request, &["paused"])?;
                ensure!(request["paused"].is_boolean(), "missing boolean paused");
            }
            "undo" => {
                write_fields(request, &["target"])?;
                let target = history.undo_target(request)?;
                receipt["target"] = target["id"].clone();
                receipt["reverses"] = target["op"].clone();
            }
            "observe" => {
                write_fields(request, &["text", "checkpoint", "observed_at"])?;
                text(request, "text")?;
                if !request["checkpoint"].is_null() {
                    receipt["manifest"] = json!(self.manifest(text(request, "checkpoint")?)?.0);
                }
                ensure!(
                    request["observed_at"].is_null() || request["observed_at"].is_i64(),
                    "expected integer observed_at"
                );
                receipt["checkpoint"] = request["checkpoint"].clone();
                receipt["pending"] = json!(true);
                receipt["raw_bytes_acknowledged"] = json!(false);
            }
            "resolve" => {
                write_fields(request, &["observation", "text"])?;
                text(request, "text")?;
                let id = text(request, "observation")?;
                ensure!(
                    history.open().any(|o| o["id"] == id),
                    "unknown open observation"
                );
            }
            "check" | "release" => self.evaluate(request, &decisions, &history, &mut receipt)?,
            _ => bail!("unsupported decision"),
        }
        let draft_seq: i64 =
            self.db
                .query_row("SELECT coalesce(max(seq), 0) FROM draft", [], |r| r.get(0))?;
        receipt["basis"] = json!({
            "revision":expected, "draft_seq":draft_seq, "intent":history.intent(),
            "paused":history.paused()?,
            "goal":history.latest("goal").map(|d| &d["id"]),
            "authority_revision":history.authority_revision,
            "concerns":history.open().map(|d| &d["id"]).collect::<Vec<_>>()
        });
        receipt["id"] = json!(Uuid::new_v4().to_string());
        receipt["actor"] = json!("owner");
        receipt["recorded_at"] = json!(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs());

        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        ensure!(expected == self.api_revision()?, "refresh_required");
        self.bump_revision()?;
        let revision = self.api_revision()?;
        receipt["revision"] = json!(revision);
        tx.execute(
            "INSERT INTO decision (revision, request_id, request_hash, receipt) VALUES (?, ?, ?, ?)",
            params![revision, request_id, hash, serde_json::to_string(&receipt)?],
        )?;
        tx.commit()?;
        Ok(receipt)
    }

    fn evaluate(
        &self,
        request: &Value,
        decisions: &[Value],
        history: &History<'_>,
        receipt: &mut Value,
    ) -> Result<()> {
        let release = request["op"] == "release";
        if release {
            write_fields(request, &["checkpoint", "purpose", "check"])?;
        } else {
            write_fields(request, &["checkpoint", "purpose"])?;
        }
        let checkpoint = text(request, "checkpoint")?;
        let purpose = text(request, "purpose")?;
        let method = match purpose {
            "source-review" => "sha256-manifest/1",
            "restore" => "restore-and-recapture/1",
            _ => bail!("unsupported purpose"),
        };
        let manifest = self.manifest(checkpoint)?.0;
        receipt["manifest"] = json!(manifest);
        ensure!(
            !history.open().any(|o| applies(o, &receipt["manifest"])),
            "pending observation"
        );
        if release {
            let id = text(request, "check")?;
            let check = decisions
                .iter()
                .find(|d| d["id"] == id && d["op"] == "check")
                .context("missing check")?;
            ensure!(
                check["checkpoint"] == checkpoint
                    && check["manifest"] == manifest
                    && check["purpose"] == purpose
                    && check["method"] == method,
                "check_mismatch"
            );
            ensure!(history.invalidations(check).is_empty(), "stale_check");
            receipt["exceptions"] = json!([]);
        }
        self.verify_inputs(checkpoint, &manifest, purpose == "restore")?;
        receipt["method"] = json!(method);
        receipt["evaluator"] = json!("etrad");
        receipt["outcome"] = json!(if release { "released" } else { "passed" });
        receipt["coverage"] = json!("retained files only");
        receipt["physical_credit"] = json!(false);
        Ok(())
    }

    fn verify_inputs(&self, checkpoint: &str, manifest: &str, restore: bool) -> Result<()> {
        let (actual, entries) = self.manifest(checkpoint)?;
        ensure!(manifest == actual, "manifest integrity failure");
        if restore {
            let scratch = tempfile::Builder::new()
                .prefix(&self.restore_scratch_prefix())
                .permissions(Permissions::from_mode(0o700))
                .tempdir_in(self.root.join(STAGING))
                .context("cannot reserve restore scratch")?;
            let tree = scratch.path().join("tree");
            fs::DirBuilder::new().mode(0o700).create(&tree)?;
            let marker = format!(
                "{}{}",
                self.marker_prefix(scratch.path())?,
                private_identity(&tree)?
            );
            File::create_new(scratch.path().join(marker))?.sync_all()?;
            File::open(scratch.path())?.sync_all()?;
            File::open(self.root.join(STAGING))?.sync_all()?;

            // TempDir can remove the marker first on drop. Use the same ordered
            // cleanup for success, a failed restore and recovery after a kill.
            let scratch = scratch.keep();
            let verified = (|| -> Result<()> {
                tree::materialize(&self.root, &entries, Some(&tree))?;
                ensure!(
                    tree::capture(self, &tree)? == entries,
                    "test restore mismatch"
                );
                Ok(())
            })();
            self.clear_abandoned_restore(&scratch)?;
            verified?;
        } else {
            tree::materialize(&self.root, &entries, None)?;
        }
        Ok(())
    }
}
