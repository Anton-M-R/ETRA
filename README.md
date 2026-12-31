# ETRA

**Which tests do you repeat when a mounting hole gets smaller?**

In the example reader, the cover and carrier share a mounting interface. Repeat their fit check together. The voltage divider does not depend on that interface, so its result still applies.

ETRA keeps design proposals, the reasons for each choice and the evidence behind it on your own computer. Version 0.2.0 has two separate tools.

- **ETRA for Mac** saves versions of ordinary design files, compares alternatives and records your decisions. It includes the local service `etrad`. [Start here](#start-on-a-mac).
- **`etra`** is the earlier CLI. It follows the links you record between files, requirements and tests in a Git repository. [Use it with Git](#use-etra-in-a-git-repository).

**0.2.0 is a prerelease for practical testing.** Use copies of your projects and keep your normal backups. Version 1.0.0 is reserved until the project owner has validated ETRA in their own work.

[Product specification](docs/specification/README.md) · [Install](#install) · [Mac app](#start-on-a-mac) · [Recovery](#back-up-and-recover) · [Agents](#work-with-agents) · [Local trial](#unreleased-local-trial) · [Git CLI](#use-etra-in-a-git-repository) · [Limits](#limits)

## Install

Download the archive for your system from the [v0.2.0 tag](https://github.com/Anton-M-R/ETRA/releases/tag/v0.2.0). Follow the [installation guide](docs/install.md) to check the system requirements, verify the archive against `SHA256SUMS` and put `etra` and `etrad` on your `PATH`. The Mac archives also contain `ETRA.app`, which needs macOS 14 or later. The Linux archives contain both command line tools without an app.

The app has an ad-hoc signature and no Apple notarization. If macOS refuses to open it, [build it from source](#build-from-source).

## Start on a Mac

Open `ETRA.app`. You need no account, network connection, database setup or agent.

1. Choose **Try the sensor hub sample**, select a location and choose **Create Sample**. The sample asks whether three sensors can share a 5 W supply. All values are fictional.
2. Open **Proposals**. It compares `Higher draw` with the current intent, `Standard sensor`. Read `budget` under **Engineering results**. With 0.04 W of controller loss, three sensors at 1.65 W need 4.99 W. At 1.70 W they need 5.14 W and exceed the limit.
3. In **Proposals**, read the observation under **Owner decision** and choose **Choose as Intent…**. Confirm that the concern stays open and give a reason. ETRA returns to **Decision** and shows the new intent. Choose **Undo Decision** in the toolbar to restore the earlier one. **History** keeps both entries.

To try your own design, choose **Copy an existing project**. ETRA reads the source folder and lets you select the files to copy. It creates a history folder and a separate working copy. Edit only the working copy in your usual tools, finish saving, then choose **Save and Refresh** under **Working copies**. ETRA does not write to the source folder. You can include the `.engtrace/` files of an earlier project. ETRA keeps them as evidence and does not treat old approvals as your decision.

You make each decision. Choosing an intent sets a direction for further work. A local release records that the retained files passed a file check. It sends nothing and gives no approval to manufacture or operate a design.

Follow the [Mac test plan](docs/testing.md#try-020-on-your-mac) for a complete trial. For scripts and Linux, use the [`etrad` guide](service/README.md).

## Back up and recover

In **Decision**, choose **Back Up Project…** and select a new folder, preferably on another disk. Test the backup before you rely on it. Choose **Restore a Backup…** on the start screen and restore it to another new folder. The restored project keeps its proposals, decisions and observations. Working copies and agent permissions stay disconnected. To continue, open **Proposals** and choose **Start Alternative…**.

ETRA has no automatic backup. A working file is safe only after a successful refresh, and a backup covers only what was saved when you made it. See [recovery](service/docs/recovery.md) for verification, exchange between copies and merges.

## Work with agents

An agent is optional. You set the goal and delegate a question with limits. The agent returns a result or proposed files, and you decide what to use.

- **Offline handoff.** The [host command](agents/README.md#external-and-offline-handoff) writes a folder with a brief and the permitted files. The agent leaves a `result.json` there.
- **Connected agent.** The same folder contains an MCP configuration with tools for that one assignment.
- **Isolated commands.** The [worker](worker/README.md) runs a command on a saved copy in a new Linux VM. You or the host start it, not the agent. It needs Apple silicon and Lima 2.x.

Give an agent the handoff folder or the MCP tools. Do not give it the project folder. Disable the shell, file and web tools of a connected agent. An agent with a shell under your user account can act as the owner. See the [instructions for agents](docs/agent-guidance.md).

## Unreleased local trial

Build `etrad` from this checkout and use copies of your projects. The published 0.2.0 archives do not include these features.

Only the owner can [record what was installed on each unit](service/docs/manufacturing.md) and [enter orders and receipts](service/docs/library.md#orders-and-receipts). ETRA cannot verify an installation or detect an order you omit. Do not automate purchases or build approvals from these records.

The [T3 trial](integrations/t3/README.md) gives each conversation its own working copy. It requires a patched T3 server and the [ETRA bridge](integrations/t3/bridge/README.md).

## Compatibility and upgrades

`etra` and `etrad` keep separate data. Neither tool converts the other's projects.

| | `etra` | ETRA for Mac and `etrad` |
| --- | --- | --- |
| Purpose | Trace recorded links and verify releases | Save proposals, owner decisions and agent work |
| Data | JSON records in `.engtrace/`, committed to Git | A private project folder with a database and file copies |
| Needs Git | For history, releases and verification | No |
| First version | 0.1.0 | 0.2.0 |

Projects from 0.1.0 need no migration. Continue to use `etra` in the same repositories. Version 0.1.0 has no `etrad` data to upgrade. Install 0.2.0 [beside the earlier version](docs/install.md#use-the-same-binaries-in-several-repositories) and keep both until your project checks pass.

Do not downgrade a project in place. An `etrad` development build before 0.2.0 may open a 0.2.0 project without a warning, although it does not understand all the records. Back up before each update. To go back, restore the earlier backup into a new folder and open it with the version that wrote it.

## Use etra in a Git repository

`etra` is a local CLI for engineers and coding agents. It follows the links you record between design files, requirements, decisions and test results. Commit the JSON files in `.engtrace/` with your design in Git. The directory [keeps its earlier name](docs/install.md#move-from-engtrace) so that existing projects and releases still work. Explore the evidence in an [offline report](docs/report.md).

<p>
  <picture>
    <source media="(max-width: 575px), (min-width: 768px) and (max-width: 899px)" srcset="docs/reader-fit-mobile.png">
    <source media="(max-width: 1199px)" srcset="docs/reader-fit-tablet.png">
    <img src="docs/reader-fit.png" alt="The report flags fit-run@1 for the posts and cover after the mounting dimensions change. The electrical check ratio-run@1 still passes.">
  </picture>
</p>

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

Use Git and Rust 1.88 or later on Linux or macOS. `etrad` also needs a C compiler. This keeps the build in the clone and adds it to `PATH` for the current shell.

```sh
git clone https://github.com/Anton-M-R/ETRA.git &&
cd ETRA &&
cargo build --release --locked --target-dir target &&
cargo build --release --locked --manifest-path service/Cargo.toml --target-dir target &&
export PATH="$PWD/target/release:$PATH" &&
etra --version &&
etrad --version
```

On macOS 14 or later with the Xcode Command Line Tools, build and open the app from the same directory. The output directory must not already contain `ETRA.app`.

```sh
bash mac/build.sh build "$PWD/target/release/etrad" &&
open build/ETRA.app
```

You can also [install a specific source revision](docs/install.md#install-from-source).

## Limits

These limits apply to ETRA for Mac and `etrad`.

- **Access is advisory.** Anyone who can open the project folder and run `etrad` can act as the owner. There is no login.
- **Stored files are not encrypted.** The project folder and its backups contain complete copies of the files you selected, including any secrets in them. Saved versions stay after you delete a file from the working copy. ETRA has no command to remove one version.
- **One local writer.** Keep projects on a local disk. Do not use network drives or folders that a cloud service syncs.
- **File checks prove file integrity only.** Engineering results depend on the inputs you declare. No result gives credit for a physical test.

These limits apply to `etra`.

A check can miss dependencies you did not record and files outside the declared scope. It cannot authenticate a reviewer or establish that hardware works. Read commands do not execute project code. Inspect commands before using `etra run` and keep secrets out of arguments and captured output.

A [release](docs/integration.md#freeze-and-recover) fixes one configuration at a Git commit. Verification reads the original Git data without rerunning tests. Release inputs must match regular Git blobs byte for byte. Git LFS pointers and filters that change the bytes are unsupported.

[Test ETRA](docs/testing.md) · [`etrad` guide](service/README.md) · [Engineering checks](service/docs/engineering.md) · [MIT License](LICENSE)
