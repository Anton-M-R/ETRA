# Engineering Trace

Engineering Trace is a local Rust CLI for engineers and agents who share a design in Git. Trace a resistor to its function and design decision. Find both sides of a mechanical fit after a dimension changes. Check which evidence still applies to one exact configuration. Use the same data in an [offline browser report](docs/report.md).

Each revision is a JSON file in `.engtrace/`. Commit these files with the design. The CLI rebuilds its index in memory on each command. It needs no server, database setup or Python runtime. A reviewed proposal remains an option until a configuration selects it. A release freezes one configuration at a specific Git commit.

## Install

For a tagged version, use the [binary installation and update guide](docs/install.md). Check [Releases](https://github.com/Anton-M-R/engineering-trace/releases) for available archives. Each archive includes the matching examples and documentation. Use a source build for development or when a matching binary is unavailable.

### Build from source

Use Rust 1.88 or later and Git on Linux or macOS. From a clone of this repository, run the following commands.

```sh
cargo install --locked --path .
engtrace --version
engtrace schema
```

Cargo installs the executable in its bin directory. Put that directory on your PATH. You can also build with `cargo build --release --locked` and copy `target/release/engtrace` to a directory on your PATH. Keep Git available for checks against a base commit, releases and verification.

To install the same revision on another machine, set `REVIEWED_SHA` to the full Git commit ID you reviewed. This command works outside a checkout.

```sh
cargo install --locked --git https://github.com/Anton-M-R/engineering-trace --rev "$REVIEWED_SHA" engtrace
```

Follow [a first project without Python](docs/first-project.md) to trace an existing C function, run its tests, release the inputs, revise the design and recover the baseline in a second clone.

Use the [record and query guide](docs/records.md) for field choices, native bindings, substitution limits, board reuse and the difference between a planned BOM and a physical build.

## Try a complete project

The optional example generator uses Python 3.11 or later. Run it from the extracted archive or the repository. It creates a new directory, copies synthetic inputs and calls the installed CLI. It leaves Git setup to you.

```sh
work=$(mktemp -d)
python3 examples/create.py reader "$work/reader"
cd "$work/reader"
engtrace why circuit:R1 --config kit
engtrace impact mechanical/interface.json --config kit
engtrace review kit
engtrace matrix kit
engtrace bom kit
engtrace check --config kit@1
engtrace graph --config kit --dot > "$work/kit.dot"
engtrace report kit --activity --output "$work/reader.html"
printf 'Open this file in a browser: %s\n' "$work/reader.html"
```

Open `reader.html` directly in a browser. Choose **BOM** and select R1. Follow the link to R2, or press `/` to find a net, record or file. **Review** shows blockers and the verification matrix. **Activity** summarizes recent local attempts when you include `--activity`. Choose **Snapshot** for the exact revision and refresh command. See the [report guide](docs/report.md) for incomplete projects, stock and builds.

R1 and R2 have the same nominal value. The KiCad netlist gives them different roles and pin connections. The positions share a calculation and a working range. The BOM keeps each path when it totals the order quantity.

Use a Git identity that can commit in this disposable project.

```sh
git init -q
git add .
git commit -qm "Record bench inputs"
engtrace release bench kit@1
git add .engtrace/releases/bench.json
git commit -qm "Freeze the bench configuration"
engtrace verify bench
engtrace bom --release bench
```

Edit the pitch in `mechanical/interface.json`. Run `engtrace check --config kit` again. The fit and both mechanical designs need review. The electrical design has no dependency on that dimension. The old release still verifies from Git.

For a complete change in a fresh example, [try a smaller hole](docs/fit-change.md). Use `repin` to draft several consumers at once. Keep the failed trial and check the revised fit.

For a separate firmware project, run `python3 examples/create.py firmware DESTINATION` from the clone. The example uses a host C compiler to check all 4,096 input codes. Add `--native` to compile a Cortex-M0 object with Clang. It does not flash a device.

For native checks on the reader, add `--native` when you create it. Install build123d in the active Python environment and put [KiCad 10](examples/kicad/README.md) on your PATH. The checks compare a new export, run scoped ERC, DRC and schematic parity checks, and compare STEP solids with their generator. The board uses synthetic pad geometry. The example allows missing footprint library warnings. It is not a fabrication design.

## Start in an existing project

For an agent-assisted project, adapt the [optional instructions for AGENTS.md](docs/agent-guidance.md). The CLI leaves your instructions and Git hooks alone.

See [project size and shared work](docs/scale.md) for a reproducible 20,338-record example, a partial machine adoption and the limits of shared stock across projects.

Select the paths that matter. Run from the project root or use `engtrace --root PATH`.

```sh
engtrace init --name fixture --control 'hardware/**' --control 'mechanical/**' --ignore '**/.DS_Store'
engtrace check || test "$?" -eq 1
engtrace schema need
engtrace save - <<'JSON'
{"id":"align","kind":"need","title":"Locate the two plates","origin":"Fixture brief"}
JSON
engtrace edit align
```

Initialization leaves existing work unregistered. The first check exits 1 and reports empty coverage and any unowned files. Start with one affected path. Use `save FILE` for JSON or `save -` for standard input. Add `--dry-run` to validate without writing. Use `--reviewed-by NAME` only after review. The default is a draft.

For an update, use the `data` object from `edit`. Keep its `base` field. A competing writer cannot overwrite that revision. Pin each input as `id@revision`. Use `history ID` and `diff ID@1 ID@2` to inspect changes. Commit `.engtrace/` with the native files.

To review unchanged drafts, use `engtrace approve align@1 --reviewed-by NAME`. You can give several exact pins in one command. It adds one review file and keeps the original revision numbers, file hashes and test runs. Check each pin before including it. Approval does not select a proposal or release a design.

For a title correction on a reviewed requirement with a complete acceptance check, use `save FILE --reviewed-by NAME --clarification REASON`. The reviewer must confirm that the meaning stays the same. The command rejects other changes. Existing consumers keep their exact pins. Queries and new manifests show the correction separately.

## Review the need

A reviewed `need` sets the scope of the whole project. A derived requirement can follow a parent need, a selected concept or an interface. Record where it came from. Each configuration must account for the reviewed project needs and the requirements derived from its design. If one applies only to another variant, use the configuration's `exclude` map to link that exact pin to an explanation. Inspect `review` for unallocated needs.

For a selected decision, use `assessment` to record what fails `without` the design, whether `existing` work suffices and whether a `simpler` choice could remove the need. These fields are optional on requirements. The tool checks that the decision contains answers. The reviewer judges them. Use native role fields and shared explanations for routine details.

## Automate the checks

See [integration and recovery](docs/integration.md) for a protected job, incremental adoption and Git conflict handling.

| Command | Scope |
| --- | --- |
| `engtrace check` | Check working revisions and discover unowned controlled files. Drafts are allowed. |
| `engtrace check --incremental --base COMMIT` | Defer only unchanged legacy gaps during adoption. Report them in `deferred`. |
| `engtrace check --config kit@1 --base COMMIT` | Check a selected configuration and protect prior records and policy against a trusted Git commit. |
| `engtrace release first kit@1` | Check the selection and its committed inputs. Write a new manifest for you to commit. |
| `engtrace verify first` | Rebuild the manifest from its source commit. A shallow clone may need more history. |

Commands return JSON with `format`, `ok`, `data` and `diagnostics`. Use `engtrace --compact check` for a single line of JSON. Exit 0 means the request succeeded. Exit 1 indicates findings. Exit 2 indicates bad input or an operation that could not complete. Help, version and successful `graph --dot` output are plain text. Use `engtrace --help` for commands and `engtrace schema` for record fields.

Check the exit status even when `data` is present. For example, an earlier release can have a reproducible bill and a failed measurement that still needs attention. Use `engtrace review kit` to inspect the selection. See [repeat tests](docs/records.md#record-evidence) for the use of `--retest` across variants.

## Inspect a work session

Run `engtrace activity --summary --since 4h` for counts by operation, outcome and actor. Omit `--summary` to inspect the timeline. Use `engtrace activity --findings --status open` for outstanding failures. Set `ENGTRACE_ACTOR` to a short label for an agent or person. See [local activity](docs/activity.md) for file changes, decision links, comparable reruns and optional output capture. Activity stays outside Git. Set `ENGTRACE_LOG=off` to disable it.

## Limits

A trace check finds inconsistencies in recorded work. It cannot prove that a requirement is necessary, that a named reviewer approved it or that hardware works. Inspect the rationale, assumptions, conditions and actual results. Git permissions and independent review protect the policy and history. Use a protected integration job with a trusted installation of the tool. Files outside declared coverage and dependencies that nobody recorded can escape detection.

Read commands do not execute project code. Only `run` launches a command supplied by the caller. Inspect it first. Its exit status is only as meaningful as the command. Keep secrets out of the recorded arguments and optional captured output. Release inputs must match regular Git blobs byte for byte. Git LFS pointers and filters that change the bytes are unsupported.

## Development

Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`. The standard Rust suite uses Git, a POSIX shell and a host C compiler. It runs the CLI in temporary projects without Python. See [testing](docs/testing.md) for installed binaries, historical releases and optional integrations with the example generator, KiCad, build123d and Clang.

## License

Engineering Trace is available under the [MIT License](LICENSE).
