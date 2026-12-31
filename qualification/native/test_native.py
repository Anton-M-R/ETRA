"""Exercise the job CLI and etrad on new, disposable copies of synthetic files."""

import hashlib
import importlib.metadata
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ETRAD = Path(os.environ.get("ETRAD_BIN", ROOT / "etrad")).resolve()
PYTHON = sys.executable


class Native(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="etra native ")))
        self.source = self.base / "source"
        self.copy = self.base / "writer"
        self.source.mkdir()
        subprocess.run([ETRAD, "create", "store"], cwd=self.base, check=True, capture_output=True)

    def api(self, op, **args):
        p = subprocess.run(
            [ETRAD, "api", "store"],
            check=False,
            cwd=self.base,
            text=True,
            capture_output=True,
            input=json.dumps(dict(op=op, **args)),
            timeout=30,
        )
        self.assertEqual(p.returncode, 0, p.stderr)
        return json.loads(p.stdout)

    def assign(self):
        original = self.api(
            "native.adopt",
            proposal="base",
            source="source",
            include=["."],
            destination="baseline",
            request_id="original",
        )
        self.api(
            "native.fork",
            proposal="jobs",
            destination="writer",
            auto_sync=False,
            checkpoint=original["checkpoint"],
            request_id="assignment",
        )

    def save(self, stale=None):
        saved = self.api("native.rescan", proposal="jobs")
        self.assertEqual(saved["state"], "partial" if stale else "captured", saved)
        if stale:
            self.assertIn(stale, str(saved["gaps"]))
        self.assertTrue(saved["saved"], saved)
        return saved["checkpoint"]

    def job(self, name, inputs, output, argv, *options, succeeds=True, tool=None):
        p = subprocess.run(
            [
                PYTHON,
                "-I",
                HERE / "run.py",
                name,
                "--tool",
                tool or f"Python {sys.version.split()[0]}",
                "--method",
                name,
                "--limits",
                "Synthetic nominal inputs only",
                *[arg for file in inputs for arg in ("--input", file)],
                "--output",
                output,
                *options,
                "--",
                *argv,
            ],
            check=False,
            cwd=self.copy,
            text=True,
            capture_output=True,
            timeout=150,
        )
        folder = self.copy / "reports" / name
        log = folder / "stderr.log"
        self.assertEqual(
            p.returncode == 0,
            succeeds,
            p.stdout + p.stderr + (log.read_text(errors="replace") if log.is_file() else ""),
        )
        return folder

    def test_solver_to_budget(self):
        (self.source / "solve.py").write_text(
            "from pathlib import Path\n"
            "leak = int(Path('leak.uA').read_text())\n"
            "Path('limit.ohm').write_text(str(1200000 // leak))\n"
        )
        (self.source / "leak.uA").write_text("100")
        (self.source / "limit.ohm").write_text("manual edit")
        self.assign()
        result = self.job(
            "reset",
            ["solve.py", "leak.uA"],
            "limit.ohm",
            [PYTHON, "-I", "solve.py"],
            "--defaults",
            "1.2 V headroom",
        )
        value = (result / "files/limit.ohm").read_text()
        self.assertEqual(value, "12000")
        self.assertEqual((self.copy / "limit.ohm").read_text(), "manual edit")
        self.assertEqual((self.source / "limit.ohm").read_text(), "manual edit")
        snapshot = self.save()
        report = self.api("native.inspect", checkpoint=snapshot)
        fact = next(f for f in report["facts"] if f["kind"] == "simulation")
        self.assertEqual(fact["status"], "exited")
        self.assertEqual(fact["gaps"], [])
        self.assertEqual(fact["observed_inputs"], "unknown")
        job = fact["declaration"]
        self.assertEqual(job["defaults"], "1.2 V headroom")
        self.assertEqual(job["settings"]["argv"], [PYTHON, "-I", "solve.py"])
        pins = {b["path"]: b["expected"] for b in fact["bindings"]}
        for path in [
            "solve.py",
            "leak.uA",
            "reports/reset/files/limit.ohm",
            "reports/reset/stdout.log",
            "reports/reset/stderr.log",
        ]:
            self.assertEqual(
                pins[path], hashlib.sha256((self.copy / path).read_bytes()).hexdigest()
            )

        # Bind the reviewed estimate to its exact run and inputs.
        limit = {"kind": "resistance", "unit": "ohm", "basis": "estimate"}
        model = {
            "executable": "solve.py",
            "environment": job["tool"],
            "settings": job["settings"],
            "inputs": {"leak": "uA"},
            "outputs": {"r": "ohm"},
            "scope": "idle",
            "files": {p: pins[p] for p in ("solve.py", "leak.uA")},
            "neglected": ["transients"],
        }
        run = {
            "method": "pullup@1",
            "inputs": {"leak": "current"},
            "outputs": {"r": "max-r"},
            "files": {
                fact["path"]: fact["sha256"],
                "reports/reset/files/limit.ohm": pins["reports/reset/files/limit.ohm"],
            },
            "status": "converged",
        }
        document = {
            "schema": "etra.engineering/1",
            "methods": {"pullup@1": {"model": model}},
            "runs": {"reset": run},
            "quantities": {
                "current": {
                    "kind": "current",
                    "unit": "uA",
                    "basis": "estimate",
                    "mode": "idle",
                    "value": (self.copy / "leak.uA").read_text(),
                },
                "max-r": dict(limit, mode="idle", value=value),
            },
            "checks": {
                "allows-10k": dict(limit, op="sum", inputs=["max-r"], modes=["idle"], lower="10000")
            },
        }

        def assess(stale=None):
            (self.copy / "etra.json").write_text(json.dumps(document))
            return self.api("engineering", checkpoint=self.save(stale))

        unbound = assess()
        self.assertEqual(unbound["checks"]["allows-10k"]["criterion"], "unresolved")
        run["basis_sha256"] = unbound["runs"]["reset"]["basis_sha256"]
        reviewed = assess()
        self.assertEqual(reviewed["runs"]["reset"]["status"], "candidate")
        self.assertEqual(reviewed["checks"]["allows-10k"]["criterion"], "met")
        (self.copy / "leak.uA").write_text("150")
        changed = assess("leak.uA")
        self.assertEqual(changed["runs"]["reset"]["status"], "stale")
        self.assertEqual(changed["checks"]["allows-10k"]["criterion"], "unresolved")
        self.assertEqual((self.source / "leak.uA").read_text(), "100")
        rerun = self.job("reset2", ["solve.py", "leak.uA"], "limit.ohm", [PYTHON, "-I", "solve.py"])
        self.assertEqual((rerun / "files/limit.ohm").read_text(), "8000")
        self.assertEqual((result / "files/limit.ohm").read_text(), "12000")

    def test_failures_preserve_diagnostics_and_never_reuse_outputs(self):
        (self.source / "in").write_text("original")
        self.assign()
        failed = self.job(
            "failed",
            ["in"],
            "out",
            [PYTHON, "-I", "-c", "print('no convergence'); exit(3)"],
            succeeds=False,
        )
        self.assertEqual((failed / "stdout.log").read_text(), "no convergence\n")
        receipt = failed / "run.json"
        saved = receipt.read_bytes()
        self.assertEqual(json.loads(saved)["records"][0]["exit_code"], 3)
        for name, script, options in [
            ("failed", "pass", []),
            ("missing", "pass", []),
            ("timeout", "import time; time.sleep(10)", ["--seconds", "1"]),
            ("link", "import os; os.symlink('in', 'out')", []),
            ("mutated", "open('in', 'w').close(); open('out', 'w').close()", []),
        ]:
            with self.subTest(name=name):
                self.job(
                    name, ["in"], "out", [PYTHON, "-I", "-c", script], *options, succeeds=False
                )
        self.assertEqual(saved, receipt.read_bytes())
        self.assertEqual((self.copy / "in").read_text(), "original")
        report = self.api("native.inspect", checkpoint=self.save())
        self.assertEqual(
            {
                f["declaration"]["method"]: f["status"]
                for f in report["facts"]
                if f["kind"] == "simulation"
            },
            {
                "failed": "failed",
                "missing": "failed",
                "timeout": "timeout",
                "link": "failed",
                "mutated": "failed",
            },
        )

    def test_refuse_outside_paths_before_launch(self):
        (self.source / "in").write_text("original")
        self.assign()
        marker = self.copy / "launched"
        (self.copy / "alias").symlink_to(self.source)
        for name, file, output in [
            ("../escape", "in", "out"),
            ("parent", "../source/in", "out"),
            ("link", "alias/in", "out"),
            ("absolute", "in", marker),
        ]:
            with self.subTest(name=name):
                self.job(
                    name,
                    [file],
                    output,
                    [PYTHON, "-I", "-c", f"open({str(marker)!r},'w')"],
                    succeeds=False,
                )
                self.assertFalse(marker.exists())

    def test_missing_result_cannot_bind_to_a_project_file_of_the_same_name(self):
        (self.source / "files").mkdir()
        (self.source / "files/out").write_text("same bytes")
        self.assign()
        run = self.job(
            "same",
            ["files/out"],
            "out",
            [PYTHON, "-I", "-c", "import shutil; shutil.copyfile('files/out','out')"],
        )
        self.save()
        (run / "files/out").unlink()
        report = self.api("native.inspect", checkpoint=self.save("files/out"))
        self.assertIn("reports/same/files/out", str(report["missing"]))

    @unittest.skipUnless("--tools" in sys.argv, "use --tools for native executables")
    def test_simulation_rtl_and_firmware(self):
        (self.source / "divider.cir").write_text(
            "Divider\nV1 in 0 3\nR1 in out 1k\nR2 out 0 1k\n"
            ".control\nop\nwrdata volts.dat v(out)\nquit\n.endc\n.end\n"
        )
        (self.source / "gate.sv").write_text(
            "module gate(input a, b, output y); assign y = a & b; endmodule\n"
        )
        for path in (ROOT / "examples/firmware/firmware").glob("levels.*"):
            shutil.copyfile(path, self.source / path.name)
        self.assign()
        spice = shutil.which("ngspice")
        clang = shutil.which("clang")
        yosys = shutil.which("yosys") or shutil.which("yowasp-yosys")
        self.assertTrue(
            spice and clang and yosys, "requires ngspice, clang and yosys or yowasp-yosys"
        )

        def version(*args):
            return subprocess.check_output(args, cwd=self.copy, text=True, timeout=120).strip()

        sim = self.job(
            "op",
            ["divider.cir"],
            "volts.dat",
            [spice, "-n", "-b", "divider.cir"],
            tool=version(spice, "-v").splitlines()[1],
        )
        self.assertAlmostEqual(float((sim / "files/volts.dat").read_text().split()[-1]), 1.5)
        image = self.job(
            "arm",
            ["levels.c", "levels.h"],
            "levels.o",
            [
                clang,
                "--target=arm-none-eabi",
                "-mcpu=cortex-m0",
                "-mthumb",
                "-ffreestanding",
                "-c",
                "levels.c",
                "-o",
                "levels.o",
            ],
            "--kind",
            "build",
            "--target",
            "Cortex-M0 object",
            tool=version(clang, "--version").splitlines()[0],
        )
        self.assertEqual((image / "files/levels.o").read_bytes()[:4], b"\x7fELF")
        rtl = self.job(
            "rtl",
            ["gate.sv"],
            "gate.json",
            [yosys, "-p", "read_verilog -sv gate.sv; prep -top gate; write_json gate.json"],
            "--kind",
            "build",
            "--target",
            "generic RTL",
            tool=version(yosys, "-V").splitlines()[0],
        )
        cells = json.loads((rtl / "files/gate.json").read_text())["modules"]["gate"]["cells"]
        self.assertIn("$and", [c["type"] for c in cells.values()])
        before = self.save()
        (self.copy / "gate.sv").write_text("module gate(); endmodule\n")
        report = self.api("native.inspect", checkpoint=self.save("gate.sv"), previous=before)
        affected = {item["path"] for item in report["impact"]}
        self.assertIn("reports/rtl/files/gate.json", affected)
        self.assertNotIn("reports/arm/files/levels.o", affected)
        self.assertNotIn("reports/op/files/volts.dat", affected)

    @unittest.skipUnless("--tools" in sys.argv, "use --tools for KiCad and CadQuery")
    def test_board_to_parametric_step(self):
        cli = shutil.which("kicad-cli")
        self.assertTrue(cli, "requires kicad-cli")
        # Generate the existing routing fixture in disposable storage. Upgrade only that board.
        demo = self.base / "electrical"
        shutil.copytree(ROOT / "examples/kicad", demo)
        shutil.copyfile(ROOT / "examples/reader/electrical/layout.py", demo / "layout.py")
        sch, pro, board = [f"sense_divider.kicad_{ext}" for ext in ("sch", "pro", "pcb")]
        env = dict(os.environ, HOME=str(self.base), KICAD_CONFIG_HOME=str(self.base / "config"))
        subprocess.run([PYTHON, "-I", "electrical/layout.py"], cwd=self.base, env=env, check=True)
        subprocess.run([cli, "pcb", "upgrade", board], cwd=demo, env=env, check=True, timeout=60)
        for file in [sch, pro, board]:
            shutil.copyfile(demo / file, self.source / file)
        (self.source / "margin.mm").write_text("1")
        (self.source / "plate.py").write_text(
            """from pathlib import Path
import cadquery as cq
board = cq.importers.importStep("reports/pcb/files/board.step").val().BoundingBox()
margin = float(Path("margin.mm").read_text())
plate = cq.Workplane("XY").box(board.xlen + 2 * margin, board.ylen + 2 * margin, 2)
cq.exporters.export(plate, "plate.step")
"""
        )
        self.assign()
        version = (
            "KiCad "
            + subprocess.check_output([cli, "version"], cwd=demo, env=env, text=True).strip()
        )
        self.job(
            "erc",
            [pro, sch],
            "erc.rpt",
            [cli, "sch", "erc", "--exit-code-violations", "-o", "erc.rpt", sch],
            tool=version,
        )
        drc = self.job(
            "drc",
            [pro, sch, board],
            "drc.json",
            [
                cli,
                "pcb",
                "drc",
                "--schematic-parity",
                "--severity-error",
                "--format",
                "json",
                "-o",
                "drc.json",
                board,
            ],
            tool=version,
        )
        findings = json.loads((drc / "files/drc.json").read_text())
        for check in ("unconnected_items", "schematic_parity", "violations"):
            self.assertEqual(findings[check], [])
        export = ["--kind", "export", "--units", "mm", "--frame"]
        self.job(
            "pcb",
            [pro, board],
            "board.step",
            [
                cli,
                "pcb",
                "export",
                "step",
                "--board-only",
                "--user-origin",
                "102x96mm",
                "-o",
                "board.step",
                board,
            ],
            *export,
            "top left at 102,96",
            tool=version,
        )
        cad = "CadQuery " + importlib.metadata.version("cadquery")
        self.job(
            "cad",
            ["reports/pcb/files/board.step", "plate.py", "margin.mm"],
            "plate.step",
            [PYTHON, "-I", "plate.py"],
            *export,
            "centre of plate",
            tool=cad,
        )
        readback = """from pathlib import Path
import cadquery as cq
box = cq.importers.importStep("reports/cad/files/plate.step").val().BoundingBox()
Path("size.mm").write_text(f"{box.xlen:.3f} {box.ylen:.3f}")
"""
        check = self.job(
            "size",
            ["reports/cad/files/plate.step"],
            "size.mm",
            [PYTHON, "-I", "-c", readback],
            tool=cad,
        )
        self.assertEqual((check / "files/size.mm").read_text(), "25.000 18.000")
        before = self.save()
        original = (self.source / board).read_text()
        self.assertIn("(at 121 105", original)
        (self.copy / board).write_text(original.replace("(at 121 105", "(at 120 105", 1))
        report = self.api("native.inspect", checkpoint=self.save(board), previous=before)
        affected = {item["path"] for item in report["impact"]}
        self.assertIn("reports/drc/files/drc.json", affected)
        self.assertIn("reports/cad/files/plate.step", affected)
        self.assertIn("reports/size/files/size.mm", affected)
        self.assertNotIn("reports/erc/files/erc.rpt", affected)
        self.assertEqual((self.source / board).read_text(), original)


if __name__ == "__main__":
    unittest.main(argv=[arg for arg in sys.argv if arg != "--tools"], verbosity=2)
