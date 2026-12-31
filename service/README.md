# etrad 0.2.0-dev.0

This standalone package keeps local draft history for one owner. Each CLI invocation runs one operation through the Rust `Project` handlers. It has no dependency on the separate ETRA 0.1 CLI.

Use a disposable project store and dedicated scratch trees on a local macOS or Linux filesystem. Keep them in separate sibling directories under your control. Stop all writers before capture. The service reads **every file**, including hidden files. There is no ignore list, secret filter or repository import. Never point it at a live checkout, home directory, another store, network mount or untrusted input. Keep the store and all parent directories stable during use.

## Try a P1-like handoff

Start at the repository root with Rust 1.88 or later, a C compiler and `jq`. This example uses a synthetic board export and a text description of an opening. It leaves the experiment in a new temporary directory.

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
```

The last list has five drafts and three heads. The two alternatives have the same baseline. The owner chooses which exact checkpoint to restore. The service makes no geometry or fit decision.

## Command rules

- `create STORE` requires a new directory with an existing parent. `open STORE` requires an existing project. Each successful command prints a JSON object with `protocol` 1 and a project UUID. Failures use stderr and a nonzero exit.
- `capture PROPOSAL TREE --request-id ID` starts a proposal. To continue it, add `--expected CHECKPOINT` with its exact current head. Each capture replaces the complete file selection. Omitting a file removes it from the new draft. Previous drafts stay available.
- `branch NEW_PROPOSAL CHECKPOINT --request-id ID` verifies the files and creates a new head with the same manifest. Its parent can be any retained checkpoint in this project. A branch gets its own checkpoint UUID. A stale or missing predecessor on an existing proposal returns `head_changed`. Keep the edits and inspect `list` before deciding where to save them.
- `list` returns the draft receipts in commit order and marks each current head. `show CHECKPOINT` returns the stored manifest. Neither operation checks current object availability.
- `restore CHECKPOINT DESTINATION` verifies bytes while writing independent files in a private sibling directory. It publishes the complete directory with an exclusive rename. Even an empty existing destination is refused. Choose a new name for each restore.

Use a fresh request ID for each new capture or branch. After a lost reply, repeat the same command in the same project. Its body includes the operation, proposal and either the absolute tree path and expected head or the source checkpoint. A trailing slash on the tree path makes no difference. An identical retry returns the saved receipt without reading the tree again, even if it changed or disappeared. A different body returns `request_mismatch`. The receipt identifies the original manifest. It says nothing about later edits. Creation and restore use exclusive destination names, without request IDs.

## Storage and limits

The process holds an exclusive advisory lock on the store directory. A second opener fails while it is busy. Before opening an existing database with SQLite, the service checks the file header for the ETRA application ID and schema version.

The locked build uses bundled SQLite 3.53.2. The service checks its version, WAL mode, FULL synchronization and foreign keys. It enables and checks `fullfsync` and `checkpoint_fullfsync` to request full disk flushes on macOS. A short immediate transaction commits the manifest, checkpoint and request receipt together in `project.sqlite`.

Capture streams whole files through `staging/`, checks SHA-256 and length, and installs read-only objects under `objects/sha256/` without replacement. It verifies existing objects before reuse. A second tree scan must match before publication. Two matching reads cannot prove that a native tool completed a save. Only acknowledged drafts are retained as history.

Manifests cover UTF-8 relative paths, directories including empty ones, file sizes, SHA-256 and the three execute bits as a numeric mask. Restore sets owner read and write access. Other permissions, timestamps, extended attributes and ownership are outside this format. Paths with `..` components or symlinks are refused. Scratch files and stored objects must be regular files with one link. Do not hard-link objects into a working copy or backup. Backslashes in entry names are unsupported. A filesystem name collision stops restore.

The writer reserves one file named `staging/.etrad-<project-uuid>.part`. On reopen, the locked service removes only an abandoned regular file at that name with the service user's ID, one link and mode 0600 or 0400. It leaves other names and links alone. A conflicting entry at the reserved name blocks capture. A crash can also leave unreferenced objects or private sibling directories. There is no garbage collection, backup, migration or power-loss qualification.

A digest check detects changed bytes but cannot authenticate the store against its owner. No protected worker channel, runtime isolation, native adapter, approval or release operation exists.

## Checks

From the repository root, run the following commands. Set `ETRAD_BIN` to an absolute installed binary path to run the public tests against that build.

```sh
export CARGO_TARGET_DIR="$PWD/target/etrad"
cargo fmt --manifest-path service/Cargo.toml --check
cargo clippy --locked --manifest-path service/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path service/Cargo.toml
```
