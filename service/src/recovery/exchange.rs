use crate::recovery::authority::{RECOVERY_SCHEMA_SQL, read_authority};
use crate::recovery::fs_io::{
    copy_and_verify_file, ensure_exact_dir_names, read_bounded_regular_file,
    stage_object_into_store, verify_regular_file, write_verified_file,
};
use crate::recovery::model::{
    EXCHANGE_FORMAT, EXCHANGE_MANIFEST_FILE, EXCHANGE_MANIFESTS_DIR, ExchangeDraft,
    ExchangeManifest, MAX_METADATA_BYTES, ManifestRecord, ObjectRecord, is_valid_sha256,
    is_valid_uuid, parse_and_verify_manifest, sha256_hex,
};
use crate::{OBJECTS, Project, STAGING, check_head, paths, retain_manifest};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use uuid::Uuid;

pub(crate) enum ExportSelector<'a> {
    Checkpoint(&'a str),
    Proposal(&'a str),
    Checkpoints(Vec<&'a str>),
}

struct VerifiedExchange {
    manifest: ExchangeManifest,
    raw_manifests: BTreeMap<String, Vec<u8>>,
    manifest_objects: BTreeMap<String, BTreeMap<String, u64>>,
}

fn decision_has_request_id(db: &Connection, request_id: &str) -> Result<bool> {
    if !db.table_exists(None, "decision")? {
        return Ok(false);
    }
    let found: Option<i64> = db
        .query_row(
            "SELECT 1 FROM decision WHERE request_id = ?",
            [request_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

fn load_draft_row(db: &Connection, checkpoint: &str) -> Result<ExchangeDraft> {
    db.query_row(
        "SELECT seq, checkpoint, proposal, parent, manifest FROM draft WHERE checkpoint = ?",
        [checkpoint],
        |r| {
            Ok(ExchangeDraft {
                source_seq: r.get(0)?,
                checkpoint: r.get(1)?,
                proposal: r.get(2)?,
                parent: r.get(3)?,
                manifest: r.get(4)?,
            })
        },
    )
    .optional()?
    .context("unknown_checkpoint")
}

fn load_merge_parents(db: &Connection, checkpoint: &str) -> Result<Vec<String>> {
    if !db.table_exists(None, "recovery_merge")? {
        return Ok(Vec::new());
    }
    let row: Option<(String, String, String)> = db
        .query_row(
            "SELECT base_checkpoint, ours_checkpoint, theirs_checkpoint
             FROM recovery_merge WHERE checkpoint = ?",
            [checkpoint],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(match row {
        Some((b, o, t)) => vec![b, o, t],
        None => Vec::new(),
    })
}

fn verify_exchange_directory(pkg_dir: &Path) -> Result<VerifiedExchange> {
    let expected_top: BTreeSet<String> = [
        EXCHANGE_MANIFEST_FILE.to_owned(),
        EXCHANGE_MANIFESTS_DIR.to_owned(),
        "objects".to_owned(),
    ]
    .into_iter()
    .collect();
    let top_entries = ensure_exact_dir_names(pkg_dir, &expected_top)?;
    ensure!(
        top_entries[EXCHANGE_MANIFESTS_DIR].is_dir(),
        "exchange manifests entry is not a directory"
    );
    ensure!(
        top_entries["objects"].is_dir(),
        "exchange objects entry is not a directory"
    );

    let obj_parent = pkg_dir.join("objects");
    let expected_obj_parent: BTreeSet<String> = ["sha256".to_owned()].into_iter().collect();
    let obj_parent_entries = ensure_exact_dir_names(&obj_parent, &expected_obj_parent)?;
    ensure!(
        obj_parent_entries["sha256"].is_dir(),
        "exchange objects/sha256 entry is not a directory"
    );

    let manifest_bytes =
        read_bounded_regular_file(&pkg_dir.join(EXCHANGE_MANIFEST_FILE), MAX_METADATA_BYTES)?;
    let manifest: ExchangeManifest =
        serde_json::from_slice(&manifest_bytes).context("invalid exchange-manifest.json")?;
    ensure!(
        manifest.format == EXCHANGE_FORMAT,
        "unsupported exchange format: {}",
        manifest.format
    );
    ensure!(is_valid_uuid(&manifest.exchange_id), "invalid exchange_id");
    ensure!(
        is_valid_uuid(&manifest.source_project),
        "invalid source_project"
    );
    if let Some(ref auth_id) = manifest.source_authority_id {
        ensure!(is_valid_uuid(auth_id), "invalid source_authority_id");
    }
    ensure!(
        manifest.source_authority_generation >= 1,
        "invalid source_authority_generation"
    );
    ensure!(!manifest.roots.is_empty(), "exchange package has no roots");
    ensure!(
        !manifest.drafts.is_empty(),
        "exchange package has no drafts"
    );

    let external_parents: BTreeSet<&str> = manifest
        .external_parents
        .iter()
        .map(String::as_str)
        .collect();
    let mut seen_checkpoints: BTreeSet<&str> = BTreeSet::new();
    let mut referenced_manifests: BTreeSet<String> = BTreeSet::new();
    let mut prev_seq: Option<i64> = None;
    for draft in &manifest.drafts {
        ensure!(
            !draft.checkpoint.trim().is_empty() && !draft.proposal.trim().is_empty(),
            "invalid draft checkpoint or proposal in exchange"
        );
        ensure!(
            is_valid_sha256(&draft.manifest),
            "invalid draft manifest digest in exchange"
        );
        if let Some(prev) = prev_seq {
            ensure!(
                prev < draft.source_seq,
                "exchange drafts are not strictly ordered by source_seq"
            );
        }
        prev_seq = Some(draft.source_seq);
        if let Some(ref parent) = draft.parent {
            ensure!(
                seen_checkpoints.contains(parent.as_str())
                    || external_parents.contains(parent.as_str()),
                "incomplete_ancestry: draft {} parent {} missing and not listed in external_parents",
                draft.checkpoint,
                parent
            );
        }
        ensure!(
            seen_checkpoints.insert(draft.checkpoint.as_str()),
            "duplicate checkpoint in exchange: {}",
            draft.checkpoint
        );
        referenced_manifests.insert(draft.manifest.clone());
    }
    for root in &manifest.roots {
        ensure!(
            seen_checkpoints.contains(root.as_str()),
            "exchange root {root} not found in drafts"
        );
    }

    let manifests_dir = pkg_dir.join(EXCHANGE_MANIFESTS_DIR);
    let expected_manifest_files: BTreeSet<String> = manifest
        .manifests
        .iter()
        .map(|m| format!("{}.json", m.digest))
        .collect();
    let actual_manifest_entries = ensure_exact_dir_names(&manifests_dir, &expected_manifest_files)?;
    for (name, meta) in &actual_manifest_entries {
        ensure!(
            meta.is_file() && meta.nlink() == 1,
            "unsafe manifest file in exchange: {name}"
        );
    }

    let mut raw_manifests = BTreeMap::new();
    let mut manifest_objects = BTreeMap::new();
    let mut all_objects: BTreeMap<String, u64> = BTreeMap::new();
    let mut manifest_digests = BTreeSet::new();

    for rec in &manifest.manifests {
        ensure!(
            is_valid_sha256(&rec.digest),
            "invalid manifest digest in exchange: {}",
            rec.digest
        );
        let path = manifests_dir.join(format!("{}.json", rec.digest));
        let raw = read_bounded_regular_file(&path, MAX_METADATA_BYTES)?;
        ensure!(
            raw.len() as u64 == rec.size,
            "manifest size mismatch in exchange: {}",
            rec.digest
        );
        let (_, objects) = parse_and_verify_manifest(&rec.digest, &raw)?;
        for (sha, size) in &objects {
            if let Some(prev) = all_objects.insert(sha.clone(), *size) {
                ensure!(
                    prev == *size,
                    "conflicting object size across exchange manifests for {sha}"
                );
            }
        }
        manifest_digests.insert(rec.digest.clone());
        raw_manifests.insert(rec.digest.clone(), raw);
        manifest_objects.insert(rec.digest.clone(), objects);
    }
    for m in &referenced_manifests {
        ensure!(
            manifest_digests.contains(m),
            "exchange draft references missing manifest {m}"
        );
    }

    let expected_object_records: Vec<ObjectRecord> = all_objects
        .iter()
        .map(|(sha256, size)| ObjectRecord {
            sha256: sha256.clone(),
            size: *size,
        })
        .collect();
    ensure!(
        expected_object_records == manifest.objects,
        "exchange object inventory mismatch"
    );

    let objects_dir = pkg_dir.join(OBJECTS);
    let expected_object_names: BTreeSet<String> = all_objects.keys().cloned().collect();
    let actual_object_entries = ensure_exact_dir_names(&objects_dir, &expected_object_names)?;
    for (name, meta) in &actual_object_entries {
        ensure!(
            meta.is_file() && meta.nlink() == 1,
            "unsafe object file in exchange: {name}"
        );
    }
    for (sha, size) in &all_objects {
        verify_regular_file(&objects_dir.join(sha), sha, *size)
            .with_context(|| format!("exchange object integrity failure: {sha}"))?;
    }

    Ok(VerifiedExchange {
        manifest,
        raw_manifests,
        manifest_objects,
    })
}

pub(crate) fn run_export(
    project: &Project,
    destination: &Path,
    selector: ExportSelector<'_>,
    include_ancestors: bool,
) -> Result<Value> {
    project.ensure_independent_destination(destination)?;
    let roots: Vec<String> = match selector {
        ExportSelector::Checkpoint(id) => {
            let draft = load_draft_row(&project.db, id)?;
            vec![draft.checkpoint]
        }
        ExportSelector::Proposal(proposal) => {
            let head: String = project
                .db
                .query_row(
                    "SELECT checkpoint FROM draft WHERE proposal = ? ORDER BY seq DESC LIMIT 1",
                    [proposal],
                    |r| r.get(0),
                )
                .optional()?
                .with_context(|| format!("unknown_proposal: {proposal}"))?;
            vec![head]
        }
        ExportSelector::Checkpoints(ids) => {
            ensure!(!ids.is_empty(), "checkpoints list cannot be empty");
            let mut seen = BTreeSet::new();
            let mut resolved = Vec::new();
            for id in ids {
                let draft = load_draft_row(&project.db, id)?;
                if seen.insert(draft.checkpoint.clone()) {
                    resolved.push(draft.checkpoint);
                }
            }
            resolved
        }
    };

    let mut queue: VecDeque<String> = roots.iter().cloned().collect();
    let mut collected: BTreeMap<String, ExchangeDraft> = BTreeMap::new();
    while let Some(cp) = queue.pop_front() {
        if collected.contains_key(&cp) {
            continue;
        }
        let draft = load_draft_row(&project.db, &cp)?;
        if include_ancestors {
            if let Some(ref parent) = draft.parent
                && !collected.contains_key(parent)
            {
                queue.push_back(parent.clone());
            }
            for mp in load_merge_parents(&project.db, &cp)? {
                if !collected.contains_key(&mp) {
                    queue.push_back(mp);
                }
            }
        }
        collected.insert(cp, draft);
    }

    let mut drafts: Vec<ExchangeDraft> = collected.values().cloned().collect();
    drafts.sort_by_key(|d| d.source_seq);

    let mut external_parents_set: BTreeSet<String> = BTreeSet::new();
    let mut needed_manifests: BTreeSet<String> = BTreeSet::new();
    for d in &drafts {
        if let Some(ref parent) = d.parent
            && !collected.contains_key(parent)
        {
            external_parents_set.insert(parent.clone());
        }
        needed_manifests.insert(d.manifest.clone());
    }
    let external_parents: Vec<String> = external_parents_set.into_iter().collect();

    let mut raw_manifests: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut objects: BTreeMap<String, u64> = BTreeMap::new();
    for digest in &needed_manifests {
        let bytes: Vec<u8> = project
            .db
            .query_row(
                "SELECT entries FROM manifest WHERE digest = ?",
                [digest],
                |r| r.get(0),
            )
            .optional()?
            .context("manifest integrity failure: missing manifest row")?;
        let (_, m_objs) = parse_and_verify_manifest(digest, &bytes)?;
        for (sha, size) in m_objs {
            if let Some(prev) = objects.insert(sha.clone(), size) {
                ensure!(
                    prev == size,
                    "manifest integrity failure: conflicting object size for {sha}"
                );
            }
        }
        raw_manifests.insert(digest.clone(), bytes);
    }

    let auth = read_authority(&project.db)?;
    let manifest_records: Vec<ManifestRecord> = raw_manifests
        .iter()
        .map(|(digest, bytes)| ManifestRecord {
            digest: digest.clone(),
            size: bytes.len() as u64,
        })
        .collect();
    let object_records: Vec<ObjectRecord> = objects
        .iter()
        .map(|(sha256, size)| ObjectRecord {
            sha256: sha256.clone(),
            size: *size,
        })
        .collect();

    let exchange = ExchangeManifest {
        format: EXCHANGE_FORMAT.to_owned(),
        exchange_id: Uuid::new_v4().to_string(),
        source_project: project.id.clone(),
        source_authority_id: auth.authority_id,
        source_authority_generation: auth.authority_generation,
        roots: roots.clone(),
        include_ancestors,
        drafts,
        external_parents,
        manifests: manifest_records,
        objects: object_records,
    };

    paths::publish_directory(destination, Some(&project.root), |stage| {
        fs::create_dir(stage.join(EXCHANGE_MANIFESTS_DIR))?;
        fs::create_dir_all(stage.join(OBJECTS))?;

        for (digest, bytes) in &raw_manifests {
            let written_digest = write_verified_file(
                &stage
                    .join(EXCHANGE_MANIFESTS_DIR)
                    .join(format!("{digest}.json")),
                bytes,
                0o400,
            )?;
            ensure!(
                written_digest == *digest,
                "manifest write integrity failure"
            );
        }

        let src_objects = project.root.join(OBJECTS);
        let dst_objects = stage.join(OBJECTS);
        for (sha, size) in &objects {
            copy_and_verify_file(
                &src_objects.join(sha),
                &dst_objects.join(sha),
                Some(sha),
                Some(*size),
                0o400,
            )
            .with_context(|| format!("object integrity failure while exporting {sha}"))?;
        }

        let manifest_bytes = serde_json::to_vec_pretty(&exchange)?;
        write_verified_file(&stage.join(EXCHANGE_MANIFEST_FILE), &manifest_bytes, 0o400)?;

        File::open(stage.join(EXCHANGE_MANIFESTS_DIR))?.sync_all()?;
        File::open(&dst_objects)?.sync_all()?;
        File::open(stage.join("objects"))?.sync_all()?;

        verify_exchange_directory(stage).context("staged exchange verification failed")?;
        Ok(())
    })?;

    let canonical_dest = paths::directory(destination)?;
    Ok(json!({
        "op": "recovery.export",
        "exchange_id": exchange.exchange_id,
        "destination": canonical_dest.to_string_lossy(),
        "roots": exchange.roots,
        "include_ancestors": exchange.include_ancestors,
        "draft_count": exchange.drafts.len(),
        "manifest_count": exchange.manifests.len(),
        "object_count": exchange.objects.len(),
        "external_parents": exchange.external_parents,
        "verified": true,
    }))
}

pub(crate) struct ImportParams<'a> {
    pub(crate) package: &'a Path,
    pub(crate) proposal: &'a str,
    pub(crate) request_id: &'a str,
    pub(crate) expected: Option<&'a str>,
    pub(crate) checkpoint: Option<&'a str>,
    pub(crate) base: Option<&'a str>,
}

pub(crate) fn run_import(project: &mut Project, params_in: ImportParams<'_>) -> Result<Value> {
    ensure!(
        !params_in.request_id.trim().is_empty() && !params_in.proposal.trim().is_empty(),
        "empty request ID or proposal"
    );
    let abs_package = paths::absolute(params_in.package)?;
    let request_hash = sha256_hex(&serde_json::to_vec(&(
        "recovery.import",
        params_in.proposal,
        &abs_package,
        params_in.expected,
        params_in.checkpoint,
        params_in.base,
    ))?);

    // Check idempotency BEFORE touching the package directory so retries succeed even if deleted.
    let prior: Option<(String, String)> = project
        .db
        .query_row(
            "SELECT request_hash, checkpoint FROM draft WHERE request_id = ?",
            [params_in.request_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((stored_hash, checkpoint)) = prior {
        ensure!(stored_hash == request_hash, "request_mismatch");
        if project.db.table_exists(None, "recovery_exchange_import")? {
            let saved: Option<String> = project
                .db
                .query_row(
                    "SELECT receipt_json FROM recovery_exchange_import WHERE local_checkpoint = ?",
                    [&checkpoint],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(json_str) = saved {
                return Ok(serde_json::from_str(&json_str)?);
            }
        }
        bail!("request_mismatch");
    }
    ensure!(
        !decision_has_request_id(&project.db, params_in.request_id)?,
        "request_mismatch"
    );

    crate::native::ensure_unmanaged_proposal(&project.db, params_in.proposal)?;
    check_head(&project.db, params_in.proposal, params_in.expected)?;
    if let Some(base_id) = params_in.base {
        let _ = load_draft_row(&project.db, base_id)?;
        if let Some(expected_id) = params_in.expected {
            ensure!(
                base_id == expected_id,
                "conflicting base and expected parent checkpoints"
            );
        }
    }

    let pkg_dir = paths::directory(&abs_package).context("cannot open exchange package")?;
    paths::ensure_outside(&pkg_dir, &project.root)?;
    paths::ensure_outside(&project.root, &pkg_dir)?;

    let verified = verify_exchange_directory(&pkg_dir)?;

    let target_cp = match params_in.checkpoint {
        Some(cp) => cp,
        None if verified.manifest.roots.len() == 1 => verified.manifest.roots[0].as_str(),
        None => bail!("ambiguous_exchange: specify checkpoint when package has multiple roots"),
    };
    let target_draft = verified
        .manifest
        .drafts
        .iter()
        .find(|d| d.checkpoint == target_cp)
        .context("unknown_checkpoint in exchange package")?;

    // Quarantine / reject duplicate source identity with conflicting content.
    if project.db.table_exists(None, "recovery_exchange_import")? {
        let prev_manifest: Option<String> = project
            .db
            .query_row(
                "SELECT source_manifest FROM recovery_exchange_import
                 WHERE source_project = ? AND source_checkpoint = ?
                 LIMIT 1",
                params![verified.manifest.source_project, target_draft.checkpoint],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prev) = prev_manifest {
            ensure!(
                prev == target_draft.manifest,
                "identity_conflict: source checkpoint {} previously imported with different manifest",
                target_draft.checkpoint
            );
        }
    }

    let raw_manifest_bytes = verified
        .raw_manifests
        .get(&target_draft.manifest)
        .context("missing target manifest bytes")?;
    if let Some(existing_bytes) = project
        .db
        .query_row(
            "SELECT entries FROM manifest WHERE digest = ?",
            [&target_draft.manifest],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()?
    {
        ensure!(
            existing_bytes == *raw_manifest_bytes,
            "manifest_conflict: existing manifest bytes differ"
        );
    }

    let target_objects = verified
        .manifest_objects
        .get(&target_draft.manifest)
        .context("missing target object list")?;
    let pkg_objects_dir = pkg_dir.join(OBJECTS);
    for (sha, size) in target_objects {
        stage_object_into_store(project, &pkg_objects_dir.join(sha), sha, *size)?;
    }
    File::open(project.root.join(OBJECTS))?.sync_all()?;
    File::open(project.root.join(STAGING))?.sync_all()?;

    let local_parent = params_in.expected.or(params_in.base);
    let incomplete_ancestry = !verified.manifest.external_parents.is_empty();

    let tx = project
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(RECOVERY_SCHEMA_SQL)?;
    crate::native::ensure_unmanaged_proposal(&tx, params_in.proposal)?;
    check_head(&tx, params_in.proposal, params_in.expected)?;
    retain_manifest(&tx, &target_draft.manifest, raw_manifest_bytes)?;

    let local_checkpoint = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO draft (checkpoint, proposal, parent, manifest, request_id, request_hash)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![
            local_checkpoint,
            params_in.proposal,
            local_parent,
            target_draft.manifest,
            params_in.request_id,
            request_hash,
        ],
    )?;
    let seq: i64 = tx.query_row(
        "SELECT seq FROM draft WHERE checkpoint = ?",
        [&local_checkpoint],
        |r| r.get(0),
    )?;

    let receipt = json!({
        "op": "recovery.import",
        "seq": seq,
        "checkpoint": local_checkpoint,
        "proposal": params_in.proposal,
        "parent": local_parent,
        "manifest": target_draft.manifest,
        "request_id": params_in.request_id,
        "exchange_id": verified.manifest.exchange_id,
        "source_project": verified.manifest.source_project,
        "source_checkpoint": target_draft.checkpoint,
        "source_proposal": target_draft.proposal,
        "source_authority_id": verified.manifest.source_authority_id,
        "foreign_authority_ignored": true,
        "incomplete_ancestry": incomplete_ancestry,
        "external_parents": verified.manifest.external_parents,
    });

    tx.execute(
        "INSERT INTO recovery_exchange_import
         (local_checkpoint, exchange_id, source_project, source_authority_id, source_checkpoint,
          source_proposal, source_manifest, incomplete_ancestry, external_parents_json, receipt_json)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            local_checkpoint,
            verified.manifest.exchange_id,
            verified.manifest.source_project,
            verified.manifest.source_authority_id,
            target_draft.checkpoint,
            target_draft.proposal,
            target_draft.manifest,
            i64::from(incomplete_ancestry),
            serde_json::to_string(&verified.manifest.external_parents)?,
            serde_json::to_string(&receipt)?,
        ],
    )?;
    tx.commit()?;

    Ok(receipt)
}
