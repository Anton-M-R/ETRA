# T3 conversations with ETRA

Use a disposable project on macOS. Keep your original files and stock T3
profile separate. Choose one installation for each trial.

| What you need | Installation | Provider access |
| --- | --- | --- |
| Your usual agents and models | [ETRA Workbench](fork/README.md), built on Apple silicon from the `etra` branch of `Anton-M-R/t3code` | Trusted agents use the host's provider sign-in and permissions. |
| An offline model trial | [Patched web client](setup/README.md), built from pinned upstream source | The ETRA launcher restricts Codex to a local model endpoint and assigned files. |

Both use T3 Code v0.1.18 as their base. Only the fork supports normal
providers on bound projects. Do not apply the [offline patch](t3-v0.1.18.patch)
to the fork. Workbench has no public binary or automatic updates. Follow
the [update and rollback procedure](../../docs/install.md#update-workbench).

## Bind a disposable project

In Workbench, use [`etra-fork`](fork/etra-fork) to bind a checkpoint to a
project name of your choice. Repeat with a different name and store for
another project. Launch with the same helper. Open the named project and
select your provider and model. You may need to sign in again. An ordinary
unbound T3 project gets no ETRA working copy or receipts.

In the offline trial, [`etra-t3-start`](setup/etra-t3-start) creates one
project named **ETRA**. Open it and select Codex.

Keep the placeholder empty. Choose **Project folder** and send an ordinary
message. Each independent conversation gets its own files from the bound
checkpoint. A new local T3 child gets a separate copy of the parent's latest
files on disk, even while the parent works. A child in another environment
has no local parent. Processes inside one turn share its copy.

For an ordinary turn, T3 sends up to 500 characters of the user's message
to the local [bridge](bridge/README.md) to focus the project brief. T3 quotes
the brief as untrusted data in the provider prompt. It keeps the original
message in the conversation. For questions about next steps, T3 asks the
model to cite the recorded direction and active holds before it suggests
work. Check the cited records. Slash commands keep their command syntax.
If the working folder or checkpoint changes during startup, T3 stops before
it sends the prompt. Retry to use the current files and brief.

## Saves and recovery

Check the opening receipt in the conversation. After a turn completes or
stops, T3 reports the saved checkpoint, the number of changed paths and up
to eight examples. An interrupted save can contain partial work. An unchanged
turn can keep the previous receipt. Check warnings for files that recovery
will omit. A terminal changes the files immediately. Closing it alone does
not save them. The next preparation or capture saves surviving edits.

Compare the proposals and review differences in the Mac app. A T3 save
leaves the owner's intent unchanged. The Mac app skips automatic capture
of these working copies. Keep the store, registry, T3 state, provider
sessions and any unsaved files together in a consistent backup.

If a save fails through the last retry, T3 shows a warning with the starting
receipt when available. Keep the files. Stop any surviving provider, shell
or editor, fix the reported problem and resume the same conversation.

After a completed and saved turn, Workbench keeps the provider open so
that its background work can report to the next turn. After a stopped or
failed turn, a failed save, or a change of provider, T3 closes the old
session before the next resume. The isolated trial closes it after every turn. A pending
shutdown blocks a replacement. A terminal cannot replace a missing folder
while a turn still appears open. After a server crash, check for surviving
processes yourself before you resume.

If the folder survived, ETRA can save unfinished edits as interrupted.
If it went missing, ETRA restores the last saved files. Keep disconnected
folders for comparison. Missing edits that never reached a save cannot
return. See the [recovery cases](bridge/README.md#recovery).

## Write limits

In Workbench, use only trusted agents. The provider can receive prompts,
briefs, file contents and tool output. The fork sets the working directory
and requests at most `auto-accept-edits` for bound projects. ETRA does
not sandbox the provider or its tools. An agent with unrestricted host
access can reach other files or act as the owner.

Both setups use the [macOS isolation launcher](isolation/README.md) for
the bound conversation's terminal. It can write even during a read-only
provider turn. Only the offline trial also restricts Codex and its children
to the assigned copy and private runtime files. Approval-required turns
in that trial get read-only access to the copy. Codex can reach the trusted
local Responses port. The server, bridge, endpoint, owner account and
programs started outside the launcher remain trusted.

T3 routes relative media previews with a conversation ID to that writer.
The file editor and draft previews have no reliable conversation ID.
The dedicated server refuses those reads and saves, absolute media file
requests and external editor launches. Use the conversation terminal for
file work. Managed Git worktrees, automatic setup and settle scripts, and
T3 file rewind are disabled. Use ETRA to compare or recover saved work.
These limits leave some [acceptance cases](../../docs/specification/acceptance.md#v28)
open. Neither setup migrates existing T3 conversations.

## Binding checks

Both helpers set `T3_ETRA_BRIDGE`, `T3_ETRA_REGISTRY`, `T3_ETRA_ISOLATE`
and `T3_ETRA_PROJECT_IDS`. Workbench uses `T3_ETRA_PROVIDER_MODE=normal`.
Only the offline launcher sets `T3_ETRA_MANAGED_ONLY=1`,
`T3_ETRA_RESPONSES_PORT` and `T3_ETRA_MODEL`.

The helpers check the registry, the projects in T3 and the JSON list in
`etra-required` next to `statev2.sqlite`. T3 retains the expected IDs and
mode in that database. Missing settings or a disagreement
stop startup or the operation. Restore a matching backup. Do not remove
the records to force a launch. A new installation cannot infer the
contents of a lost database. A stock T3 binary does not enforce these checks.

The dedicated offline server refuses project creation, deletion, moves
and extra tracked folders. In Workbench, only a project that both the
bridge and the independent list identify as unmanaged uses its usual folder.

## Reproduce the trial

These commands test the offline patch. Use upstream T3 Code v0.1.18 at
`54edf6af83e72fefa86c2977afdd762b9075101c`. Its package manifests still
say 0.1.17. For the fork, use the [Workbench guide](fork/README.md) and
[normal provider checks](live/T3.md#normal-providers-in-etra-workbench).

The [journey](trial/ETRAJourney.test.ts) and [fixture](trial/ETRAFixture.ts)
run real T3 server services in a test process. They close the services,
open the same SQLite file with new services and reload the conversations.
A scripted provider supplies turn events. The test runs shell edits in
the directory the provider receives. It uses Git, a native PTY, a real
bridge and an `etrad` store. It checks concurrent writers, a child,
ignored binary files, an interrupted save, recovery with a busy sibling,
a refused outside write and lost settings. It does not start a development
server, exercise the desktop UI or contact a model. See the separate
[local model trial](live/T3.md#local-codex-save-and-recovery) for a native Codex run.

Use Node 26.15.1, pnpm 12.26.0, Python 3.11 or later, Git and Rust 1.88
or later. The PTY test requires `/usr/bin/sandbox-exec` and a working
`node-pty` binary. Start in the ETRA source checkout with the launch
variables unset. Use a fresh copy of the pinned T3 source.

```sh
export ETRA_ROOT="$(pwd -P)"
export T3_SOURCE=/absolute/path/to/isolated/t3
cargo build --locked --manifest-path service/Cargo.toml
cd "$T3_SOURCE"
patch_file="$ETRA_ROOT/integrations/t3/t3-v0.1.18.patch"
git apply --check "$patch_file"
git apply "$patch_file"
cp "$ETRA_ROOT"/integrations/t3/trial/*.ts apps/server/src/orchestration-v2/
pnpm --filter . --filter 't3...' --filter '@t3tools/oxlint-plugin-t3code...' install --frozen-lockfile --ignore-scripts
cd apps/server
../../node_modules/.bin/vp test run --maxWorkers=1 --testTimeout=300000 \
  src/orchestration-v2/ETRAJourney.test.ts stories/EtraWorkspace.story.ts
```

Run the related T3 suites from `apps/server`.

```sh
../../node_modules/.bin/vp test run --maxWorkers=1 stories/ProviderTurnStart.story.ts \
  src/orchestration-v2/ProviderTurnStartWorkspace.test.ts src/orchestration-v2/ThreadLaunchService.test.ts \
  src/orchestration-v2/CheckpointCaptureService.test.ts src/orchestration-v2/ProviderSessionManager.test.ts \
  src/orchestration-v2/EffectWorker.test.ts src/orchestration-v2/RunFinalizationService.test.ts \
  src/terminal/Manager.test.ts src/project/ProjectSetupScriptRunner.test.ts \
  src/project/ProjectService.test.ts src/workspace/WorkspaceFileSystem.test.ts
```

Check formatting, lint and types from the T3 root.

```sh
cd "$T3_SOURCE"
sed -n 's|^+++ b/||p' "$patch_file" | xargs node_modules/.bin/effect-tsgo vp check \
  apps/server/src/orchestration-v2/ETRAJourney.test.ts apps/server/src/orchestration-v2/ETRAFixture.ts
```
