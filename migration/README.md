# Move a project to ETRA and keep a way back

Give an agent the [migration instruction](AGENT.md) and one request, such as
“Move this project to ETRA. Preserve the history and show me any gaps.”
You decide twice. First, allow a specific copy. After a successful test
restore, decide whether to use ETRA as the authority for that selection.

`etra-migrate` is an owner tool for macOS and Linux. It uses Python 3.11 or
later and the [etrad owner API](../service/docs/native.md). Set `ETRAD_BIN`
to a trusted absolute executable path. Otherwise the tool looks beside the
script, one directory above it in an archive, then on `PATH`.

Keep the store and session private. Give the agent only the review data you
can share and an isolated writer after transfer. A review ID identifies a
decision. It does not authenticate a person. Anyone who can run arbitrary
commands as the owner can bypass this workflow. Give neither the owner shell
nor the store to an untrusted agent.

## Prepare a review

Use stable local directories with no symbolic links or `..` path components.
Stop writers and save all open documents. Keep the original, store, session
and working copy separate. Choose new names under existing directories. Keep
one active migration per source. Back up the original, including its Git data.

From an extracted archive, set the paths and work in a private owner directory.
In a checkout, use the built `service/target/debug/etrad` instead.

```sh
export ETRAD_BIN="$PWD/etrad"
migrate="$PWD/migration/etra-migrate"
cd -P /path/to/private-owner-directory
"$ETRAD_BIN" create history
"$migrate" plan history /path/to/original working session
```

Skip `create` to use an existing store. The plan reads the source. It creates
no draft or working copy. It writes review metadata to `session/plan.json`
and a decision record to `session/state.json`. The service can use temporary
storage in the store during inventory. Do not edit the session files.

The default proposal includes every eligible file, even ignored and untracked
files. For a narrower proposal, add `--include .engtrace engineering firmware case.FCStd`.
Use exact relative file or directory names. Each must select at least one file.
A new proposal needs a fresh session. The tool rejects an empty selection.

Inspect the full review before copying. The JSON summary gives counts and a
`review` path. With `jq`, for example, use the following queries.

```sh
jq '{source,store,destination,restore,include,selected,selected_bytes,
     repositories,excluded,omitted,unknown,missing,omitted_inputs,
     unread_revisions,untracked_revisions,standalone,collisions,gaps}' session/plan.json
jq -c '.files[] | select(.selected) | [.path,.size,.sha256,.reader_scope]' session/plan.json
jq -c '.records[] | select(.selected) | [.path,.pin,.state,.selected_inputs,.inputs,.basis]' session/plan.json
jq -c '.dependencies[]' session/plan.json
```

- `excluded` gives paths and reasons. A directory entry covers its subtree.
  Name filters can miss secrets in ordinary files. `omitted` lists eligible
  files outside the selection. `unknown` files can still be selected.
- `repositories` reports local Git evidence. The nearest available index
  determines `untracked_revisions`. Git can report ignored files as untracked.
  Missing readers, packed commits and external Git directories can leave gaps.
  Only the working bytes transfer. The original keeps Git history, the index,
  staged versions and excluded paths.
- `revisions` counts selected revision files. `references` counts their
  readable, declared `inputs`, including unresolved references. A format 1
  filename can suggest a pin beyond the reader limit. `unread_revisions`
  lists those paths. Their contents and links remain unknown.
- `standalone` lists revisions in the copy outside the known inputs of all
  included configurations. The tool follows each record's `selected_inputs`
  in its own register. An empty list ends that path. If the field is absent,
  the tool follows the declared `inputs`, which can include historical links.
  This estimate omits variant filters and compatibility substitutions.
  It never limits the copy. `dependencies` keeps historical links, including
  rejected options. `omitted_inputs` identifies links cut by the file selection.
  `missing` and `gaps` cover the inventory before copying and the saved
  selection after verification.
- `collisions` flags different bytes under one project name and pin, both
  across registers in this inventory and against previous imports. Check
  both file paths or the earlier checkpoint. The tool chooses no winner.
  All imported reviews and releases are historical.
  Migration grants no engineering approval.

## Decide whether to copy

For refusal, run `"$migrate" cancel session`. To consent, replace `COPY_ID`
with the `copy_id` from the exact plan you reviewed. Never automate approval.

```sh
"$migrate" copy session --approve COPY_ID
"$migrate" status session
```

This saves a draft, publishes `working` and restores that checkpoint into
`session/restore`. Allow space for all three and temporary files. The store
retains these bytes even after cancellation. The test compares the full set
of restored file paths, sizes, SHA-256 values and execute bits with the
selected source inventory. It rechecks the source, saved objects and working
copy. The original remains authoritative at `stage: verified`.

Review the checkpoint, evidence gaps and restored files. Keep them unchanged.
To refuse transfer, run `"$migrate" cancel session`. This saves surviving
eligible edits and detaches the copy. It keeps both folders and the draft.

## Decide whether to transfer

Only after a successful test restore, replace `TRANSFER_ID` with that result's
`transfer_id`. The inventory digest and copy ID cannot approve this decision.

```sh
"$migrate" transfer session --approve TRANSFER_ID
"$migrate" status session
```

Transfer repeats verification. At `stage: active`, `authority: etra` records
the owner's choice in this session. Keep that record with your backups.
This choice changes no source files, OS permissions, service approvals or T3
settings. Keep the original unchanged. Use `destination` for direct local
work. Give a fresh agent the assigned writer, `verified_checkpoint`, current
`checkpoint`, proposal and outstanding gaps. `status` reports pending edits
in `workspace` without saving. The service has no background process.
Use [native.rescan](../service/docs/native.md) to save work between exports.

For T3, [bind the checkpoint](../integrations/t3/bridge/README.md) separately.
T3 writers are distinct forks. The following commands cover this migration's
writer only. Stop T3 and save and export other writers separately before
returning to the original workflow.

## Export and return

Stop writers. Choose fresh export directories outside all managed locations.
Export keeps the current authority. Rollback saves again to include later edits.

```sh
"$migrate" export session first-export
"$migrate" rollback session final-export
"$migrate" status session
```

Each command rescans the working copy and restores the resulting checkpoint.
Rollback also detaches the writer and records `authority: original`. Check
`detached: true` and the final export. The working folder and history remain.
Compare the final export with `session/restore` to identify edits and deletions.
Reconcile those edits with the original separately. No command writes them
back. A file export omits the store history. Use a separate
[service backup](../service/docs/recovery.md) to keep that history.

## If a step stops

- Read `status` after a lost reply. For `copying`, retry the same copy command.
  For `staged`, preserve any existing test restore before a retry. The tool
  refuses to overwrite a folder. A failed restore gives no transfer ID.
- If the inventory, parent, working copy or restore changed, stop. Preserve
  local edits. You can export an edited draft before transfer. At
  `stage: changed` the prior transfer ID no longer applies.
  Cancel and make another plan with fresh destinations. The
  service detects changes to included and omitted eligible files and the
  exclusion list. It does not read the contents of excluded files.
- If exclusions or unreadable files block detachment, preserve those files
  outside the working copy and resolve the gap. Repeat `cancel` or `rollback`.
  Once cancellation starts, transfer is blocked. After an interrupted detach,
  repeat rollback with the same export first. If detachment committed, the
  retry checks the export against the saved checkpoint. Preserve any changed
  files separately. Return the original export to that path or restore it
  with `etrad open STORE restore CHECKPOINT EXPORT` before retrying.
  Use a fresh name if another capture is necessary.
  A missing or replaced writer requires separate
  [recovery](../service/docs/native.md#release-a-working-folder).
- Keep trusted parent directories stable. No scan detects unsaved editor
  buffers or prevents a concurrent write after the last check. The session
  and store do not share an atomic transaction. Keep both receipts if power
  fails. Verify the last saved checkpoint before resuming.

## Test

From the repository root with a built service, run the disposable CLI trials.

```sh
ETRAD_BIN="$PWD/service/target/debug/etrad" python3 -B -m unittest discover -s migration/tests -v
```
