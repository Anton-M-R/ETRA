"""Attest unchanged content once. A review does not modify any design revision."""

from test_cli import Project, commit, git, save


class DraftReview(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.init()
        self.source = self.write("design/channel.txt", "3\n")
        self.write("design/check.sh", 'test "$(cat design/channel.txt)" = 3\n')
        self.pins = ["read@1", "channel@1", "inspect@1", "trial@1", "unit@1"]
        save(
            self,
            "read",
            "need",
            "Use the third input",
            reviewed=False,
            origin="Bench",
            conditions="Host",
            criterion="Select input 3",
            verification="native",
        )
        save(
            self,
            "channel",
            "software",
            "Select the input",
            reviewed=False,
            uses=["read@1"],
            sources=["design/channel.txt"],
        )
        save(
            self,
            "inspect",
            "test",
            "Check the selected input",
            reviewed=False,
            mode="native",
            uses=["read@1"],
            method="Compare channel to 3",
            conditions="Host",
            sources=["design/check.sh"],
        )
        self.trial = self.run_cli(
            "run",
            "--id",
            "trial",
            "--test",
            "inspect@1",
            "--subject",
            "channel@1",
            "--tool",
            "POSIX sh",
            "--",
            "sh",
            "design/check.sh",
        )["data"]
        save(
            self,
            "unit",
            "configuration",
            "Fixture",
            reviewed=False,
            variant="one",
            roots=["channel@1"],
            evidence=["trial@1"],
        )
        self.base = commit(self.root)
        self.approve = ["approve", "--reviewed-by", "Reviewer"]

    def test_one_review_of_five_exact_drafts_preserves_the_run_and_releases(self):
        before = self.run_cli("check", "--config", "unit", code=1)
        self.assertCountEqual(before["data"]["drafts"], self.pins)
        planned = self.run_cli(*self.approve, *self.pins, "--dry-run")["data"]
        self.assertEqual(git(self.root, "status", "--porcelain"), "")
        self.assertEqual(self.run_cli(*self.approve, *self.pins)["data"], planned)
        self.assertEqual(len(git(self.root, "ls-files", "--others").splitlines()), 1)
        self.assertEqual(git(self.root, "diff"), "")
        self.assertEqual(planned["records"]["trial@1"], self.trial["digest"])
        after = self.run_cli("show", "trial")["data"]
        self.assertEqual(after["state"], "reviewed")
        self.assertEqual(after["digest"], self.trial["digest"])
        self.assertEqual(after["execution"], self.trial["execution"])
        self.assertEqual(after["approvals"][planned["digest"]], "Reviewer")
        self.assertEqual(self.run_cli("history", "trial")["data"], [after])
        self.run_cli("check", "--config", "unit", "--base", self.base)
        uncommitted = self.run_cli("release", "first", "unit@1", code=1)
        self.assertIn("uncommitted", self.codes(uncommitted))
        accepted = commit(self.root)
        release = self.run_cli("release", "first", "unit@1")["data"]
        self.assertEqual(release["records"], planned["records"])
        self.assertEqual(release["reviews"]["trial@1"], "Reviewer")
        self.assertEqual(self.run_cli("verify", "first")["data"], release)
        next((self.root / ".engtrace/reviews").glob("*.json")).unlink()
        self.assertIn("history", self.codes(self.run_cli("check", "--base", accepted, code=1)))
        self.assertIn("draft", self.codes(self.run_cli("check", "--config", "unit", code=1)))
        self.assertEqual(self.run_cli("verify", "first")["data"], release)

    def test_no_partial_approval_or_silent_loss_of_process_results(self):
        self.run_cli(*self.approve, "read@1", "channel", code=2)
        self.run_cli(*self.approve, "read@1", "read@1", code=2)
        self.run_cli(*self.approve, "read@1", "missing@1", code=2)
        edit = self.run_cli("edit", "trial")["data"]
        wrong = self.run_cli("save", "-", "--reviewed-by", "Reviewer", spec=edit, code=2)
        self.assertIn("approve", wrong["diagnostics"][0]["message"])
        self.source.write_text("4\n")
        rejected = self.run_cli(*self.approve, "read@1", "trial@1", code=2)
        self.assertIn("stale", self.codes(rejected))
        self.assertEqual(self.run_cli("show", "read")["data"]["state"], "draft")
        self.assertEqual(self.run_cli("show", "trial")["data"], self.trial)

    def test_review_checks_the_actual_record_after_a_merge(self):
        save(self, "idea", "proposal", "Use a switch", uses=["read@1"], reviewed=False)
        self.run_cli(*self.approve, "idea@1")
        path = next((self.root / ".engtrace/reviews").glob("*.json"))
        review = path.read_bytes()
        path.unlink()
        (self.root / ".engtrace/records/idea/000000001.json").unlink()
        save(self, "idea", "proposal", "Use a dial", uses=["read@1"], reviewed=False)
        path.write_bytes(review)
        rejected = self.run_cli("check", code=2)
        self.assertIn("pin-content", self.codes(rejected))
        self.assertIn("idea@1", rejected["diagnostics"][0]["message"])

    def test_a_review_cannot_accept_a_run_after_a_requirement_change(self):
        edit = self.run_cli("edit", "read")["data"]
        self.run_cli(
            "save", "-", "--reviewed-by", "Reviewer", spec=dict(edit, criterion="Use input 2")
        )
        result = self.run_cli(*self.approve, "trial@1", code=2)
        self.assertIn("stale", self.codes(result))
        self.assertIn("read@1", result["diagnostics"][0]["message"])

    def test_retirement_keeps_history_and_cannot_excuse_an_active_input(self):
        self.run_cli(*self.approve, *self.pins)
        commit(self.root)
        release = self.run_cli("release", "first", "unit@1")["data"]
        self.run_cli("retire", "read@1", "--reason", "Ignore the need", code=2)
        self.run_cli("retire", "channel@1", "--reason", "Use the new channel selector")
        for args in [[], ["--config", "unit"]]:
            report = self.run_cli("check", *args, code=1)
            self.assertIn("retired", self.codes(report))
        self.run_cli("release", "invalid", "unit@1", code=1)
        self.assertEqual(self.run_cli("verify", "first")["data"], release)
        self.run_cli("retire", "unit@1", "trial@1", "--reason", "Remove the old fixture")
        self.assertIn("uncovered", self.codes(self.run_cli("check", code=1)))
        self.source.unlink()
        report = self.run_cli("check")["data"]
        self.assertNotIn("channel@1", report["pins"])
        self.assertEqual(
            self.run_cli("show", "channel@1")["data"]["retirement"]["reason"],
            "Use the new channel selector",
        )
        self.assertEqual(self.run_cli("verify", "first")["data"], release)

    def test_unused_alternative_can_leave_the_working_set_without_losing_its_reason(self):
        save(self, "experimental", "proposal", "Use a jumper", uses=["read@1"], reviewed=False)
        self.run_cli("retire", "experimental@1", "--reason", "Requires a service visit")
        self.run_cli(*self.approve, "experimental@1", code=2)
        self.run_cli("check")
        edit = self.run_cli("edit", "experimental")["data"]
        changed = self.run_cli("save", "-", spec=dict(edit, title="Use a removable jumper"))
        self.assertIn(changed["data"]["pin"], self.run_cli("check")["data"]["pins"])
        self.assertIn("retirement", self.run_cli("history", "experimental")["data"][0])
