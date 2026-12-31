# T3 server trial

Use an isolated T3 installation and disposable project copies. Never point this trial at originals.
The [patch](t3-v0.1.18.patch) targets T3 Code v0.1.18, commit `54edf6af83e72fefa86c2977afdd762b9075101c`.
The package manifests at this commit still say 0.1.17. Use the commit to identify the source.

## Reproduce the trial

The trial runs the T3 server services in a test process on macOS. T3 uses an in-memory
SQLite database. The test does not restart T3 or reload saved conversations from disk.
The bridge registry and the `etrad` store use real files. The trial uses Git and a native PTY.
A scripted provider replaces the external model. The test runs shell edits in the directory
that the provider receives. It does not contact a provider or start a development server.

Use Node 26.15.1, pnpm 12.26.0, Python 3.11 or later, Git and Rust 1.88 or later.
Start in the ETRA checkout. Set `T3_SOURCE` to an unmodified copy of the T3 source.

```sh
export ETRA_ROOT="$(pwd -P)"
export T3_SOURCE=/absolute/path/to/isolated/t3
cargo build --locked --manifest-path service/Cargo.toml
cd "$T3_SOURCE"
patch_file="$ETRA_ROOT/integrations/t3/t3-v0.1.18.patch"
git apply --check "$patch_file"
git apply "$patch_file"
cp "$ETRA_ROOT/integrations/t3/trial/ETRAJourney.test.ts" apps/server/src/orchestration-v2/
pnpm --filter . --filter 't3...' --filter '@t3tools/oxlint-plugin-t3code...' install --frozen-lockfile --ignore-scripts
cd apps/server
../../node_modules/.bin/vp test run src/orchestration-v2/ETRAJourney.test.ts
```

The [journey](trial/ETRAJourney.test.ts) supplies all three settings below in its test environment.
It checks overlapping turns, an interrupted save, recovery with a busy sibling, ignored binary
files, an absolute write outside the PTY, a missing or stale registry, and an unmanaged project.
The test needs `/usr/bin/sandbox-exec` and a working `node-pty` native binary.

Run the related T3 suites from `apps/server` with the trial settings unset in the calling shell.

```sh
../../node_modules/.bin/vp test run stories/EtraWorkspace.story.ts stories/ProviderTurnStart.story.ts \
  src/orchestration-v2/ProviderTurnStartWorkspace.test.ts src/orchestration-v2/ThreadLaunchService.test.ts \
  src/orchestration-v2/CheckpointCaptureService.test.ts src/orchestration-v2/ProviderSessionManager.test.ts \
  src/orchestration-v2/EffectWorker.test.ts src/orchestration-v2/RunFinalizationService.test.ts \
  src/terminal/Manager.test.ts src/project/ProjectSetupScriptRunner.test.ts
```

Check formatting, lint and types from the T3 root. The command uses the paths from the patch.

```sh
cd "$T3_SOURCE"
sed -n 's|^+++ b/||p' "$patch_file" | xargs node_modules/.bin/effect-tsgo vp check \
  apps/server/src/orchestration-v2/ETRAJourney.test.ts
```

## Bind a disposable project

Stop the isolated server and its sessions before changing a binding. Follow the
[bridge setup](bridge/README.md#set-up) to bind the T3 project ID to a checkpoint.
Set these variables in the server launch environment. Keep the list of expected project
IDs independent of the registry. Back it up with the launch configuration.

```sh
export T3_ETRA_BRIDGE="$ETRA_ROOT/integrations/t3/bridge/etra-t3"
export T3_ETRA_REGISTRY=/absolute/path/to/owner/registry.sqlite
export T3_ETRA_PROJECT_IDS='["project-id-from-t3"]'
```

Supply a nonempty JSON array with every managed project ID. T3 checks the persisted thread
and project against the bridge at launch. A disagreement, partial configuration, bridge error
or invalid reply stops the operation. With all three settings absent T3 uses its standard
behavior, including writes to the configured project directory. A stale list and a matching
stale registry can also lose a binding.

Open the existing project folder and send a normal message. Each conversation gets a separate
writer. A local child starts from its parent's saved work. If the parent predates the binding,
open its terminal first. The parent of a linked environment has no local writer.
Use the project folder option. Managed Git worktree launches, setup scripts and T3 rewind
are disabled. Git checkpoints do not represent ETRA history.

## Saves and recovery

T3 saves through the checkpoint outbox after a turn finishes or stops. It flags partial work.
Terminal input changes the writer immediately. Closing the terminal alone does not save it.
The next preparation or capture saves surviving changes. During a live turn, a terminal leaves
the save to that turn. ETRA omits [some paths](bridge/README.md#limits), including secrets and
links. Check the recovery notices in the conversation and the terminal. If a save fails after
the retries, T3 posts a warning. Keep the writer and its files until the next successful save.

After a crash, a terminal cannot replace a missing folder while a turn still appears open.
Stop any surviving provider, shell or editor first. Keep disconnected folders for comparison.
Prefer returning the same folder to its previous path if it contains unsaved work. Start a
new turn in the same conversation. Its resume check restores the last saved files if the folder
is missing. If the files survived, the check saves unfinished edits as interrupted.
Unsaved files that no longer exist cannot be recovered.

## Write limits

Managed turns require the Codex driver. T3 sends a read-only or writer-only Codex policy,
disables escalation and excludes both temporary roots. The tests inspect the Codex app-server
request. They do not prove how a live provider enforces it. The macOS PTY uses a separate
write restriction. A managed terminal on another platform stops before spawn.
Some commands need a temporary directory. In particular, zsh here-documents and writes
through `/dev/stderr` can fail.

The bridge, the owner configuration and the server remain trusted. The patch controls provider
turns and T3 terminals. It does not isolate separate server tools, external editors, other
clients, network access or the entire user account. Keep those away from original files.
