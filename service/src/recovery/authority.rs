use crate::recovery::model::{DetachedWorkspace, DisabledAuthorization};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const RECOVERY_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS recovery_authority (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    authority_id TEXT NOT NULL,
    authority_generation INTEGER NOT NULL CHECK (authority_generation >= 1),
    recovered_from_backup_id TEXT,
    recovered_from_authority_id TEXT,
    recovered_cutoff_seq INTEGER,
    live_authorizations_disabled INTEGER NOT NULL CHECK (live_authorizations_disabled IN (0, 1))
) STRICT;

CREATE TABLE IF NOT EXISTS recovery_retired_authority (
    authority_id TEXT PRIMARY KEY,
    authority_generation INTEGER NOT NULL CHECK (authority_generation >= 1),
    backup_id TEXT,
    reason TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS recovery_detached_workspace (
    id INTEGER PRIMARY KEY,
    source_table TEXT NOT NULL,
    detached_count INTEGER NOT NULL CHECK (detached_count >= 0),
    proposals_json TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS recovery_exchange_import (
    local_checkpoint TEXT PRIMARY KEY REFERENCES draft(checkpoint),
    exchange_id TEXT NOT NULL,
    source_project TEXT NOT NULL,
    source_authority_id TEXT,
    source_checkpoint TEXT NOT NULL,
    source_proposal TEXT NOT NULL,
    source_manifest TEXT NOT NULL,
    incomplete_ancestry INTEGER NOT NULL CHECK (incomplete_ancestry IN (0, 1)),
    external_parents_json TEXT NOT NULL,
    receipt_json TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS recovery_merge (
    checkpoint TEXT PRIMARY KEY REFERENCES draft(checkpoint),
    base_checkpoint TEXT NOT NULL REFERENCES draft(checkpoint),
    ours_checkpoint TEXT NOT NULL REFERENCES draft(checkpoint),
    theirs_checkpoint TEXT NOT NULL REFERENCES draft(checkpoint),
    resolutions_json TEXT NOT NULL,
    receipt_json TEXT NOT NULL
) STRICT;
"#;

#[derive(Debug, Clone)]
pub(crate) struct AuthorityRecord {
    pub(crate) authority_id: Option<String>,
    pub(crate) authority_generation: i64,
    pub(crate) recovered_from_backup_id: Option<String>,
    pub(crate) recovered_from_authority_id: Option<String>,
    pub(crate) recovered_cutoff_seq: Option<i64>,
    pub(crate) live_authorizations_disabled: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct SanitizationReport {
    pub(crate) disabled_authorizations: Vec<DisabledAuthorization>,
    pub(crate) detached_workspaces: Vec<DetachedWorkspace>,
}

pub(crate) fn read_authority(db: &Connection) -> Result<AuthorityRecord> {
    if !db.table_exists(None, "recovery_authority")? {
        return Ok(AuthorityRecord {
            authority_id: None,
            authority_generation: 1,
            recovered_from_backup_id: None,
            recovered_from_authority_id: None,
            recovered_cutoff_seq: None,
            live_authorizations_disabled: false,
        });
    }
    let row = db
        .query_row(
            "SELECT authority_id, authority_generation, recovered_from_backup_id,
                    recovered_from_authority_id, recovered_cutoff_seq, live_authorizations_disabled
             FROM recovery_authority WHERE singleton = 1",
            [],
            |r| {
                Ok(AuthorityRecord {
                    authority_id: Some(r.get(0)?),
                    authority_generation: r.get(1)?,
                    recovered_from_backup_id: r.get(2)?,
                    recovered_from_authority_id: r.get(3)?,
                    recovered_cutoff_seq: r.get(4)?,
                    live_authorizations_disabled: r.get::<_, i64>(5)? != 0,
                })
            },
        )
        .optional()?;
    Ok(row.unwrap_or(AuthorityRecord {
        authority_id: None,
        authority_generation: 1,
        recovered_from_backup_id: None,
        recovered_from_authority_id: None,
        recovered_cutoff_seq: None,
        live_authorizations_disabled: false,
    }))
}

pub(crate) fn ensure_authority_initialized(db: &mut Connection) -> Result<(String, i64)> {
    let existing = read_authority(db)?;
    if let Some(id) = existing.authority_id {
        return Ok((id, existing.authority_generation));
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(RECOVERY_SCHEMA_SQL)?;
    let new_id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT OR IGNORE INTO recovery_authority
         (singleton, authority_id, authority_generation, recovered_from_backup_id,
          recovered_from_authority_id, recovered_cutoff_seq, live_authorizations_disabled)
         VALUES (1, ?, 1, NULL, NULL, NULL, 0)",
        [&new_id],
    )?;
    let (id, generation): (String, i64) = tx.query_row(
        "SELECT authority_id, authority_generation FROM recovery_authority WHERE singleton = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    tx.commit()?;
    Ok((id, generation))
}

pub(crate) fn check_expected_authority(db: &Connection, request: &Value) -> Result<()> {
    let expected_id = match request.get("expected_authority_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.as_str()),
        Some(_) => anyhow::bail!("invalid expected_authority_id"),
    };
    let expected_gen = match request.get("expected_authority_generation") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => Some(
            n.as_i64()
                .context("invalid expected_authority_generation")?,
        ),
        Some(_) => anyhow::bail!("invalid expected_authority_generation"),
    };

    if expected_id.is_none() && expected_gen.is_none() {
        return Ok(());
    }

    let current = read_authority(db)?;
    if let Some(id) = expected_id {
        if db.table_exists(None, "recovery_retired_authority")? {
            let retired: Option<String> = db
                .query_row(
                    "SELECT reason FROM recovery_retired_authority WHERE authority_id = ?",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            ensure!(
                retired.is_none(),
                "stale_authority: authority_id {id} was retired by recovery"
            );
        }
        ensure!(
            current.authority_id.as_deref() == Some(id),
            "stale_authority: authority_id mismatch"
        );
    }
    if let Some(gen_val) = expected_gen {
        ensure!(
            current.authority_generation == gen_val,
            "stale_authority: authority_generation mismatch (expected {gen_val}, current {})",
            current.authority_generation
        );
    }
    Ok(())
}

pub(crate) fn rotate_authority_on_restore(
    db: &Connection,
    backup_id: &str,
    previous_authority_id: &str,
    previous_generation: i64,
    cutoff_seq: i64,
    detached: &[DetachedWorkspace],
) -> Result<(String, i64)> {
    ensure!(
        !db.is_autocommit(),
        "authority rotation requires a transaction"
    );
    db.execute_batch(RECOVERY_SCHEMA_SQL)?;
    let new_authority_id = Uuid::new_v4().to_string();
    let new_generation = previous_generation
        .checked_add(1)
        .context("authority generation overflow")?;
    db.execute(
        "INSERT OR IGNORE INTO recovery_retired_authority
         (authority_id, authority_generation, backup_id, reason)
         VALUES (?, ?, ?, 'recovered_from_backup')",
        params![previous_authority_id, previous_generation, backup_id],
    )?;
    db.execute(
        "INSERT INTO recovery_authority
         (singleton, authority_id, authority_generation, recovered_from_backup_id,
          recovered_from_authority_id, recovered_cutoff_seq, live_authorizations_disabled)
         VALUES (1, ?, ?, ?, ?, ?, 1)
         ON CONFLICT(singleton) DO UPDATE SET
           authority_id = excluded.authority_id,
           authority_generation = excluded.authority_generation,
           recovered_from_backup_id = excluded.recovered_from_backup_id,
           recovered_from_authority_id = excluded.recovered_from_authority_id,
           recovered_cutoff_seq = excluded.recovered_cutoff_seq,
           live_authorizations_disabled = 1",
        params![
            new_authority_id,
            new_generation,
            backup_id,
            previous_authority_id,
            cutoff_seq,
        ],
    )?;
    for item in detached {
        db.execute(
            "INSERT INTO recovery_detached_workspace (source_table, detached_count, proposals_json)
             VALUES (?, ?, ?)",
            params![
                item.table,
                item.detached_count as i64,
                serde_json::to_string(&item.proposals)?,
            ],
        )?;
    }
    Ok((new_authority_id, new_generation))
}

pub(crate) fn status_payload(db: &Connection) -> Result<Value> {
    let auth = read_authority(db)?;
    let retired = if db.table_exists(None, "recovery_retired_authority")? {
        let mut stmt = db.prepare(
            "SELECT authority_id, authority_generation, backup_id, reason
             FROM recovery_retired_authority
             ORDER BY authority_generation, authority_id",
        )?;
        stmt.query_map([], |r| {
            Ok(json!({
                "authority_id": r.get::<_, String>(0)?,
                "authority_generation": r.get::<_, i64>(1)?,
                "backup_id": r.get::<_, Option<String>>(2)?,
                "reason": r.get::<_, String>(3)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let detached = if db.table_exists(None, "recovery_detached_workspace")? {
        let mut stmt = db.prepare(
            "SELECT source_table, detached_count, proposals_json
             FROM recovery_detached_workspace ORDER BY id",
        )?;
        stmt.query_map([], |r| {
            let proposals_str: String = r.get(2)?;
            let proposals: Value =
                serde_json::from_str(&proposals_str).unwrap_or_else(|_| json!([]));
            Ok(json!({
                "table": r.get::<_, String>(0)?,
                "detached_count": r.get::<_, i64>(1)?,
                "proposals": proposals,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let imports = if db.table_exists(None, "recovery_exchange_import")? {
        let mut stmt = db.prepare(
            "SELECT local_checkpoint, exchange_id, source_project, source_authority_id,
                    source_checkpoint, source_proposal, source_manifest, incomplete_ancestry
             FROM recovery_exchange_import
             ORDER BY rowid",
        )?;
        stmt.query_map([], |r| {
            Ok(json!({
                "local_checkpoint": r.get::<_, String>(0)?,
                "exchange_id": r.get::<_, String>(1)?,
                "source_project": r.get::<_, String>(2)?,
                "source_authority_id": r.get::<_, Option<String>>(3)?,
                "source_checkpoint": r.get::<_, String>(4)?,
                "source_proposal": r.get::<_, String>(5)?,
                "source_manifest": r.get::<_, String>(6)?,
                "incomplete_ancestry": r.get::<_, i64>(7)? != 0,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let merges = if db.table_exists(None, "recovery_merge")? {
        let mut stmt = db.prepare(
            "SELECT checkpoint, base_checkpoint, ours_checkpoint, theirs_checkpoint, resolutions_json
             FROM recovery_merge ORDER BY rowid",
        )?;
        stmt.query_map([], |r| {
            let res_str: String = r.get(4)?;
            let resolutions: Value = serde_json::from_str(&res_str).unwrap_or_else(|_| json!({}));
            Ok(json!({
                "checkpoint": r.get::<_, String>(0)?,
                "base": r.get::<_, String>(1)?,
                "ours": r.get::<_, String>(2)?,
                "theirs": r.get::<_, String>(3)?,
                "resolutions": resolutions,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    Ok(json!({
        "op": "recovery.status",
        "authority_id": auth.authority_id,
        "authority_generation": auth.authority_generation,
        "recovered_from_backup_id": auth.recovered_from_backup_id,
        "recovered_from_authority_id": auth.recovered_from_authority_id,
        "recovered_cutoff_seq": auth.recovered_cutoff_seq,
        "live_authorizations_disabled": auth.live_authorizations_disabled,
        "retired_authorities": retired,
        "detached_workspaces": detached,
        "imports": imports,
        "merges": merges,
    }))
}

fn sanitize_native_tables(
    db: &Connection,
    detached_workspaces: &mut Vec<DetachedWorkspace>,
) -> Result<()> {
    // Detach only `native_workspace` so recovered stores never read or reattach the original
    // project's managed working directories. Retain `intake_receipt`, `native_pin`, and
    // `native_interruption` as immutable history.
    if db.table_exists(None, "native_workspace")? {
        let mut stmt = db.prepare("SELECT proposal FROM native_workspace ORDER BY proposal")?;
        let proposals: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let deleted = db.execute("DELETE FROM native_workspace", [])? as u64;
        if deleted > 0 {
            detached_workspaces.push(DetachedWorkspace {
                table: "native_workspace".to_owned(),
                detached_count: deleted,
                proposals,
            });
        }
    }
    Ok(())
}

fn sanitize_agent_tables(
    db: &Connection,
    disabled_authorizations: &mut Vec<DisabledAuthorization>,
) -> Result<()> {
    if db.table_exists(None, "agent_delegation")? {
        let revoked = db.execute(
            "UPDATE agent_delegation
             SET state = 'revoked',
                 reason = coalesce(reason, 'revoked_by_recovery'),
                 expires = 0
             WHERE state = 'active'",
            [],
        )? as u64;
        if revoked > 0 {
            disabled_authorizations.push(DisabledAuthorization {
                table: "agent_delegation".to_owned(),
                rows_affected: revoked,
                action: "revoked_active_delegations".to_owned(),
            });
        }
    }
    if db.table_exists(None, "agent_assignment")? {
        let closed = db.execute(
            "UPDATE agent_assignment
             SET state = 'closed',
                 reason = coalesce(reason, 'revoked_by_recovery'),
                 reopen = NULL
             WHERE state IN ('proposed', 'ready', 'claimed', 'parked')",
            [],
        )? as u64;
        if closed > 0 {
            disabled_authorizations.push(DisabledAuthorization {
                table: "agent_assignment".to_owned(),
                rows_affected: closed,
                action: "closed_open_assignments".to_owned(),
            });
        }
    }
    if db.table_exists(None, "agent_attempt")? {
        let revoked = db.execute(
            "UPDATE agent_attempt
             SET state = 'revoked',
                 reason = coalesce(reason, 'revoked_by_recovery'),
                 lease_expires = 0
             WHERE state = 'live'",
            [],
        )? as u64;
        let scrubbed_grants = db.execute(
            "UPDATE agent_attempt
             SET grant_hash = 'revoked:' || seq
             WHERE grant_hash NOT LIKE 'revoked:%'",
            [],
        )? as u64;
        let affected = revoked.max(scrubbed_grants);
        if affected > 0 {
            disabled_authorizations.push(DisabledAuthorization {
                table: "agent_attempt".to_owned(),
                rows_affected: affected,
                action: "revoked_and_grants_scrubbed".to_owned(),
            });
        }
    }
    if db.table_exists(None, "agent_effect")? {
        // Both `reserved` and `dispatching` effects must become `unknown` pending explicit
        // settlement: the original writer may have dispatched/spent a reservation after backup.
        let settled = db.execute(
            "UPDATE agent_effect
             SET evidence = 'outstanding at recovery',
                 state = 'unknown'
             WHERE state IN ('reserved', 'dispatching')",
            [],
        )? as u64;
        if settled > 0 {
            disabled_authorizations.push(DisabledAuthorization {
                table: "agent_effect".to_owned(),
                rows_affected: settled,
                action: "unsettled_effects_marked_unknown".to_owned(),
            });
        }
    }
    if db.table_exists(None, "agent_request")? {
        // Strip cached bearer grants from saved `agent.start` responses while keeping `(id, hash)`
        // so replaying the original `request_id` cannot return a bearer grant or start a new attempt.
        let scrubbed = db.execute(
            "UPDATE agent_request
             SET response = json_set(
                 json_remove(response, '$.grant'),
                 '$.grant_revoked_by_recovery',
                 json('true')
             )
             WHERE json_valid(response)
               AND json_extract(response, '$.grant') IS NOT NULL",
            [],
        )? as u64;
        if scrubbed > 0 {
            disabled_authorizations.push(DisabledAuthorization {
                table: "agent_request".to_owned(),
                rows_affected: scrubbed,
                action: "redacted_cached_grants".to_owned(),
            });
        }
    }
    Ok(())
}

fn sanitize_library_tables(
    db: &Connection,
    disabled_authorizations: &mut Vec<DisabledAuthorization>,
) -> Result<()> {
    // Explicitly revoke every active `library_grant` (both `search` and `transfer`, including
    // wildcard `*` and every entry-specific override) by appending a revocation row with
    // `allow = 0` and `onward = 0`. Preserve all destination UUIDs and historic grant evidence.
    if db.table_exists(None, "library_grant")? {
        let mut stmt = db.prepare(
            "SELECT destination, entry, access, recorded_at
             FROM library_grant
             WHERE seq IN (
                 SELECT max(seq) FROM library_grant GROUP BY destination, entry, access
             )
               AND (allow != 0 OR onward != 0)
             ORDER BY seq",
        )?;
        let active: Vec<(String, String, String, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);

        for (destination, entry, access, recorded_at) in &active {
            db.execute(
                "INSERT INTO library_grant
                 (destination, entry, access, allow, onward, reason, recorded_at)
                 VALUES (?, ?, ?, 0, 0, 'revoked_by_recovery', ?)",
                params![destination, entry, access, recorded_at],
            )?;
        }
        if !active.is_empty() {
            disabled_authorizations.push(DisabledAuthorization {
                table: "library_grant".to_owned(),
                rows_affected: active.len() as u64,
                action: "revoked_search_and_transfer_grants".to_owned(),
            });
        }
    }

    // Force `library_stock.location` detached so `library/stock.rs` unconditionally detects
    // recovery (`certain == false`, refusing stock mutations until explicit `library.stock.recover`),
    // while retaining all `library_action` (`held`/`uncertain`) and `library_hold` rows intact.
    if db.table_exists(None, "library_stock")? {
        let detached = db.execute(
            "UPDATE library_stock
             SET location = 'recovered:' || generation
             WHERE location NOT LIKE 'recovered:%'",
            [],
        )? as u64;
        if detached > 0 {
            disabled_authorizations.push(DisabledAuthorization {
                table: "library_stock".to_owned(),
                rows_affected: detached,
                action: "detached_stock_authority_location".to_owned(),
            });
        }
    }
    Ok(())
}

/// Sanitize a snapshot or restored database (NEVER call on the live source database!).
///
/// Uses concrete, schema-exact actions for ETRA's known tables:
/// - `native_workspace`: detached (retaining `intake_receipt`, `native_pin`, `native_interruption`)
/// - `agent_*`: active delegations/attempts revoked, grant hashes & cached `agent_request` grants
///   scrubbed, open assignments closed, unsettled effects neutralized (`agent_result` retained)
/// - `library_grant`: all active `search`/`transfer` grants (wildcard `*` and entry overrides)
///   explicitly revoked with `allow = 0, onward = 0` while preserving UUIDs and historic rows
/// - `library_stock`: `location` forced detached so stock authority is uncertain until explicit
///   `library.stock.recover`, while retaining all `library_action`/`library_hold` reservations,
///   personal decisions, and committed history verbatim.
pub(crate) fn sanitize_snapshot_db(db: &Connection) -> Result<SanitizationReport> {
    let mut detached_workspaces = Vec::new();
    let mut disabled_authorizations = Vec::new();

    sanitize_native_tables(db, &mut detached_workspaces)?;
    sanitize_agent_tables(db, &mut disabled_authorizations)?;
    sanitize_library_tables(db, &mut disabled_authorizations)?;

    Ok(SanitizationReport {
        disabled_authorizations,
        detached_workspaces,
    })
}

/// Verify that a backup database contains no attached `native_workspace` paths, no live agent
/// delegations/assignments/attempts/effects/cached grants, no active `library_grant` rows,
/// and no live `library_stock` location binding.
pub(crate) fn verify_sanitized_db(db: &Connection) -> Result<()> {
    if db.table_exists(None, "native_workspace")? {
        let count: i64 = db.query_row("SELECT COUNT(*) FROM native_workspace", [], |r| r.get(0))?;
        ensure!(
            count == 0,
            "backup contains attached managed workspace directories in native_workspace"
        );
    }

    if db.table_exists(None, "agent_delegation")? {
        let active: i64 = db.query_row(
            "SELECT COUNT(*) FROM agent_delegation WHERE state = 'active'",
            [],
            |r| r.get(0),
        )?;
        ensure!(active == 0, "backup contains active agent delegations");
    }
    if db.table_exists(None, "agent_assignment")? {
        let open: i64 = db.query_row(
            "SELECT COUNT(*) FROM agent_assignment
             WHERE state IN ('proposed', 'ready', 'claimed', 'parked')",
            [],
            |r| r.get(0),
        )?;
        ensure!(open == 0, "backup contains open agent assignments");
    }
    if db.table_exists(None, "agent_attempt")? {
        let live: i64 = db.query_row(
            "SELECT COUNT(*) FROM agent_attempt
             WHERE state = 'live' OR grant_hash NOT LIKE 'revoked:%'",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            live == 0,
            "backup contains live agent attempts or unscrubbed grant hashes"
        );
    }
    if db.table_exists(None, "agent_effect")? {
        let unsettled: i64 = db.query_row(
            "SELECT COUNT(*) FROM agent_effect WHERE state IN ('reserved', 'dispatching')",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            unsettled == 0,
            "backup contains active reserved/dispatching agent effects"
        );
    }
    if db.table_exists(None, "agent_request")? {
        let leaked: i64 = db.query_row(
            "SELECT COUNT(*) FROM agent_request
             WHERE json_valid(response)
               AND json_extract(response, '$.grant') IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            leaked == 0,
            "backup contains cached bearer grants in agent_request"
        );
    }

    if db.table_exists(None, "library_grant")? {
        let active: i64 = db.query_row(
            "SELECT COUNT(*) FROM library_grant
             WHERE seq IN (
                 SELECT max(seq) FROM library_grant GROUP BY destination, entry, access
             )
               AND (allow != 0 OR onward != 0)",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            active == 0,
            "backup contains active library grants (allow or onward enabled)"
        );
    }
    if db.table_exists(None, "library_stock")? {
        let live: i64 = db.query_row(
            "SELECT COUNT(*) FROM library_stock WHERE location NOT LIKE 'recovered:%'",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            live == 0,
            "backup contains attached library_stock authority location"
        );
    }

    Ok(())
}
