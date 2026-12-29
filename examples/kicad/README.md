# KiCad netlist sample

This directory holds a synthetic KiCad 10 project and its netlist export. The tests for `engtrace.kicad.positions` read the export.

| File | Content |
| --- | --- |
| `sense_divider.kicad_sch` | The schematic. It is the source of the sample. |
| `sense_divider.kicad_pro` | The ERC settings of the project. |
| `sense_divider.xml` | The normalized `kicadxml` netlist export of the schematic. |

## Circuit

The circuit divides a battery voltage by two for an ADC input. R1 and R2 are both 10k. R1 is the high side of the divider and R2 is the low side, so the same value has two roles. The `Role` field records the role of each part. C1 filters the divided voltage. TP1 is a test point on the same net. H1 is a mounting hole without pins. It shows that a component without connections stays in the result.

The symbols are original and the schematic embeds them under the library name `demo`. The footprint fields name footprints from the KiCad standard libraries. No library data is in this directory. The project file turns off the two ERC checks that depend on installed libraries, `lib_symbol_issues` and `footprint_link_issues`. All other checks keep their default severity.

## Regeneration

Run these commands from the repository root. They need `kicad-cli` from KiCad 10 on the `PATH`. On macOS it is in `/Applications/KiCad/KiCad.app/Contents/MacOS`.

```sh
work=$(mktemp -d)
cp examples/kicad/sense_divider.kicad_sch examples/kicad/sense_divider.kicad_pro "$work"
(
  cd "$work"
  export KICAD_CONFIG_HOME="$work/config"
  kicad-cli sch erc --severity-all --exit-code-violations -o erc.rpt sense_divider.kicad_sch
  kicad-cli sch export netlist --format kicadxml -o export.xml sense_divider.kicad_sch
)
sed -E \
  -e 's|^    <source>.*/([^/]+)</source>$|    <source>\1</source>|' \
  -e 's|^    <date>.*</date>$|    <date>1970-01-01T00:00:00</date>|' \
  "$work/export.xml" > examples/kicad/sense_divider.xml
rm -r "$work"
```

The commands work on a disposable copy because KiCad writes local state files next to the project. `KICAD_CONFIG_HOME` keeps KiCad away from the user settings and makes the result independent of them. ERC must report 0 violations. Run KiCad from the directory of the schematic. KiCad writes the path that you give it into the `Sheetfile` property of each component.

## Normalization

KiCad writes two volatile values into each export. Both are direct children of `<design>` and have an indent of four spaces.

- `<source>` holds the absolute path of the schematic. The `sed` command keeps only the file name.
- `<date>` holds the export time. The `sed` command sets a fixed time.

The `sed` command changes nothing else. The `<source>` and `<date>` elements of the title block have a deeper indent, so they keep their values. A second regeneration must leave `git diff` empty. A change of the KiCad version can change the `<tool>` line and the layout of the export.

The UUIDs in the schematic are synthetic. Keep them when you edit the file by hand, because KiCad copies them into the `<tstamps>` elements of the export.

## Limits

The docstring of `engtrace/kicad.py` lists the limits of the reader. This sample has one sheet, one unit for each symbol and no design variants.
