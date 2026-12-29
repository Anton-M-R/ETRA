"""Check the ideal unloaded divider. Optionally compare actual KiCad exports and run ERC and DRC."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from decimal import Decimal
from pathlib import Path

folder = Path("electrical")
name = "sense_divider"
netlist = ET.parse(folder / f"{name}.xml")


def bounds(ref):
    comp = netlist.find(f"components/comp[@ref='{ref}']")
    value = comp.findtext("value")
    if not value.endswith("k"):
        raise ValueError(f"{ref} must use kΩ notation in this fixture")
    resistance = Decimal(value[:-1]) * 1000
    tolerance = comp.findtext("fields/field[@name='Tolerance']")
    if not tolerance.endswith("%"):
        raise ValueError("Expected a percentage")
    delta = resistance * Decimal(tolerance[:-1]) / 100
    return resistance - delta, resistance + delta


a_min, a_max = bounds("R1")
b_min, b_max = bounds("R2")
low = b_min / (a_max + b_min)
high = b_max / (a_min + b_max)
print(f"Unloaded ratio: {low} to {high}")
if low < Decimal("0.495") or high > Decimal("0.505"):
    raise SystemExit("Outside the allowed interval")


def native(work):
    for suffix in ("kicad_pro", "kicad_sch", "kicad_pcb"):
        shutil.copy(folder / f"{name}.{suffix}", work)
    env = dict(os.environ, KICAD_CONFIG_HOME=str(work / "config"))

    def kicad(*args):
        subprocess.run(["kicad-cli", *args], env=env, cwd=work, check=True)

    kicad(
        "sch",
        "erc",
        "--severity-all",
        "--exit-code-violations",
        "-o",
        "erc.rpt",
        f"{name}.kicad_sch",
    )
    kicad("sch", "export", "netlist", "--format", "kicadxml", "-o", "new.xml", f"{name}.kicad_sch")
    fresh = ET.parse(work / "new.xml")
    for section in ("components", "nets"):
        if ET.tostring(fresh.find(section)) != ET.tostring(netlist.find(section)):
            raise SystemExit(f"Regenerate the netlist. The {section} differ.")
    kicad(
        "pcb",
        "drc",
        "--schematic-parity",
        "--severity-all",
        "--format",
        "json",
        "-o",
        "drc.json",
        f"{name}.kicad_pcb",
    )
    report = json.loads((work / "drc.json").read_bytes())
    # The fixture has original test pads and no external footprint libraries.
    for finding in report["violations"]:
        if (finding["type"], finding["severity"]) != ("lib_footprint_issues", "warning"):
            raise SystemExit(finding["description"])
    if report["unconnected_items"] or report["schematic_parity"]:
        raise SystemExit("Connectivity or schematic mismatch")
    print(f"DRC reported {len(report['violations'])} allowed footprint library warnings.")
    print("No other violations. The exported components and nets match.")


if "--kicad" in sys.argv:
    with tempfile.TemporaryDirectory() as work:
        native(Path(work))
