# ETRA

ETRA keeps engineering files, design choices and evidence on your computer. You can compare two proposals, see which checks a change affects and recover the files behind a decision.

**0.3.0 is a prerelease for testing on disposable copies.** Keep the original project and an independent backup. [Check the evidence and gaps for each milestone](docs/specification/roadmap.md#milestones) before you rely on a feature.

| What you want to do | Where to start |
| --- | --- |
| Review two designs and undo a decision without an agent | [ETRA for Mac](#start-on-a-mac) and its local service `etrad` |
| Try a migration, give a T3 conversation a separate copy and return to the original workflow | [Disposable project walkthrough](docs/testing.md#disposable-project) |
| Check a bill, inspect an order or find a substitution on one unit | [Workshop and builds](#workshop-and-builds) |
| Trace requirements and test results in a Git repository | [`etra` and the reader example](#use-etra-in-a-git-repository) |

[Install](#install) · [Recovery](#back-up-and-recover) · [Agents](#work-with-agents) · [Limits](#limits) · [Product specification](docs/specification/README.md)

## Install

For 0.3.0, [build from this source](#build-from-source) or use a matching, [verified archive](docs/install.md#download-and-verify) if available. Keep the scripts with their matching service. Check that `etra --version` and `etrad --version` both report `0.3.0`. The command line tools run on macOS and Linux. The Mac app targets macOS 14 or later. It has an ad hoc signature and no Apple notarization.

The published [v0.2.0 prerelease](https://github.com/Anton-M-R/ETRA/releases/tag/v0.2.0) includes the Mac app and both command line tools. It lacks managed T3, staged migration, automatic project briefs, combined workshop bills, order tracking and serial build records. The [earlier local trial](docs/specification/acceptance.md#earlier-trial) is separate from both versions.

## Start on a Mac

Open `ETRA.app`. You need no account, network connection, database setup or agent.

1. Choose **Try the sensor hub sample**, select a location and choose **Create Sample**. The sample asks whether three sensors can share a 5 W supply. All values are fictional.
2. Open **Proposals**. It compares `Higher draw` with the current intent, `Standard sensor`. Read `budget` under **Engineering results**. With 0.04 W of controller loss, three sensors at 1.65 W need 4.99 W. At 1.70 W they need 5.14 W and exceed the limit.
3. In **Proposals**, read the observation under **Owner decision** and choose **Choose as Intent…**. Confirm that the concern stays open and give a reason. ETRA returns to **Decision** and shows the new intent. Choose **Undo Decision** in the toolbar to restore the earlier one. **History** keeps both entries.

For a simple trial, choose **Copy an existing project**. Select files from a disposable source. Keep the history folder and working copy separate. Edit only the working copy in your own tools. Finish saving, then choose **Save and Refresh** under **Working copies**. ETRA leaves the source in place. For a test restore and an explicit choice of authority, use the [migration workflow](migration/README.md) instead.

In 0.3.0, open **Engineering** and choose a save. Search **Summary** for a part or issue. Follow **Records** and **Dependencies** to the source. Set **Compare from** to an earlier save, then check **Impact** and **Gaps**. Imported `.engtrace/` approvals stay historical. Calculations need a [model in `etra.json`](service/docs/engineering.md) at the root of the saved files.

You make each decision. Choosing an intent sets a direction for further work. A local release records that the retained files passed a file check. It sends nothing and gives no approval to manufacture or operate a design.

Follow the [Mac test plan](docs/testing.md#mac-trial). For scripts and Linux, use the [`etrad` guide](service/README.md).

## Managed T3

The [managed setup](integrations/t3/setup/README.md) builds a separate, patched T3 Code server and web client on macOS. Bind an exact checkpoint, then launch with a local GGUF model or a trusted local Responses endpoint. Use the **ETRA** project in that installation. Your usual T3 installation and its conversations stay separate.

Ask a question in a normal Codex turn. The bridge prepares a working copy and supplies a short brief from saved files and decisions. Check the save receipt and exclusions after the turn. A new independent conversation starts at the bound checkpoint. A local T3 child gets a copy of the parent's latest files on disk. Processes within one turn share its copy. A save leaves your intent unchanged.

Use the conversation terminal for direct edits. It can write even during a read-only provider turn. The [managed server](integrations/t3/README.md#write-limits) disables the file editor, Git worktrees and file rewind. Run [native calculations](qualification/native/README.md) only within the assigned worker. Populated-board KiCad DRC is [unsupported in this sandbox](integrations/t3/isolation/README.md#check-the-boundary).

Use the [walkthrough](docs/testing.md#managed-t3) to compare the saved edit in the Mac app. If a save fails, keep the folder, stop surviving writers, correct the cause and resume the same conversation. [Recovery](integrations/t3/bridge/README.md#recovery) can restore only retained bytes. Closing a terminal alone does not save its edits.

## Workshop and builds

In **Bill and stock**, select a saved plan and choose a separate stock store. Compare fitted demand, free stock and pending orders. For several projects, choose **Add Project** and **Calculate Combined Bill**. The [combined bill](service/docs/library.md#combined-bill) counts free stock once and rounds uncovered demand to packs. Check for omitted orders and confirm [receipts](service/docs/library.md#orders-and-receipts). A delivery notice adds no stock.

For a [provisional budget](mac/README.md#workshop), use manual amounts or include one subtotal. Enter each payment, commitment and extra cost once. An incomplete bill or unknown cost leaves the balance unknown. The app clears the estimate when you leave the page.

In **Builds**, select a [recorded batch](service/docs/manufacturing.md) and a serial number. Compare each position with its pinned plan. Review the affected checks after a substitution or rework. Recording a part does not consume stock. ETRA cannot verify what someone installed or order parts for you.

## Back up and recover

In **Decision**, choose **Back Up Project…** and select a new folder, preferably on another disk. Test the backup before you rely on it. Choose **Restore a Backup…** on the start screen and restore it to another new folder. The restored project keeps its proposals, decisions and observations. Working copies and agent permissions stay disconnected. To continue, open **Proposals** and choose **Start Alternative…**.

ETRA has no automatic backup. Check each writer's latest receipt first. The app skips automatic capture of T3 writers. A project backup omits unsaved edits, the T3 installation and registry, the migration session and any separate stock store. Keep those separately. Follow the [recovery guide](service/docs/recovery.md) and [upgrade checks](docs/install.md#update-and-recover) before resuming.

## Work with agents

An agent is optional. For a bounded assignment outside managed T3, use the [agent host](agents/README.md). You set the goal and delegate a question with limits. The agent returns a result or proposed files, and you decide what to use.

- **Offline handoff.** The [host command](agents/README.md#external-and-offline-handoff) writes a folder with a brief and the permitted files. The agent leaves a `result.json` there.
- **Connected agent.** The same folder contains an MCP configuration with tools for that one assignment.
- **Isolated commands.** The [worker](worker/README.md) runs a command on a saved copy in a new Linux VM. You or the host start it, not the agent. It needs Apple silicon and Lima 2.x.

Give an agent the handoff folder or the MCP tools. Do not give it the project folder. Disable the shell, file and web tools of a connected agent. An agent with a shell under your user account can act as the owner. See the [instructions for agents](docs/agent-guidance.md).

## Compatibility and upgrades

`etra` and `etrad` keep separate histories. Copying Git records into a service project preserves selected evidence. It does not synchronize the histories.

| | `etra` | ETRA for Mac and `etrad` |
| --- | --- | --- |
| Purpose | Trace recorded links and verify releases | Save proposals, owner decisions and agent work |
| Data | JSON records in `.engtrace/`, committed to Git | A private project folder with a database and file copies |
| Needs Git | For history, releases and verification | No |
| First version | 0.1.0 | 0.2.0 |

Git projects from 0.1.0 need no migration. Continue to use `etra` in those repositories. Install each version [in its own directory](docs/install.md#use-the-same-binaries-in-several-repositories) and keep both until your project checks pass.

Do not downgrade a project in place. Older services can miss newer records, including orders. To go back, retain any newer work and restore the earlier backup into a fresh folder with the version that wrote it.

## Use etra in a Git repository

`etra` is a local CLI for engineers and coding agents. It follows the links you record between design files, requirements, decisions and test results. Commit the JSON files in `.engtrace/` with your design in Git. The directory [keeps its earlier name](docs/install.md#move-from-engtrace) so that existing projects and releases still work. Explore the evidence in an [offline report](docs/report.md).

<p>
  <picture>
    <source media="(max-width: 575px), (min-width: 768px) and (max-width: 899px)" srcset="docs/reader-fit-mobile.png">
    <source media="(max-width: 1199px)" srcset="docs/reader-fit-tablet.png">
    <img src="docs/reader-fit.png" alt="The report flags fit-run@1 for the posts and cover after the mounting dimensions change. The electrical check ratio-run@1 still passes.">
  </picture>
</p>

Which tests do you repeat when a mounting hole gets smaller? The cover and carrier share a mounting interface. Repeat their fit check together. The voltage divider does not depend on that interface, so its result still applies.

The cover needs at least **0.10 mm of radial clearance** on each post. At the worst tolerance limits, a 3.4 mm hole leaves only 0.07 mm. A 3.5 mm hole passes with 0.12 mm. [Reproduce both trials](docs/fit-change.md).

### Try a complete project

Start in the clone or extracted archive with `etra` on your `PATH`. The [example generator](examples/create.py) uses Python 3.11 or later. It copies synthetic files into a new directory and runs the fit and divider calculations. The CLI itself needs no Python, server or database setup.

```sh
work=$(mktemp -d "${TMPDIR:-/tmp}/etra.XXXXXXXX") &&
python3 examples/create.py reader "$work/reader" &&
cd "$work/reader" &&
etra report kit@1 --output "$work/reader.html"
```

Open the file shown in `data.path`. In **Review**, select **Locate two opposed posts**. The project starts with 3.6 mm holes and a passing fit check. The suffix `@1` means revision 1.

Use the same shell to trace the mounting dimensions before you change them.

```sh
etra why mount --config kit@1
etra impact mount --config kit@1
etra matrix kit@1
```

`why` finds the clearance requirement. `impact` lists the designs and tests that use the dimensions. In the matrix, `carrier@1` and `cover@1` share one passing result, `fit-run@1`. [Change the hole diameter](docs/fit-change.md#try-a-smaller-hole) to reproduce the warning above.

### Give an agent a task

Start the agent in the fresh reader directory with `etra` on its path. Point it to the [project instructions](docs/agent-guidance.md). The project carries the design history, so a new agent can start with one sentence.

> Can we reduce the cover holes to 3.4 mm, and which checks would we need to repeat?

Try the [read-only briefing](docs/context.md) yourself. It uses the same records as the report.

```sh
etra find cover hole
etra context cover --config kit@1
```

Check the clearance limit, both sides of the fit and the exact test result. Add `--evidence-details` to see the observations and commands. These can contain private data. Use `--cost` for the relevant bill lines and order quantities. After editing a shared input, [preview which records need new pins](docs/fit-change.md#limits-of-repin).

Run `etra schema` to list record kinds and `etra schema interface` for the [fields and link targets](docs/records.md).

Commands normally return JSON with `ok`, `data`, `diagnostics` and `format`. Use `etra --compact check` for one line of JSON. Check the exit status even when data is present. Exit 0 means success, 1 means findings and 2 means invalid input or an operation that could not finish.

### Start in an existing project

Start with [`etra scan`](docs/integration.md#look-before-initialization). It suggests owners, links and gaps without changing files. Choose the files to track with [`etra init`](docs/integration.md#choose-a-boundary). It leaves existing files unregistered. [Record one change](docs/records.md#make-one-change) as a draft. A reviewed proposal remains an option until a configuration selects it through a decision.

- [Trace a C function without Python](docs/first-project.md). Test all 4,096 input codes, commit a release and verify it after the code changes.
- [Inspect an electronic position](docs/records.md#inspect-an-electronic-position). Run `etra why circuit:R1 --config kit` in the reader to see why two 10 kΩ resistors have different roles.
- [Adopt one part of a design](docs/integration.md). Choose which files to track, review drafts and protect earlier revisions in CI. See [project size and shared work](docs/scale.md) for larger repositories.
- [Coordinate parallel changes](docs/integration.md#parallel-work). Share plans before editing files. Use `etra work --with BRANCH` to find overlapping changes and checks to repeat together.
- [Challenge a requirement](docs/reasoning.md). Check whether a material inspection can support a claim about stiffness. Trace the decision to its options, calculations and tests.
- [Inspect local activity](docs/activity.md). Find a failed check and its next comparable run. Activity stays outside Git. Set `ETRA_LOG=off` to disable it.

<details>
<summary>Optional checks with KiCad, build123d and Clang</summary>

Add `--native` when you create a new reader to compare a fresh [KiCad 10 export](examples/kicad/README.md), check the schematic and board, and compare the STEP solids with their generator. Put `kicad-cli` on your `PATH` and install build123d in the active Python environment. The board uses synthetic pads and allows missing footprint library warnings. It is unsuitable for fabrication.

For the firmware example, run `python3 examples/create.py firmware DESTINATION` from the clone or archive with a host C compiler. Add `--native` to compile a Cortex-M0 object with Clang. It does not flash a device.

</details>

## Build from source

Start at the root of the reviewed 0.3.0 source. Use Rust 1.88 or later and a C compiler on Linux or macOS. Use Git for the Git CLI. These commands keep the build in the source tree and set paths for this shell.

```sh
export ETRA_ROOT="$(pwd -P)" &&
cargo build --release --locked --target-dir target &&
cargo build --release --locked --manifest-path service/Cargo.toml --target-dir "$ETRA_ROOT/target" &&
export PATH="$ETRA_ROOT/target/release:$PATH" &&
export ETRAD_BIN="$ETRA_ROOT/target/release/etrad" &&
etra --version &&
etrad --version
```

On macOS 14 or later with Xcode tools and a Swift 6 compiler, build and open the app from the same directory. The output directory must not already contain `ETRA.app`.

```sh
bash mac/build.sh build "$ETRAD_BIN" &&
codesign --verify --deep --strict build/ETRA.app &&
open build/ETRA.app
```

You can also [install a specific source revision](docs/install.md#install-from-source).

## Limits

These limits apply to ETRA for Mac and `etrad`.

- **Owner access is advisory.** Anyone with an unrestricted shell that can open the store and run `etrad` can act as the owner. Managed T3 uses a [macOS sandbox](docs/specification/architecture.md#trust-on-a-personal-computer) for its Codex process and terminal. The server, bridge, model endpoint, host tools and external editors remain trusted. A local endpoint can see project context. Check where it sends and stores data.
- **Stored files are not encrypted.** The project folder and its backups contain complete copies of the files you selected, including any secrets in them. Saved versions stay after you delete a file from the working copy. ETRA has no command to remove one version.
- **One operation at a time per store.** Use separate local working copies for concurrent writers. Keep stores off network drives and cloud sync services.
- **File checks prove file integrity only.** Engineering results depend on the inputs you declare. No result gives credit for a physical test.

These limits apply to `etra`.

A check can miss dependencies you did not record and files outside the declared scope. It cannot authenticate a reviewer or establish that hardware works. Read commands do not execute project code. Inspect commands before using `etra run` and keep secrets out of arguments and captured output.

A [release](docs/integration.md#freeze-and-recover) fixes one configuration at a Git commit. Verification reads the original Git data without rerunning tests. Release inputs must match regular Git blobs byte for byte. Git LFS pointers and filters that change the bytes are unsupported.

[Test ETRA](docs/testing.md) · [`etrad` guide](service/README.md) · [Engineering checks](service/docs/engineering.md) · [MIT License](LICENSE)
