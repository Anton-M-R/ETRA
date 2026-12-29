"""Publish only a complete trace at an identifiable commit. Rebuild it in a new clone."""

import json
import tempfile
from pathlib import Path

from test_cli import Project, commit, git, save
from test_configuration import software


class Release(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.config = software(self)
        save(self, "unit", "configuration", "Dial reader", **self.config)

    def test_require_committed_inputs_and_recover_exact_history(self):
        commit(self.root)
        self.write("design/log.txt", "8/8 correct. Trial 2")
        edit = self.run_cli("edit", "run")["data"]
        self.run_cli("save", "-", "--reviewed-by", "tester", spec=edit)
        save(
            self,
            "unit",
            "configuration",
            "Dial reader",
            base="unit@1",
            **(self.config | {"evidence": ["run@2"]}),
        )
        report = self.run_cli("release", "alpha", "unit@2", code=1)
        self.assertIn("uncommitted", self.codes(report))
        self.assertFalse((self.root / ".engtrace/releases/alpha.json").exists())
        source = commit(self.root)
        self.write("scratch/notes", "unrelated")
        released = self.run_cli("release", "alpha", "unit@2")["data"]
        self.assertEqual(released["commit"], source)
        self.assertEqual(released["configuration"], "unit@2")
        self.assertNotIn("decoder@1", released["records"])
        self.assertFalse(released["physical_verification"])
        self.run_cli("release", "alpha", "unit@2", code=2)
        commit(self.root)
        self.write("design/main.c", "changed after the release")
        commit(self.root)
        with tempfile.TemporaryDirectory() as work:
            git(Path(work), "clone", "-q", str(self.root), "copy")
            self.root = Path(work) / "copy"
            self.command[-1] = str(self.root)
            self.assertEqual(self.run_cli("verify", "alpha")["data"], released)
            self.assertEqual(self.run_cli("releases")["data"][0]["name"], "alpha")
            self.assertIn("changed", self.codes(self.run_cli("check", "--config", "unit", code=1)))
            self.assertEqual(git(self.root, "status", "--porcelain"), "")

    def test_never_release_when_drafts_are_in_the_selected_design(self):
        save(
            self,
            "unit",
            "configuration",
            "Dial reader",
            base="unit@1",
            reviewed=False,
            **self.config,
        )
        commit(self.root)
        report = self.run_cli("release", "bad", "unit@2", code=1)
        self.assertIn("draft", self.codes(report))
        self.assertEqual(self.run_cli("releases")["data"], [])

    def test_a_reviewed_project_need_must_be_accounted_for(self):
        save(self, "splash", "need", "Tolerate water spray", reviewed=False)
        self.run_cli("check", "--config", "unit")
        save(self, "splash", "need", "Tolerate water spray", base="splash@1")
        commit(self.root)
        findings = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("unallocated", self.codes(findings))
        self.run_cli("release", "incomplete", "unit@1", code=1)
        save(
            self,
            "unit",
            "configuration",
            "Dial reader",
            base="unit@1",
            exclude={"splash@2": "Dry bench fixture only."},
            **self.config,
        )
        commit(self.root)
        self.run_cli("release", "dry", "unit@2")
        self.assertEqual(self.run_cli("review", "unit")["data"]["unallocated"], [])

    def test_changed_release_manifest_and_unregistered_file_block_verification(self):
        commit(self.root)
        self.write("design/board.kicad_pcb", "not registered")
        report = self.run_cli("release", "alpha", "unit@1", code=1)
        self.assertIn("uncovered", self.codes(report))
        (self.root / "design/board.kicad_pcb").unlink()
        self.run_cli("release", "alpha", "unit@1")
        path = self.root / ".engtrace/releases/alpha.json"
        path.write_text(path.read_text().replace("unit@1", "unit@7"))
        self.assertIn("modified", self.codes(self.run_cli("verify", "alpha", code=2)))


def reader(project):
    project.init()
    save(
        project,
        "read",
        "need",
        "Sense light",
        origin="Operator",
        criterion="Eight levels",
        verification="simulation",
        conditions="Model at room temperature",
    )
    save(project, "divider", "proposal", "Use a ratio", uses=["read@1"])
    save(project, "adc", "proposal", "Use an external converter", uses=["read@1"], reviewed=False)
    save(
        project,
        "select",
        "decision",
        "Use the divider",
        choice="divider@1",
        options=["divider@1", "adc@1"],
        reason="No extra control bus",
        assessment={
            "without": "The input is out of scale.",
            "existing": "Only a raw input exists.",
            "simpler": "A wire does not divide the voltage.",
        },
    )
    save(project, "channels", "interface", "ADC channel map", uses=["read@1"])
    project.write("design/source.txt", "netlist generator")
    project.write(
        "design/positions.json",
        json.dumps(
            {
                "components": {
                    "R1": {
                        "value": "10k",
                        "pins": {"1": "high", "2": "out"},
                        "fields": {"Role": "Bias high"},
                    },
                    "R2": {
                        "value": "10k",
                        "pins": {"1": "out", "2": "low"},
                        "fields": {"Role": "Bias low"},
                    },
                }
            }
        ),
    )
    save(
        project,
        "circuit",
        "schematic",
        "Reader circuit",
        uses=["divider@1", "channels@1"],
        sources=["design/source.txt"],
        read={"path": "design/positions.json"},
    )
    project.write("design/board.txt", "board A")
    save(
        project,
        "board",
        "pcb",
        "Reader",
        uses=["circuit@1"],
        sources=["design/board.txt"],
        goal="Minimize routing length",
        constraints=["Keep sensor access"],
    )
    project.write("design/source.txt", "netlist generator with a comment")
    project.run_cli(
        "save", "-", "--reviewed-by", "designer", spec=project.run_cli("edit", "circuit")["data"]
    )
    save(
        project,
        "reuse",
        "compatibility",
        "Keep board",
        board="board@1",
        previous="circuit@1",
        replacement="circuit@2",
        reason="No net or footprint changed",
        conditions="Board A",
    )
    save(
        project,
        "res",
        "part",
        "Thin film",
        sku="R10",
        unit_cost="0.07",
        currency="EUR",
        origin="Lot quote",
    )
    lines = [{"item": "res@1", "slot": ref, "position": "circuit@2:" + ref} for ref in ["R1", "R2"]]
    save(
        project,
        "parts",
        "bom",
        "Reader parts",
        uses=["board@1"],
        lines=lines,
        omit=[{"design": "board@1", "reason": "The fixture supplies the bare board."}],
    )
    save(
        project,
        "sweep",
        "test",
        "Sweep",
        mode="simulation",
        uses=["read@1"],
        method="Evaluate ratio",
        conditions="Room temperature",
    )
    project.write("design/sweep.txt", "8 levels at room temperature")
    save(
        project,
        "result",
        "evidence",
        "Sweep result",
        test="sweep@1",
        subjects=["board@1", "circuit@2"],
        sources=["design/sweep.txt"],
        observed="Eight levels",
        conditions="Room temperature",
        outcome="pass",
    )
    config = {
        "variant": "normal",
        "roots": ["parts@1"],
        "evidence": ["result@1"],
        "compatibility": ["reuse@1"],
        "decisions": ["select@1"],
    }
    save(project, "reader", "configuration", "Reader", **config)
    return config, lines


class BoardRelease(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.config, self.lines = reader(self)

    def test_compatibility_and_reproducible_released_bom(self):
        self.run_cli("check")
        self.run_cli("check", "--config", "reader")
        commit(self.root)
        release = self.run_cli("release", "first", "reader@1")["data"]
        self.assertNotIn("circuit@1", release["records"])
        self.assertIn("board@1", release["records"])
        self.assertEqual(release["bom"]["installed_cost"], {"EUR": "0.14"})
        self.assertEqual(release["bom"]["omissions"][0]["design"], "board@1")
        self.assertEqual(
            [line["role"] for line in release["bom"]["lines"]], ["Bias high", "Bias low"]
        )
        self.write("design/positions.json", "{}")
        self.assertEqual(self.run_cli("bom", "--release", "first")["data"], release["bom"])

    def test_schematic_and_firmware_must_check_the_shared_pin_map_together(self):
        self.write("design/read.c", "const int channel = 3;")
        save(
            self,
            "fw",
            "software",
            "Select the input",
            uses=["channels@1"],
            sources=["design/read.c"],
        )
        save(
            self,
            "pins",
            "test",
            "Trace the input",
            uses=["channels@1"],
            mode="inspection",
            method="Compare nets with ADC selection",
            conditions="Bench",
        )
        self.write("design/inspection.txt", "Selected channel matches the ADC pin")
        check = {
            "test": "pins@1",
            "observed": "Channel 3",
            "conditions": "Bench",
            "outcome": "pass",
            "sources": ["design/inspection.txt"],
        }
        save(self, "pin-map", "evidence", "Firmware only", subjects=["fw@1"], **check)

        def select(base, result):
            selection = self.config | {
                "roots": ["parts@1", "fw@1"],
                "evidence": ["result@1", result],
            }
            save(self, "reader", "configuration", "ADC", base=base, **selection)

        select("reader@1", "pin-map@1")
        report = self.run_cli("check", "--config", "reader", code=1)
        joint = [r for r in report["diagnostics"] if r["code"] == "fit"]
        subjects = ["circuit@2", "fw@1"]
        self.assertEqual([r["subjects"] for r in joint], [subjects])
        save(
            self,
            "pin-map",
            "evidence",
            "Check both sides",
            subjects=subjects,
            base="pin-map@1",
            **check,
        )
        select("reader@2", "pin-map@2")
        matrix = self.run_cli("check", "--config", "reader")["data"]["matrix"]
        self.assertEqual(
            [r["passes"] for r in matrix if r["requirement"] == "channels@1"], [["pin-map@2"]]
        )

    def test_missing_and_duplicate_placements_are_both_blocking(self):
        save(
            self,
            "parts",
            "bom",
            "Reader parts",
            base="parts@1",
            uses=["board@1"],
            lines=[self.lines[0], dict(self.lines[0], slot="copy")],
        )
        save(
            self,
            "reader",
            "configuration",
            "Reader",
            base="reader@1",
            **(self.config | {"roots": ["parts@2"]}),
        )
        report = self.run_cli("check", "--config", "reader", code=1)
        self.assertTrue({"missing-line", "duplicate-position"} <= self.codes(report))

    def test_a_compatibility_claim_cannot_silently_refresh_old_evidence(self):
        self.run_cli(
            "save",
            "-",
            "--reviewed-by",
            "tester",
            spec=dict(self.run_cli("edit", "result")["data"], subjects=["board@1"]),
        )
        save(
            self,
            "reader",
            "configuration",
            "Reader",
            base="reader@1",
            **(self.config | {"evidence": ["result@2"]}),
        )
        self.assertIn(
            "compatibility-evidence",
            self.codes(self.run_cli("check", "--config", "reader", code=1)),
        )

    def test_working_check_does_not_apply_reuse_to_a_second_unreviewed_pair(self):
        save(self, "mount", "assembly", "Mount the board", uses=["board@1"])
        save(
            self,
            "field",
            "configuration",
            "Separate field unit",
            variant="field",
            roots=["mount@1"],
        )
        self.assertIn("outdated", self.codes(self.run_cli("check", "--config", "field", code=1)))
        self.run_cli("check", "--config", "reader")
        report = self.run_cli("check", code=1)
        self.assertIn("field@1", report["data"]["needs_review"])
        self.assertNotIn("reader@1", report["data"]["needs_review"])
        self.assertIn("outdated", self.codes(report))
        revised = self.run_cli("edit", "field")["data"]
        self.run_cli(
            "save",
            "-",
            "--reviewed-by",
            "designer",
            spec=dict(revised, compatibility=["reuse@1"]),
        )
        self.run_cli("check")

    def test_duplicate_position_across_parent_and_child_bom(self):
        save(
            self,
            "top",
            "bom",
            "Parent",
            uses=["board@1"],
            lines=[{"slot": "sub", "item": "parts@1"}, self.lines[0]],
        )
        save(
            self,
            "reader",
            "configuration",
            "Reader",
            base="reader@1",
            **(self.config | {"roots": ["top@1"]}),
        )
        self.assertIn(
            "duplicate-position", self.codes(self.run_cli("check", "--config", "reader", code=1))
        )

    def test_grouped_positions_keep_individual_roles_and_unselected_parts_out_of_the_baseline(self):
        save(self, "other", "part", "Unscreened part", sku="UNSCREENED", reviewed=False)
        save(
            self,
            "parts",
            "bom",
            "Reader parts",
            base="parts@1",
            uses=["board@1"],
            omit=[{"design": "board@1", "reason": "The fixture supplies the bare board."}],
            lines=[
                {
                    "item": "res@1",
                    "positions": ["circuit@2:R1", "circuit@2:R2"],
                    "slot": "network",
                    "alternatives": ["other@1"],
                }
            ],
        )
        save(
            self,
            "reader",
            "configuration",
            "Reader",
            base="reader@1",
            **(self.config | {"roots": ["parts@2"]}),
        )
        estimate = self.run_cli("bom", "reader")["data"]
        self.assertEqual(estimate["totals"][0]["installed"], 2)
        self.assertEqual(estimate["lines"][0]["alternatives"], ["other@1"])
        commit(self.root)
        released = self.run_cli("release", "group", "reader@2")["data"]
        self.assertNotIn("other@1", json.dumps(released))
        self.assertEqual([r["role"] for r in released["bom"]["lines"]], ["Bias high", "Bias low"])

    def test_a_bom_inside_an_assembly_cannot_bypass_the_root_check(self):
        save(self, "inside", "assembly", "Box", uses=["parts@1"])
        save(
            self,
            "reader",
            "configuration",
            "Reader",
            base="reader@1",
            **(self.config | {"roots": ["inside@1"]}),
        )
        self.assertIn("bom-root", self.codes(self.run_cli("check", "--config", "reader", code=1)))


class ArchiveSafety(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.config = software(self)
        save(self, "unit", "configuration", "Reader", **self.config)

    def test_unrelated_uncommitted_draft_is_outside_the_release(self):
        commit(self.root)
        save(self, "new", "proposal", "Another idea", uses=["read@1"], reviewed=False)
        release = self.run_cli("release", "starter", "unit@1")["data"]
        self.assertNotIn("new@1", release["records"])
        self.assertEqual(self.run_cli("verify", "starter")["data"], release)

    def test_eol_normalization_explains_why_clean_git_is_insufficient(self):
        self.write(".gitattributes", "design/main.c text eol=lf\n")
        self.write("design/main.c", "int channel(void) {return 1;}\r\n")
        self.run_cli(
            "save", "-", "--reviewed-by", "tester", spec=self.run_cli("edit", "firmware")["data"]
        )
        self.run_cli(
            "save",
            "-",
            "--reviewed-by",
            "tester",
            spec=dict(self.run_cli("edit", "run")["data"], subjects=["firmware@2"]),
        )
        save(
            self,
            "unit",
            "configuration",
            "Reader",
            base="unit@1",
            **(self.config | {"roots": ["firmware@2"], "evidence": ["run@2"]}),
        )
        commit(self.root)
        self.assertEqual(git(self.root, "status", "--porcelain"), "")
        result = self.run_cli("release", "normalized", "unit@2", code=1)
        self.assertIn("git-bytes", self.codes(result))

    def test_repeat_verification_rejects_resealed_manifest(self):
        import hashlib

        commit(self.root)
        record = self.run_cli("release", "starter", "unit@1")["data"]
        record["matrix"] = []
        del record["digest"]
        raw = json.dumps(record, indent=2, ensure_ascii=False, sort_keys=True) + "\n"
        record["digest"] = hashlib.sha256(raw.encode()).hexdigest()
        self.write(".engtrace/releases/starter.json", json.dumps(record))
        self.assertIn("modified", self.codes(self.run_cli("verify", "starter", code=2)))
