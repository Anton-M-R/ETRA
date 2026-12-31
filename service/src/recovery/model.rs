use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(crate) const BACKUP_FORMAT: &str = "etra.backup/1";
pub(crate) const EXCHANGE_FORMAT: &str = "etra.exchange/1";
pub(crate) const BACKUP_MANIFEST_FILE: &str = "backup-manifest.json";
pub(crate) const BACKUP_DB_FILE: &str = "database.sqlite";
pub(crate) const EXCHANGE_MANIFEST_FILE: &str = "exchange-manifest.json";
pub(crate) const EXCHANGE_MANIFESTS_DIR: &str = "manifests";
pub(crate) const MAX_METADATA_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct ManifestEntry {
    pub(crate) path: String,
    #[serde(flatten)]
    pub(crate) kind: ManifestKind,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ManifestKind {
    Directory,
    File {
        sha256: String,
        size: u64,
        execute: u32,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DatabaseRecord {
    pub(crate) file: String,
    pub(crate) sha256: String,
    pub(crate) size: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ManifestRecord {
    pub(crate) digest: String,
    pub(crate) size: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ObjectRecord {
    pub(crate) sha256: String,
    pub(crate) size: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DisabledAuthorization {
    pub(crate) table: String,
    pub(crate) rows_affected: u64,
    pub(crate) action: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DetachedWorkspace {
    pub(crate) table: String,
    pub(crate) detached_count: u64,
    pub(crate) proposals: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct BackupManifest {
    pub(crate) format: String,
    pub(crate) backup_id: String,
    pub(crate) project_id: String,
    pub(crate) source_authority_id: String,
    pub(crate) source_authority_generation: i64,
    pub(crate) schema_version: i32,
    pub(crate) cutoff_seq: i64,
    pub(crate) draft_count: u64,
    pub(crate) manifest_count: u64,
    pub(crate) object_count: u64,
    pub(crate) database: DatabaseRecord,
    pub(crate) tables: Vec<String>,
    pub(crate) manifests: Vec<ManifestRecord>,
    pub(crate) objects: Vec<ObjectRecord>,
    pub(crate) disabled_authorizations: Vec<DisabledAuthorization>,
    pub(crate) detached_workspaces: Vec<DetachedWorkspace>,
    pub(crate) omitted_unreferenced_objects: u64,
    pub(crate) excluded_transient: Vec<String>,
    pub(crate) limitations: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExchangeDraft {
    pub(crate) source_seq: i64,
    pub(crate) checkpoint: String,
    pub(crate) proposal: String,
    pub(crate) parent: Option<String>,
    pub(crate) manifest: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExchangeManifest {
    pub(crate) format: String,
    pub(crate) exchange_id: String,
    pub(crate) source_project: String,
    pub(crate) source_authority_id: Option<String>,
    pub(crate) source_authority_generation: i64,
    pub(crate) roots: Vec<String>,
    pub(crate) include_ancestors: bool,
    pub(crate) drafts: Vec<ExchangeDraft>,
    pub(crate) external_parents: Vec<String>,
    pub(crate) manifests: Vec<ManifestRecord>,
    pub(crate) objects: Vec<ObjectRecord>,
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn is_valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn is_valid_uuid(s: &str) -> bool {
    Uuid::parse_str(s).is_ok()
}

pub(crate) fn valid_manifest_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', '\0'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

pub(crate) fn validate_manifest_entries(
    entries: &[ManifestEntry],
) -> Result<BTreeMap<String, u64>> {
    let mut prev_path: Option<&str> = None;
    let mut directories = BTreeSet::new();
    let mut objects: BTreeMap<String, u64> = BTreeMap::new();

    for entry in entries {
        ensure!(
            valid_manifest_path(&entry.path),
            "unsafe manifest path: {}",
            entry.path
        );
        if let Some(prev) = prev_path {
            ensure!(
                prev < entry.path.as_str(),
                "manifest entries unsorted or duplicate: {}",
                entry.path
            );
        }
        prev_path = Some(&entry.path);

        if let Some((parent, _)) = entry.path.rsplit_once('/') {
            ensure!(
                directories.contains(parent),
                "manifest entry missing parent directory: {}",
                entry.path
            );
        }

        match &entry.kind {
            ManifestKind::Directory => {
                directories.insert(entry.path.as_str());
            }
            ManifestKind::File {
                sha256,
                size,
                execute,
            } => {
                ensure!(is_valid_sha256(sha256), "invalid object address: {sha256}");
                ensure!(execute & !0o111 == 0, "unsafe execute bits");
                if let Some(existing) = objects.insert(sha256.clone(), *size) {
                    ensure!(
                        existing == *size,
                        "manifest integrity failure: conflicting size for {sha256}"
                    );
                }
            }
        }
    }

    Ok(objects)
}

pub(crate) fn parse_and_verify_manifest(
    expected_digest: &str,
    bytes: &[u8],
) -> Result<(Vec<ManifestEntry>, BTreeMap<String, u64>)> {
    ensure!(
        is_valid_sha256(expected_digest),
        "invalid manifest digest: {expected_digest}"
    );
    ensure!(
        sha256_hex(bytes) == expected_digest,
        "manifest integrity failure"
    );
    let entries: Vec<ManifestEntry> =
        serde_json::from_slice(bytes).context("invalid manifest JSON")?;
    let objects = validate_manifest_entries(&entries)?;
    Ok((entries, objects))
}

pub(crate) fn default_limitations() -> Vec<String> {
    vec![
        "SHA-256 digests detect byte corruption or missing objects but do not provide cryptographic signatures.".to_owned(),
        "Recovered stores rotate to a new authority generation with live authorizations disabled and original managed working directories detached.".to_owned(),
        "External providers, shared inventory and host power-loss qualification are outside local store recovery.".to_owned(),
    ]
}
