use crate::recovery::authority::RECOVERY_SCHEMA_SQL;
use crate::recovery::fs_io::verify_regular_file;
use crate::recovery::model::{
    ManifestEntry, ManifestKind, parse_and_verify_manifest, sha256_hex, validate_manifest_entries,
};
use crate::{OBJECTS, Project, check_head, retain_manifest};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ResolutionChoice {
    Base,
    Ours,
    Theirs,
}

impl ResolutionChoice {
    pub(crate) fn parse(raw: &str) -> Result<Self> {
        match raw {
            "base" => Ok(Self::Base),
            "ours" => Ok(Self::Ours),
            "theirs" => Ok(Self::Theirs),
            _ => bail!("invalid resolution choice '{raw}': expected 'base', 'ours' or 'theirs'"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ConflictRecord {
    path: String,
    kind: String,
    base: Option<ManifestEntry>,
    ours: Option<ManifestEntry>,
    theirs: Option<ManifestEntry>,
    alternatives: [&'static str; 3],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ResolvedConflictRecord {
    path: String,
    kind: String,
    chosen: ResolutionChoice,
    result: Option<ManifestEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct AppliedChange {
    path: String,
    source: &'static str,
    action: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MergeOutcome {
    merged_entries: Vec<ManifestEntry>,
    unresolved_conflicts: Vec<ConflictRecord>,
    resolved_conflicts: Vec<ResolvedConflictRecord>,
    applied: Vec<AppliedChange>,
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

fn load_manifest_entries(db: &Connection, checkpoint: &str) -> Result<Vec<ManifestEntry>> {
    let row: Option<(String, Vec<u8>)> = db
        .query_row(
            "SELECT manifest.digest, manifest.entries
             FROM draft JOIN manifest ON manifest.digest = draft.manifest
             WHERE draft.checkpoint = ?",
            [checkpoint],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (digest, bytes) = row.context("unknown_checkpoint")?;
    let (entries, _) = parse_and_verify_manifest(&digest, &bytes)?;
    Ok(entries)
}

type ParentGraph = (BTreeMap<String, Vec<String>>, BTreeMap<String, i64>);

fn build_parent_graph(db: &Connection) -> Result<ParentGraph> {
    let mut parents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut seqs: BTreeMap<String, i64> = BTreeMap::new();
    let mut stmt = db.prepare("SELECT seq, checkpoint, parent FROM draft")?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (seq, cp, parent) = row?;
        seqs.insert(cp.clone(), seq);
        let entry = parents.entry(cp).or_default();
        if let Some(p) = parent {
            entry.push(p);
        }
    }
    if db.table_exists(None, "recovery_merge")? {
        let mut mstmt = db
            .prepare("SELECT checkpoint, ours_checkpoint, theirs_checkpoint FROM recovery_merge")?;
        for row in mstmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (cp, ours, theirs) = row?;
            let entry = parents.entry(cp).or_default();
            if !entry.contains(&ours) {
                entry.push(ours);
            }
            if !entry.contains(&theirs) {
                entry.push(theirs);
            }
        }
    }
    Ok((parents, seqs))
}

fn ancestors_of(start: &str, parents: &BTreeMap<String, Vec<String>>) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    queue.push_back(start.to_owned());
    while let Some(node) = queue.pop_front() {
        if !visited.insert(node.clone()) {
            continue;
        }
        if let Some(ps) = parents.get(&node) {
            for p in ps {
                if !visited.contains(p) {
                    queue.push_back(p.clone());
                }
            }
        }
    }
    visited
}

fn lowest_common_ancestors(db: &Connection, ours: &str, theirs: &str) -> Result<Vec<String>> {
    let (parents, seqs) = build_parent_graph(db)?;
    let anc_ours = ancestors_of(ours, &parents);
    let anc_theirs = ancestors_of(theirs, &parents);
    let common: BTreeSet<String> = anc_ours.intersection(&anc_theirs).cloned().collect();
    if common.is_empty() {
        return Ok(Vec::new());
    }

    let mut lcas = Vec::new();
    for candidate in &common {
        let dominated = common
            .iter()
            .any(|other| other != candidate && ancestors_of(other, &parents).contains(candidate));
        if !dominated {
            lcas.push(candidate.clone());
        }
    }
    lcas.sort_by_key(|cp| std::cmp::Reverse(seqs.get(cp).copied().unwrap_or(0)));
    Ok(lcas)
}

fn ancestor_prefixes(path: &str) -> Vec<&str> {
    let mut prefixes = Vec::new();
    for (idx, ch) in path.char_indices() {
        if ch == '/' {
            prefixes.push(&path[..idx]);
        }
    }
    prefixes
}

fn three_way_merge(
    base_entries: &[ManifestEntry],
    ours_entries: &[ManifestEntry],
    theirs_entries: &[ManifestEntry],
    resolutions: &BTreeMap<String, ResolutionChoice>,
) -> Result<MergeOutcome> {
    let base_map: BTreeMap<&str, &ManifestEntry> =
        base_entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let ours_map: BTreeMap<&str, &ManifestEntry> =
        ours_entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let theirs_map: BTreeMap<&str, &ManifestEntry> = theirs_entries
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();

    let all_paths: BTreeSet<&str> = base_map
        .keys()
        .chain(ours_map.keys())
        .chain(theirs_map.keys())
        .copied()
        .collect();

    let mut candidate: BTreeMap<&str, Option<ManifestEntry>> = BTreeMap::new();
    let mut conflicts: BTreeMap<&str, String> = BTreeMap::new();
    let mut applied_map: BTreeMap<&str, AppliedChange> = BTreeMap::new();

    // Pass 1: per-slot three-way comparison.
    for &path in &all_paths {
        let b = base_map.get(path).copied();
        let o = ours_map.get(path).copied();
        let t = theirs_map.get(path).copied();

        if o == t {
            candidate.insert(path, o.cloned());
            if o != b {
                let action = match (b, o) {
                    (None, Some(_)) => "added",
                    (Some(_), None) => "removed",
                    _ => "modified",
                };
                applied_map.insert(
                    path,
                    AppliedChange {
                        path: path.to_owned(),
                        source: "both_equal",
                        action,
                    },
                );
            }
        } else if o == b {
            candidate.insert(path, t.cloned());
            let action = match (b, t) {
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                _ => "modified",
            };
            applied_map.insert(
                path,
                AppliedChange {
                    path: path.to_owned(),
                    source: "theirs",
                    action,
                },
            );
        } else if t == b {
            candidate.insert(path, o.cloned());
            let action = match (b, o) {
                (None, Some(_)) => "added",
                (Some(_), None) => "removed",
                _ => "modified",
            };
            applied_map.insert(
                path,
                AppliedChange {
                    path: path.to_owned(),
                    source: "ours",
                    action,
                },
            );
        } else {
            let kind = match (b, o, t) {
                (None, Some(_), Some(_)) => "both_added_differently",
                (Some(_), None, Some(_)) => "delete_modify",
                (Some(_), Some(_), None) => "modify_delete",
                (Some(_), Some(_), Some(_)) => "modify_modify",
                _ => "conflict",
            };
            conflicts.insert(path, kind.to_owned());
        }
    }

    // Pass 2: structural parent/descendant invariants (directory delete vs descendant,
    // or file vs descendant). Flag both ancestor and affected descendant explicitly so
    // neither is silently overwritten or orphaned.
    let mut structural: Vec<(&str, &'static str)> = Vec::new();
    for &path in &all_paths {
        let descendant_in_candidate = candidate.get(path).and_then(|v| v.as_ref()).is_some();
        let descendant_in_conflict = conflicts.contains_key(path)
            && (ours_map.contains_key(path) || theirs_map.contains_key(path));
        if !descendant_in_candidate && !descendant_in_conflict {
            continue;
        }
        for prefix in ancestor_prefixes(path) {
            if conflicts.contains_key(prefix) {
                let prefix_non_dir_possible = !matches!(
                    ours_map.get(prefix).map(|e| &e.kind),
                    Some(ManifestKind::Directory)
                ) || !matches!(
                    theirs_map.get(prefix).map(|e| &e.kind),
                    Some(ManifestKind::Directory)
                );
                if prefix_non_dir_possible {
                    let kind = if matches!(
                        ours_map.get(prefix).map(|e| &e.kind),
                        Some(ManifestKind::File { .. })
                    ) || matches!(
                        theirs_map.get(prefix).map(|e| &e.kind),
                        Some(ManifestKind::File { .. })
                    ) {
                        "file_vs_descendant"
                    } else {
                        "directory_delete_vs_descendant"
                    };
                    structural.push((path, kind));
                }
            } else {
                match candidate.get(prefix).and_then(|v| v.as_ref()) {
                    None => {
                        structural.push((prefix, "directory_delete_vs_descendant"));
                        structural.push((path, "directory_delete_vs_descendant"));
                    }
                    Some(entry) if !matches!(entry.kind, ManifestKind::Directory) => {
                        structural.push((prefix, "file_vs_descendant"));
                        structural.push((path, "file_vs_descendant"));
                    }
                    _ => {}
                }
            }
        }
    }
    for (path, kind) in structural {
        conflicts.entry(path).or_insert_with(|| kind.to_owned());
        candidate.remove(path);
        applied_map.remove(path);
    }

    // Pass 3: validate explicit intentional resolutions.
    for path in resolutions.keys() {
        ensure!(
            conflicts.contains_key(path.as_str()),
            "resolution targets non-conflicting path: {path}"
        );
    }

    let mut unresolved_conflicts = Vec::new();
    let mut resolved_conflicts = Vec::new();
    for (&path, kind) in &conflicts {
        let base_entry = base_map.get(path).copied().cloned();
        let ours_entry = ours_map.get(path).copied().cloned();
        let theirs_entry = theirs_map.get(path).copied().cloned();
        if let Some(&choice) = resolutions.get(path) {
            let chosen_entry = match choice {
                ResolutionChoice::Base => base_entry.clone(),
                ResolutionChoice::Ours => ours_entry.clone(),
                ResolutionChoice::Theirs => theirs_entry.clone(),
            };
            candidate.insert(path, chosen_entry.clone());
            resolved_conflicts.push(ResolvedConflictRecord {
                path: path.to_owned(),
                kind: kind.clone(),
                chosen: choice,
                result: chosen_entry,
            });
        } else {
            unresolved_conflicts.push(ConflictRecord {
                path: path.to_owned(),
                kind: kind.clone(),
                base: base_entry,
                ours: ours_entry,
                theirs: theirs_entry,
                alternatives: ["base", "ours", "theirs"],
            });
        }
    }

    let mut merged_entries: Vec<ManifestEntry> = candidate.into_values().flatten().collect();
    merged_entries.sort_by(|a, b| a.path.cmp(&b.path));
    if unresolved_conflicts.is_empty() {
        validate_manifest_entries(&merged_entries)
            .context("structural_conflict: resolved selection does not form a valid tree")?;
    }

    let applied: Vec<AppliedChange> = applied_map.into_values().collect();
    Ok(MergeOutcome {
        merged_entries,
        unresolved_conflicts,
        resolved_conflicts,
        applied,
    })
}

pub(crate) struct MergeParams<'a> {
    pub(crate) base: Option<&'a str>,
    pub(crate) ours: &'a str,
    pub(crate) theirs: &'a str,
    pub(crate) proposal: Option<&'a str>,
    pub(crate) request_id: Option<&'a str>,
    pub(crate) expected: Option<&'a str>,
    pub(crate) dry_run: bool,
    pub(crate) resolutions: BTreeMap<String, ResolutionChoice>,
}

pub(crate) fn run_merge(project: &mut Project, params_in: MergeParams<'_>) -> Result<Value> {
    let request_hash = if !params_in.dry_run {
        let proposal = params_in
            .proposal
            .filter(|s| !s.trim().is_empty())
            .context("missing or empty proposal")?;
        let request_id = params_in
            .request_id
            .filter(|s| !s.trim().is_empty())
            .context("missing or empty request_id")?;
        let hash = sha256_hex(&serde_json::to_vec(&(
            "recovery.merge",
            proposal,
            params_in.expected,
            params_in.base,
            params_in.ours,
            params_in.theirs,
            &params_in.resolutions,
        ))?);

        let prior: Option<(String, String)> = project
            .db
            .query_row(
                "SELECT request_hash, checkpoint FROM draft WHERE request_id = ?",
                [request_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((stored_hash, checkpoint)) = prior {
            ensure!(stored_hash == hash, "request_mismatch");
            if project.db.table_exists(None, "recovery_merge")? {
                let saved: Option<String> = project
                    .db
                    .query_row(
                        "SELECT receipt_json FROM recovery_merge WHERE checkpoint = ?",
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
            !decision_has_request_id(&project.db, request_id)?,
            "request_mismatch"
        );
        crate::native::ensure_unmanaged_proposal(&project.db, proposal)?;
        check_head(&project.db, proposal, params_in.expected)?;
        Some(hash)
    } else {
        None
    };

    let ours_entries = load_manifest_entries(&project.db, params_in.ours)?;
    let theirs_entries = load_manifest_entries(&project.db, params_in.theirs)?;

    let (base_id, outcome) = if let Some(explicit_base) = params_in.base {
        let base_entries = load_manifest_entries(&project.db, explicit_base)?;
        let out = three_way_merge(
            &base_entries,
            &ours_entries,
            &theirs_entries,
            &params_in.resolutions,
        )?;
        (explicit_base.to_owned(), out)
    } else {
        let lcas = lowest_common_ancestors(&project.db, params_in.ours, params_in.theirs)?;
        ensure!(
            !lcas.is_empty(),
            "no_common_base: specify an explicit base checkpoint"
        );
        if lcas.len() == 1 {
            let base_entries = load_manifest_entries(&project.db, &lcas[0])?;
            let out = three_way_merge(
                &base_entries,
                &ours_entries,
                &theirs_entries,
                &params_in.resolutions,
            )?;
            (lcas[0].clone(), out)
        } else {
            let first_entries = load_manifest_entries(&project.db, &lcas[0])?;
            let first_outcome = three_way_merge(
                &first_entries,
                &ours_entries,
                &theirs_entries,
                &params_in.resolutions,
            );
            let mut ambiguous = false;
            for other_base in &lcas[1..] {
                let other_entries = load_manifest_entries(&project.db, other_base)?;
                let other_outcome = three_way_merge(
                    &other_entries,
                    &ours_entries,
                    &theirs_entries,
                    &params_in.resolutions,
                );
                match (&first_outcome, &other_outcome) {
                    (Ok(a), Ok(b))
                        if a.merged_entries == b.merged_entries
                            && a.unresolved_conflicts == b.unresolved_conflicts => {}
                    _ => {
                        ambiguous = true;
                        break;
                    }
                }
            }
            if ambiguous {
                return Ok(json!({
                    "op": "recovery.merge",
                    "status": "base_ambiguity",
                    "committed": false,
                    "checkpoint": null,
                    "ours": params_in.ours,
                    "theirs": params_in.theirs,
                    "base_candidates": lcas,
                    "conflicts": [],
                    "note": "Multiple lowest common ancestors yield different merge results; specify an explicit base checkpoint.",
                }));
            }
            (lcas[0].clone(), first_outcome?)
        }
    };

    if !outcome.unresolved_conflicts.is_empty() {
        return Ok(json!({
            "op": "recovery.merge",
            "status": "conflict",
            "committed": false,
            "checkpoint": null,
            "base": base_id,
            "ours": params_in.ours,
            "theirs": params_in.theirs,
            "conflicts": outcome.unresolved_conflicts,
            "resolved_conflicts": outcome.resolved_conflicts,
            "applied": outcome.applied,
            "evaluation_required": true,
            "note": "Unresolved conflicts block commit. Inspect alternatives, keep source proposals intact, or supply explicit resolutions per conflicting path.",
        }));
    }

    let objects = validate_manifest_entries(&outcome.merged_entries)?;
    let obj_dir = project.root.join(OBJECTS);
    for (sha, size) in &objects {
        verify_regular_file(&obj_dir.join(sha), sha, *size)
            .with_context(|| format!("object integrity failure during merge: {sha}"))?;
    }

    let manifest_bytes = serde_json::to_vec(&outcome.merged_entries)?;
    let manifest_digest = sha256_hex(&manifest_bytes);

    if params_in.dry_run {
        return Ok(json!({
            "op": "recovery.merge",
            "status": "clean",
            "committed": false,
            "checkpoint": null,
            "base": base_id,
            "ours": params_in.ours,
            "theirs": params_in.theirs,
            "manifest": manifest_digest,
            "entries": outcome.merged_entries,
            "conflicts": [],
            "resolved_conflicts": outcome.resolved_conflicts,
            "applied": outcome.applied,
            "evaluation_required": true,
        }));
    }

    let proposal = params_in.proposal.expect("validated proposal");
    let request_id = params_in.request_id.expect("validated request_id");
    let request_hash = request_hash.expect("validated hash");
    let parent = params_in.expected.unwrap_or(params_in.ours);

    let tx = project
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(RECOVERY_SCHEMA_SQL)?;
    crate::native::ensure_unmanaged_proposal(&tx, proposal)?;
    check_head(&tx, proposal, params_in.expected)?;
    retain_manifest(&tx, &manifest_digest, &manifest_bytes)?;

    let checkpoint = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO draft (checkpoint, proposal, parent, manifest, request_id, request_hash)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![
            checkpoint,
            proposal,
            parent,
            manifest_digest,
            request_id,
            request_hash,
        ],
    )?;
    let seq: i64 = tx.query_row(
        "SELECT seq FROM draft WHERE checkpoint = ?",
        [&checkpoint],
        |r| r.get(0),
    )?;

    let receipt = json!({
        "op": "recovery.merge",
        "status": "merged",
        "committed": true,
        "seq": seq,
        "checkpoint": checkpoint,
        "proposal": proposal,
        "parent": parent,
        "base": base_id,
        "ours": params_in.ours,
        "theirs": params_in.theirs,
        "manifest": manifest_digest,
        "request_id": request_id,
        "conflicts": [],
        "resolved_conflicts": outcome.resolved_conflicts,
        "applied": outcome.applied,
        "evaluation_required": true,
    });

    tx.execute(
        "INSERT INTO recovery_merge
         (checkpoint, base_checkpoint, ours_checkpoint, theirs_checkpoint, resolutions_json, receipt_json)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![
            checkpoint,
            base_id,
            params_in.ours,
            params_in.theirs,
            serde_json::to_string(&params_in.resolutions)?,
            serde_json::to_string(&receipt)?,
        ],
    )?;
    tx.commit()?;

    Ok(receipt)
}
