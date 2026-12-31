# Backup, recovery, exchange and three-way merge

Use the owner API with one JSON object on stdin to `etrad api STORE`. Send EOF
after the object. The Rust entry point is `Project::api(&mut self, request)`
dispatching `"recovery.*"` operations to
`Project::recovery_api(&mut self, request)`. Every successful response is a flat
JSON object with `protocol: 1` and the opened store's `project` UUID. Errors go
to stderr with a nonzero exit.

Every request may optionally include `protocol` (`1`), `project` (matching store
UUID), `expected_authority_id` (UUID) and `expected_authority_generation`
(integer). If an authority check fails or names an authority retired by
recovery, the operation fails with `stale_authority`.

All paths may be absolute or relative to the service working directory. Paths
with `..`, symlinks in any prefix or entry, hard links (`nlink != 1`), special
files, alias/mount overlaps with the store (including macOS
`/System/Volumes/Data`) and output destinations (`recovery.backup`,
`recovery.restore`, `recovery.export`) inside any managed `native_workspace`
directory or its original `source` (enforced via
`Project::ensure_independent_destination`) are refused. Incoming backups and
exchange packages are read strictly read-only and never mutated.

## Operations

| `op` | Required fields | Optional fields | Summary |
| --- | --- | --- | --- |
| `recovery.status` | | authority guards | Return authority generation, lineage, retired authorities, detached workspaces, imports and merges. Read-only. |
| `recovery.backup` | `destination` | authority guards | Export a verified backup package to a new exclusive directory using SQLite `VACUUM INTO` and double-verified referenced objects. |
| `recovery.verify` | | `backup`, authority guards | Strictly read-only verification of a backup package (`target: "backup"`) or the opened store (`target: "store"`). |
| `recovery.restore` | `backup`, `destination` | authority guards | Verify `backup` read-only and recover into a new exclusive store with a rotated authority generation and disabled live authorizations/workspaces. |
| `recovery.export` | `destination` and one of `checkpoint`, `proposal`, `checkpoints` | `include_ancestors` (default `true`), authority guards | Export immutable committed drafts, exact manifests and verified objects to a new exclusive `etra.exchange/1` package. |
| `recovery.import` | `package`, `proposal`, `request_id` | `expected`, `checkpoint`, `base`, authority guards | Verify an exchange package read-only and import a selected checkpoint into `proposal` as a new local draft. |
| `recovery.merge` | `ours`, `theirs` (plus `proposal`, `request_id` unless `dry_run: true`) | `base`, `expected`, `dry_run`, `resolutions`, authority guards | Three-way composition of retained checkpoints with explicit conflicts and intentional alternative selection. |

## Backup, verification and restoration

- **`recovery.backup`** holds the exclusive `Project` lock, takes a consistent
  SQLite snapshot with `VACUUM INTO` (no `-wal`, `-shm`, `-journal`, `staging/`
  or `cache/`), sanitizes live grants/credentials and managed workspace bindings
  on the snapshot copy only, streams and re-verifies every object referenced by
  committed manifests, writes `backup-manifest.json` (`format: "etra.backup/1"`),
  verifies the staged package and publishes atomically (`NOREPLACE`). Unreferenced
  orphan objects in the source store are not copied and are counted in
  `omitted_unreferenced_objects`.
  - Result fields: `op`, `backup_id`, `destination`, `source_authority_id`,
    `source_authority_generation`, `cutoff_seq`, `draft_count`, `manifest_count`,
    `object_count`, `database_sha256`, `database_size`,
    `omitted_unreferenced_objects`, `disabled_authorizations`,
    `detached_workspaces`, `verified`, `limitations`.
- **`recovery.verify`** can be invoked on any opened store, including the
  original backed-up store or a fresh `etrad create` host store. When `backup`
  is set, it checks exact directory contents, parses `backup-manifest.json`
  (`deny_unknown_fields`), verifies the SQLite header/size/SHA-256 before
  opening with `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_URI` and `immutable=1`,
  checks `integrity_check` and `foreign_key_check`, validates every manifest
  digest/schema/path/execute mask and every referenced object file, and rejects
  backups containing active grants or attached managed workspace directories.
  - Result fields (`target: "backup"`): `op`, `target`, `backup`, `backup_id`,
    `backup_project`, `source_authority_id`, `source_authority_generation`,
    `cutoff_seq`, `draft_count`, `manifest_count`, `object_count`,
    `database_sha256`, `verified`, `limitations`.
  - Result fields (`target: "store"`): `op`, `target`, `authority_id`,
    `authority_generation`, `cutoff_seq`, `draft_count`, `manifest_count`,
    `object_count`, `unreferenced_objects`, `verified`, `limitations`.
- **`recovery.restore`** verifies `backup` first, builds the recovered store in
  a private sibling directory, copies the verified database and objects, opens
  `project.sqlite` with full ETRA WAL/FULL/`fullfsync` settings, issues a new
  `authority_id` (UUID v4) and increments `authority_generation`, records the
  prior `authority_id` in `recovery_retired_authority`, disables any live
  grants/tokens and detaches managed workspace bindings, runs `REINDEX`,
  `integrity_check` and `foreign_key_check`, checkpoints WAL cleanly and
  publishes atomically to `destination`.
  - Result fields: `op`, `backup_id`, `backup`, `destination`,
    `restored_project`, `previous_authority_id`, `previous_authority_generation`,
    `authority_id`, `authority_generation`, `cutoff_seq`, `draft_count`,
    `manifest_count`, `object_count`, `disabled_authorizations`,
    `detached_workspaces`, `verified`, `limitations`.

## Offline exchange between copies

- **`recovery.export`** publishes an `etra.exchange/1` directory containing
  `exchange-manifest.json`, exact raw manifest files under `manifests/<digest>.json`
  and verified content under `objects/sha256/<digest>`. No `request_id`,
  `request_hash`, grants, credentials, decisions or managed directory bindings
  are exported. When `include_ancestors` is `false`, omitted parent IDs are
  listed explicitly in `external_parents`.
  - Result fields: `op`, `exchange_id`, `destination`, `roots`,
    `include_ancestors`, `draft_count`, `manifest_count`, `object_count`,
    `external_parents`, `verified`.
- **`recovery.import`** verifies the incoming exchange package strictly
  read-only (format, exact directory layout, DAG closure, `external_parents`,
  manifest byte digests and schemas, object byte digests and sizes, and
  duplicate-identity content conflict checks). Objects are staged through
  `staging/` and installed with `NOREPLACE`. A new local checkpoint UUID is
  committed on `proposal` with `crate::native::ensure_unmanaged_proposal`
  protection (refusing to advance a proposal attached to a live
  `native_workspace`), `expected` head guarding (`head_changed` on mismatch) and
  `request_id` idempotency (`request_mismatch` on changed body). Foreign
  authority is never trusted (`foreign_authority_ignored: true`).
  - Result fields: `op`, `seq`, `checkpoint`, `proposal`, `parent`, `manifest`,
    `request_id`, `exchange_id`, `source_project`, `source_checkpoint`,
    `source_proposal`, `source_authority_id`, `foreign_authority_ignored`,
    `incomplete_ancestry`, `external_parents`.

## Three-way merge and explicit conflicts

- **`recovery.merge`** composes `ours` and `theirs` against `base`. When `base`
  is omitted, it computes Lowest Common Ancestor(s) across `draft` and
  `recovery_merge` ancestry: zero common ancestors fail with `no_common_base`,
  and multiple LCAs yielding different results return `status: "base_ambiguity"`,
  `committed: false` and `base_candidates` without guessing.
- Equal edits on both sides are taken once; single-sided edits from `base` are
  taken cleanly. Two different changes, add/add differences, modify/delete,
  delete/modify, `directory_delete_vs_descendant` and `file_vs_descendant`
  produce explicit conflict entries with `path`, `kind`, `base`, `ours`,
  `theirs` and `alternatives` (`["base", "ours", "theirs"]`).
- Unresolved conflicts never commit, never consume `request_id` and never
  overwrite or delete any proposal. The response returns `status: "conflict"`,
  `committed: false`, `checkpoint: null`, `conflicts` and `applied`.
- To commit an intentional alternative per conflicting path, pass
  `resolutions: {"<path>": "ours" | "theirs" | "base"}`. Resolutions targeting
  non-conflicting paths, unknown choices or structurally contradictory choices
  are rejected. Original bytes and source checkpoints always remain intact.
- Committed merges record multi-parent provenance in `recovery_merge`, guard
  `proposal` with `crate::native::ensure_unmanaged_proposal` and `expected`
  (`head_changed`), support `request_id` idempotency and set
  `evaluation_required: true` because a slot-clean combination still requires
  fresh engineering evaluation.

## Integration hooks and non-resurrection guarantees

1. **Module & API dispatch**: Add `mod recovery;` to `service/src/lib.rs` and
   route `op if op.starts_with("recovery.") => self.recovery_api(request)?` in
   `Project::api` (`service/src/api.rs`).
2. **Schema compatibility**: Recovery metadata tables (`recovery_authority`,
   `recovery_retired_authority`, `recovery_detached_workspace`,
   `recovery_exchange_import`, `recovery_merge`) are created lazily with
   `CREATE TABLE IF NOT EXISTS` while keeping `PRAGMA user_version = 1`
   unchanged.
3. **Preventing resurrection of grants and managed working copies**:
   - Recovery copies **never** automatically read or reattach managed working
     directories from the original project (such as `native.*` workspaces in
     [native.md](native.md)). During both `recovery.backup` (on the snapshot
     only) and `recovery.restore` (on the new store before publish), recovery
     applies concrete, schema-exact sanitization with no blanket table-name
     heuristics:
     - **Native (`native_workspace`)**: detaches `native_workspace` only
       (recording proposal names and counts in `recovery_detached_workspace`
       with no reattachable host paths), while retaining `intake_receipt`,
       `native_pin` and `native_interruption` as immutable history.
     - **Agents (`agent_*`)**: revokes active `agent_delegation` (`expires = 0`,
       preserving historical `body.read_paths` for scoping previous results)
       and live `agent_attempt` (`lease_expires = 0`), scrubs all
       `agent_attempt.grant_hash` values so pre-recovery bearer grants cannot
       match, closes open `agent_assignment` rows (`proposed`/`ready`/`claimed`/
       `parked`), marks unsettled `agent_effect` rows (both `reserved` and
       `dispatching`) as `unknown` pending explicit settlement (never
       `not_sent`, since the original writer may have spent a reservation after
       backup), and strips cached `$.grant` tokens from `agent_request.response`
       (setting `grant_revoked_by_recovery: true` while keeping `(id, hash)` so
       replaying `agent.start` cannot re-issue a grant), while preserving
       `agent_result` and settled records.
     - **Library (`library_grant`, `library_stock`)**: explicitly revokes every
       active `library_grant` (both `search` and `transfer`, including wildcard
       `*` and entry-specific overrides) by appending `allow = 0, onward = 0`
       rows while preserving destination UUIDs and historic rows; forces
       `library_stock.location` detached (`recovered:<generation>`) so
       `library/stock.rs` unconditionally detects recovery (`certain: false`)
       and blocks stock mutations until explicit `library.stock.recover`, while
       retaining all `library_action` (`held`/`uncertain`) and `library_hold`
       reservations, personal decisions (`decision`, `library_adoption`,
       `library_binding`, `library_disposition`), and history verbatim.
   - **Verification**: `recovery.verify` and `recovery.restore` verify all of
     these invariants on incoming backups and reject any backup containing
     attached `native_workspace` rows, active agent delegations/assignments/
     attempts/effects/cached grants, active `library_grant` rows (`allow != 0`
     or `onward != 0`), or an attached `library_stock` location.
   - **Integrator hook**: Future modules introducing live credentials or
     attached host paths should add a concrete rule in
     `recovery::authority::sanitize_snapshot_db` and `verify_sanitized_db` (or
     bind issued grants to `Project::recovery_authority_info` so pre-recovery
     `(authority_id, authority_generation)` grants are rejected after restore).
4. **Limits**: Digest verification detects modified or missing bytes but does
   not provide cryptographic signatures or host power-loss qualification.
   Recovered stores do not automatically reconcile external systems, shared
   inventory or remote providers; owners must explicitly `restore` or
   `native.fork` into new working directories after recovery.
