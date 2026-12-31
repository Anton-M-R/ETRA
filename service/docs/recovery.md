# Backup, recovery, exchange and merge

## What the owner needs to know

A backup is a verified copy of the project history and retained files at one
point in time. Edits that ETRA has not captured are not in it. Refresh the
working copies before you make a backup. Keep it on another disk. It is not
encrypted and can contain private files.

Restore into a new folder. The backup itself stays unchanged. The restored
project keeps its drafts, decisions, observations and agent results. Some
things need your attention before you continue.

| Item | After a restore | What to do |
| --- | --- | --- |
| Original project | It still works. ETRA cannot detect or stop it. | Use only one of the two projects. |
| Working copies | They are disconnected. The folders stay on disk. | Start a new working copy with `native.fork`. |
| Agents | All delegations, open assignments and grants have ended. | Delegate again. |
| External actions without a confirmed result | Each reserved or dispatched action is `unknown`. | Check the provider records, then use `agent.settle`. Do not send it again before that. |
| Library sharing | All search and transfer grants are revoked. | Grant access again. |
| Shared stock, if this project manages it | Reservations stay, but stock changes are blocked. | Follow the [stock recovery steps](library.md#shared-stock). |

ETRA does not contact a provider, compare stock between projects or combine
later work from the original project. A digest can show changed or missing
bytes. It cannot prove who made the backup. Recovery after a power failure
has not been tested.

## Request format

Send one JSON object on stdin to `etrad api STORE`, then EOF. Each successful
reply is one JSON object with `protocol: 1` and the `project` UUID of the opened
store. Errors go to stderr with a nonzero exit.

Each request can include `protocol` (`1`), `project` (the UUID of the opened
store), `expected_authority_id` (UUID) and `expected_authority_generation`
(integer). The last two are the authority guards in the table below. The request
fails with `stale_authority` if they do not match the opened store.

Paths can be absolute or relative to the working directory of the service. The
service refuses paths with `..`, symlinks, hard links, special files and overlaps
with the store. A new backup, restore or export cannot be inside a managed
working copy or its original source. The service never changes an incoming backup
or exchange package.

## Operations

| `op` | Required fields | Optional fields | Summary |
| --- | --- | --- | --- |
| `recovery.status` | | authority guards | Return authority generation, lineage, retired authorities, detached workspaces, imports and merges. Read-only. |
| `recovery.backup` | `destination` | authority guards | Write a verified backup to a new directory. |
| `recovery.verify` | | `backup`, authority guards | Check a backup (`target: "backup"`) or the opened store (`target: "store"`) without changing it. |
| `recovery.restore` | `backup`, `destination` | authority guards | Verify a backup and restore it to a new store without active grants or working copies. |
| `recovery.export` | `destination` and one of `checkpoint`, `proposal`, `checkpoints` | `include_ancestors` (default `true`), authority guards | Write selected drafts and their files to a new `etra.exchange/1` package. |
| `recovery.import` | `package`, `proposal`, `request_id` | `expected`, `checkpoint`, `base`, authority guards | Verify a package and save one checkpoint from it as a new local draft. |
| `recovery.merge` | `ours`, `theirs` (plus `proposal`, `request_id` unless `dry_run: true`) | `base`, `expected`, `dry_run`, `resolutions`, authority guards | Combine two checkpoints and report each conflict. |

## Backup, verification and restore

- **`recovery.backup`** takes a consistent database snapshot with `VACUUM INTO`.
  It ends grants and disconnects working copies in the snapshot only. It copies
  and checks every object that a committed manifest needs, writes
  `backup-manifest.json` (`format: "etra.backup/1"`) and verifies the complete
  package before it publishes the new directory. `omitted_unreferenced_objects`
  counts stored objects that no manifest uses.
  - Result fields: `op`, `backup_id`, `destination`, `source_authority_id`,
    `source_authority_generation`, `cutoff_seq`, `draft_count`, `manifest_count`,
    `object_count`, `database_sha256`, `database_size`,
    `omitted_unreferenced_objects`, `disabled_authorizations`,
    `detached_workspaces`, `verified`, `limitations`.
- **`recovery.verify`** works from any opened store, including an empty one from
  `etrad create`. With `backup`, it checks the directory contents, the database
  and every manifest and object. It refuses a backup with a connected working
  copy, an active agent or library grant, an open assignment, a
  `reserved` or `dispatching` action or an attached stock authority. Without `backup`, it checks the opened store.
  - Result fields (`target: "backup"`): `op`, `target`, `backup`, `backup_id`,
    `backup_project`, `source_authority_id`, `source_authority_generation`,
    `cutoff_seq`, `draft_count`, `manifest_count`, `object_count`,
    `database_sha256`, `verified`, `limitations`.
  - Result fields (`target: "store"`): `op`, `target`, `authority_id`,
    `authority_generation`, `cutoff_seq`, `draft_count`, `manifest_count`,
    `object_count`, `unreferenced_objects`, `verified`, `limitations`.
- **`recovery.restore`** verifies the backup, then builds the new store in a
  private directory beside the destination. It assigns a new `authority_id`,
  increases `authority_generation` by one and records the earlier ID as retired.
  It ends grants again, checks the database and publishes the complete directory.
  A failed restore does not create the destination.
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
  `staging/` and never replace existing objects. A new local checkpoint UUID is
  committed on `proposal`. The import refuses a proposal that has a managed
  working copy. A different current head returns `head_changed`. A changed
  request body under the same ID returns `request_mismatch`. The package grants
  no authority here (`foreign_authority_ignored: true`).
  - Result fields: `op`, `seq`, `checkpoint`, `proposal`, `parent`, `manifest`,
    `request_id`, `exchange_id`, `source_project`, `source_checkpoint`,
    `source_proposal`, `source_authority_id`, `foreign_authority_ignored`,
    `incomplete_ancestry`, `external_parents`.

## Merge and conflicts

- **`recovery.merge`** composes `ours` and `theirs` against `base`. When `base`
  is omitted, it finds the nearest common ancestor in the draft and merge history.
  Without one, it fails with `no_common_base`. If several candidates give
  different results, it returns `status: "base_ambiguity"`, `committed: false`
  and `base_candidates`.
- Equal edits on both sides are taken once. An edit on only one side is taken
  without a conflict. Two different changes, add/add differences, modify/delete,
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
- A committed merge records both parents. It uses the same `proposal`, `expected`
  and `request_id` rules as an import. It returns `evaluation_required: true`,
  because two changes without a file conflict can still break a shared limit.

## Records after a restore

- **Working copies.** `detached_workspaces` in `recovery.status` lists the
  proposal names and counts, without the old paths. The intake receipts, imported
  pins and interruption records stay in the history.
- **Agents.** Earlier grants cannot match. A repeated `agent.start` request does
  not return its old grant. Submitted results and settled actions stay unchanged.
- **Library.** Revocations are new entries, so earlier grants stay visible.
  Adoptions and personal decisions stay unchanged.
- **Stock.** `library.stock.status` reports `certain: false`. Every reservation
  fails until you complete the recovery and reconciliation. ETRA relies on your
  statement that the former writer is retired and that you supplied all receipts.
