"""Incremental coverage never blesses the legacy tree or weakens a configuration gate."""

from test_cli import Project, commit, git, save


class Adoption(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.old = self.write("old.kicad_sch", "legacy")
        self.write("hardware/to-review.kicad_sch", "legacy too")
        self.write("hardware/.DS_Store", "not a design")
        self.write("hardware/backups/board.zip", "scratch")
        self.write("hardware/tmp/cache", "uncontrolled")
        self.run_cli(
            "init",
            "--name",
            "Partial",
            "--control",
            "**/*.kicad_sch",
            "--control",
            "hardware/**",
            "--ignore",
            "hardware/backups/**",
            "--ignore",
            "hardware/tmp/**",
            "--ignore",
            "**/.DS_Store",
        )
        save(self, "observe", "need", "Read the pointer")
        self.base = commit(self.root)

    def test_existing_unowned_files_are_reported_while_new_and_edited_files_block(self):
        self.write(".engtrace/.DS_Store", "noise")
        full = self.run_cli("check", code=1)
        self.assertEqual(
            full["data"]["uncovered"], ["hardware/to-review.kicad_sch", "old.kicad_sch"]
        )
        args = ["check", "--incremental", "--base", self.base]
        partial = self.run_cli(*args)
        self.assertEqual(partial["data"]["deferred"], full["data"]["uncovered"])
        self.assertEqual(partial["data"]["mode"], "incremental")
        self.old.write_text("changed")
        self.write("hardware/fresh.kicad_pcb", "new footprint")
        report = self.run_cli(*args, code=1)
        self.assertEqual(
            {d["path"] for d in report["diagnostics"]},
            {"old.kicad_sch", "hardware/fresh.kicad_pcb"},
        )

    def test_incremental_cannot_be_used_as_a_release_gate(self):
        self.run_cli("check", "--incremental", code=2)
        self.run_cli("check", "--incremental", "--config", "kit", "--base", self.base, code=2)

    def test_removed_legacy_file_is_visible_even_without_a_record(self):
        self.old.unlink()
        report = self.run_cli("check", "--incremental", "--base", self.base, code=1)
        self.assertIn("deleted-controlled", self.codes(report))

    def test_existing_ownership_cannot_be_silently_removed(self):
        save(self, "drawing", "need", "Read the drawing", sources=["old.kicad_sch"])
        base = commit(self.root)
        save(self, "drawing", "need", "Read the drawing", base="drawing@1")
        result = self.run_cli("check", "--incremental", "--base", base, code=1)
        self.assertIn("old.kicad_sch", [row.get("path") for row in result["diagnostics"]])
        self.assertEqual(result["data"]["deferred"], ["hardware/to-review.kicad_sch"])
