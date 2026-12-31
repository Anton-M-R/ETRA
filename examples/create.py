"""Populate a new directory using only the installed ETRA CLI and synthetic inputs."""

import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REVIEW = "Synthetic example"
PYTHON = f"Python {platform.python_version()}"


class Example:
    def __init__(self, path, profile):
        executable = os.environ.get("ETRA_BIN", os.environ.get("ENGTRACE_BIN", "etra"))
        self.binary = shutil.which(executable)
        if not self.binary:
            raise SystemExit(f"Cannot find {executable!r}. Check PATH or set ETRA_BIN.")
        self.path = path
        shutil.copytree(HERE / profile, path, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
        self.env = dict(
            os.environ, PATH=str(Path(sys.executable).parent) + os.pathsep + os.environ["PATH"]
        )
        folders = (
            ["checks", "firmware"]
            if profile == "firmware"
            else ["checks", "electrical", "mechanical"]
        )
        self.cli(
            "init",
            "--name",
            profile,
            *(word for f in folders for word in ("--control", f + "/**")),
            "--ignore",
            "**/__pycache__/**",
            "--ignore",
            "**/*.kicad_prl",
            "--ignore",
            "**/*-backups/**",
            "--ignore",
            "**/.DS_Store",
        )

    def cli(self, *args, data=None):
        result = subprocess.run(
            [self.binary, "--root", self.path, *args],
            env=self.env,
            input=json.dumps(data) if data else None,
            text=True,
            stdout=subprocess.PIPE,
            check=False,
        )
        if result.returncode:
            raise SystemExit(result.stdout or result.returncode)
        return json.loads(result.stdout)["data"]

    def save(self, key, kind, title, *, draft=False, **fields):
        flags = [] if draft else ["--reviewed-by", REVIEW]
        return self.cli(
            "save", "-", *flags, data={"id": key, "kind": kind, "title": title, **fields}
        )

    def run(self, key, test, subjects, command, tool=PYTHON):
        self.cli(
            "run",
            "--id",
            key,
            "--test",
            test,
            "--tool",
            tool,
            "--capture-stdout",
            "--reviewed-by",
            REVIEW,
            *(word for s in subjects for word in ("--subject", s)),
            "--",
            "python3",
            "-B",
            *command,
        )


def firmware(project, native):
    save = project.save
    conditions = "Host C17 simulation of the 12-bit input"
    save(
        "display",
        "need",
        "Distinguish eight equal input levels",
        origin="Operator exercise",
        criterion="Map each code from 0 to 4095 to floor(code / 512)",
        conditions=conditions,
        verification="native",
    )
    save(
        "levels",
        "software",
        "Select the indicator level",
        uses=["display@1"],
        sources=["firmware/levels.c", "firmware/levels.h"],
    )
    save(
        "host",
        "test",
        "Exercise all 4096 codes",
        uses=["display@1"],
        conditions=conditions,
        method="Compile on the host and compare every code with integer division",
        mode="native",
        sources=["checks/host.py", "checks/host.c"],
    )
    cc = subprocess.check_output(["cc", "--version"], text=True).splitlines()[0]
    if native:
        cc += " / " + subprocess.check_output(["clang", "--version"], text=True).splitlines()[0]
    project.run(
        "host-run", "host@1", ["levels@1"], ["checks/host.py"] + (["--arm"] if native else []), cc
    )
    save(
        "kit",
        "configuration",
        "Host qualification",
        roots=["levels@1"],
        variant="host",
        evidence=["host-run@1"],
    )


def reader(project, native):
    save = project.save
    for file in (HERE / "kicad").glob("sense_divider.*"):
        shutil.copy(file, project.path / "electrical")
    subprocess.run([sys.executable, "-B", "electrical/layout.py"], cwd=project.path, check=True)
    if native:
        subprocess.run([sys.executable, "-B", "mechanical/model.py"], cwd=project.path, check=True)

    electrical = "Unloaded ideal DC model at the two component tolerance limits"
    fit = "Worst opposing pitch and diameter limits, with aligned midpoints"
    save(
        "sample",
        "need",
        "Provide a scaled sample",
        origin="Bench exercise",
        conditions=electrical,
        criterion="Keep the unloaded ratio between 0.495 and 0.505 inclusive",
        verification="calculation",
    )
    save(
        "divider",
        "proposal",
        "Use a passive divider",
        uses=["sample@1"],
        goal="Minimize part count",
        reopen="The next stage draws significant current",
    )
    save(
        "buffer",
        "proposal",
        "Use a buffered reference",
        uses=["sample@1"],
        goal="Reduce loading",
        draft=True,
    )
    save(
        "architecture",
        "decision",
        "Use the divider",
        choice="divider@1",
        options=["divider@1", "buffer@1"],
        reason="The unloaded exercise needs no active stage.",
        assessment={
            "without": "The input reaches the test point without scaling.",
            "existing": "The fixture has no scaled output.",
            "simpler": "A single resistor cannot set this unloaded ratio.",
        },
    )
    save(
        "ratio",
        "calculation",
        "Bound the two extreme ratios",
        uses=["divider@1"],
        sources=["checks/divider.py"],
        conditions=electrical,
    )
    save(
        "circuit",
        "schematic",
        "Scale and expose the sample",
        uses=["divider@1"],
        sources=["electrical/sense_divider.kicad_sch", "electrical/sense_divider.kicad_pro"],
        read={"path": "electrical/sense_divider.xml", "format": "kicad"},
        roles=[
            {
                "refs": ["R1", "R2"],
                "critical": True,
                "coupled": True,
                "basis": "ratio@1",
                "unit": "ohm",
                "limits": {"min": 9900, "max": 10100},
                "conditions": electrical,
            },
            {"refs": ["J1"], "title": "Connect the input and return"},
            {"refs": ["TP1"], "title": "Expose the sample to the probe"},
            {"refs": ["H1"], "title": "Locate the layout on the fixture"},
        ],
    )
    board_inputs = ["circuit@1"]
    if native:
        save(
            "connect",
            "constraint",
            "Preserve the exported connectivity",
            uses=["sample@1"],
            origin="Layout exercise",
            criterion="Match the export and pass the scoped ERC, DRC and parity checks",
            conditions="Isolated KiCad configuration and synthetic pads",
            verification="native",
        )
        board_inputs.append("connect@1")
    save(
        "board",
        "pcb",
        "Route the example board",
        uses=board_inputs,
        goal="Keep the route on one side",
        constraints=["Keep TP1 accessible", "Fit the 23 mm by 16 mm outline"],
        sources=["electrical/layout.py"],
        outputs=["electrical/sense_divider.kicad_pcb"],
    )
    save(
        "transfer",
        "test",
        "Check the end points",
        uses=["sample@1"],
        conditions=electrical,
        mode="calculation",
        method="Evaluate the two opposing resistor limits",
    )
    project.run("ratio-run", "transfer@1", ["board@1", "circuit@1"], ["checks/divider.py"])

    save(
        "seat",
        "need",
        "Seat the removable cover",
        origin="Fixture setup",
        conditions=fit,
        criterion="Leave at least 0.10 mm radial clearance on both posts",
        verification="calculation",
    )
    save(
        "mount",
        "interface",
        "Locate two opposed posts",
        uses=["seat@1"],
        read={"path": "mechanical/interface.json"},
        verification="calculation",
    )
    for key in ("carrier", "cover"):
        save(
            key,
            "mechanical",
            f"Shape the {key}",
            uses=["mount@1"],
            sources=["mechanical/model.py"],
            outputs=[f"mechanical/{key}.step"] if native else [],
        )
    save(
        "fit",
        "test",
        "Check both sides of the fit",
        uses=["seat@1", "mount@1"],
        mode="calculation",
        method="Subtract the worst pitch offset from radial clearance",
        conditions=fit,
        sources=["checks/fit.py"],
    )
    fit_tool = PYTHON
    if native:
        from importlib.metadata import version

        fit_tool += " / build123d " + version("build123d")
    project.run(
        "fit-run",
        "fit@1",
        ["carrier@1", "cover@1"],
        ["checks/fit.py"] + (["--solids"] if native else []),
        fit_tool,
    )

    evidence = ["ratio-run@1", "fit-run@1"]
    uses = ["board@1", "carrier@1", "cover@1"]
    if native:
        kicad = subprocess.check_output(["kicad-cli", "version"], text=True).strip()
        save(
            "rules",
            "test",
            "Compare the native files",
            uses=["connect@1"],
            mode="native",
            method="Re-export the netlist. Check ERC, DRC and parity. Allow absent library warnings.",
            conditions="Isolated KiCad configuration and synthetic pads",
        )
    save("device", "assembly", "Mount the reader", uses=uses)
    if native:
        project.run(
            "rules-run", "rules@1", ["board@1"], ["checks/divider.py", "--kicad"], f"KiCad {kicad}"
        )
        evidence.append("rules-run@1")

    for key, title, cost in [
        ("film", "Divider resistor", "0.04"),
        ("filter", "Filter capacitor", "0.07"),
        ("header", "Input connector", "0.24"),
        ("blank", "Fabricated layout", "1.20"),
        ("body", "Carrier", "1.90"),
        ("lid", "Cover", "1.10"),
        ("screw", "Case fastener", "0.03"),
    ]:
        save(
            key,
            "part",
            title,
            sku="DEMO-" + key.upper(),
            unit_cost=cost,
            currency="EUR",
            origin="Synthetic estimate, per unit",
        )
    lines = [
        {"slot": ref, "item": part + "@1", "position": "circuit@1:" + ref}
        for ref, part in (("R1", "film"), ("R2", "film"), ("C1", "filter"), ("J1", "header"))
    ]
    save(
        "populated",
        "bom",
        "Populated board",
        uses=["board@1"],
        lines=[
            *lines,
            {"slot": "pcb", "item": "blank@1", "design": "board@1", "role": "Carry the circuit"},
        ],
        omit=[
            {"position": "circuit@1:TP1", "reason": "Copper feature"},
            {"position": "circuit@1:H1", "reason": "Hole in the board"},
        ],
    )
    save(
        "materials",
        "bom",
        "Reader kit",
        uses=["device@1"],
        lines=[
            {"slot": "reader", "item": "populated@1"},
            {
                "slot": "carrier",
                "item": "body@1",
                "design": "carrier@1",
                "role": "Support the board",
            },
            {
                "slot": "cover",
                "item": "lid@1",
                "design": "cover@1",
                "role": "Protect the probe area",
            },
            {"slot": "case", "item": "screw@1", "qty": 4, "role": "Secure the case to the bench"},
        ],
    )
    save(
        "kit",
        "configuration",
        "Bench assembly",
        roots=["materials@1"],
        variant="bench",
        decisions=["architecture@1"],
        evidence=evidence,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", choices=["firmware", "reader"])
    parser.add_argument("destination", type=Path, help="new directory")
    parser.add_argument("--native", action="store_true", help="also use the optional native tools")
    args = parser.parse_args()
    if args.destination.exists():
        parser.error("Choose a new directory")
    project = Example(args.destination.resolve(), args.profile)
    (reader if args.profile == "reader" else firmware)(project, args.native)
    project.cli("check", "--config", "kit@1")
    print(f"Created {args.profile} at {project.path}. Trace checks passed for kit@1.")


if __name__ == "__main__":
    main()
