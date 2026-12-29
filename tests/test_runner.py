"""Only explicit run commands execute programs. Read commands never do."""

import sys

from test_cli import Project, save


class NativeChecks(Project):
    def setUp(self):
        super().setUp()
        self.init()
        save(
            self,
            "line",
            "need",
            "Signal the active line",
            conditions="Host",
            origin="Brief",
            criterion="Return 1",
            verification="native",
        )
        self.source = self.write("design/line.c", "int line(void) {return 1;}")
        save(self, "app", "software", "Select line", uses=["line@1"], sources=["design/line.c"])
        save(
            self,
            "select",
            "test",
            "Check line",
            mode="native",
            method="Exercise line()",
            uses=["line@1"],
            conditions="Host",
        )
        self.args = [
            "run",
            "--test",
            "select@1",
            "--subject",
            "app@1",
            "--id",
            "observed",
            "--tool",
            "Host Python",
            "--reviewed-by",
            "operator",
        ]

    def test_explicit_run_captures_success_then_failed_repeat_invalidates_it(self):
        code = "from pathlib import Path; Path('marker').write_text('run'); print('one')"
        result = self.run_cli(*self.args, "--", sys.executable, "-c", code)["data"]
        self.assertEqual(result["execution"]["exit"], 0)
        self.assertEqual(result["spec"]["outcome"], "pass")
        (self.root / "marker").unlink()
        save(
            self,
            "target",
            "configuration",
            "Host",
            variant="one",
            roots=["app@1"],
            evidence=["observed@1"],
        )
        self.run_cli("check", "--config", "target")
        self.assertFalse((self.root / "marker").exists())
        bad = self.run_cli(
            *self.args,
            "--base",
            "observed@1",
            "--",
            sys.executable,
            "-c",
            "raise SystemExit(4)",
            code=1,
        )
        self.assertEqual(bad["data"]["execution"]["exit"], 4)
        self.assertIn("failed", self.codes(bad))
        self.assertIn("outdated", self.codes(self.run_cli("check", "--config", "target", code=1)))

    def test_missing_tool_and_changed_input_never_create_a_pass(self):
        self.assertIn(
            "skipped", self.codes(self.run_cli(*self.args, "--", "./missing-tool", code=2))
        )
        code = "from pathlib import Path; Path('design/line.c').write_text('edited')"
        altered = self.run_cli(*self.args, "--", sys.executable, "-c", code, code=2)
        self.assertIn("stale", self.codes(altered))
        self.run_cli(*self.args, "--", sys.executable, "-c", "print(1)", code=2)
        self.run_cli("show", "observed", code=2)

    def test_explicit_local_script_is_an_input_even_outside_discovery_patterns(self):
        script = self.write("tools/check.sh", "#!/bin/sh\necho 'line returned 1'\n")
        script.chmod(0o755)
        run = self.run_cli(*self.args, "--", "./tools/check.sh")["data"]
        self.assertIn("tools/check.sh", run["hashes"])
        self.assertNotIn("line returned 1", run["spec"]["observed"])
        save(
            self,
            "target",
            "configuration",
            "Host",
            variant="one",
            roots=["app@1"],
            evidence=["observed@1"],
        )
        self.run_cli("check", "--config", "target")
        script.write_text("#!/bin/sh\nexit 1\n")
        report = self.run_cli("check", "--config", "target", code=1)
        self.assertTrue({"changed", "stale"} <= self.codes(report))
        self.assertEqual(self.run_cli("matrix", "target")["data"][0]["passes"], [])

    def test_direct_script_must_stay_unchanged_during_execution(self):
        self.write("tools/change.sh", 'echo "# new check" >> "$0"\n')
        result = self.run_cli(*self.args, "--", "sh", "tools/change.sh", code=2)
        self.assertIn("stale", self.codes(result))
        self.run_cli("show", "observed", code=2)

    def test_a_missing_test_after_a_checkout_change_returns_a_diagnostic(self):
        command = (
            "from pathlib import Path; Path('.engtrace/records/select/000000001.json').unlink()"
        )
        result = self.run_cli(*self.args, "--", sys.executable, "-c", command, code=2)
        self.assertIn("unknown", self.codes(result))
        self.run_cli("show", "observed", code=2)

    def test_selective_stdout_capture_records_a_short_report_without_duplicate_bindings(self):
        self.write("tools/check.sh", "echo 'line returned 1'\necho 'scratch' >&2\n")
        run = self.run_cli(
            *self.args, "--capture-stdout", "--", "sh", "tools/check.sh", "design/line.c"
        )["data"]
        self.assertEqual(run["spec"]["observed"], "line returned 1")
        self.assertEqual(run["spec"]["sources"], ["tools/check.sh"])

    def test_dry_run_and_discovery_before_installation_in_a_project(self):
        fields = self.run_cli("schema", "evidence")["data"]
        self.assertIn("subjects", fields["required"])
        probe = {"id": "pending", "kind": "software", "title": "Next", "uses": ["line@1"]}
        self.assertEqual(
            self.run_cli("save", "-", "--dry-run", spec=probe)["data"]["pin"], "pending@1"
        )
        self.run_cli("show", "pending", code=2)
        self.assertEqual(self.run_cli("list", "--kind", "software")["data"][0]["pin"], "app@1")

    def test_timeout_and_measurement_mode_never_save_a_pass(self):
        expired = self.run_cli(
            *self.args,
            "--timeout",
            "1",
            "--",
            sys.executable,
            "-c",
            "import time; time.sleep(10)",
            code=2,
        )
        self.assertIn("skipped", self.codes(expired))
        self.run_cli("show", "observed", code=2)
        test = self.run_cli("edit", "select")["data"]
        self.run_cli("save", "-", "--reviewed-by", "operator", spec=dict(test, mode="measurement"))
        args = ["select@2" if word == "select@1" else word for word in self.args]
        self.run_cli(*args, "--", sys.executable, "-c", "print('not a measurement')", code=2)
        self.run_cli("show", "observed", code=2)

    def test_process_evidence_cannot_be_substituted_for_a_different_input_set(self):
        code = "import sys; sys.stdout.buffer.write(b'x' * 1000000); print('done',file=sys.stderr)"
        result = self.run_cli(*self.args, "--", sys.executable, "-c", code)["data"]
        self.assertEqual(set(result["execution"]["inputs"]), {"select@1", "app@1", "line@1"})
        save(
            self,
            "target",
            "configuration",
            "Host",
            variant="one",
            roots=["app@1"],
            evidence=["observed@1"],
        )
        self.run_cli("check", "--config", "target")
        edit = self.run_cli("edit", "observed")["data"]
        self.run_cli("save", "-", "--reviewed-by", "operator", spec=edit, code=2)
        self.run_cli(
            "save", "-", "--reviewed-by", "operator", spec=dict(edit, observed="New result")
        )
        save(
            self,
            "target",
            "configuration",
            "Host",
            variant="one",
            roots=["app@1"],
            evidence=["observed@2"],
            base="target@1",
        )
        self.assertIn("no-source", self.codes(self.run_cli("check", "--config", "target", code=1)))

    def test_explicit_configuration_can_run_against_a_reused_board(self):
        from test_release import reader

        self.root /= "board"
        self.root.mkdir()
        self.command[-1] = str(self.root)
        config, _ = reader(self)
        args = [
            "run",
            "--test",
            "sweep@1",
            "--subject",
            "board@1",
            "--subject",
            "circuit@2",
            "--id",
            "new-run",
            "--tool",
            "Synthetic runner",
            "--reviewed-by",
            "operator",
        ]
        command = ["--", sys.executable, "-c", "print('checked')"]
        self.assertIn("stale", self.codes(self.run_cli(*args, *command, code=2)))
        result = self.run_cli(*args, "--config", "reader@1", *command)["data"]
        self.assertIn("circuit@2", result["execution"]["inputs"])
        self.assertNotIn("circuit@1", result["execution"]["inputs"])
        save(
            self,
            "reader",
            "configuration",
            "Reader",
            base="reader@1",
            **(config | {"evidence": ["new-run@1"]}),
        )
        self.run_cli("check", "--config", "reader")

    def test_process_cannot_run_after_validation_of_a_bad_result_request(self):
        script = "from pathlib import Path; Path('bad').touch()"
        self.run_cli(*self.args, "--base", "observed@1", "--", sys.executable, "-c", script, code=2)
        self.assertFalse((self.root / "bad").exists())
