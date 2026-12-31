//! Delegation, claims, grants and cost holds for agents. The caller holds the store lock, so a
//! pause and a dispatch are serialized. Access to this channel without a grant is owner access.
mod brief;
mod effects;

use crate::{Project, digest};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Params, params};
use serde_json::{Map, Value, json};
use std::ops::Deref;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const MAX_BODY: usize = 256 * 1024;
const MAX_LEASE: i64 = 86_400;
const MAX_DELEGATION: i64 = 30 * 86_400;
const MAX_PER_ATTEMPT: i64 = 50;

fn fields(op: &str) -> Option<(bool, &'static str)> {
    Some(match op {
        "agent.delegate" => (
            false,
            "expected_revision purpose mode deliverable stop_rule questions models checkpoints \
             read_paths destinations budget max_attempts expires_in worker_may_open \
             acknowledge_unknown",
        ),
        "agent.assign" => (
            false,
            "delegation question approach next_check role base reviews strongest_alternative \
             known_gaps depends_on",
        ),
        "agent.accept" => (false, "assignment"),
        "agent.start" => (false, "assignment provider model lease_seconds workspaces"),
        "agent.report" => (false, "attempt process handle reported_model note"),
        "agent.stop" => (false, "reason attempt assignment delegation"),
        "agent.reserve" => (false, "attempt destination operation input_sha256 maximum"),
        "agent.dispatch" => (false, "action"),
        "agent.settle" => (
            false,
            "action outcome evidence actual provider_reference reported_model",
        ),
        "agent.evaluate" => (
            false,
            "assignment result disposition reason acknowledged goal_met",
        ),
        "agent.recover" => (false, "reason"),
        "agent.next" | "agent.status" => (false, "delegation"),
        "agent.result" => (false, "result"),
        "agent.lookup" => (false, ""),
        "agent.brief" => (true, ""),
        "agent.heartbeat" => (true, "lease_seconds"),
        "agent.files" => (true, "checkpoint"),
        "agent.read" => (true, "checkpoint path offset limit"),
        "agent.propose" => (
            true,
            "question approach next_check reason role reviews known_gaps",
        ),
        "agent.submit" => (
            true,
            "outcome summary evidence limits next_check files trigger reported_model",
        ),
        _ => return None,
    })
}

/// Reads have no receipt. Every other operation needs a request ID.
fn is_read(op: &str) -> bool {
    matches!(
        op,
        "agent.next"
            | "agent.status"
            | "agent.result"
            | "agent.lookup"
            | "agent.brief"
            | "agent.heartbeat"
            | "agent.files"
            | "agent.read"
    )
}

struct Request<'a>(&'a Map<String, Value>);

impl Request<'_> {
    fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key).filter(|v| !v.is_null())
    }

    fn opt_text(&self, key: &str) -> Result<Option<&str>> {
        self.get(key)
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| anyhow!("invalid_request: {key} must be nonempty text"))
            })
            .transpose()
    }

    fn text(&self, key: &str) -> Result<&str> {
        self.opt_text(key)?
            .ok_or_else(|| anyhow!("invalid_request: missing {key}"))
    }

    fn choice(&self, key: &str, choices: &[&str]) -> Result<&str> {
        let value = self.text(key)?;
        ensure!(
            choices.contains(&value),
            "invalid_request: {key} must be one of {choices:?}"
        );
        Ok(value)
    }

    fn int(&self, key: &str, default: Option<i64>, min: i64, max: i64) -> Result<i64> {
        let value = match self.get(key) {
            Some(v) => v.as_i64(),
            None => default,
        };
        value
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| anyhow!("invalid_request: {key} must be an integer in {min}..={max}"))
    }

    fn flag(&self, key: &str) -> Result<bool> {
        self.get(key).map_or(Ok(false), |v| {
            v.as_bool()
                .ok_or_else(|| anyhow!("invalid_request: {key} must be true or false"))
        })
    }

    fn texts(&self, key: &str) -> Result<Vec<String>> {
        self.get(key).map_or(Ok(vec![]), |v| {
            serde_json::from_value(v.clone())
                .map_err(|_| anyhow!("invalid_request: {key} must be a list of text"))
        })
    }
}

/// The owner state that every grant is checked against.
struct Now {
    time: i64,
    revision: i64,
    /// Moves on every goal, select, pause and undo. A grant from an earlier value is dead.
    authority: i64,
    goal: String,
    paused: bool,
    intent: Value,
    decisions: Vec<Value>,
    concerns: Vec<Value>,
}

impl Now {
    /// The checkpoint that a record is about. A resolution inherits it from its observation.
    fn subject<'a>(&'a self, record: &'a Value) -> &'a Value {
        if record["op"] == "resolve" {
            self.decision(&record["observation"])
                .map_or(&Value::Null, |o| &o["checkpoint"])
        } else {
            &record["checkpoint"]
        }
    }

    fn decision(&self, id: &Value) -> Option<&Value> {
        self.decisions
            .iter()
            .find(|d| !id.is_null() && d["id"] == *id)
    }
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn has(list: &Value, wanted: &str) -> bool {
    strings(list).any(|item| item == wanted)
}

/// Exact claims only. Whether two different texts mean the same is a judgment for an agent.
fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn number(value: &Value) -> i64 {
    value.as_i64().unwrap_or_default()
}

/// End all agent authority in a store and remove the raw grants from
/// saved receipts. Every outstanding cost becomes unknown.
fn revoke_all(db: &Connection, reason: &str) -> Result<()> {
    if !db.table_exists(None, "agent_request")? {
        return Ok(());
    }
    db.execute(
        "UPDATE agent_delegation SET state='revoked', reason=? WHERE state='active'",
        [reason],
    )?;
    db.execute(
        "UPDATE agent_attempt SET state='revoked', reason=? WHERE state='live'",
        [reason],
    )?;
    db.execute(
        "UPDATE agent_assignment SET state='closed', reason=?, reopen=NULL
         WHERE state IN ('proposed', 'ready', 'claimed', 'parked')",
        [reason],
    )?;
    db.execute(
        "UPDATE agent_request SET response=json_remove(response, '$.grant')
         WHERE json_extract(response, '$.grant') IS NOT NULL",
        [],
    )?;
    // A copy cannot show what the original store sent after it was made.
    db.execute(
        "UPDATE agent_effect SET state='unknown', evidence='outstanding at recovery'
         WHERE state IN ('reserved', 'dispatching')",
        [],
    )?;
    Ok(())
}

/// A hold that was never dispatched ends with its attempt. A dispatched one is uncertain.
fn settle_orphans(db: &Connection) -> Result<()> {
    db.execute(
        "UPDATE agent_effect SET
             evidence=CASE state WHEN 'reserved' THEN 'authority ended before dispatch'
                                 ELSE 'no outcome before the attempt ended' END,
             state=CASE state WHEN 'reserved' THEN 'not_sent' ELSE 'unknown' END
         WHERE state IN ('reserved', 'dispatching')
             AND attempt IN (SELECT id FROM agent_attempt WHERE state<>'live')",
        [],
    )?;
    Ok(())
}

/// Keeps these method names apart from the other operations on a project.
struct Agents<'p>(&'p Project);

impl Deref for Agents<'_> {
    type Target = Project;
    fn deref(&self) -> &Project {
        self.0
    }
}

impl Project {
    pub(crate) fn agent_api(&mut self, request: &Value) -> Result<Value> {
        Agents(self).run(request)
    }
}

impl Agents<'_> {
    fn run(&self, request: &Value) -> Result<Value> {
        let map = request
            .as_object()
            .context("invalid_request: expected an object")?;
        let req = Request(map);
        let op = req.text("op")?;
        let (worker, allowed) =
            fields(op).with_context(|| format!("unsupported: unknown operation {op}"))?;
        // Check the channel before anything else, so a grant never probes an owner operation.
        ensure!(
            worker == map.contains_key("grant"),
            "denied: {op} {}",
            if worker {
                "needs a grant"
            } else {
                "is unavailable to a worker"
            }
        );
        for key in map.keys() {
            ensure!(
                matches!(key.as_str(), "op" | "protocol" | "project")
                    || (key == "grant" && worker)
                    || (key == "request_id" && (!is_read(op) || op == "agent.lookup"))
                    || allowed.split_whitespace().any(|f| f == key),
                "invalid_request: unknown field {key} for {op}"
            );
        }
        ensure!(
            serde_json::to_vec(request)?.len() <= MAX_BODY,
            "invalid_request: request exceeds {MAX_BODY} bytes"
        );
        let now = self.agent_now()?;
        let exists: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='agent_request')",
            [],
            |r| r.get(0),
        )?;
        if !exists {
            match op {
                "agent.delegate" => (),
                "agent.status" => {
                    return Ok(json!({"protection": "advisory", "delegations": [],
                        "assignments": [], "attempts": [], "effects": [], "results": []}));
                }
                _ if worker => bail!("denied: unknown grant"),
                _ => bail!("not_found: no delegation exists"),
            }
        }

        let mut tx = self.db.unchecked_transaction()?;
        tx.execute_batch(include_str!("agents/schema.sql"))?;
        // Recovery must keep every hold in the copy before expiry can mark it not sent.
        if exists && op != "agent.recover" {
            // Commit revocation even when the operation itself is refused.
            self.reconcile(&now)?;
            tx.commit()?;
            tx = self.db.unchecked_transaction()?;
        }

        let response = if worker {
            self.worker_op(op, &req, request, &now)?
        } else if is_read(op) {
            match op {
                "agent.next" => self.next(req.text("delegation")?)?,
                "agent.status" => self.agent_status(req.opt_text("delegation")?, &now)?,
                "agent.result" => self.result(req.text("result")?, &now)?,
                _ => {
                    let id = format!("owner:{}", req.text("request_id")?);
                    let mut receipt = self.receipt_for(&id)?.context("not_found: request")?.1;
                    receipt["replayed"] = json!(true);
                    receipt
                }
            }
        } else {
            self.once("owner", &req, request, || match op {
                "agent.delegate" => self.delegate(&req, &now),
                "agent.assign" => self.assign(&req, &now),
                "agent.accept" => self.accept(&req),
                "agent.start" => self.start(&req, &now),
                "agent.report" => self.report(&req),
                "agent.stop" => self.stop(&req),
                "agent.recover" => self.recover(req.text("reason")?),
                "agent.reserve" => self.reserve(&req),
                "agent.dispatch" => self.dispatch(&req),
                "agent.settle" => self.settle(&req),
                _ => self.evaluate(&req, &now),
            })?
        };
        tx.commit()?;
        Ok(response)
    }

    fn worker_op(&self, op: &str, req: &Request, raw: &Value, now: &Now) -> Result<Value> {
        let attempt = self
            .row(
                "SELECT * FROM agent_attempt WHERE grant_hash=?",
                [digest(req.text("grant")?.as_bytes())],
            )?
            .context("denied: unknown grant")?;
        let id = string(&attempt["id"]);
        if op == "agent.submit" {
            // Work that arrives after its authority ended is still kept.
            return self.once(id, req, raw, || self.submit(req, &attempt, now));
        }
        if op == "agent.propose" {
            return self.once(id, req, raw, || {
                Self::live(&attempt)?;
                self.propose(req, &attempt, now)
            });
        }
        Self::live(&attempt)?;
        match op {
            "agent.brief" => {
                self.db.execute(
                    "UPDATE agent_attempt SET basis_revision=? WHERE id=?",
                    params![now.revision, id],
                )?;
                Ok(json!({"attempt": id, "brief": self.brief(id, now)?}))
            }
            "agent.heartbeat" => self.heartbeat(req, &attempt, now),
            "agent.files" => self.agent_files(req, &attempt),
            _ => self.agent_read(req, &attempt),
        }
    }

    fn live(attempt: &Value) -> Result<()> {
        ensure!(
            attempt["state"] == "live",
            "revoked: attempt is {} ({})",
            string(&attempt["state"]),
            string(&attempt["reason"])
        );
        Ok(())
    }

    // ---- storage helpers

    fn rows(&self, sql: &str, params: impl Params) -> Result<Vec<Value>> {
        let mut stmt = self.db.prepare(sql)?;
        let names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
        let mut rows = stmt.query(params)?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let mut item = Map::new();
            for (i, name) in names.iter().enumerate() {
                let value = match row.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Text(t) if matches!(name.as_str(), "body" | "reopen") => {
                        serde_json::from_slice(t)?
                    }
                    ValueRef::Text(t) => json!(std::str::from_utf8(t)?),
                    _ => bail!("unexpected column type"),
                };
                item.insert(name.clone(), value);
            }
            found.push(Value::Object(item));
        }
        Ok(found)
    }

    fn row(&self, sql: &str, params: impl Params) -> Result<Option<Value>> {
        Ok(self.rows(sql, params)?.into_iter().next())
    }

    fn count(&self, sql: &str, params: impl Params) -> Result<i64> {
        Ok(self.db.query_row(sql, params, |r| r.get(0))?)
    }

    fn agent_record(&self, kind: &str, id: &str) -> Result<Value> {
        self.row(&format!("SELECT * FROM agent_{kind} WHERE id=?"), [id])?
            .with_context(|| format!("not_found: {kind} {id}"))
    }

    fn receipt_for(&self, id: &str) -> Result<Option<(String, Value)>> {
        let found: Option<(String, String)> = self
            .db
            .query_row(
                "SELECT hash, response FROM agent_request WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        found
            .map(|(hash, response)| Ok((hash, serde_json::from_str(&response)?)))
            .transpose()
    }

    fn once(
        &self,
        scope: &str,
        req: &Request,
        raw: &Value,
        run: impl FnOnce() -> Result<Value>,
    ) -> Result<Value> {
        let id = format!("{scope}:{}", req.text("request_id")?);
        let hash = digest(&serde_json::to_vec(raw)?);
        if let Some((earlier, mut response)) = self.receipt_for(&id)? {
            ensure!(earlier == hash, "request_mismatch");
            response["replayed"] = json!(true);
            return Ok(response);
        }
        let response = run()?;
        self.db.execute(
            "INSERT INTO agent_request VALUES (?, ?, ?)",
            params![id, hash, response.to_string()],
        )?;
        Ok(response)
    }

    // ---- authority

    fn agent_now(&self) -> Result<Now> {
        let status = self.overview()?;
        let list = |key: &str| status[key].as_array().cloned().unwrap_or_default();
        let int = |key: &str| status[key].as_i64().context("invalid status");
        Ok(Now {
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)?
                .as_secs()
                .try_into()?,
            revision: int("revision")?,
            authority: int("authority_revision")?,
            goal: status["goal"]
                .as_str()
                .context("invalid status")?
                .to_owned(),
            paused: status["paused"].as_bool().context("invalid status")?,
            intent: status["intent"].clone(),
            decisions: list("decisions"),
            concerns: list("concerns"),
        })
    }

    /// Bring stored agent state up to the owner decisions and the clock.
    fn reconcile(&self, now: &Now) -> Result<()> {
        for d in self.rows("SELECT * FROM agent_delegation WHERE state='active'", [])? {
            let id = string(&d["id"]);
            if now.paused || number(&d["authority"]) != now.authority {
                let reason = format!("owner decision at revision {}", now.authority);
                self.end_delegation(id, "revoked", &reason)?;
            } else if number(&d["expires"]) <= now.time {
                self.end_delegation(id, "expired", "time limit reached")?;
            }
        }
        for a in self.rows(
            "SELECT id FROM agent_attempt WHERE state='live' AND lease_expires<=?",
            [now.time],
        )? {
            self.end_attempt(string(&a["id"]), "expired", "lease expired", "ready")?;
        }
        for a in self.rows(
            "SELECT * FROM agent_assignment WHERE state='parked' AND reopen IS NOT NULL",
            [],
        )? {
            let trigger = &a["reopen"];
            let found = now.decisions.iter().find(|d| {
                number(&d["revision"]) > number(&a["parked_revision"])
                    && d["op"] == trigger["op"]
                    && (trigger["checkpoint"].is_null() || *now.subject(d) == trigger["checkpoint"])
            });
            if let Some(d) = found {
                self.set_assignment(
                    string(&a["id"]),
                    "ready",
                    &format!("reopened by {}", string(&d["id"])),
                )?;
            }
        }
        settle_orphans(&self.db)
    }

    fn set_assignment(&self, id: &str, state: &str, reason: &str) -> Result<()> {
        self.db.execute(
            "UPDATE agent_assignment SET state=?, reason=?, reopen=NULL WHERE id=?",
            params![state, reason, id],
        )?;
        Ok(())
    }

    fn end_attempt(&self, id: &str, state: &str, reason: &str, assignment: &str) -> Result<()> {
        let ended = self.db.execute(
            "UPDATE agent_attempt SET state=?, reason=? WHERE id=? AND state='live'",
            params![state, reason, id],
        )?;
        if ended == 1 {
            let attempt = self.agent_record("attempt", id)?;
            self.set_assignment(string(&attempt["assignment"]), assignment, reason)?;
            settle_orphans(&self.db)?;
        }
        Ok(())
    }

    /// Submitted results stay open for the owner's evaluation.
    fn end_delegation(&self, id: &str, state: &str, reason: &str) -> Result<()> {
        self.db.execute(
            "UPDATE agent_delegation SET state=?, reason=? WHERE id=? AND state='active'",
            params![state, reason, id],
        )?;
        self.db.execute(
            "UPDATE agent_attempt SET state='revoked', reason=? WHERE delegation=? AND state='live'",
            params![reason, id],
        )?;
        self.db.execute(
            "UPDATE agent_assignment SET state='closed', reason=?, reopen=NULL WHERE delegation=?
                 AND state IN ('proposed', 'ready', 'claimed', 'parked')",
            params![reason, id],
        )?;
        settle_orphans(&self.db)
    }

    fn active_delegation(&self, id: &str) -> Result<Value> {
        let d = self.agent_record("delegation", id)?;
        ensure!(
            d["state"] == "active",
            "revoked: delegation is {} ({})",
            string(&d["state"]),
            string(&d["reason"])
        );
        Ok(d)
    }

    // ---- owner and host operations

    fn delegate(&self, req: &Request, now: &Now) -> Result<Value> {
        ensure!(
            req.int("expected_revision", None, 0, i64::MAX)? == now.revision,
            "refresh_required: revision is {}",
            now.revision
        );
        ensure!(!now.paused, "paused: resume the project first");
        ensure!(!now.goal.trim().is_empty(), "missing_input: no active goal");
        let questions = req.texts("questions")?;
        ensure!(
            !questions.is_empty() && questions.iter().all(|q| !q.trim().is_empty()),
            "invalid_request: questions must be nonempty"
        );
        let models = req.get("models").and_then(Value::as_array);
        let valid = |m: &Value| {
            let named = |key: &str| m[key].as_str().is_some_and(|s| !s.trim().is_empty());
            let known = m.as_object().is_some_and(|o| {
                o.keys()
                    .all(|k| matches!(k.as_str(), "provider" | "model" | "reported_as"))
            });
            let aliases = &m["reported_as"];
            let aliases_ok = aliases.is_null()
                || aliases
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_string));
            named("provider") && named("model") && known && aliases_ok
        };
        ensure!(
            models.is_some_and(|m| !m.is_empty() && m.iter().all(valid)),
            "invalid_request: models needs exact provider and model names"
        );
        let checkpoints = req.texts("checkpoints")?;
        for checkpoint in &checkpoints {
            self.manifest(checkpoint)?;
        }
        let destinations = req.texts("destinations")?;
        let budget = req.get("budget");
        let accepted = req.texts("acknowledge_unknown")?;
        for id in &accepted {
            ensure!(
                self.count(
                    "SELECT count(*) FROM agent_effect WHERE id=? AND state='unknown'",
                    [id],
                )? == 1,
                "invalid_request: {id} is not a current unknown action"
            );
        }
        if let Some(b) = budget {
            ensure!(
                b.as_object().is_some_and(|o| o.len() == 2)
                    && b["unit"].as_str().is_some_and(|u| !u.trim().is_empty())
                    && b["limit"].as_i64().is_some_and(|n| n > 0),
                "invalid_request: budget needs a unit and a positive integer limit"
            );
            ensure!(
                !destinations.is_empty(),
                "invalid_request: a budget needs a destination"
            );
            for effect in self.rows(
                "SELECT id FROM agent_effect WHERE state='unknown' ORDER BY seq",
                [],
            )? {
                let id = string(&effect["id"]);
                ensure!(
                    accepted.iter().any(|a| a == id),
                    "effect_unknown: settle or acknowledge {id}"
                );
            }
        }
        let body = json!({
            "purpose": req.text("purpose")?,
            "mode": req.choice("mode", &["assess", "alternatives", "pursue"])?,
            "deliverable": req.text("deliverable")?,
            "stop_rule": req.text("stop_rule")?,
            "goal": now.goal,
            "questions": questions,
            "models": models,
            "checkpoints": checkpoints,
            "read_paths": req.texts("read_paths")?,
            "destinations": destinations,
            "budget": budget,
            "acknowledge_unknown": accepted,
            "max_attempts": req.int("max_attempts", Some(3), 1, 1000)?,
            "worker_may_open": req.flag("worker_may_open")?,
        });
        let id = new_id();
        let expires = now.time + req.int("expires_in", Some(28_800), 1, MAX_DELEGATION)?;
        self.db.execute(
            "INSERT INTO agent_delegation (id, authority, expires, body) VALUES (?, ?, ?, ?)",
            params![id, now.authority, expires, body.to_string()],
        )?;
        Ok(
            json!({"delegation": id, "authority_revision": now.authority, "expires": expires,
                  "terms": body}),
        )
    }

    fn assign(&self, req: &Request, now: &Now) -> Result<Value> {
        let delegation = self.active_delegation(req.text("delegation")?)?;
        let question = req.text("question")?;
        ensure!(
            strings(&delegation["body"]["questions"]).any(|q| normal(q) == normal(question)),
            "denied: the question is outside this delegation"
        );
        self.open_assignment(req, &delegation, req.opt_text("base")?, "ready", now)
    }

    fn open_assignment(
        &self,
        req: &Request,
        delegation: &Value,
        base: Option<&str>,
        state: &str,
        now: &Now,
    ) -> Result<Value> {
        let terms = &delegation["body"];
        if let Some(base) = base {
            ensure!(
                has(&terms["checkpoints"], base),
                "denied: the base is outside this delegation"
            );
        }
        let role = match req.get("role") {
            Some(_) => req.choice("role", &["ordinary", "alternative", "review"])?,
            None => "ordinary",
        };
        let reviews = req.opt_text("reviews")?;
        ensure!(
            (role == "review") == reviews.is_some(),
            "invalid_request: a review names the result in reviews"
        );
        if let Some(result) = reviews {
            let result = self.agent_record("result", result)?;
            let origin = self.agent_record("assignment", string(&result["assignment"]))?;
            // A review shows the result to a new worker, so it must stay in the same data scope.
            ensure!(
                origin["delegation"] == delegation["id"],
                "denied: the result is outside this delegation"
            );
        }
        let depends_on = req.texts("depends_on")?;
        for id in &depends_on {
            // Dependencies exist before their dependants, so a cycle cannot form.
            ensure!(
                self.agent_record("assignment", id)?["delegation"] == delegation["id"],
                "denied: the dependency is outside this delegation"
            );
        }
        let (question, approach) = (req.text("question")?, req.text("approach")?);
        let claim = digest(&serde_json::to_vec(&json!([
            now.authority,
            base,
            normal(question),
            normal(approach),
            reviews
        ]))?);
        if let Some(open) = self.row(
            "SELECT id FROM agent_assignment WHERE claim=?
                 AND state IN ('proposed', 'ready', 'claimed', 'parked', 'submitted')",
            [&claim],
        )? {
            bail!("duplicate_claim: {}", string(&open["id"]));
        }
        let body = json!({
            "question": question,
            "approach": approach,
            "role": role,
            "base": base,
            "reviews": reviews,
            "next_check": req.text("next_check")?,
            "strongest_alternative": req.opt_text("strongest_alternative")?,
            "known_gaps": req.texts("known_gaps")?,
            "depends_on": depends_on,
            "proposal_reason": req.opt_text("reason")?,
        });
        let id = new_id();
        self.db.execute(
            "INSERT INTO agent_assignment (id, delegation, state, claim, body)
             VALUES (?, ?, ?, ?, ?)",
            params![
                id,
                string(&delegation["id"]),
                state,
                claim,
                body.to_string()
            ],
        )?;
        Ok(json!({"assignment": id, "state": state}))
    }

    fn accept(&self, req: &Request) -> Result<Value> {
        let assignment = self.agent_record("assignment", req.text("assignment")?)?;
        self.active_delegation(string(&assignment["delegation"]))?;
        ensure!(
            assignment["state"] == "proposed" || assignment["state"] == "parked",
            "not_ready: assignment is {}",
            string(&assignment["state"])
        );
        self.set_assignment(string(&assignment["id"]), "ready", "accepted by the owner")?;
        Ok(json!({"assignment": assignment["id"], "state": "ready"}))
    }

    fn start(&self, req: &Request, now: &Now) -> Result<Value> {
        let assignment = self.agent_record("assignment", req.text("assignment")?)?;
        let delegation = self.active_delegation(string(&assignment["delegation"]))?;
        let (terms, body) = (&delegation["body"], &assignment["body"]);
        let assignment_id = string(&assignment["id"]);
        let delegation_id = string(&delegation["id"]);
        ensure!(
            assignment["state"] == "ready",
            "not_ready: assignment is {}",
            string(&assignment["state"])
        );
        for id in strings(&body["depends_on"]) {
            ensure!(
                self.agent_record("assignment", id)?["state"] == "accepted",
                "not_ready: dependency {id} has no accepted result"
            );
        }
        ensure!(
            self.attempts_left(&delegation)? > 0,
            "exhausted: no attempts remain"
        );
        let (provider, model) = (req.text("provider")?, req.text("model")?);
        ensure!(
            terms["models"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|m| m["provider"] == provider && m["model"] == model),
            "model_unavailable: {provider}/{model} is not delegated"
        );
        let lease = (now.time + req.int("lease_seconds", Some(900), 1, MAX_LEASE)?)
            .min(number(&delegation["expires"]));
        let independence = match body["reviews"].as_str() {
            None => Value::Null,
            Some(result) => {
                let result = self.agent_record("result", result)?;
                let author = self.agent_record("attempt", string(&result["attempt"]))?;
                let same = author["provider"] == provider && author["requested_model"] == model;
                json!(if same {
                    "fresh_session_same_model"
                } else {
                    "different_model"
                })
            }
        };
        let native = self.native_findings(req, terms, body["base"].as_str())?;
        let generation = 1 + self.count(
            "SELECT count(*) FROM agent_attempt WHERE assignment=?",
            [assignment_id],
        )?;
        let (id, grant) = (
            new_id(),
            format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
        );
        self.db.execute(
            "INSERT INTO agent_attempt (id, assignment, delegation, grant_hash, generation,
                 lease_expires, basis_revision, provider, requested_model, started, body)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                assignment_id,
                delegation_id,
                digest(grant.as_bytes()),
                generation,
                lease,
                now.revision,
                provider,
                model,
                now.time,
                json!({"native": native, "independence": independence,
                    "scope": {"checkpoints": terms["checkpoints"],
                              "read_paths": terms["read_paths"]}})
                .to_string()
            ],
        )?;
        self.set_assignment(assignment_id, "claimed", "attempt started")?;
        Ok(
            json!({"attempt": id, "assignment": assignment_id, "grant": grant,
                  "generation": generation, "lease_expires": lease, "provider": provider,
                  "requested_model": model, "independence": independence,
                  "brief": self.brief(&id, now)?}),
        )
    }

    fn attempts_left(&self, delegation: &Value) -> Result<i64> {
        let used = self.count(
            "SELECT count(*) FROM agent_attempt WHERE delegation=?",
            [string(&delegation["id"])],
        )?;
        Ok(number(&delegation["body"]["max_attempts"]) - used)
    }

    /// Record a model report. A host observes the provider. A worker only claims a name.
    fn observe_model(&self, attempt: &str, reported: &str, by_host: bool) -> Result<()> {
        let attempt = self.agent_record("attempt", attempt)?;
        let delegation = self.agent_record("delegation", string(&attempt["delegation"]))?;
        let expected = delegation["body"]["models"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|m| {
                m["provider"] == attempt["provider"] && m["model"] == attempt["requested_model"]
            })
            .is_some_and(|m| m["model"] == reported || has(&m["reported_as"], reported));
        // What the host observed outranks a name that the worker claims.
        if !by_host && attempt["model_status"] == "confirmed" {
            return Ok(());
        }
        // A mismatch is permanent. A later matching call does not make the earlier work exact.
        let status = match (expected, by_host) {
            _ if attempt["model_status"] == "mismatch" => return Ok(()),
            (false, _) => "mismatch",
            (true, true) => "confirmed",
            (true, false) => "self_reported",
        };
        let id = string(&attempt["id"]);
        self.db.execute(
            "UPDATE agent_attempt SET reported_model=?, model_status=? WHERE id=?",
            params![reported, status, id],
        )?;
        if status == "mismatch" {
            self.end_attempt(id, "revoked", "the reported model differs", "parked")?;
        }
        Ok(())
    }

    fn report(&self, req: &Request) -> Result<Value> {
        let id = req.text("attempt")?;
        self.agent_record("attempt", id)?;
        let process = req.choice("process", &["launched", "running", "exited", "unknown"])?;
        self.db.execute(
            "UPDATE agent_attempt SET process=?, handle=coalesce(?, handle), note=coalesce(?, note)
             WHERE id=?",
            params![process, req.opt_text("handle")?, req.opt_text("note")?, id],
        )?;
        if let Some(model) = req.opt_text("reported_model")? {
            self.observe_model(id, model, true)?;
        }
        if process == "exited" {
            self.end_attempt(id, "ended", "process exited without an answer", "ready")?;
        }
        self.attempt_view(id)
    }

    fn attempt_view(&self, id: &str) -> Result<Value> {
        let a = self.agent_record("attempt", id)?;
        let live = a["state"] == "live";
        Ok(
            json!({"attempt": id, "state": a["state"], "reason": a["reason"],
            "authority": if live { "live" } else { "revoked" }, "process": a["process"],
            "requested_model": a["requested_model"], "reported_model": a["reported_model"],
            "model_status": a["model_status"],
            "effects": self.effects("attempt", id)?}),
        )
    }

    fn stop(&self, req: &Request) -> Result<Value> {
        let reason = req.text("reason")?;
        let targets = ["attempt", "assignment", "delegation"];
        let mut named = targets.iter().filter(|t| req.get(t).is_some());
        let (Some(&kind), None) = (named.next(), named.next()) else {
            bail!("invalid_request: name one attempt, assignment or delegation");
        };
        let id = req.text(kind)?;
        self.agent_record(kind, id)?;
        // The assignment stays parked after an intervention. Only the owner reopens it.
        match kind {
            "attempt" => self.end_attempt(id, "revoked", reason, "parked")?,
            "assignment" => {
                for a in self.rows(
                    "SELECT id FROM agent_attempt WHERE assignment=? AND state='live'",
                    [id],
                )? {
                    self.end_attempt(string(&a["id"]), "revoked", reason, "closed")?;
                }
                self.db.execute(
                    "UPDATE agent_assignment SET state='closed', reason=?, reopen=NULL WHERE id=?
                         AND state IN ('proposed', 'ready', 'claimed', 'parked')",
                    params![reason, id],
                )?;
            }
            _ => self.end_delegation(id, "stopped", reason)?,
        }
        if kind == "attempt" {
            return self.attempt_view(id);
        }
        let attempts = self
            .rows(
                &format!("SELECT id FROM agent_attempt WHERE {kind}=? ORDER BY seq"),
                [id],
            )?
            .iter()
            .map(|a| self.attempt_view(string(&a["id"])))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({kind: id, "authority": "revoked", "attempts": attempts}))
    }

    /// A restored copy carries grants from the time of its backup. End them all.
    fn recover(&self, reason: &str) -> Result<Value> {
        let active = self.rows(
            "SELECT id FROM agent_delegation WHERE state='active' ORDER BY seq",
            [],
        )?;
        revoke_all(&self.db, reason)?;
        let unknown: Vec<_> = self
            .all_effects()?
            .into_iter()
            .filter(|e| e["state"] == "unknown")
            .collect();
        Ok(
            json!({"revoked": active.iter().map(|d| &d["id"]).collect::<Vec<_>>(),
                  "unknown_effects": unknown}),
        )
    }

    fn evaluate(&self, req: &Request, now: &Now) -> Result<Value> {
        let assignment = self.agent_record("assignment", req.text("assignment")?)?;
        let (id, result_id) = (string(&assignment["id"]), req.text("result")?);
        let result = self.result(result_id, now)?;
        ensure!(
            result["assignment"] == assignment["id"],
            "invalid_request: the result belongs to another assignment"
        );
        let disposition = req.choice("disposition", &["accepted", "rejected"])?;
        let reason = req.text("reason")?;
        let met = req.flag("goal_met")?;
        ensure!(
            assignment["state"] == "submitted"
                && result["outcome"] == "answered"
                && result["late"].is_null(),
            "not_ready: assignment is {} and the result is {} {}",
            string(&assignment["state"]),
            string(&result["standing"]),
            string(&result["outcome"])
        );
        if disposition == "accepted" {
            let acknowledged = req.texts("acknowledged")?;
            match string(&result["standing"]) {
                "current" => (),
                "refresh_required" => {
                    let open = result["new_records"].as_array().into_iter().flatten();
                    for record in open {
                        let record = string(&record["id"]);
                        ensure!(
                            acknowledged.iter().any(|a| a == record),
                            "refresh_required: {record}"
                        );
                    }
                }
                other => bail!("{other}: the result has no decision rights"),
            }
            ensure!(
                result["model_status"] != "mismatch",
                "model_unavailable: the reported model differs from the request"
            );
        }
        ensure!(
            !met || disposition == "accepted",
            "invalid_request: goal_met needs an accepted result"
        );
        let delegation = string(&assignment["delegation"]);
        let row = self.agent_record("delegation", delegation)?;
        ensure!(
            !met || row["body"]["mode"] == "pursue",
            "invalid_request: goal_met applies only to pursue"
        );
        self.set_assignment(id, disposition, reason)?;
        if row["state"] == "active" {
            let mut complete = met;
            if row["body"]["mode"] != "pursue" {
                let accepted = self.rows(
                    "SELECT body FROM agent_assignment WHERE delegation=? AND state='accepted'",
                    [delegation],
                )?;
                complete = strings(&row["body"]["questions"]).all(|q| {
                    accepted
                        .iter()
                        .any(|a| normal(string(&a["body"]["question"])) == normal(q))
                });
            }
            if complete {
                self.end_delegation(delegation, "completed", "the owner accepted the result")?;
            }
        }
        Ok(
            json!({"assignment": id, "result": result_id, "disposition": disposition,
            "model_status": result["model_status"],
            "delegation_state": self.agent_record("delegation", delegation)?["state"],
            "engineering_credit": false, "released": false}),
        )
    }

    /// Suggest one action. It never repeats a question on unchanged evidence.
    fn next(&self, id: &str) -> Result<Value> {
        let d = self.agent_record("delegation", id)?;
        let holds = match d["body"]["budget"] {
            Value::Null => vec![],
            _ => self.unacknowledged(&d)?,
        };
        let reply = |action: &str, reason: &str| {
            json!({"delegation": id, "action": action, "reason": reason,
                   "unsettled": holds})
        };
        if d["state"] != "active" {
            return Ok(reply("stop", string(&d["state"])));
        }
        let all = self.rows(
            "SELECT * FROM agent_assignment WHERE delegation=? ORDER BY seq",
            [id],
        )?;
        let any = |state: &str| all.iter().any(|a| a["state"] == state);
        let accepted = |id: &str| {
            all.iter()
                .any(|a| a["id"] == id && a["state"] == "accepted")
        };
        let ready = all
            .iter()
            .find(|a| a["state"] == "ready" && strings(&a["body"]["depends_on"]).all(accepted));
        let unasked = strings(&d["body"]["questions"]).find(|q| {
            !all.iter()
                .any(|a| normal(string(&a["body"]["question"])) == normal(q))
        });
        if self.attempts_left(&d)? > 0 {
            if let Some(a) = ready {
                let reason = a["reason"].as_str().unwrap_or("not attempted");
                let mut next = reply("start", reason);
                next["assignment"] = a["id"].clone();
                return Ok(next);
            }
            if let Some(q) = unasked {
                let mut next = reply("assign", "no work on this question");
                next["question"] = json!(q);
                return Ok(next);
            }
        }
        if any("claimed") {
            return Ok(reply("wait", "an attempt is live"));
        }
        Ok(reply(
            "stop",
            if ready.is_some() || unasked.is_some() {
                "exhausted"
            } else if any("submitted") || any("proposed") || any("accepted") {
                "awaiting_owner"
            } else if any("parked") || any("ready") {
                "blocked"
            } else {
                "no_viable_option"
            },
        ))
    }

    fn agent_status(&self, delegation: Option<&str>, now: &Now) -> Result<Value> {
        if let Some(id) = delegation {
            self.agent_record("delegation", id)?;
        }
        let list = |sql: &str| self.rows(&format!("{sql} ORDER BY seq"), params![delegation]);
        let results = self
            .rows(
                "SELECT r.id FROM agent_result r JOIN agent_assignment a ON a.id=r.assignment
                 WHERE ?1 IS NULL OR a.delegation=?1 ORDER BY r.seq",
                params![delegation],
            )?
            .iter()
            .map(|r| self.result_summary(string(&r["id"]), now))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({
            "protection": "advisory",
            "authority_revision": now.authority,
            "delegations": list(
                "SELECT id, state, reason, authority, expires, body FROM agent_delegation
                 WHERE ?1 IS NULL OR id=?1")?,
            "assignments": list(
                "SELECT id, delegation, state, reason, reopen, body FROM agent_assignment
                 WHERE ?1 IS NULL OR delegation=?1")?,
            "attempts": list(
                "SELECT id, assignment, delegation, state, reason, generation, lease_expires,
                     basis_revision, provider, requested_model, reported_model, model_status,
                     process, handle, note, started FROM agent_attempt
                 WHERE ?1 IS NULL OR delegation=?1")?,
            "effects": match delegation {
                Some(id) => self.effects("delegation", id)?,
                None => self.all_effects()?,
            },
            "results": results,
        }))
    }
}
