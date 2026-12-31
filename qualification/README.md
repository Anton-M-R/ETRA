# Try ETRA with a light gate

Open a terminal in the unpacked ETRA 0.2 directory. Use Python 3.11 or later.
The rehearsal creates a temporary project and removes it when the run ends.
It needs no account, network access or CAD application.

```sh
python3 qualification/journey.py
```

The goal is a 6 mm slot with its upper edge at 37 mm. The rehearsal compares
two edits to the same drawing. Keeping the center at 31 mm puts the edge at
31 + 3 = 34 mm. Moving the center to 34 mm puts it at 34 + 3 = 37 mm.

Watch which version stays selected after a report arrives. ETRA should refuse
the outdated choice and flag only the shifted slot's check. The rehearsal
then restores that version and compares every file with the saved input.
An `OK` means these software checks passed. The optical trigger still needs
a physical test.

## Run all five cases

```sh
python3 qualification/journey.py --full
```

The full run includes the light gate. Each case uses a new store. A failed
check names the case and exits with a nonzero status. Keep the output if you
need to investigate a failure.

| Case | Expected result |
| --- | --- |
| Owner (V02, V10, V26) | A rescan finds both edits. The slot affects the beam and trigger. The finish stays outside the impact. |
| Handoff (V02, V23, V26) | A changed goal makes the first answer late. The next offline worker sees that answer and a newer draft. Its files stay on the assigned base. A restored copy has no live assignment or attached working copy. |
| Plate (V02, V11) | A pin moves from local x = 59 − 14 = 45 mm to 54 − 14 = 40 mm. The export stays unchanged. Removing the datum leaves the check unresolved. A new datum gives 54 − 9 = 45 mm. The interrupted edit remains recoverable. |
| Carrier (V03) | The alternatives weigh 42 + 25 = 67 g and 28 + 46 = 74 g. Combining both changes gives 88 g, above the 80 g limit. Both merge orders expose the same conflicts. Undo retains the observation. |
| Recovery (V20, V23) | Replaying a choice records it once. A changed retry fails. A later observation challenges a local source review. With the original store offline, a missing object blocks restore. Replacing it recovers the exact backup cutoff. |

These are synthetic software cases. ETRA evaluates the quantities and links
declared in `etra.json`. The rehearsal writes the drawing inputs and never
executes them. It uses the real [offline host](../agents/README.md) with
scripted answers. It does not test a live provider, worker isolation, CAD
rendering, physical behavior, upgrades or recovery on a second machine.

## Run from a source checkout

From the repository root, build the local service and choose it explicitly.
The same variable can point to an installed executable. Unset `ETRAD_BIN`
to use the executable next to the unpacked `qualification/` directory.

```sh
cargo build --locked --manifest-path service/Cargo.toml
ETRAD_BIN="${CARGO_TARGET_DIR:-$PWD/service/target}/debug/etrad" python3 qualification/journey.py --full
```
