# Local activity

Use `etra --root PATH activity` to inspect one checkout. Each event has a start time in UTC, an ID, an operation, an outcome and a duration in milliseconds. By default you get the latest 50 matching events, oldest first. `data.matched` counts all matches before the limit.

```sh
etra activity --summary --since 4h
etra activity --since 4h --limit 100
etra activity --actor layout --operation save
etra activity --file mechanical/cover.step
etra activity --pin architecture
etra activity --operation check --outcome fail
```

Use `--summary` for counts by actor, operation and outcome. It covers the full set of matches before the display limit. The `unattributed` count includes commands without a known actor.

Use relative times such as `30m` or an RFC 3339 timestamp such as `2026-01-15T12:00:00Z`. The start is inclusive. `--until` excludes its end time. Use `--event ID` to inspect one event. For an exact decision, `data.record` reads the rationale and assessment from the register. It lists configurations that reference the decision and their evidence pins. A missing record, a digest mismatch or an unreadable register gives `null`. The event remains visible.

Use `ETRA_ACTOR=layout` for a session, or add `--actor layout` to a command. Labels accept up to 64 ASCII letters, digits, dots, underscores or hyphens. The command line takes precedence. An unknown actor is `null`. The flag `invalid_actor` marks an unusable environment label without storing its text. A label is a caller's statement. It does not authenticate a person or grant review authority.

## What appears

The log observes `init`, `save`, `repin`, `approve`, `retire`, `run`, `check`, `release` and `verify`. It skips dry runs, lookups and command-line parsing errors. A successful `repin` or array `save` lists the new pins. A single save compares its bound sources and outputs with the previous revision. An added file means the record first bound it. A `rebound` file changed its role but kept the same bytes. The CLI cannot tell which person or process created it. A check can observe external edits and missing or new files. It cannot reconstruct changes between commands.

The log records revision IDs, digests, changed relative paths, diagnostic codes and optional actor labels. It omits free-text diagnostics, argument lists and design content. Keep sensitive data out of names and labels. Store required evidence explicitly in versioned records. The release gate does not use this log.

## Diagnose a failed run

Use `etra activity --operation run --since 2h`. The rows include the result ID, exact test and subject pins, exit status if known and elapsed time. Filter with `--outcome fail` for completed failures. A missing tool gives `skipped`. The local outcome `timeout` distinguishes a deadline from a launch failure. Both give the CLI diagnostic `skipped` and create no evidence. A `stale` event means that the inputs did not qualify, even if the command returned zero. A `started` event has no recorded completion. It might still be running.

Check the script path before a recorded run. If a shell starts and exits with an error, the CLI records a failure even if the script path was wrong. An exit code alone cannot distinguish a bad path from a failed check. [Revise the test and repeat it](records.md#record-evidence) to correct the command.

To keep diagnostic text, add `--local-output` to `run` before the command separator `--`. The local event keeps the last 4096 bytes of stdout and stderr separately, including on failure or timeout. An event with `has_output` can be inspected with `etra activity --event ID --output`. Each stream includes a byte count and a truncation flag. The CLI replaces invalid UTF-8. Output is absent from ordinary lists. There is no secret detection or redaction.

On Linux and macOS, Ctrl+C, SIGTERM and SIGHUP during a run stop the check's process group. The CLI returns exit 2 with `interrupted` and saves no result. Set `--timeout SECONDS` below the deadline of an outer agent. SIGKILL and a power loss prevent cleanup. A program that starts a separate process group can escape cancellation. Check for unfinished files before you repeat the command.

The versioned process record always includes the command arguments and tool label. Keep credentials out of both. The separate `--capture-stdout` option puts the first 4096 bytes of stdout in the versioned observation. Review it before committing. Local output never substitutes for the required evidence.

## Find unresolved work

```sh
etra activity --findings --status open
etra activity --findings --operation run --status resolved
etra activity --findings --status unknown
```

Each row identifies a diagnostic and its latest matching `event`. Follow `compared_with` to inspect the later attempt. The CLI compares all retained results before it filters by actor or time. One agent can therefore see that another agent completed the fix. Repeated findings with the same status, subject and location share a row. Check `occurrences` for their count.

- `open` means the finding still appears in the latest comparable failure or has no later completed attempt.
- `resolved` requires a later comparable pass. It describes a recorded check. Run the check again to assess the current tree.
- `unknown` covers incomplete attempts, changed scope, overlap, missing records and insufficient detail. An `unfinished` run may still be active. A skipped check or a timeout cannot close an earlier failure. If a later run completed, an incomplete attempt links to it and keeps its unknown status.

Runs match by result ID and exact configuration, if supplied. A new result ID can refer to an earlier failure with `run --retest ID@REV`. Repeat the same test pin with the same command, tool label, directly bound script contents and set of subject IDs. Subject revisions may change. The comparison reads both process records and checks their digests. Substituting a new procedure or losing either record makes the result uncertain.

For `check` and `release`, the policy, exact selection, set of checked record digests and Git base must match. An `empty` register can gain records and an `uncovered` file can gain an owner. Those comparisons allow a change to the set of checked records. The CLI resolves `--base` to a commit on each check. A new revision of the same configuration or a different base gives `unknown` with `scope-changed` and a link to the new check. Other configuration IDs have independent histories. For `verify`, the release digest must match. A finding that disappears while another error still blocks a check has no confirmed resolution.

## Storage

Events stay in `$XDG_STATE_HOME/engtrace/activity-v1/` or `$HOME/.local/state/engtrace/activity-v1/`. Set `ETRA_LOG_DIR` to an absolute directory to override the state directory. The CLI adds `engtrace/activity-v1/` below it. This path is part of the storage format. It keeps the earlier product name so that ETRA can read the history that `engtrace` recorded. Keep it outside project and Git trees. The subdirectory name in `data.project` is a hash of the canonical checkout path. A move, a clone or another worktree starts a separate history. Set `ETRA_LOG=off` for sessions that must not record local activity.

If `ETRA_LOG`, `ETRA_LOG_DIR` or `ETRA_ACTOR` is unset, the CLI reads the [earlier `ENGTRACE_` name](install.md#move-from-engtrace). The `ETRA_` name takes precedence.

The CLI writes one private file per event by atomic rename. Each checkout keeps up to 256 runs and 256 changes. Checks and verifications share two separate limits of 256 passes and 256 other attempts. A busy agent can repeat successful checks without displacing earlier failures. If a later pass may have expired, the finding shows `unknown` with `retention-limit`.

The CLI trims events older than 30 days on the next read or write. An activity query also trims expired logs of checkouts idle for more than 30 days under the same state directory. No service runs in the background. Each event has a 96 KiB limit. Long lists show up to 64 entries. `truncated` marks omitted details.

Storage is best effort. A disabled or inaccessible log does not block engineering work. Inspect `data.recording`. A new location shows `not-started`. For `unavailable`, check `data.storage_issue` for the cause. The CLI withholds claims of resolution if `data.invalid` counts unreadable events. An empty history cannot prove that no work occurred. The log can be lost or edited and is unsuitable for an audit.

If Git tracks your home directory, the default path may give `inside-project`. Set `ETRA_LOG_DIR` to a private absolute path outside all Git trees.

To discard sensitive local output, stop writers and delete the event file named `ID.json` in the matching project subdirectory. Delete that subdirectory to clear its history. Neither action removes content that you chose to save in the register or commit to Git.
