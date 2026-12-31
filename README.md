# ETRA

**Which tests do you repeat when a mounting hole gets smaller?**

In the example reader, the cover and carrier share a mounting interface. Repeat their fit check together. The voltage divider does not depend on that interface, so its result still applies.

`etra` is a local CLI for engineers and coding agents. It follows the links you record between design files, requirements, decisions and test results. Commit the JSON files in `.engtrace/` with your design in Git. The directory [keeps its earlier name](docs/install.md#move-from-engtrace) so that existing projects and releases still work. Explore the evidence in an [offline report](docs/report.md).

[Install](#install) · [Build](#build-from-source) · [Try the reader](#try-a-complete-project) · [Agent task](#give-an-agent-a-task)

<p>
  <picture>
    <source media="(max-width: 575px), (min-width: 768px) and (max-width: 899px)" srcset="docs/reader-fit-mobile.png">
    <source media="(max-width: 1199px)" srcset="docs/reader-fit-tablet.png">
    <img src="docs/reader-fit.png" alt="The report flags fit-run@1 for the posts and cover after the mounting dimensions change. The electrical check ratio-run@1 still passes.">
  </picture>
</p>

The cover needs at least **0.10 mm of radial clearance** on each post. At the worst tolerance limits, a 3.4 mm hole leaves only 0.07 mm. A 3.5 mm hole passes with 0.12 mm. [Reproduce both trials](docs/fit-change.md).

## Install

ETRA 0.1.0 is a prerelease. Download it from the [v0.1.0 tag](https://github.com/Anton-M-R/ETRA/releases/tag/v0.1.0) for macOS or Linux on Arm64 or x86-64. There is no stable release yet. See [which version to use](docs/install.md#versions). Follow the [installation guide](docs/install.md) to check the system requirements, verify the archive against `SHA256SUMS` and put `etra` on your `PATH`. Each archive includes the examples below.

## Build from source

Use Git and Rust 1.88 or later on Linux or macOS. This keeps the build in the clone and adds it to `PATH` for the current shell.

```sh
git clone https://github.com/Anton-M-R/ETRA.git &&
cd ETRA &&
cargo build --release --locked --target-dir target &&
export PATH="$PWD/target/release:$PATH" &&
etra --version
```

You can also [install a specific source revision](docs/install.md#install-from-source).

## Try a complete project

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

## Give an agent a task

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

## Start in an existing project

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

## Limits

A check can miss dependencies you did not record and files outside the declared scope. It cannot authenticate a reviewer or establish that hardware works. Read commands do not execute project code. Inspect commands before using `etra run` and keep secrets out of arguments and captured output.

A [release](docs/integration.md#freeze-and-recover) fixes one configuration at a Git commit. Verification reads the original Git data without rerunning tests. Release inputs must match regular Git blobs byte for byte. Git LFS pointers and filters that change the bytes are unsupported.

## Testing the 0.2.0 development build

The standalone [`etrad` local draft history tool](https://github.com/Anton-M-R/ETRA/blob/main/service/README.md) in `service/` is built from source separately. It is not included in the 0.1.0 archives. Use it only with disposable scratch copies and a separate local store. It only saves drafts and has no protected approval channel or release operation.

[Development and tests](docs/testing.md) · [MIT License](LICENSE)
