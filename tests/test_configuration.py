"""Release gates for distinct choices, test procedures and evidence."""

from test_cli import Project, save


def software(project):
    project.init()
    save(
        project,
        "read",
        "need",
        "Show the selected channel",
        criterion="Return one digit",
        conditions="Host simulation",
        origin="Operator",
        verification="native",
    )
    for key in ["lookup", "decoder"]:
        save(
            project,
            key,
            "proposal",
            key.capitalize(),
            goal="Limit memory",
            reason="Small table",
            uses=["read@1"],
            reopen="Larger channel count",
            reviewed=key == "lookup",
        )
    save(
        project,
        "select",
        "decision",
        "Choose a table",
        options=["lookup@1", "decoder@1"],
        choice="lookup@1",
        reason="Fits in flash",
    )
    project.write("design/main.c", "int channel(void) {return 1;}\n")
    save(
        project,
        "firmware",
        "software",
        "Select channel",
        uses=["lookup@1"],
        sources=["design/main.c"],
    )
    save(
        project,
        "digits",
        "test",
        "Check digits",
        uses=["read@1"],
        mode="native",
        method="Exercise every channel",
        conditions="Host simulation",
    )
    project.write("design/log.txt", "8/8 correct")
    save(
        project,
        "run",
        "evidence",
        "Channel test",
        test="digits@1",
        subjects=["firmware@1"],
        outcome="pass",
        observed="8/8 correct",
        conditions="Host simulation",
        sources=["design/log.txt"],
    )
    return {
        "roots": ["firmware@1"],
        "decisions": ["select@1"],
        "evidence": ["run@1"],
        "variant": "standard",
    }


class Configuration(Project):
    def setUp(self):
        super().setUp()
        self.config = software(self)

    def select(self, **overrides):
        return save(self, "unit", "configuration", "Dial reader", **(self.config | overrides))

    def test_selected_proposal_excludes_other_option_and_tracks_evidence(self):
        self.select()
        report = self.run_cli("check", "--config", "unit@1")
        self.assertNotIn("decoder@1", report["data"]["pins"])
        self.assertEqual(report["data"]["mode"], "configuration")
        matrix = self.run_cli("matrix", "unit")["data"]
        self.assertEqual(matrix[0]["requirement"], "read@1")
        self.assertEqual(matrix[0]["passes"], ["run@1"])
        self.write("design/main.c", "int channel(void) {return -1;}\n")
        report = self.run_cli("check", "--config", "unit@1", code=1)
        self.assertIn("changed", self.codes(report))
        self.assertIn("stale", self.codes(report))
        self.assertEqual(self.run_cli("matrix", "unit")["data"][0]["passes"], [])
        self.assertIn("run@1", report["data"]["needs_review"])

    def test_no_decision_and_no_evidence_are_distinct_gaps(self):
        self.select(decisions=[], evidence=[])
        report = self.run_cli("check", "--config", "unit", code=1)
        self.assertTrue({"unselected", "unverified"} <= self.codes(report))

    def test_draft_in_selected_closure_blocks_and_unrelated_work_does_not(self):
        save(self, "idea", "preference", "Explore a knob", reviewed=False)
        self.select()
        self.run_cli("check", "--config", "unit")
        self.select(base="unit@1", reviewed=False)
        report = self.run_cli("check", "--config", "unit@2", code=1)
        self.assertIn("draft", self.codes(report))

    def test_evidence_mode_and_subject_must_match_the_actual_design(self):
        self.write("design/second.c", "void program(void) {}")
        save(
            self,
            "other",
            "software",
            "Second target",
            uses=["lookup@1"],
            sources=["design/second.c"],
        )
        self.select(roots=["other@1"])
        self.assertIn("unverified", self.codes(self.run_cli("check", "--config", "unit", code=1)))
        save(
            self,
            "measure",
            "test",
            "Inspect digits",
            uses=["read@1"],
            mode="inspection",
            method="Look at output",
            conditions="On bench",
        )
        report = self.run_cli("edit", "run")["data"]
        self.run_cli("save", "-", "--reviewed-by", "tester", spec=dict(report, test="measure@1"))
        self.select(base="unit@1", evidence=["run@2"])
        self.assertIn("unverified", self.codes(self.run_cli("check", "--config", "unit", code=1)))

    def test_neither_a_requirement_nor_an_empty_config_is_a_design(self):
        self.run_cli(
            "save",
            "-",
            spec={
                "kind": "configuration",
                "id": "empty",
                "roots": [],
                "title": "Empty",
                "variant": "one",
            },
            code=2,
        )
        self.run_cli(
            "save",
            "-",
            spec={
                "kind": "configuration",
                "id": "only",
                "roots": ["read@1"],
                "title": "Only",
                "variant": "one",
            },
            code=2,
        )
