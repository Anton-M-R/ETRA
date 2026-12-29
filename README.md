# Engineering Trace

Engineering Trace is a local CLI for engineers and agents who share a design in Git. Ask why a position exists, what a source change affects, and which evidence supports a particular configuration. The CLI uses Python 3.11 or later. It has no runtime package dependencies or server.

A reviewed proposal is still an option. A configuration names the selected decisions, designs and evidence. A release records the exact source commit. A later checkout can reconstruct the trace and the installed bill of materials (BOM) from that commit.

## Try it in a new directory

Run these commands from a clone of this repository. The example creates synthetic data in a new directory. It does not initialize Git or change an existing project.

```sh
python3 -m venv .venv
. .venv/bin/activate
python -m pip install .
work=$(mktemp -d)
python examples/create.py reader "$work/reader"
cd "$work/reader"
engtrace why circuit:R1 --config kit
engtrace impact mechanical/interface.json --config kit
engtrace review kit
engtrace matrix kit
engtrace bom kit
engtrace check --config kit@1
```

R1 and R2 have the same nominal value. The netlist gives them different roles and pin connections. The two positions share a calculation and a permissible range. The BOM keeps both paths even when the purchase view groups them by part.

Edit the pitch in `mechanical/interface.json`. Run the check again. Both sides of the fit and the old evidence need review. The electrical design has no dependency on that dimension.

For a separate firmware project, run `python examples/create.py firmware DESTINATION` from the clone. The example uses a host C compiler to check all 4,096 input codes. Add `--native` to cross-compile a Cortex-M0 object with Clang. On the reader example, `--native` adds [KiCad 10](examples/kicad/README.md) and build123d checks. Install build123d in the active environment and put `kicad-cli` on the path first. The reader uses synthetic pad geometry. Its native check allows missing footprint library warnings.

## Use it in an existing project

Choose the source paths you intend to control. Run from the project root or use `engtrace --root PATH` before the command.

```sh
engtrace init --name fixture --control 'hardware/**' --control 'mechanical/**'
engtrace check
engtrace schema need
engtrace save - <<'JSON'
{"id":"align","kind":"need","title":"Locate the two plates","origin":"Fixture brief"}
JSON
engtrace edit align
```

Initialization leaves existing work unregistered. A check reports empty coverage, missing sources and unowned controlled files. Start with one affected path. Use `save FILE` for JSON or `save -` for standard input. Add `--dry-run` to validate without writing. The default state is draft. Use `--reviewed-by NAME` only after review.

For an update, use the `data` object from `edit`. Keep its `base` field. A competing writer cannot overwrite the revision. Pin each input as `id@revision`. Use `history ID` and `diff ID@1 ID@2` to inspect changes. Commit `.engtrace/` with the native files. The index is rebuilt on every read.

## Review the need

A requirement can follow a parent need, a selected concept or an interface. Record the source of the obligation. A reviewed requirement derived from the selected design needs an implementation. If it applies only to another variant, use the configuration's `exclude` map to link that exact requirement pin to an explanation.

For a selected decision, use `assessment` to record what fails `without` the design, whether `existing` work suffices and whether a `simpler` choice could remove the need. The same fields are available on requirements. The tool checks that the decision contains answers. The reviewer judges them. Use native role fields and shared explanations for routine details.

## Check and release

- `engtrace check` reports working changes and coverage. Drafts are allowed.
- `engtrace check --config kit@1 --base BASE_COMMIT` checks a selection and compares existing records and policy with a trusted Git commit. Use a protected integration job with a trusted installation of the tool.
- `engtrace release first kit@1` writes a baseline after checking the selection and its committed inputs. Commit the new file in `.engtrace/releases/`.
- `engtrace verify first` rebuilds the baseline from Git. `engtrace bom --release first` returns the frozen BOM. Keep the source commit reachable. A shallow clone may need more history.

Commands return JSON with `format`, `ok`, `data` and `diagnostics`. Exit 0 means the request succeeded. Exit 1 indicates findings. Exit 2 indicates bad input or an operation that could not complete. Use `engtrace --help` for the command list and `engtrace schema` for record fields.

## Limits

A trace check can detect inconsistencies in recorded work. It cannot prove that a requirement is necessary, that an engineer named in a record approved it, or that hardware works. Inspect the rationale, conditions, assumptions and actual results. Git permissions and independent review protect the policy and the history. Files outside declared coverage and dependencies that nobody recorded can escape detection.

Read commands do not execute project code. Only `run` launches a command supplied by the caller. Inspect it first. Command arguments are recorded. Keep secrets out of them. Release inputs must match regular Git blobs byte for byte. Filtered assets such as Git LFS objects need a different storage arrangement.

Run `python -m unittest discover -s tests -v` from this clone to exercise the CLI. The optional native integration test uses KiCad and build123d when both are available.

No project license has been selected.
