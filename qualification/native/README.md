# Run a calculation in a writer's copy

Run [run.py](run.py) **inside the assigned worker** at the root of its copy.
The worker must already have the tool and its libraries. In an isolated T3
terminal, use the installed helper at `$ETRA_NATIVE_RUN`. For a separate
worker, set that variable to the helper from the trusted ETRA package.
The helper uses Python 3.9 or later and the standard library. It has no
store argument.

Save the starting files first. Stop other writers in this copy until the
result is saved. Review the command, scripts and inputs before you run them.
The helper is not a sandbox. The command has the worker's permissions. Do
not run project commands as the owner or give a worker the owner store.
The service never launches a tool when it reads a file or a run record.

## Calculate a limit

Suppose a reset model reads `leak.uA` and writes `limit.ohm`. In this synthetic
example the available voltage is 1.2 V. With 100 µA of leakage, the upper
bound is 1.2 V / 0.0001 A = 12,000 Ω. The [portable test](test_native.py)
creates these files in a disposable copy.

```sh
py=$(command -v python3)
"$py" -I "$ETRA_NATIVE_RUN" reset-1 \
    --tool "$("$py" --version)" --method 'Rmax = headroom / leakage' \
    --defaults '1.2 V headroom' --limits 'Idle only. Ignore transients.' \
    --input solve.py --input leak.uA --output limit.ohm \
    -- "$py" -I solve.py
cat reports/reset-1/files/limit.ohm
```

Supply one `--input` for each source, configuration, local library, defaults
file and upstream result. Supply one `--output` for each file to keep. Use
distinct relative paths to regular files without links. For a tool command,
give an absolute executable after `--` and separate arguments. The helper
does not read commands from the project. Omit credentials from the arguments
and logs. ETRA retains both.

The command runs in a temporary directory with copies of the declared
inputs at their original relative paths. It gets an empty home, a separate
KiCad configuration, a temporary directory, the C locale and a search path
with the tool directory and system defaults. It gets no stdin. Set
`--seconds` to change the 120 second timeout. A first CAD import can take
several minutes. Allow more time for it, for example `--seconds 360`. Use
the worker to limit memory and disk space. Only the selected outputs and
both logs survive cleanup.

Each name creates a new `reports/NAME/` directory. The helper refuses to
reuse it. It writes the following files.

* `run.json` contains an [etra.native/1 record](../../service/docs/native.md#attach-existing-run-or-assembly-records).
  It records the arguments, executable hash, environment, tool label, method,
  defaults, limits, timeout, status, diagnostics and file hashes.
* `files/` holds the selected outputs. A previous edit at the original output
  path stays intact. A later job can specify `--input reports/reset-1/files/limit.ohm`.
* `stdout.log` and `stderr.log` keep the tool's output even after an error.

A zero exit from the helper means `exited`. The process returned zero, the
declared outputs were present and the input hashes still matched. Check
the diagnostics, warnings and convergence yourself. A `failed`, `timeout` or
`unavailable` run can have partial results. A missing record means that the
attempt is incomplete. Keep it separate and use a new name to retry.
The tool label is supplied by the caller. The helper cannot identify every
actual read, system library, hidden default or source of nondeterminism.

## Choose a native tool

Use the same command form with the options below. Each tool must be
available to that worker. The [opt-in tests](test_native.py) give complete
commands for these jobs.

| Job | Inputs and options | Result to inspect |
| --- | --- | --- |
| Python, custom solver or ngspice | Use the default `simulation` kind. Include the model, settings and included decks. Run ngspice with `-n -b` on a deck that writes the trace. | Check the raw values, units and convergence. |
| Firmware or SystemVerilog | Add `--kind build --target 'Cortex-M0 object'` or `--kind build --target 'generic RTL'`. Include the headers, target settings and sources. | Inspect the object or Yosys netlist. A build gives no deployment credit. |
| KiCad | Include the project, schematic, board and relevant libraries. Run ERC and DRC separately. For STEP, add `--kind export --units mm --frame 'top left at 102,96'` and match the actual export origin. | Inspect the rule reports, parity and STEP contents. A bare board omits components. |
| Parametric CAD | Include the editable generator, parameters and upstream STEP. Set `--kind export`, `--units` and `--frame` for the new part. | Read the new STEP in a separate job. Check geometry against the intended frame. |

In a restricted worker, YoWASP Yosys can fail when it tries to open parent
directories. Map only the staged files to `/work`. This example assumes a
private installation of YoWASP Yosys 0.71 in the worker's `$HOME/venv`.
With this command the executable hash identifies `env`. Pin the YoWASP
package separately if you need to repeat the run.

```sh
python3 -I "$ETRA_NATIVE_RUN" rtl-1 --kind build --target 'generic RTL' \
    --tool 'YoWASP Yosys 0.71' --method 'Prepare top module gate' \
    --limits 'No technology mapping or timing check' \
    --input gate.sv --output netlist.json \
    -- /usr/bin/env YOWASP_MOUNT=/work=. "$HOME/venv/bin/yowasp-yosys" \
    -p 'read_verilog -sv /work/gate.sv; prep -top gate; write_json /work/netlist.json'
```

For example, export the bare board from the synthetic KiCad fixture.

```sh
kicad=$(command -v kicad-cli || echo /Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli)
python3 -I "$ETRA_NATIVE_RUN" pcb-1 --kind export --units mm \
    --frame 'Top left at 102,96 mm in board coordinates' \
    --tool "KiCad $("$kicad" version)" --method 'Board STEP export' \
    --limits 'Bare board only' --input sense_divider.kicad_pro \
    --input sense_divider.kicad_pcb --output board.step \
    -- "$kicad" pcb export step --board-only --user-origin 102x96mm \
    -o board.step sense_divider.kicad_pcb
```

In the macOS T3 worker, KiCad 10.0.0 could run ERC and export a bare board.
DRC aborted on the synthetic divider board. It requested window services
inside the restricted process. Keep a missing DRC report unresolved.
To repeat DRC, select a worker with a working headless installation.
The [Linux VM worker](../../worker/README.md#tool-images) can accept
`--script qualification/native/run.py` followed by `--` and the job arguments.
Use tool paths from that image. Check both the worker receipt and `run.json`.

## Check the saved result and its consumers

In T3, wait for the capture receipt. Outside T3, the trusted host can use
[`native.rescan`](../../service/docs/native.md) for a managed writer. Check
`saved`, `excluded`, `missing` and `gaps`. A partial save can retain a run with
a stale binding. An excluded file is outside the result. Inspect the saved
checkpoint before relying on any output. From the owner side, compare it
with the last checked checkpoint. Substitute their UUIDs and the store path.

```sh
echo '{"op":"native.inspect","checkpoint":"NEW","previous":"CHECKED"}' |
    etrad api STORE |
    jq '{runs:[.facts[] | select(.declaration) | {path,status,bindings,gaps}],
         impact,missing,gaps}'
```

A binding with `matches: false` identifies a changed or missing file. Follow
`impact` from each change to its consumers. A downstream file can still
match its hash after a premise changed. Recheck the chain before reuse.
Raw simulation results are generated outputs. Raw instrument readings are
inputs to their observation records. Neither grants physical credit.

To use an estimate in a budget, follow the
[engineering model contract](../../service/docs/engineering.md).
Use the resolved project paths and hashes in `bindings`. Pin the model
sources and defaults in `methods`, and the run record and results in
`runs`. Bind ports to quantities with the correct units and mode. Record
unobserved dependencies in `gaps`. Check the method and result before
recording `converged` and the initial `basis_sha256`. Never refresh the basis
of a stale run. For the reset example, changing the leakage to 150 µA makes
the 10 kΩ check unresolved. A fresh calculation gives 8 kΩ.

## Rehearse on disposable copies

From the unpacked release, use Python 3.11 or later. In a checkout, first
build the service and set `ETRAD_BIN` to its absolute path.

```sh
python3 -B qualification/native/test_native.py
python3 -B qualification/native/test_native.py --tools
```

The first command needs only Python and `etrad`. The second also requires
KiCad 10, CadQuery in the same interpreter, ngspice, Clang with ARM support
and Yosys or YoWASP Yosys. Put the executables on `PATH`. It upgrades a copy
of the synthetic board, checks the schematic and board, and generates a
25 mm by 18 mm plate from the board export. Moving a hole affects the plate
check and DRC. The schematic-only ERC stays outside the impact. A change to
RTL leaves the firmware object and simulated divider outside the impact.
These tests use local executables on synthetic data. They do not verify
tool availability inside a particular T3 worker or physical performance.
