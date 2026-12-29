"""Position coverage, physical limits and exact board compatibility."""

import json
from pathlib import Path

from test_cli import Project, save


class Electronics(Project):
    def setUp(self):
        super().setUp()
        self.init()
        save(self, "sense", "need", "Read the input")
        save(self, "scale", "function", "Attenuate the signal", uses=["sense@1"])
        save(self, "divider", "proposal", "Use a ratio", uses=["scale@1"])
        self.write("design/budget.py", "# Synthetic calculation")
        save(
            self,
            "bounds",
            "calculation",
            "Limit ratio error",
            uses=["scale@1"],
            sources=["design/budget.py"],
        )
        self.write("design/input.kicad_sch", "synthetic input")
        self.sch = {
            "uses": ["divider@1"],
            "sources": ["design/input.kicad_sch"],
            "read": {"path": "design/input.xml", "format": "kicad"},
        }

    def test_native_reference_coverage_and_two_equal_values_with_different_roles(self):
        xml = Path(__file__).parents[1] / "examples/kicad/sense_divider.xml"
        self.write("design/input.xml", xml.read_text())
        for ref in ["R1", "R2"]:
            save(
                self,
                ref.lower(),
                "position",
                "Input leg" if ref == "R1" else "Return leg",
                uses=["scale@1"],
                ref=ref,
                unit="ohm",
                limits={"min": 9900, "max": 10100},
                coupled=["R1" if ref == "R2" else "R2"],
                critical=True,
                basis="bounds@1",
                conditions="At assembly",
            )
        self.sch["uses"].extend(["r1@1", "r2@1"])
        save(self, "input", "schematic", "Reader", **self.sch)
        report = self.run_cli("check", code=1)
        self.assertEqual(
            {d["ref"] for d in report["diagnostics"] if d["code"] == "untraced-position"},
            {"J1", "TP1", "H1"},
        )
        why = self.run_cli("why", "input@1:R1")["data"]
        self.assertEqual(why["position"]["pins"]["1"], "/VBAT")
        self.assertEqual(why["position"]["value"], "10k")
        self.assertEqual(why["position"]["tolerance"], "1%")
        self.assertEqual(
            {n["pin"] for n in why["nodes"]}, {"scale@1", "sense@1", "bounds@1", "r1@1"}
        )
        self.assertIn("r2@1", {n["pin"] for n in self.run_cli("impact", "r1")["data"]["nodes"]})
        check = ["fit", "input:R1", "--nominal", "10000", "--unit", "ohm", "--tolerance"]
        self.run_cli(*check, "1%")
        self.assertIn("range", self.codes(self.run_cli(*check, "2%", code=1)))

    def test_open_limit_and_missing_basis_are_not_proof(self):
        self.write(
            "design/positions.json",
            json.dumps(
                {
                    "components": {
                        "R9": {"value": "1k", "pins": {"1": "high", "2": "low"}, "fields": {}}
                    }
                }
            ),
        )
        save(
            self,
            "r9",
            "position",
            "Input",
            uses=["scale@1"],
            ref="R9",
            unit="ohm",
            limits={"min": 950, "max": None},
            tolerance=10,
            critical=True,
        )
        save(
            self,
            "input",
            "schematic",
            "Reader",
            uses=["divider@1", "r9@1"],
            sources=["design/input.kicad_sch"],
            read={"path": "design/positions.json"},
        )
        report = self.run_cli("check", code=1)
        self.assertTrue({"open-limit", "no-basis"} <= self.codes(report))

    def test_unrecognized_dnp_is_not_an_installed_part(self):
        xml = Path(__file__).parents[1] / "examples/kicad/sense_divider.xml"
        text = xml.read_text().replace('<comp ref="R1">', '<comp ref="R1"><property name="dnp"/>')
        self.write("design/input.xml", text)
        self.assertTrue(self.run_cli("kicad", "design/input.xml")["data"]["R1"]["dnp"])

    def test_explicit_compatibility_only_changes_one_edge_for_one_configuration(self):
        self.write(
            "design/positions.json",
            json.dumps({"components": {"R9": {"value": "1k", "pins": {"1": "high", "2": "low"}}}}),
        )
        save(self, "r9", "position", "Input", ref="R9", uses=["scale@1"])
        save(
            self,
            "input",
            "schematic",
            "Reader",
            uses=["divider@1", "r9@1"],
            sources=["design/input.kicad_sch"],
            read={"path": "design/positions.json"},
        )
        self.write("design/rev-a.kicad_pcb", "layout A")
        save(
            self,
            "board",
            "pcb",
            "Reader board",
            uses=["input@1"],
            goal="Minimize area",
            constraints=["Keep test access"],
            sources=["design/rev-a.kicad_pcb"],
        )
        self.write("design/input.kicad_sch", "edited annotation")
        self.run_cli(
            "save", "-", "--reviewed-by", "designer", spec=self.run_cli("edit", "input")["data"]
        )
        save(self, "unit", "configuration", "Reader", roots=["board@1"], variant="standard")
        old = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("outdated", self.codes(old))
        save(
            self,
            "reuse",
            "compatibility",
            "Keep board",
            board="board@1",
            previous="input@1",
            replacement="input@2",
            reason="Only an annotation changed",
            conditions="Existing stock",
        )
        self.assertIn("outdated", self.codes(self.run_cli("check", "--config", "unit", code=1)))
        save(
            self,
            "unit",
            "configuration",
            "Reader",
            base="unit@1",
            roots=["board@1"],
            variant="standard",
            compatibility=["reuse@1"],
        )
        new = self.run_cli("check", "--config", "unit", code=1)
        self.assertNotIn("outdated", self.codes(new))
        self.assertNotIn("input@1", new["data"]["pins"])
        self.assertIn("input@2", new["data"]["pins"])
        self.assertEqual(self.run_cli("show", "board")["data"]["spec"]["uses"], ["input@1"])
        self.assertIn("input@1", {n["pin"] for n in self.run_cli("why", "unit@1")["data"]["nodes"]})

    def test_group_can_inherit_two_different_roles_and_one_limit(self):
        xml = Path(__file__).parents[1] / "examples/kicad/sense_divider.xml"
        self.write("design/input.xml", xml.read_text())
        save(
            self,
            "input",
            "schematic",
            "Reader",
            **self.sch,
            roles=[
                {
                    "refs": ["R1", "R2"],
                    "unit": "ohm",
                    "basis": "bounds@1",
                    "critical": True,
                    "limits": {"min": 9900, "max": 10100},
                    "conditions": "Static",
                    "coupled": True,
                }
            ],
        )
        for ref, peer, title in [
            ("R1", "R2", "Divider high side"),
            ("R2", "R1", "Divider low side"),
        ]:
            role = self.run_cli("why", "input:" + ref)["data"]["position"]
            self.assertEqual(role["title"], title)
            self.assertEqual(role["coupled"], [peer])

    def test_conflicting_native_and_authored_tolerance_is_rejected_at_save(self):
        xml = Path(__file__).parents[1] / "examples/kicad/sense_divider.xml"
        self.write("design/input.xml", xml.read_text())
        self.run_cli(
            "save",
            "-",
            code=2,
            spec=dict(
                self.sch,
                id="input",
                kind="schematic",
                title="Reader",
                roles=[{"refs": ["R1"], "tolerance": "2%"}],
            ),
        )
        self.assertEqual(self.run_cli("list", "--kind", "schematic")["data"], [])

    def test_one_sided_limits_and_fractional_tolerance_are_exact(self):
        self.write(
            "design/positions.json",
            json.dumps({"components": {"R1": {"value": "0.3", "pins": {"1": "A", "2": "B"}}}}),
        )
        save(
            self,
            "input",
            "schematic",
            "Reader",
            uses=["divider@1"],
            read={"path": "design/positions.json"},
            roles=[
                {
                    "refs": ["R1"],
                    "title": "Sense",
                    "limits": {"max": 0.33},
                    "unit": "ohm",
                    "tolerance": "10%",
                    "conditions": "Initial",
                }
            ],
        )
        args = ["fit", "input:R1", "--nominal", "0.3", "--unit", "ohm", "--tolerance"]
        self.assertTrue(self.run_cli(*args, "10%")["data"]["within_limits"])
        self.assertIn("range", self.codes(self.run_cli(*args, "10.1%", code=1)))
        self.run_cli(*args, "-1%", code=2)

    def test_fit_cannot_read_the_other_variants_schematic(self):
        xml = Path(__file__).parents[1] / "examples/kicad/sense_divider.xml"
        self.write("design/input.xml", xml.read_text())
        role = {
            "refs": ["R1"],
            "unit": "ohm",
            "limits": {"min": 9800, "max": 10200},
            "conditions": "Initial",
        }
        save(self, "input", "schematic", "Reader", **self.sch, roles=[role])
        save(
            self,
            "input",
            "schematic",
            "Revised",
            base="input@1",
            **self.sch,
            roles=[dict(role, limits={"max": 10100})],
        )
        save(self, "unit", "configuration", "Selected reader", variant="small", roots=["input@2"])
        args = ["--unit", "ohm", "--nominal", "10000", "--tolerance", "2%", "--config", "unit"]
        self.run_cli("fit", "input:R1", *args, code=1)
        self.run_cli("fit", "input@1:R1", *args, code=2)

    def test_native_value_notation_preserves_units_and_digit_positions(self):
        examples = {
            "R1": ("10kΩ", "ohm", 10000),
            "R2": ("4k7", "ohm", 4700),
            "R3": ("0R1", "ohm", 0.1),
            "R4": ("10 k", "ohm", 10000),
            "C1": ("100nF", "F", 1e-7),
            "C2": ("4µ7", "F", 4.7e-6),
            "C3": ("10pF", "ohm", 1e-11),
            "R5": ("10k 1%", "ohm", 10000),
        }
        parts = {}
        roles = []
        for ref, (value, unit, nominal) in examples.items():
            parts[ref] = {
                "value": value,
                "pins": {"1": "in", "2": "out"},
                "fields": {"Role": "Input filter", "Tolerance": "±0.1%"},
            }
            roles.append(
                {
                    "refs": [ref],
                    "unit": unit,
                    "limits": {"min": nominal * 0.998, "max": nominal * 1.002},
                    "conditions": "Initial",
                }
            )
        self.write("design/net.json", json.dumps({"components": parts}))
        save(
            self,
            "input",
            "schematic",
            "Reader",
            uses=["divider@1"],
            read={"path": "design/net.json"},
            sources=["design/input.kicad_sch"],
            roles=roles,
        )
        report = self.run_cli("check", code=1)
        self.assertEqual(
            [(d["ref"], d["code"]) for d in report["diagnostics"]],
            [("C3", "invalid"), ("R5", "invalid")],
        )
        self.assertEqual(self.run_cli("why", "input:R2")["data"]["position"]["value"], "4k7")
