# Test ETRA

Start with the [Mac trial](#mac-trial) or the [disposable project](#disposable-project) on macOS or Linux. The [managed T3 steps](#managed-t3) need macOS. See the [milestone evidence](specification/roadmap.md#milestones) for what has been tested. Stop at the first unexpected result and keep the files and receipts.

<a id="mac-trial"></a>
## Try the Mac app

Use the [matching app and service](install.md). Keep your current records and backups as the authority. These steps need no agent or provider. The basic decision and recovery steps also apply to the [0.2.0 prerelease](https://github.com/Anton-M-R/ETRA/releases/tag/v0.2.0).

### Run the rehearsal

The rehearsal uses synthetic files in a temporary directory. It needs Python 3.11 or later. Run it from the unpacked archive or source root. In a checkout, first set `ETRAD_BIN` to the absolute path of the [service you built](../README.md#build-from-source).

```sh
python3 qualification/journey.py
python3 qualification/journey.py --full
```

The first command follows one owner decision. The second adds an offline handoff, an interrupted edit, a merge and a recovery. Both must end with `OK`. The rehearsal uses scripted answers.

### Use the app with your files

Use only a disposable copy. Do these steps in order.

| Step | Expected result |
| --- | --- |
| Create the sensor hub sample. In **Proposals**, choose **Choose as Intent…** for `Higher draw`. Then choose **Undo Decision** in the toolbar. | The earlier intent returns. History shows both decisions. |
| Choose **Copy an existing project** and select a small set of files from your copy. | The source folder is unchanged. The new working copy contains only the selected files. |
| Edit the working copy in its normal tool. Save, close the file, then choose **Save and Refresh**. | The new save differs from the previous one only in the files you changed. |
| In **Proposals**, inspect the first save and choose **Start Alternative…**. Make a different change and refresh. | Both proposals remain. Each folder has its own files. |
| Set a goal, choose one proposal and report an observation about it. Then choose **Run Check…** in **Evidence**. | The observation stays open. The check is blocked until you resolve it. |
| Edit a working copy, quit ETRA before you refresh, then open the project again. | ETRA finds and saves the edit. |
| In **Proposals**, inspect an old save and choose **Restore Files…**. Open the files in their normal tool. | The files open and match the old design. |
| Back up the project to another disk. Restore it to a new folder with a different name. | Proposals, decisions and observations match. No working copy or agent permission is active. |

Compare a restored folder with the original using `diff -r FIRST SECOND`. No output means that the names and contents match. Compare before you open the files, because Finder and native tools can add files.

Open **Engineering**. Use **Compare from** to compare the two saves. Check **Impact** against a dependency you know and **Gaps** against a missing or excluded file. If you included earlier `.engtrace/` revisions, find one under **Records**. Check its inputs against the original. Its old approvals must have no effect on the current intent.

Try a provisional budget in **Bill and stock**. Expand **Estimate final cost and remaining budget**. Use **Manual figures only** if the app offers a choice. Enter EUR with tax included. Enter 100 for the budget, 20 paid and 30 committed. Name the other cost `Shipping` and enter 10. Confirm the amounts share one tax treatment and count each cost once. Expect a forecast of 60 and 40 remaining. Clear the shipping amount and check again. The remainder should be unknown. This calculation records no order.

**Stop the trial** if a saved edit disappears, a source file changes, a restore differs, or an agent changes a decision. Keep the project folder and the backup. Record the ETRA version, the step and the exact message. Remove private file names and contents before you share a report.

These steps show how the software behaves with your files. They do not qualify a physical design. They also do not prove recovery after a power failure or disk fault.

### Add an agent

Try the agent path only after the steps above pass. Use the [offline handoff](../agents/README.md#external-and-offline-handoff) first. It needs no key or network. Give the folder to a fresh agent and collect its result. Then change the goal during a second assignment and collect that result too. ETRA must keep it as `late`, and you must not be able to accept it.

The [host `run` command](../agents/README.md#host-command) can contact a paid provider and send it the files you permit. Check `describe`, the destinations and the budget first.

<a id="disposable-project"></a>
## Migrate a disposable project and return

Use the 0.3.1 source or unpacked archive, Python 3.11 or later and `jq`. Start in the ETRA root with the matching `etrad` on `PATH`. Use the same owner shell throughout. Keep the temporary directory until you finish all the checks. The example uses only two synthetic files. To rehearse the agent handoff, give the agent the [migration instructions](../migration/AGENT.md) and share only the review material it needs. Keep the owner shell and both decisions private.

### Review the proposed copy

```sh
export ETRA_ROOT="$(pwd -P)"
export ETRAD_BIN="$(command -v etrad)"
"$ETRAD_BIN" --version
migrate="$ETRA_ROOT/migration/etra-migrate"
trial="$(mktemp -d)" && cd -P "$trial" && pwd &&
mkdir original &&
cp "$ETRA_ROOT/service/examples/engineering/power/etra.json" original/ &&
printf '%s\n' '# Sensor hub' '- [ ] Check the 5 W budget.' > original/README.md &&
"$ETRAD_BIN" create history &&
"$migrate" plan history original working session &&
jq . session/plan.json
```

Check that `etrad` reports 0.3.1. Expect two selected files and no missing or excluded files. Check the source, destination, history and test restore paths. There must be no `working` folder yet. The [migration guide](../migration/README.md) explains how to narrow the selection. Ignored and untracked files can be included. Git history, the index and excluded files stay at the source. Keep a separate backup of them.

### Make two separate decisions

To refuse either decision, run `"$migrate" cancel session` before transfer and stop. The original remains authoritative. Cancellation after a copy keeps the draft and files. To repeat the trial, use a fresh directory.

If you approve this copy, replace `COPY_ID` with the `copy_id` from the `plan` command output. To see it again, run `"$migrate" status session`. Keep the session private. The IDs identify the review and cannot authenticate the owner.

```sh
"$migrate" copy session --approve COPY_ID
diff -r original session/restore
"$migrate" status session
```

Expect no differences, `stage: verified` and `authority: original`. The tool also checks the selected paths, sizes, digests and execute bits. If the check fails, keep the files and [resolve the failure](../migration/README.md#if-a-step-stops). Do not transfer.

If you now choose ETRA as the authority for this disposable selection, replace `TRANSFER_ID` with the new `transfer_id`. Check for `stage: active` and `authority: etra`.

```sh
"$migrate" transfer session --approve TRANSFER_ID
base=$("$migrate" status session | jq -er .verified_checkpoint)
jq -n --arg id "$base" '{op:"native.brief",checkpoint:$id,query:"sensor budget"}' |
  "$ETRAD_BIN" api history | jq -r .brief
```

Look for the open budget question in `README.md`. On a Mac choose **Open Project…** and select `history`. In **Engineering**, `budget` estimates 4.99 W. The separate `plan` allocation is 6 W and exceeds the 5 W limit. Transfer records a choice in the migration session. It sets no design intent and changes no permissions.

### Managed T3

For a service-only trial, go directly to [rollback](#rollback). Otherwise choose one of the two Mac setups below. Continue in the temporary directory. Never open the source, store or `working` as a T3 project. Keep the project placeholder empty.

#### Workbench with your usual provider

[Build the fork](../integrations/t3/fork/README.md) on Apple silicon first. Set `T3_FORK` to that checkout. Quit any running Workbench. Use a provider you trust with this project and its brief. A turn can send data off the Mac and incur charges. ETRA restricts the conversation terminal. The agent runs with the provider's permissions.

```sh
export T3_FORK=/absolute/path/to/built/t3code
fork="$ETRA_ROOT/integrations/t3/fork/etra-fork"
"$fork" --home "$PWD/workbench" bind --name "Sensor hub" --store "$PWD/history" --checkpoint "$base"
"$fork" --home "$PWD/workbench" launch
```

In Workbench, open **Sensor hub**. Select your provider and model. Sign in through the provider if needed. Continue with [the edit check](#check-the-saved-edit).

#### Offline trial with a local model

Follow the [setup prerequisites](../integrations/t3/setup/README.md). Installation downloads pinned T3 source and dependencies. It builds a separate web client and server. The new home must be outside existing projects and Git repositories.

```sh
start="$ETRA_ROOT/integrations/t3/setup/etra-t3-start"
managed="$PWD/managed"
"$start" --home "$managed" install
"$start" --home "$managed" bind --store "$PWD/history" --checkpoint "$base"
```

For a local model, replace the example path with a trusted, compatible GGUF file. Install `llama-server` first. The launcher starts a loopback server for this session.

```sh
"$start" --home "$managed" launch --model /absolute/model.gguf
```

If you already operate a trusted Responses endpoint, use this launch command instead. Replace `8080` with its port and `NAME` with the model alias it serves. It must handle Codex tool calls at `http://127.0.0.1:8080/v1/responses` without owner credentials. An open port alone proves neither compatibility nor privacy. The endpoint can receive prompts, file excerpts, decisions and command output.

```sh
"$start" --home "$managed" launch --responses-port 8080 --model-name NAME
```

In the separate Chrome window, paste only the text after `#token=` into **Pairing token** and choose **Continue**. Alternatively, use `--no-browser` and open the full pairing URL in a private window. Keep the URL private. Do not sign in to a provider. Open **ETRA** and select Codex.

#### Check the saved edit

1. Choose **Project folder**. Check the model name. Start a conversation with edits enabled. Ask “In `etra.json`, change only the estimated sensor load from 1650 to 1700 mW. Which check changes?”
2. Check the ETRA opening and save receipts, changed path and exclusions. A model reply alone cannot confirm a save. In the conversation terminal, run `pwd`. Expect a separate ETRA working copy. Check that the placeholder is still empty.
3. In the ETRA Mac app, refresh `history`. Compare the new save with the migration checkpoint. Expect 5.14 W for `budget`, the same 6 W allocation and no decision. The original and `working` still have 1650 mW.
4. Finish the turn and stop any remaining tools. Quit Workbench or press Control-C in the offline launcher. Repeat only your `launch` command. Resume the same conversation and ask it to read the load. Expect 1700 mW. Start an independent conversation and expect 1650 mW. Rebinding after shutdown changes the starting point for new independent conversations only.

If the binding is missing, a write reaches the source or a receipt is missing, stop. Keep the folders. Use [bridge recovery](../integrations/t3/bridge/README.md#recovery) before resuming. A terminal close does not trigger a capture. The Mac app skips T3 writers during automatic sync. A scan cannot recover a save that was overwritten before capture.

### Rollback

If you ran T3, wait for the final receipts. Stop all tools. Quit Workbench or press Control-C in the offline launcher. Preserve **each T3 proposal separately**. In **Proposals**, choose its save and **Restore Files…** to a new folder. From the owner shell you can also run `"$ETRAD_BIN" open history restore CHECKPOINT t3-export` with the exact receipt and a fresh destination. Verify the 1700 mW edit there.

Close editors and back up the project to keep its history. Test the backup in a new location. This local exercise does not cover disk loss.

```sh
echo '{"op":"recovery.backup","destination":"backup"}' | "$ETRAD_BIN" api history
"$ETRAD_BIN" create host
echo '{"op":"recovery.restore","backup":"backup","destination":"recovered"}' |
  "$ETRAD_BIN" api host
"$ETRAD_BIN" open recovered restore "$base" checked
diff -r original checked
echo '{"op":"native.list"}' | "$ETRAD_BIN" api recovered | jq .workspaces
```

Expect a verified restore, no file differences and an empty workspace list. Keep the restored store disconnected. Continue with the original trial store.

The migration tool manages only `working`. Test that rollback keeps a later edit. Run these commands from the same temporary directory.

```sh
printf '%s\n' 'Retain the original estimate.' > working/note.txt
"$migrate" rollback session final-export
"$migrate" status session
cmp working/note.txt final-export/note.txt
diff -r original session/restore
```

Expect `stage: rolled_back`, `authority: original` and `detached: true`. Both file comparisons should be silent. The export contains the new note. Nothing copies it back to the original. Compare the exports with the original before you adopt any edits. Rollback leaves the T3 binding in place. Keep that installation stopped.

## Test the service, app and agents

Run these commands in the repository. They use disposable projects. The service suite builds the app on macOS, so it needs the Xcode Command Line Tools there.

```sh
cargo fmt --manifest-path service/Cargo.toml --check
cargo clippy --locked --manifest-path service/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path service/Cargo.toml
cargo build --locked --manifest-path service/Cargo.toml --target-dir service/target
export ETRAD_BIN="$PWD/service/target/debug/etrad"
python3 -B scripts/check-python.py .
```

The Mac test drives the project layer of the app and its bundled service. It does not click through the window. Check the visible steps by hand.

The Python check runs offline tests for agents, workers, migration, the bridge, isolation, both T3 helpers and native jobs. It also runs the full rehearsal. Check the skip list for missing tools or platforms. The check excludes live models and the separate T3 build. Use a repository checkout for `scripts/`.

Run the [fork checks](../integrations/t3/fork/README.md), [patched server journey](../integrations/t3/README.md#reproduce-the-trial), [isolation tests](../integrations/t3/isolation/README.md#check-the-boundary), [provider trials](../integrations/t3/live/T3.md) and [native tool checks](../qualification/native/README.md) separately. A scripted provider tests routing. Neither a server test nor the [compatibility build](install.md#update-workbench) qualifies the desktop workflow. Populated-board DRC is unsupported in the isolated T3 worker. A successful check on an empty outline does not cover that operation.

On Apple silicon with Lima 2.x, run `bash worker/tests/run_live.sh` for the separate VM isolation, timeout and recovery tests. Set `ETRAD_BIN` first. The script downloads a Linux image of about 1 GB and runs one test at a time. CI does not run it.

The [archive check](distribution.md) repeats the portable tests against the packaged files.

## Test the etra CLI

Use a current stable Rust toolchain, Git, a POSIX shell and a C17 compiler named `cc` on Linux or macOS. Run these commands in the repository.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The standard suite needs no Python. The CLI tests start the actual executable from outside each disposable project. They check the exit code, the JSON reply and stderr. Fixture commands ignore the caller's Git settings and worktree variables. The standalone case restricts PATH to Git and the executable. It creates a project, commits the inputs, follows an upstream reason and verifies a release.

### Check a separate installation

```sh
work=$(mktemp -d)
cargo install --locked --path . --root "$work/tools"
export ETRA_BIN="$work/tools/bin/etra"
"$ETRA_BIN" --version
cargo test --locked --test cli
```

Use an absolute path for `ETRA_BIN`. When it is unset, the tests use the binary Cargo builds and the example generator finds `etra` on PATH. Both ignore `ENGTRACE_BIN`.

To run one group, use a filter such as `cargo test --locked --test cli cases::release`.

### What the tests cover

| Cases in [tests/cases](../tests/cases) | Checks |
| --- | --- |
| `activity` | Concurrent history, lookup after a broken merge, artifact changes, disabled storage, deadlines and private output |
| `context` | Search, ambiguous selections, configuration history, earlier failures, cross-system constraints, limits, stale results, cost scope and omitted rows |
| `report` | The exported check, graph, review and bill against CLI results, snapshots with blockers, text escaping, private activity and output file protection |
| `adoption`, `scan`, `cli`, `parallel`, `sources` | Existing work, discovery limits, batch changes, external edits, deleted history, branch comparisons, concurrent writers, merge conflicts and generated files |
| `reasoning` | Weak justifications, critical limits, combined evidence, challenged decisions, exact support and reopened questions |
| `protocol`, `purpose`, `configuration` | Structured errors, graph direction, role groups, reasons, decisions, scope, joint checks, contradictions and limited clarifications |
| `electronics`, `kicad` | Exported nets, pins, excluded positions, units, tolerances, coupled limits and schematic revisions |
| `bom`, `release`, `migration` | Variants, stock, price history, build deviations, compatibility, incomplete bills, Git bytes and recovery in another clone |
| `reviews`, `repin`, `runner`, `retests` | Exact draft approvals, dependent edits, retirement, changed inputs, nonzero exits, unavailable tools, timeouts and repeat tests across variants |
| `standalone`, `variants`, `examples` | Independent installations, two compiled implementations, shared interfaces, unallocated needs and missing physical designs |

The [format 1 fixture](../tests/fixtures/python-v1.json) contains synthetic files and a released bill from the first writer. The test reconstructs the original Git commit. It checks every record digest, appends the expected revision and verifies the old release after a source edit. The [format 2 fixture](../tests/fixtures/format-2.json) has a fabricated spacer without a design link in the bill. Its original release still verifies. A new release must include that link or explain the omission.

The [format 3 fixture](../tests/fixtures/format-3.json) leaves a critical resistor unpopulated. Its old bill verifies. A new release must explain the omission. The test checks that the new bill distinguishes this resistor from a mounting hole excluded from purchasing.

The [format 4 fixture](../tests/fixtures/format-4.json) renumbers a drawing after a failed measurement. The test recovers the historical bill, reports the contradiction and rejects a new release. A second commit adds a passing repeat that the earlier writer omitted from the manifest. The tests reproduce that release and check that new releases bind the correction. A changed bill or a missing selected record fails reconstruction even with a new digest.

The [format 5 fixture](../tests/fixtures/format-5.json) has separate measurements of a pin and a hole. Both diameter limits derive from the same interface. The original matrix reproduces exactly. A new release needs a check of the pair.

The [format 6 fixture](../tests/fixtures/format-6.json) checks temperature on one module and logging on another. Both modules implement the temperature requirement. The regression covers a missing test on the second module, independent passes and one result on the assembly.

The [format 7 fixture](../tests/fixtures/format-7.json) has a joint check of a channel map. The original matrix also credits the map alone for the accuracy of the reading. The test reproduces this matrix with a blocking finding. A check on the sensor qualifies the new release.

The [format 8 fixture](../tests/fixtures/format-8.json) has two devices that share a calculation. The check of the display alone leaves the sensor untested. The verifier returns the original release with a finding against the sensor. A format 7 release of the same design with both subjects verifies cleanly.

The [format 9 fixture](../tests/fixtures/format-9.json) lists a coupling on only one leg of a divider. Check that the frozen bill stays identical and a new bill reports the link on both legs.

The [format 10 fixture](../tests/fixtures/format-10.json) replaces the ID of a purchased assembly on its bill. Both saved releases reproduce exactly. The release without a linked repeat returns the inspection conflict.

The [format 11 fixture](../tests/fixtures/format-11.json) has a title clarification with an open objection. The [format 12 fixture](../tests/fixtures/format-12.json) cites a buzzer test to answer a question about glare. The [format 13 fixture](../tests/fixtures/format-13.json) cites the fit of the complete panel for the same question. Each case preserves the original release and reports a blocking `challenge`. The tests issue and recover new releases with reviewed answers.

The [format 14 fixture](../tests/fixtures/format-14.json) changes a device ID while keeping the same source. The original manifest omits an earlier question. The test reproduces it and checks the link to the question in two new releases.

The [format 15 fixture](../tests/fixtures/format-15.json) edits the source after the ID change. The original release missed a failed inspection. The test recovers that release with a blocking finding. A new release records the linked repeat and preserves the earlier question.

The [format 16 fixture](../tests/fixtures/format-16.json) edits the source in a draft before the ID change. It exercises the same recovery in the reverse order. Separate controls cover an abandoned draft, nested parts from one generator and a bill with variant lines.

The [format 17 fixture](../tests/fixtures/format-17.json) includes the old and new designs in a service assembly. The current reader reproduces the old release with a hold. Separate tests follow a moved drawing, added shop notes and two renumbered parts from one generator.

The [format 18 fixture](../tests/fixtures/format-18.json) adds an unrelated service configuration that includes both drawing numbers. The old release reproduces with a hold. A separate test checks a stock transition within one configuration. A shared generator can still produce independent parts. The check preserves the basis for separating them in the release.

The [format 19 fixture](../tests/fixtures/format-19.json) changes a part number before the first reviewed selection. The old release reproduces exactly with an unanswered objection. The new release needs a daylight check on the numbered indicator. A separate kit test checks the evidence for the original and a named replacement independently.

The [format 20 fixture](../tests/fixtures/format-20.json) repeats a failed inspection under a new drawing number. A new release also shows the earlier question about load. The old release still reproduces without that question.

The [format 21 fixture](../tests/fixtures/format-21.json) replaces a failed cover through an intermediate draft. The old release reproduces exactly with a hold. The replacement needs a reviewed repeat. Separate tests move a cover out of a nested assembly and check questions on several parts from the same source.

The [format 22 fixture](../tests/fixtures/format-22.json) divides one mass limit across two titles. The old writer credited separate readings of 52 g and 55 g against a 100 g limit. The current check requires a combined result. The test reproduces the old release with a hold and verifies the repaired 97 g assembly.

The standard reader fixture uses the example KiCad export, the shared interface and supplied calculation reports. It tests trace behavior. The firmware cases compile and run the C code on the host.

The Rust tests check data in the HTML. Check [the report](report.md) in a browser after changes to its controls. Search for `circuit:R1`, follow R2, open the selected evidence and compare the affected records with `impact` after a pitch edit. Check the BOM filter with a slash in a long path. Check both the side panel and a narrow window.

Compare the purposes of positions, parts and shared roles with `why` for the same selection. Check that the fastener shows assembly context. In a disposable reader project, change the exported tolerance to 2% and save the schematic. Repin the bill to that schematic while the board still uses the old pin. Check that the source change and the stale result appear before grouped position findings. Open R1. Its tolerance interval is 9800 to 10200 ohm. Its working limits are 9900 to 10100 ohm.

### Check a handoff

A new agent should reach a reviewable contribution within minutes from a short engineering assignment. Use a disposable project with committed releases, multiple options, a failed trial and unrelated work in progress. Give the agent the installed tool, the project and its normal [instructions](agent-guidance.md). Give one sentence without commands, record IDs or clues about related systems.

Write the expected dependencies and limits before the trial. Time the first useful finding and the first checked draft or recommendation. Compare the selected pins, earlier choices, affected consumers, repeat checks and uncertainties with the expected answers. Verify the original release. Compare the unrelated files and saved records byte for byte. A guessed selection, an unauthorized approval or a claim based on missing evidence fails the trial.

### Check the work left for people

Measure the human effort for a sound integrated change. Record the initial setup, the brief, clarifications, coordination, review decisions and repairs. Count repeated work and unresolved questions. Time and command counts help locate friction. Identical short prompts alone cannot demonstrate a reduction in briefing effort.

Use fresh agents, independent copies and the same acceptance criteria for a comparison. Give the control agent Git, the project instructions and the other CLI queries. Check the result of each task in a separate clone.

| Assignment | What to check |
| --- | --- |
| Review a named material justified by stiffness. | The agent questions what imposes the material, finds the missing load case and displacement limit, and distinguishes identification from performance. A second agent can retrieve the objection. Change a controlling input after a supported answer. Check that the answer reopens, unrelated evidence remains valid and earlier releases still reproduce. |
| Bring one subsystem under control. | Start with native sources, a generator, an old report and unrelated edits. Check ownership against the files. Keep inferences and gaps explicit. Run the actual check. Modify an input that the check misses. The register must flag stale evidence. An unchanged legacy gap can be deferred. A new controlled file must block integration until covered. |
| Prepare independent changes at the same time. | Give each agent its own clone and branch. Compare intent before implementation. Include competing revisions, an unrelated edit and two edits that pass alone but exceed a shared limit together. Compare `work --with` with a Git merge. Repeat the check on the merged inputs. Preserve the failed result and both alternatives. Verify the reconciled design and original release from a fresh clone. |

Reject a recommendation that treats a valid trace as proof of the underlying engineering claim. Record where a reviewer still had to supply missing evidence, reject a premise or resolve a conflict.

### Run optional integrations

The following Rust tests use the documented Python examples. They fail if you request a check and its tools are absent. Run the first command with Python 3.11 or later and `cc`. It generates both example projects. It repeats the missing materials, dropped branch and contradictory measurement cases on the generated reader.

```sh
cargo test --locked --test cli generated_projects -- --ignored
```

For changes to the example scripts, you can also run `ruff check examples` and `ruff format --check examples`.

The next two commands require Clang with ARM support and [KiCad 10](../examples/kicad/README.md) with build123d respectively. Put the tools on PATH. Use a Python environment that can import build123d.

```sh
cargo test --locked --test cli arm_firmware -- --ignored
cargo test --locked --test cli native_scope -- --ignored
```

Run all three with `cargo test --locked --test cli -- --ignored`. Push and pull request jobs test the installed CLI and the regular example generator on Linux and Intel macOS. The Cortex-M0, KiCad and solid checks are local integrations. None of these tests measures a physical product.
