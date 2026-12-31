# etrad

`etrad` keeps the design history of one owner on one computer. It saves complete drafts, records owner decisions and checks retained files. [ETRA for Mac](../README.md#start-on-a-mac) uses it for every operation. You can also run it from a shell on macOS or Linux. Each command opens the project, runs one operation and exits.

`etrad` does not change the `.engtrace/` records of the separate `etra` CLI. It can [copy and inspect them](docs/native.md#inventory-boundary), but it grants no approval from them. [Compare the two tools](../README.md#compatibility-and-upgrades).

Keep the project store, each source and each working copy in separate directories on a local disk. Stop all writers before a capture. The `capture` command reads **every file** in the tree, including hidden files. It has no ignore list or secret filter. For an existing project, use the [selective copy](docs/native.md) instead. It lets you name the files to retain.

## Operations

| Task | Entry point |
| --- | --- |
| Save, branch, inspect and restore drafts | `create` and `open`, described below |
| Goals, choices, observations, checks and local releases | [Owner decisions](docs/decisions.md) |
| Working copies of existing files | [Native files](docs/native.md) |
| Limits and quantities declared in `etra.json` | [Engineering checks](docs/engineering.md) |
| Comparison of a claim with raw observations | [Controlled evidence](docs/evidence.md) |
| Reusable project knowledge and stock | [Libraries](docs/library.md) |
| Backup, restore, exchange and merge | [Recovery](docs/recovery.md) |
| Delegation to agents | [Agent coordination](../agents/README.md) |

All rows except the first use `etrad api STORE`. It takes one JSON object on stdin and prints one JSON object. This command requires owner access.

## Unreleased local trial

Use the service built from this checkout for the following tasks. The published 0.2.0 binaries lack these operations.

- Use the owner API to [record a build by serial number](docs/manufacturing.md) or [enter orders and receipts](docs/library.md#orders-and-receipts). A worker grant does not permit either write.
- Run `etrad open PROJECT bill CHECKPOINT --stock STOCK_STORE` as the owner to see the [current bill](docs/library.md#current-bill). It can miss unrecorded orders. Do not automate purchases or approvals from these results.
- To try [T3 working copies](../integrations/t3/README.md), use a patched T3 server and [configure the bridge](../integrations/t3/bridge/README.md).

## Try a handoff

Start at the repository root with Rust 1.88 or later, a C compiler and `jq`. In an extracted archive or an installation, skip the build and set `etrad` to the absolute path of the executable. This example uses a synthetic board export and a text description of an opening. It leaves the experiment in a new temporary directory.

```sh
set -eu
export CARGO_TARGET_DIR="$PWD/target/etrad"
cargo build --locked --manifest-path service/Cargo.toml
etrad="$CARGO_TARGET_DIR/debug/etrad"
demo="$(mktemp -d)"
cd -P "$demo"
pwd

mkdir -p original/board
printf '\000\377\012' > original/board/export.bin
printf 'center_y_mm=-7.75\nwidth_mm=3.5\n' > original/opening.txt
"$etrad" create history
base=$("$etrad" open history capture baseline original --request-id base-1 | jq -er .checkpoint)

a=$("$etrad" open history branch narrow "$base" --request-id narrow-1 | jq -er .checkpoint)
"$etrad" open history restore "$a" first
printf 'center_y_mm=-7.75\nwidth_mm=2.5\n' > first/opening.txt
"$etrad" open history capture narrow first --expected "$a" --request-id narrow-2

# A successor starts from the original checkpoint in a fresh directory.
"$etrad" open history list
b=$("$etrad" open history branch fixed-edge "$base" --request-id edge-1 | jq -er .checkpoint)
"$etrad" open history restore "$b" successor
printf 'center_y_mm=-7.25\nwidth_mm=2.5\n' > successor/opening.txt
chosen=$("$etrad" open history capture fixed-edge successor --expected "$b" \
    --request-id edge-2 | jq -er .checkpoint)
"$etrad" open history show "$chosen"
"$etrad" open history restore "$chosen" handoff
cmp original/board/export.bin handoff/board/export.bin
cmp successor/opening.txt handoff/opening.txt
"$etrad" open history list
printf '{"op":"overview"}' | "$etrad" api history
```

The last list has five drafts and three heads. The two alternatives have the same baseline. The overview shows them with no intent, because a draft is not a decision. The owner chooses which exact checkpoint to restore. The service makes no geometry or fit decision.

## Back up and restore

Continue in the same shell. The backup and the restored project need new directory names. Any existing store can run the restore, so an empty one is enough after you lose the original.

```sh
printf '{"op":"recovery.backup","destination":"backup"}' | "$etrad" api history
"$etrad" create host
printf '{"op":"recovery.verify","backup":"backup"}' | "$etrad" api host
printf '{"op":"recovery.restore","backup":"backup","destination":"recovered"}' |
    "$etrad" api host
"$etrad" open recovered list
```

The restored project keeps its history. It has no active agent permissions or connected working copies. Use the restored project or the original, not both. ETRA does not combine later changes by itself. See [recovery](docs/recovery.md) for the guarantees and limits.

## Command rules

- `create STORE` requires a new directory with an existing parent. `open STORE` requires an existing project. Each successful command prints a JSON object with `protocol` 1 and a project UUID. Failures use stderr and a nonzero exit.
- `capture PROPOSAL TREE --request-id ID` starts a proposal. To continue it, add `--expected CHECKPOINT` with its exact current head. Each capture replaces the complete file selection. Omitting a file removes it from the new draft. Previous drafts stay available.
- `branch NEW_PROPOSAL CHECKPOINT --request-id ID` verifies the files and creates a new head with the same manifest. Its parent can be any retained checkpoint in this project. A branch gets its own checkpoint UUID. A stale or missing predecessor on an existing proposal returns `head_changed`. Keep the edits and inspect `list` before deciding where to save them.
- `list` returns the draft receipts in commit order and marks each current head. `show CHECKPOINT` returns the stored manifest. Neither operation checks current object availability.
- `restore CHECKPOINT DESTINATION` verifies bytes while writing independent files in a private sibling directory. It publishes the complete directory with an exclusive rename. Even an empty existing destination is refused. Choose a new name for each restore.

Use a fresh request ID for each new capture or branch. After a lost reply, repeat the same command in the same project. Its body includes the operation, proposal and either the absolute tree path and expected head or the source checkpoint. A trailing slash on the tree path makes no difference. An identical retry returns the saved receipt without reading the tree again, even if it changed or disappeared. A different body returns `request_mismatch`. The receipt identifies the original manifest. It says nothing about later edits. Creation and restore use exclusive destination names, without request IDs.

## Storage and limits

The process holds an exclusive advisory lock on the store directory. If another process holds it, the `pause` and `observe` requests wait up to three seconds. Other commands also start with three seconds. They extend the wait in steps of three seconds while the modification time of `project.sqlite` advances, up to 12 seconds in total. `store busy` means that the request did not run. Repeat the identical request with the same ID, if it has one. If the owner revision changed in the meantime, a decision can still return `refresh_required`. The Rust call `Project::open` does not wait. Before opening an existing database with SQLite, the service checks the file header for the ETRA application ID and schema version.

The locked build uses bundled SQLite 3.53.2. The service checks its version, WAL mode, FULL synchronization and foreign keys. It enables and checks `fullfsync` and `checkpoint_fullfsync` to request full disk flushes on macOS. A short immediate transaction commits the manifest, checkpoint and request receipt together in `project.sqlite`.

Capture streams whole files through `staging/`, checks SHA-256 and length, and installs read-only objects under `objects/sha256/` without replacement. It verifies existing objects before reuse. A second tree scan must match before publication. Two matching reads cannot prove that a native tool completed a save. Only acknowledged drafts are retained as history.

Manifests cover UTF-8 relative paths, directories including empty ones, file sizes, SHA-256 and the three execute bits as a numeric mask. Restore sets owner read and write access. Other permissions, timestamps, extended attributes and ownership are outside this format. Paths with `..` components or symlinks are refused. Scratch files and stored objects must be regular files with one link. Do not hard-link objects into a working copy or backup. Backslashes in entry names are unsupported. A filesystem name collision stops restore.

The writer reserves one file named `staging/.etrad-<project-uuid>.part`. On reopen, the locked service removes only an abandoned regular file at that name with the service user's ID, one link and mode 0600 or 0400. It leaves other names and links alone. A conflicting entry at the reserved name blocks capture. A crash can also leave unreferenced objects or private sibling directories. There is no garbage collection or power-loss qualification. Do not copy an open store as a backup. Use `recovery.backup`.

A digest check detects changed bytes but cannot authenticate the store against its owner. The store and its backups are not encrypted. They keep complete copies of captured files, including secrets, after you delete the originals. There is no command to remove a draft.

The service itself does not isolate a process. Agent grants limit a worker only if it cannot reach `etrad` or the store by another route. The [protected worker](../worker/README.md) runs commands in a separate VM.

## Versions

Version 0.1.0 did not include `etrad`. There is no older release to migrate. The store schema number did not change between the `0.2.0-dev` builds and 0.2.0, so a development build may open a newer store and miss records that it does not know. Do not downgrade a store in place. Make a backup before an update. To go back, restore that backup into a new directory and use the build that wrote it.

## Checks

The [test guide](../docs/testing.md) covers the app, agents and worker. For the service, run the following commands from the repository root. Set `ETRAD_BIN` to an absolute installed binary path to run the public tests against that build.

```sh
export CARGO_TARGET_DIR="$PWD/target/etrad"
cargo fmt --manifest-path service/Cargo.toml --check
cargo clippy --locked --manifest-path service/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path service/Cargo.toml
```
