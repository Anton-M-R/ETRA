use crate::recovery::authority::{
    ensure_authority_initialized, read_authority, rotate_authority_on_restore,
    sanitize_snapshot_db, verify_sanitized_db,
};
use crate::recovery::fs_io::{
    check_sqlite_header, copy_and_verify_file, ensure_exact_dir_names, inspect_dir_entries,
    open_regular_nofollow, open_sqlite_immutable, read_bounded_regular_file, verify_regular_file,
    verify_sqlite_integrity, write_verified_file,
};
use crate::recovery::model::{
    BACKUP_DB_FILE, BACKUP_FORMAT, BACKUP_MANIFEST_FILE, BackupManifest, DatabaseRecord,
    DetachedWorkspace, DisabledAuthorization, MAX_METADATA_BYTES, ManifestRecord, ObjectRecord,
    default_limitations, is_valid_sha256, is_valid_uuid, parse_and_verify_manifest,
};
use crate::{APPLICATION_ID, DB, OBJECTS, Project, SCHEMA_VERSION, STAGING, paths};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use uuid::Uuid;

struct SnapshotSummary {
    project_id: String,
    schema_version: i32,
    cutoff_seq: i64,
    draft_count: u64,
    tables: Vec<String>,
    manifests: Vec<ManifestRecord>,
    objects: BTreeMap<String, u64>,
}

fn summarize_and_validate_db(db: &Connection) -> Result<SnapshotSummary> {
    verify_sqlite_integrity(db)?;
    let application: i32 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    ensure!(application == APPLICATION_ID, "not an ETRA store database");
    let schema_version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(schema_version == SCHEMA_VERSION, "unsupported store schema");

    let project_id: String =
        db.query_row("SELECT id FROM project WHERE singleton = 1", [], |r| {
            r.get(0)
        })?;
    ensure!(
        is_valid_uuid(&project_id),
        "invalid project UUID in database"
    );

    let mut table_stmt = db.prepare(
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
         ORDER BY name",
    )?;
    let tables: Vec<String> = table_stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;

    let mut draft_stmt = db.prepare(
        "SELECT seq, checkpoint, proposal, parent, manifest, request_id
         FROM draft ORDER BY seq",
    )?;
    let mut seen_checkpoints: BTreeMap<String, i64> = BTreeMap::new();
    let mut cutoff_seq: i64 = 0;
    let mut draft_count: u64 = 0;
    let mut referenced_manifests: BTreeSet<String> = BTreeSet::new();
    for row in draft_stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })? {
        let (seq, checkpoint, proposal, parent, manifest, request_id) = row?;
        ensure!(seq > cutoff_seq, "non-monotonic draft seq");
        ensure!(
            !checkpoint.trim().is_empty()
                && !proposal.trim().is_empty()
                && !request_id.trim().is_empty(),
            "invalid empty field in draft seq {seq}"
        );
        if let Some(parent_id) = parent {
            let parent_seq = seen_checkpoints.get(&parent_id).with_context(|| {
                format!("draft {checkpoint} parent {parent_id} out of order or missing")
            })?;
            ensure!(*parent_seq < seq, "draft ancestry cycle or invalid order");
        }
        seen_checkpoints.insert(checkpoint, seq);
        referenced_manifests.insert(manifest);
        cutoff_seq = seq;
        draft_count += 1;
    }

    let mut manifest_stmt = db.prepare("SELECT digest, entries FROM manifest ORDER BY digest")?;
    let mut manifests = Vec::new();
    let mut objects: BTreeMap<String, u64> = BTreeMap::new();
    let mut actual_manifest_digests = BTreeSet::new();
    for row in manifest_stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
    })? {
        let (digest, bytes) = row?;
        let (_, manifest_objects) = parse_and_verify_manifest(&digest, &bytes)?;
        for (sha, size) in manifest_objects {
            if let Some(prev) = objects.insert(sha.clone(), size) {
                ensure!(
                    prev == size,
                    "manifest integrity failure: conflicting object size for {sha}"
                );
            }
        }
        actual_manifest_digests.insert(digest.clone());
        manifests.push(ManifestRecord {
            digest,
            size: bytes.len() as u64,
        });
    }
    for m in &referenced_manifests {
        ensure!(
            actual_manifest_digests.contains(m),
            "draft references missing manifest {m}"
        );
    }

    Ok(SnapshotSummary {
        project_id,
        schema_version,
        cutoff_seq,
        draft_count,
        tables,
        manifests,
        objects,
    })
}

pub(crate) fn verify_backup_directory(backup_dir: &Path) -> Result<BackupManifest> {
    let expected_top: BTreeSet<String> = [
        BACKUP_MANIFEST_FILE.to_owned(),
        BACKUP_DB_FILE.to_owned(),
        "objects".to_owned(),
    ]
    .into_iter()
    .collect();
    let top_entries = ensure_exact_dir_names(backup_dir, &expected_top)?;
    ensure!(
        top_entries["objects"].is_dir(),
        "backup objects entry is not a directory"
    );

    let objects_parent = backup_dir.join("objects");
    let expected_obj_parent: BTreeSet<String> = ["sha256".to_owned()].into_iter().collect();
    let obj_parent_entries = ensure_exact_dir_names(&objects_parent, &expected_obj_parent)?;
    ensure!(
        obj_parent_entries["sha256"].is_dir(),
        "backup objects/sha256 entry is not a directory"
    );

    let manifest_bytes =
        read_bounded_regular_file(&backup_dir.join(BACKUP_MANIFEST_FILE), MAX_METADATA_BYTES)?;
    let manifest: BackupManifest =
        serde_json::from_slice(&manifest_bytes).context("invalid backup-manifest.json")?;
    ensure!(
        manifest.format == BACKUP_FORMAT,
        "unsupported backup format: {}",
        manifest.format
    );
    ensure!(is_valid_uuid(&manifest.backup_id), "invalid backup_id");
    ensure!(is_valid_uuid(&manifest.project_id), "invalid project_id");
    ensure!(
        is_valid_uuid(&manifest.source_authority_id),
        "invalid source_authority_id"
    );
    ensure!(
        manifest.source_authority_generation >= 1,
        "invalid source_authority_generation"
    );
    ensure!(
        manifest.database.file == BACKUP_DB_FILE,
        "unexpected backup database filename"
    );
    ensure!(
        is_valid_sha256(&manifest.database.sha256),
        "invalid database sha256"
    );

    let db_path = backup_dir.join(BACKUP_DB_FILE);
    for suffix in ["-wal", "-shm", "-journal"] {
        ensure!(
            fs::symlink_metadata(backup_dir.join(format!("{BACKUP_DB_FILE}{suffix}")))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "unexpected transient SQLite sidecar in backup: {BACKUP_DB_FILE}{suffix}"
        );
    }
    check_sqlite_header(&db_path, Some(manifest.schema_version))?;
    verify_regular_file(&db_path, &manifest.database.sha256, manifest.database.size)
        .context("backup database integrity mismatch")?;

    let db = open_sqlite_immutable(&db_path)?;
    let summary = summarize_and_validate_db(&db)?;
    verify_sanitized_db(&db)?;
    let db_auth = read_authority(&db)?;
    ensure!(
        db_auth.authority_id.as_deref() == Some(manifest.source_authority_id.as_str())
            && db_auth.authority_generation == manifest.source_authority_generation,
        "backup authority metadata mismatch"
    );
    db.close().map_err(|(_, e)| e)?;

    ensure!(
        summary.project_id == manifest.project_id,
        "backup project_id mismatch"
    );
    ensure!(
        summary.schema_version == manifest.schema_version,
        "backup schema_version mismatch"
    );
    ensure!(
        summary.cutoff_seq == manifest.cutoff_seq,
        "backup cutoff_seq mismatch"
    );
    ensure!(
        summary.draft_count == manifest.draft_count,
        "backup draft_count mismatch"
    );
    ensure!(
        summary.tables == manifest.tables,
        "backup table inventory mismatch"
    );
    ensure!(
        summary.manifests == manifest.manifests
            && summary.manifests.len() as u64 == manifest.manifest_count,
        "backup manifest inventory mismatch"
    );

    let expected_objects: Vec<ObjectRecord> = summary
        .objects
        .iter()
        .map(|(sha256, size)| ObjectRecord {
            sha256: sha256.clone(),
            size: *size,
        })
        .collect();
    ensure!(
        expected_objects == manifest.objects
            && expected_objects.len() as u64 == manifest.object_count,
        "backup object inventory mismatch"
    );

    let obj_dir = backup_dir.join(OBJECTS);
    let expected_names: BTreeSet<String> = summary.objects.keys().cloned().collect();
    let actual_obj_entries = ensure_exact_dir_names(&obj_dir, &expected_names)?;
    for (sha, meta) in &actual_obj_entries {
        ensure!(
            meta.is_file() && meta.nlink() == 1,
            "unsafe backup object entry: {sha}"
        );
    }
    for (sha, size) in &summary.objects {
        verify_regular_file(&obj_dir.join(sha), sha, *size)
            .with_context(|| format!("backup object integrity failure: {sha}"))?;
    }

    Ok(manifest)
}

pub(crate) fn run_backup(project: &mut Project, destination: &Path) -> Result<Value> {
    project.ensure_independent_destination(destination)?;
    let (source_authority_id, source_authority_generation) =
        ensure_authority_initialized(&mut project.db)?;

    let (manifest, canonical_dest) =
        paths::publish_directory(destination, Some(&project.root), |stage| {
            fs::create_dir_all(stage.join(OBJECTS))?;
            let db_stage = stage.join(BACKUP_DB_FILE);
            let db_stage_str = db_stage
                .to_str()
                .context("non-UTF-8 backup destination path")?;

            // SQLite VACUUM INTO produces a clean, transactionally consistent standalone snapshot
            // from the live WAL database without copying transient -wal/-shm/-journal files.
            project.db.execute("VACUUM INTO ?1", [db_stage_str])?;

            let mut snap_db = Connection::open_with_flags(
                &db_stage,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?;
            snap_db.pragma_update(None, "trusted_schema", false)?;
            snap_db.execute_batch(
                "PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA fullfsync=ON;",
            )?;
            verify_sqlite_integrity(&snap_db)?;

            let tx = snap_db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let sanitization = sanitize_snapshot_db(&tx)?;
            tx.commit()?;
            verify_sqlite_integrity(&snap_db)?;

            let summary = summarize_and_validate_db(&snap_db)?;
            ensure!(
                summary.project_id == project.id,
                "snapshot project ID mismatch"
            );
            snap_db.close().map_err(|(_, e)| e)?;

            for suffix in ["-wal", "-shm", "-journal"] {
                ensure!(
                    fs::symlink_metadata(stage.join(format!("{BACKUP_DB_FILE}{suffix}")))
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                    "unexpected transient SQLite sidecar after snapshot"
                );
            }

            let db_file = File::open(&db_stage)?;
            db_file.set_permissions(Permissions::from_mode(0o400))?;
            db_file.sync_all()?;
            drop(db_file);

            let (db_file, db_meta) = open_regular_nofollow(&db_stage)?;
            let (db_sha256, db_size) =
                crate::recovery::fs_io::copy_hashed(&db_file, std::io::sink())?;
            ensure!(db_size == db_meta.len(), "snapshot database changed");
            drop(db_file);

            let src_objects_dir = project.root.join(OBJECTS);
            let dst_objects_dir = stage.join(OBJECTS);
            let mut objects_records = Vec::with_capacity(summary.objects.len());
            for (sha, size) in &summary.objects {
                copy_and_verify_file(
                    &src_objects_dir.join(sha),
                    &dst_objects_dir.join(sha),
                    Some(sha),
                    Some(*size),
                    0o400,
                )
                .with_context(|| format!("object integrity failure while backing up {sha}"))?;
                objects_records.push(ObjectRecord {
                    sha256: sha.clone(),
                    size: *size,
                });
            }

            let mut omitted_unreferenced_objects = 0u64;
            for entry in fs::read_dir(&src_objects_dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let is_referenced = name
                    .to_str()
                    .is_some_and(|s| summary.objects.contains_key(s));
                if !is_referenced {
                    omitted_unreferenced_objects += 1;
                }
            }

            File::open(&dst_objects_dir)?.sync_all()?;
            File::open(stage.join("objects"))?.sync_all()?;

            let manifest = BackupManifest {
                format: BACKUP_FORMAT.to_owned(),
                backup_id: Uuid::new_v4().to_string(),
                project_id: project.id.clone(),
                source_authority_id: source_authority_id.clone(),
                source_authority_generation,
                schema_version: summary.schema_version,
                cutoff_seq: summary.cutoff_seq,
                draft_count: summary.draft_count,
                manifest_count: summary.manifests.len() as u64,
                object_count: objects_records.len() as u64,
                database: DatabaseRecord {
                    file: BACKUP_DB_FILE.to_owned(),
                    sha256: db_sha256,
                    size: db_size,
                },
                tables: summary.tables,
                manifests: summary.manifests,
                objects: objects_records,
                disabled_authorizations: sanitization.disabled_authorizations,
                detached_workspaces: sanitization.detached_workspaces,
                omitted_unreferenced_objects,
                excluded_transient: vec![
                    "project.sqlite-wal".to_owned(),
                    "project.sqlite-shm".to_owned(),
                    "project.sqlite-journal".to_owned(),
                    "staging/".to_owned(),
                    "cache/".to_owned(),
                ],
                limitations: default_limitations(),
            };
            let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
            write_verified_file(&stage.join(BACKUP_MANIFEST_FILE), &manifest_bytes, 0o400)?;

            // Self-verify the complete staged backup strictly read-only before publishing.
            verify_backup_directory(stage).context("staged backup verification failed")?;
            Ok(manifest)
        })
        .and_then(|manifest| {
            let canonical = paths::directory(destination)?;
            Ok((manifest, canonical))
        })?;

    Ok(json!({
        "op": "recovery.backup",
        "backup_id": manifest.backup_id,
        "destination": canonical_dest.to_string_lossy(),
        "source_authority_id": manifest.source_authority_id,
        "source_authority_generation": manifest.source_authority_generation,
        "cutoff_seq": manifest.cutoff_seq,
        "draft_count": manifest.draft_count,
        "manifest_count": manifest.manifest_count,
        "object_count": manifest.object_count,
        "database_sha256": manifest.database.sha256,
        "database_size": manifest.database.size,
        "omitted_unreferenced_objects": manifest.omitted_unreferenced_objects,
        "disabled_authorizations": manifest.disabled_authorizations,
        "detached_workspaces": manifest.detached_workspaces,
        "verified": true,
        "limitations": manifest.limitations,
    }))
}

pub(crate) fn run_verify(project: &Project, backup: Option<&Path>) -> Result<Value> {
    if let Some(backup_path) = backup {
        let backup_dir = paths::directory(backup_path).context("cannot inspect backup")?;
        paths::ensure_outside(&backup_dir, &project.root)?;
        paths::ensure_outside(&project.root, &backup_dir)?;
        let manifest = verify_backup_directory(&backup_dir)?;
        return Ok(json!({
            "op": "recovery.verify",
            "target": "backup",
            "backup": backup_dir.to_string_lossy(),
            "backup_id": manifest.backup_id,
            "backup_project": manifest.project_id,
            "source_authority_id": manifest.source_authority_id,
            "source_authority_generation": manifest.source_authority_generation,
            "cutoff_seq": manifest.cutoff_seq,
            "draft_count": manifest.draft_count,
            "manifest_count": manifest.manifest_count,
            "object_count": manifest.object_count,
            "database_sha256": manifest.database.sha256,
            "verified": true,
            "limitations": manifest.limitations,
        }));
    }

    let summary = summarize_and_validate_db(&project.db)?;
    ensure!(summary.project_id == project.id, "project ID mismatch");
    let obj_dir = project.root.join(OBJECTS);
    for (sha, size) in &summary.objects {
        verify_regular_file(&obj_dir.join(sha), sha, *size)
            .with_context(|| format!("store object integrity failure: {sha}"))?;
    }
    let all_entries = inspect_dir_entries(&obj_dir)?;
    let unreferenced_objects = all_entries
        .keys()
        .filter(|name| !summary.objects.contains_key(*name))
        .count() as u64;
    let auth = read_authority(&project.db)?;
    Ok(json!({
        "op": "recovery.verify",
        "target": "store",
        "authority_id": auth.authority_id,
        "authority_generation": auth.authority_generation,
        "cutoff_seq": summary.cutoff_seq,
        "draft_count": summary.draft_count,
        "manifest_count": summary.manifests.len() as u64,
        "object_count": summary.objects.len() as u64,
        "unreferenced_objects": unreferenced_objects,
        "verified": true,
        "limitations": default_limitations(),
    }))
}

pub(crate) fn run_restore(
    project: &Project,
    backup_path: &Path,
    destination: &Path,
) -> Result<Value> {
    let backup_dir = paths::directory(backup_path).context("cannot inspect backup")?;
    paths::ensure_outside(&backup_dir, &project.root)?;
    paths::ensure_outside(&project.root, &backup_dir)?;

    // Verify the incoming backup strictly read-only BEFORE creating any destination files.
    let manifest = verify_backup_directory(&backup_dir)?;

    project.ensure_independent_destination(destination)?;
    let dest_abs = paths::absolute(destination)?;
    if let Some(parent) = dest_abs.parent() {
        let parent_canon = paths::directory(parent)?;
        paths::ensure_outside(&parent_canon, &backup_dir)?;
    }

    struct RestoreOutput {
        authority_id: String,
        authority_generation: i64,
        disabled_authorizations: Vec<DisabledAuthorization>,
        detached_workspaces: Vec<DetachedWorkspace>,
    }

    let output = paths::publish_directory(destination, Some(&project.root), |stage| {
        paths::ensure_outside(stage, &backup_dir)?;
        paths::ensure_outside(&backup_dir, stage)?;

        fs::create_dir_all(stage.join(OBJECTS))?;
        fs::create_dir(stage.join(STAGING))?;

        let db_dest = stage.join(DB);
        copy_and_verify_file(
            &backup_dir.join(BACKUP_DB_FILE),
            &db_dest,
            Some(&manifest.database.sha256),
            Some(manifest.database.size),
            0o600,
        )
        .context("failed to copy verified backup database")?;

        let src_objects = backup_dir.join(OBJECTS);
        let dst_objects = stage.join(OBJECTS);
        for obj in &manifest.objects {
            copy_and_verify_file(
                &src_objects.join(&obj.sha256),
                &dst_objects.join(&obj.sha256),
                Some(&obj.sha256),
                Some(obj.size),
                0o400,
            )
            .with_context(|| format!("failed to copy verified object {}", obj.sha256))?;
        }

        // Open the restored store database with full ETRA durability settings, rotate authority,
        // defensively disable live authorizations/workspaces, rebuild indexes, and verify.
        let mut restored_db = Connection::open_with_flags(
            &db_dest,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        restored_db.pragma_update(None, "trusted_schema", false)?;
        restored_db.execute_batch(
            "PRAGMA fullfsync=ON; PRAGMA checkpoint_fullfsync=ON;
             PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
        )?;
        let configured: bool = restored_db.query_row(
            "SELECT journal_mode='wal' AND synchronous=2 AND foreign_keys=1
                    AND fullfsync=1 AND checkpoint_fullfsync=1
             FROM pragma_journal_mode, pragma_synchronous, pragma_foreign_keys,
                  pragma_fullfsync, pragma_checkpoint_fullfsync",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            configured,
            "required SQLite settings unavailable on restore"
        );

        let tx = restored_db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sanitization = sanitize_snapshot_db(&tx)?;

        let mut all_detached = manifest.detached_workspaces.clone();
        all_detached.extend(sanitization.detached_workspaces.clone());
        let mut all_disabled = manifest.disabled_authorizations.clone();
        all_disabled.extend(sanitization.disabled_authorizations.clone());

        let (new_authority_id, new_generation) = rotate_authority_on_restore(
            &tx,
            &manifest.backup_id,
            &manifest.source_authority_id,
            manifest.source_authority_generation,
            manifest.cutoff_seq,
            &all_detached,
        )?;
        tx.execute_batch("REINDEX;")?;
        tx.commit()?;

        verify_sqlite_integrity(&restored_db)?;
        restored_db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        restored_db.close().map_err(|(_, e)| e)?;

        File::open(&dst_objects)?.sync_all()?;
        File::open(stage.join("objects"))?.sync_all()?;
        File::open(stage.join(STAGING))?.sync_all()?;

        Ok(RestoreOutput {
            authority_id: new_authority_id,
            authority_generation: new_generation,
            disabled_authorizations: all_disabled,
            detached_workspaces: all_detached,
        })
    })?;

    let canonical_dest: PathBuf = paths::directory(destination)?;
    Ok(json!({
        "op": "recovery.restore",
        "backup_id": manifest.backup_id,
        "backup": backup_dir.to_string_lossy(),
        "destination": canonical_dest.to_string_lossy(),
        "restored_project": manifest.project_id,
        "previous_authority_id": manifest.source_authority_id,
        "previous_authority_generation": manifest.source_authority_generation,
        "authority_id": output.authority_id,
        "authority_generation": output.authority_generation,
        "cutoff_seq": manifest.cutoff_seq,
        "draft_count": manifest.draft_count,
        "manifest_count": manifest.manifest_count,
        "object_count": manifest.object_count,
        "disabled_authorizations": output.disabled_authorizations,
        "detached_workspaces": output.detached_workspaces,
        "verified": true,
        "limitations": default_limitations(),
    }))
}
