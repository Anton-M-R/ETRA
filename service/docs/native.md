# Native files and working copies

Use the owner API with one JSON object on stdin to `etrad api STORE`. Supply
the fields below at the top level. Use an absolute path for `native.check_path`.
Other paths can also be relative to the service working directory.
Use stable local directories. Keep the store,
source and each working copy separate. Choose a new destination with an
existing parent. Use one proposal and directory per writer.

| Operation | Required fields | Optional fields | Result |
| --- | --- | --- | --- |
| `native.check_path` | `path` | | Return `allowed: true` if the path is outside the store, adopted sources and managed working copies. |
| `native.inventory` | `source` | | Read the source without running it. Return `inventory` (digest), `files`, `bytes`, `repositories`, `excluded`, `unknown`, `missing`, `records` and `gaps`. |
| `native.adopt` | `source`, `include`, `proposal`, `destination`, `request_id` | `inventory` | Save selected bytes as a draft and publish a new working copy. A supplied inventory digest must still match. |
| `native.fork` | `checkpoint`, `proposal`, `destination`, `request_id` | `auto_sync` (boolean, default `true`) | Start another writer at an exact retained draft. |
| `native.status` | `proposal` | | Compare the folder to its last receipt without saving. |
| `native.rescan` | `proposal` | `interrupted` (boolean) | Read the folder again and save surviving edits. Set interrupted after an incomplete save. |
| `native.list` | | | Return the status of each managed proposal in `workspaces` without saving. This works while paused. |
| `native.sync` | | | Report all managed proposals in `workspaces`. Save edits only when `auto_sync` is true. |
| `native.detach` | `proposal`, `expected`, `request_id` | | Stop managing a clean or missing folder. Keep the files and history. Return `detached: true` and the last `checkpoint`. |
| `native.inspect` | `checkpoint` | `previous` (checkpoint) | Inspect retained inputs. Return `files`, `facts`, `dependencies`, `records`, `missing`, `gaps` and `impact`. |

Use `native.check_path` before you create a registry file or a workspace
directory. The parent must exist. The last component can be absent, a
directory or a regular file with one link. The service rejects symbolic
links and `..` components. It checks all adopted sources, even after detach.
The check does not create, change or reserve the path.

Use an array of exact relative file or directory paths for `include`. Use
`["."]` for all allowed files. Adoption and fork return `proposal`,
`destination`, `checkpoint` and `manifest`. Retry the same request to recover
its receipt. A receipt refers to that save only. Read status for later edits.

Status and rescan return `proposal`, `destination`, `published`, `auto_sync`, the last
saved `checkpoint`, `request_id` and `manifest`. They report `state` (`captured`,
`editing` or `partial`), `unsettled` (count or null), `changes` (each with
`path`, `kind` and `generated`), `saved` (boolean) and `gaps`. A partial set
can have a durable receipt.
No state proves that a tool finished a save. An inspection concerns the
named immutable checkpoint only. The reader grants no physical credit.

Set `auto_sync: false` on a fork when the writer must decide when to save.
For that writer, `native.sync` reports pending changes and `saved: false`.
Use `native.rescan` to save them. The choice applies to that working copy
only. Existing writers and new forks without the field use automatic sync.
Use an updated service for every client that calls `native.sync`. Older
versions save all managed writers.

For a fork with `auto_sync: false`, a rescan must keep at least one saved
file path if the last checkpoint contained files. A file at that path can
have different contents. A directory cannot take its place. If all saved
files disappear or move, the service keeps the last checkpoint and reports
`saved: false`, `unsettled: null` and a gap. This check cannot detect a partial
loss. An interrupted rescan marks only a new checkpoint. With no changes,
the previous checkpoint keeps its original interruption status.

Use `native.list` to check for edits without saving. When recording is active,
call `native.sync` on restart, at handoff and before choosing inputs to check.
Call `native.rescan` on a settled save hint. Only these two operations can
advance a managed proposal. Use a separate fork for regeneration. Inspect it
against the earlier receipt to compare both outputs.
The CLI has no background process between calls.

## Adopt a selection

Run these commands in a test directory with a new store named `history`
and a project copy named `source`. Use the printed inventory to select
files. Edit the inclusion list for the project. Each line sent to the API
is a separate request.

```sh
etrad create history
echo '{"op":"native.inventory","source":"source"}' | etrad api history > inventory.json
jq '{bytes, repositories, excluded, unknown, missing, gaps, collisions}' inventory.json
jq -c '{op:"native.adopt",source,inventory,include:["README.md","hardware"],
        proposal:"first",destination:"first",request_id:"first-1"}' inventory.json |
    etrad api history > receipt.json
jq -c '{op:"native.inspect",checkpoint}' receipt.json | etrad api history
```

A different inventory yields `inventory_changed`. Start another proposal to
adopt a different selection or to compare a later source revision. The source
and the stored objects stay separate from the editable files. An omitted
file has no deletion event. Removed files in a managed folder remain
recoverable from earlier checkpoints. The recorder identifies the editor
as unknown. If the folder goes missing or changes identity, retain the
last receipt and inspect the gap. A replacement folder cannot take over.

Stop writers during capture. Use the same constraints on parents, files and
names as [draft history](../README.md). After a lost reply repeat adoption
or fork with the same request ID and body. If publication stopped after the
draft commit, that retry can restore the retained draft to a new directory
at the original destination. It refuses to overwrite a different directory.
For `published: false`, use the returned `request_id` to find the original
adoption or fork request. Repeat it with all original fields.
If a rescan reply was lost, repeat the scan. Equal entries add no draft.
The reported count applies to the scan only. A capture cannot recover an
intermediate write that an editor already replaced.

## Release a working folder

Use `native.detach` with the last saved checkpoint as `expected` and a new
request ID. Repeat the same request after a lost reply. Resolve any unreadable
or excluded files and save edits first. Detach refuses a replacement folder.
It can release a missing folder so a new proposal can use that path. Detach
never deletes a file, draft or intake receipt. Choose an unused destination
for the next adoption or fork. The service refuses to overwrite a folder.

Keep restores and backups outside managed folders and adopted sources.
The intake retains hashes of the original path and directory identity to
protect the source after detach. The service checks a working directory by
its inode and birth time when available. Older bindings and filesystems
without birth time use the device number and inode. A device number change
can invalidate those bindings.

On macOS, run `cargo test --locked --test native managed_apfs -- --ignored`
from the service directory to check remounts. The test mounts two temporary
APFS images to change the device number.

## Inventory boundary

Inventory reads files without running project programs. It excludes links,
special files, other devices, unsupported names, Git control directories,
some caches and common sensitive names such as `.env`, `.ssh`, private key
files and names containing `secret`. Review the selection before adoption.
Name checks cannot find secrets in ordinary files. The service hashes the
allowed files, including untracked files. `bytes` is their total length.
Allow extra working space for temporary copies, the draft and the new folder.

A fork preserves names that the parent checkpoint explicitly retained.
Name exclusions apply to new paths. A normal new `.DS_Store` file in a
working copy is ignored. If a link or other exclusion blocks a retained
path or its parent, the scan reports a gap and saves no changes. The last
checkpoint keeps the original files.

For ordinary Git roots, including nested repositories, the service reads
HEAD and local ref data. It runs `/usr/bin/git` in a temporary directory
with a copy of the index and numbered inputs. It does not load project
configuration, attributes, hooks or filters. `changes` compares raw working
bytes and the owner execute bit with the index. It includes ignored files
in the untracked group. `staged` compares the index tree with a loose HEAD
commit. With packed commits, external Git directories, unsupported indexes
or no local Git reader, some fields stay unknown. A Git pin alone cannot
supply an absent object. A Git LFS pointer retains only the pointer.

The format 1 reader preserves selected `.engtrace` bytes. It exposes policy,
pins, historical specifications, source hashes and input references.
`collisions` reports different file bytes for the same project name and pin.
It checks registers with the same name within one inventory and compares
incoming records with prior imports. The recorded digest is a declaration.
The file SHA-256 binds the retained revision.

For a record with a `read` field, the reader merges a valid retained
snapshot into the reported `spec`. An invalid snapshot leaves the original
specification in place and adds a gap. When present, `selected_inputs`
lists the record's direct pin links without configuration context. It
does not apply variant filters or board compatibility substitutions.
Each record with a pin has the raw `state` from its file and an
`effective_state` of `draft`, `reviewed`, `retired` or null. Use
`effective_state` for display and decisions. The reader applies the review
files of the same register. A review counts only if its file name equals its
digest, it names a reviewer or a reason, and it matches the record digest. A
withdrawal overrides an approval. It cannot close a reviewed challenge, need,
function, quality or constraint. Null means that the recorded state and
reviewer do not agree, so the state is unknown. Each invalid state or review
adds an `invalid review state` gap. If the reader skipped a review file, its
effect is absent and `gaps` names the file. An effective state is a claim in
the project files. It is not an owner decision.
No legacy actor, selection or release grants local approval. Include
engineering indexes and standalone records explicitly. A partial import
can leave many unresolved links.

## Inspect a checkpoint

For a comparison, send `{"op":"native.inspect","checkpoint":"NEW","previous":"OLD"}`
with the two actual UUIDs. The result includes the original intake in
`provenance`, the file changes in `changes`, and the affected paths in
`impact`. Each dependency runs from input to consumer. The reader follows
both the old and new candidate links. `interface_changes` compares KiCad
UUIDs and declared assembly occurrence IDs. Duplicates or absent identifiers
leave identity unresolved. A named file, hash or configuration does not
prove that a tool read it.

Inventory and checkpoint inspection use the same text limits and order.
The reader checks `.engtrace` records first. It then checks project guidance
(README text files, `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md` and
`WORKFLOW.md`). Other supported text, JSON, KiCad files, firmware sources,
scripts and simulations come next. Observation files follow, then neutral
CAD files. Within each group, the reader takes smaller files first. It
breaks ties by relative path.

Text inspection has a limit of 16 MiB per file and 96 MiB in total. Each
`text reader limit` entry in `gaps` names the skipped file and the limit
that applied. The reader continues with files that fit. Inventory hashes
all allowed files. Checkpoint inspection verifies every retained file,
including skipped files and formats read as bytes only. The report always
has partial coverage and `physical_credit: false`. Use these results to
choose the next check.

* KiCad inspection reads selected modern board and schematic S-expressions.
  It records version, layer stack, occurrences, placements, pad nets, models
  and centred round non-plated holes. It associates footprint paths with
  unique symbol UUIDs. A missing model, ambiguous symbol or unknown version
  requires inspection. This reader does not run ERC, DRC or an exporter.
* For an enclosure, include the board, schematic, STEP export, case script,
  export instructions and design notes. The `board-export` fact records
  the documented origin. A source change with an unchanged export requires
  another fit check. The `hood-profile` fact compares literal Y intervals
  for supported centred cuts. Nominal contact cannot establish airflow.
* For a mounting pattern, include the board, mechanical envelope, stand
  script and exporter. The `mounting-pattern` fact checks the top-left
  origin and outline dimensions against the report. It compares all centred
  hole coordinates and diameters to the nearest nanometre in any list order.
  The supported stand rule uses board height minus Y for the stand location
  and X for height relative to the board base. It compares each nominal
  height pattern to the first shape's pattern. The source rule cannot prove
  the shape of a manufactured part.
* STEP inspection exposes schema, unit declarations, product names and up
  to 512 local axis placements. It does not solve the assembly or certify a
  solid. Native CAD binaries and meshes retain their exact bytes. They need
  a suitable reader for further interpretation.
* Firmware inspection follows local includes and collects PlatformIO settings.
  Files within a build root are possible inputs and images. SPICE inspection
  follows local includes and records selected analysis settings. Observation
  files retain their headers or raw bytes. These readers observe no build,
  deployment, solver run or instrument.

## Attach existing run or assembly records

An optional JSON file in the selection can supply `{"schema":"etra.native/1","records":[]}`.
Each array item needs a `kind`. Use project-relative or record-relative
paths. The reader checks maps named `inputs`, `outputs` and `raw` against
retained SHA-256 values. A complete map cannot establish actual read coverage.

| Kind | Reported fields |
| --- | --- |
| `assembly` | `document`, `version`, `element`, `configuration`, `units`, `frame` and `occurrences`. Each occurrence names an `id`, `path`, `sha256`, `version` and `placement`. |
| `export` | `inputs`, `outputs`, `tool`, `units`, `frame`, `settings`, `status`. |
| `build` | `inputs`, `outputs`, `target`, `toolchain`, `settings`, `dependencies`, `status`. |
| `deployment` | `image`, `image_sha256`, `unit`, `status`, `observation`. The reader compares the image digest. The executing image remains unknown. |
| `simulation` | `inputs`, `raw`, `method`, `tool`, `settings`, `environment`, `defaults`, `status`, `limits`. |
| `observation` | `inputs`, `raw`, `method`, `instrument`, `calibration`, `uncertainty`, `clock`, `controls`, `status`, `limits`. |

Keep original data in the selection. These records are unverified
declarations. Use [evidence records](evidence.md) for a separate assessment.
