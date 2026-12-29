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
        assessment={
            "without": "No digit appears.",
            "existing": "There is no decoder.",
            "simpler": "A constant would hide changes.",
        },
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

    def test_one_passing_subject_does_not_cover_a_second_independent_implementation(self):
        self.write("design/alt.c", "int channel(void) {return 2;}")
        save(
            self,
            "alternate",
            "software",
            "Second implementation",
            uses=["lookup@1"],
            sources=["design/alt.c"],
        )
        self.select(roots=["firmware@1", "alternate@1"])
        result = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("untested-design", self.codes(result))
        self.assertIn("alternate@1", result["data"]["needs_review"])

    def test_query_resolves_selected_pin_even_if_a_new_draft_exists(self):
        self.select()
        changed = dict(self.run_cli("edit", "firmware")["data"], title="Explore a sleep mode")
        self.run_cli("save", "-", spec=changed)
        data = self.run_cli("why", "firmware", "--config", "unit")["data"]
        pins = {n["pin"] for n in data["nodes"]}
        self.assertIn("firmware@1", pins)
        self.assertNotIn("firmware@2", pins)

    def test_empty_report_is_not_usable_evidence(self):
        for index, content in enumerate(["", " \t\n"], 1):
            self.write("design/log.txt", content)
            self.run_cli(
                "save", "-", "--reviewed-by", "tester", spec=self.run_cli("edit", "run")["data"]
            )
            self.select(evidence=[f"run@{index + 1}"], base=None if index == 1 else "unit@1")
            report = self.run_cli("check", "--config", "unit", code=1)
            self.assertIn("empty-source", self.codes(report))


class SharedFit(Project):
    def test_shared_fit_needs_both_consumer_revisions_in_one_check(self):
        self.shared_fit(False)

    def test_shared_datum_reaches_both_designs_through_local_interfaces(self):
        self.shared_fit(True)

    def shared_fit(self, derived):
        self.init()
        save(
            self,
            "attach",
            "need",
            "Align parts",
            verification="calculation",
            conditions="Worst limits",
            criterion="No interference",
            origin="Drawing",
        )
        save(
            self,
            "joint",
            "interface",
            "Alignment datum",
            uses=["attach@1"],
            verification="calculation",
        )
        for key in ["plate", "knob"]:
            datum = "joint@1"
            if derived:
                save(self, key + "-datum", "interface", "Local reference", uses=[datum])
                datum = key + "-datum@1"
            self.write(f"design/{key}.py", "# geometry")
            save(
                self,
                key,
                "mechanical",
                key.title(),
                uses=[datum],
                sources=[f"design/{key}.py"],
                goal="Light",
                constraints=["Keep hole center"],
            )
        save(
            self,
            "fit",
            "test",
            "Fit",
            uses=["joint@1", "attach@1"],
            method="Corner cases",
            mode="calculation",
            conditions="Worst limits",
        )
        self.write("design/log", "No interference")
        save(
            self,
            "trial",
            "evidence",
            "Check",
            test="fit@1",
            subjects=["plate@1"],
            observed="Fits",
            conditions="Worst limits",
            outcome="pass",
            sources=["design/log"],
        )
        save(
            self,
            "unit",
            "configuration",
            "Hinge",
            roots=["plate@1", "knob@1"],
            variant="one",
            evidence=["trial@1"],
        )
        report = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("fit", self.codes(report))
        self.run_cli(
            "save",
            "-",
            "--reviewed-by",
            "tester",
            spec=dict(self.run_cli("edit", "trial")["data"], subjects=["plate@1", "knob@1"]),
        )
        self.run_cli(
            "save",
            "-",
            "--reviewed-by",
            "tester",
            spec=dict(self.run_cli("edit", "unit")["data"], evidence=["trial@2"]),
        )
        self.run_cli("check", "--config", "unit")


class ReviewScope(Project):
    def setUp(self):
        super().setUp()
        self.config = software(self)
        save(self, "unit", "configuration", "Reader", **self.config)

    def test_conflicting_result_with_other_id_removes_the_pass(self):
        self.write("design/rerun.log", "Only 3/8")
        save(
            self,
            "rerun",
            "evidence",
            "Contradiction",
            test="digits@1",
            subjects=["firmware@1"],
            conditions="Host",
            observed="3/8",
            outcome="fail",
            sources=["design/rerun.log"],
        )
        report = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("conflicting-evidence", self.codes(report))
        self.assertEqual(self.run_cli("matrix", "unit")["data"][0]["passes"], [])

    def test_decision_review_asks_for_judgment_once_not_per_feature(self):
        choice = self.run_cli("edit", "select")["data"]
        choice.pop("assessment", None)
        self.run_cli("save", "-", "--reviewed-by", "tester", spec=choice)
        save(
            self,
            "unit",
            "configuration",
            "Reader",
            base="unit@1",
            **(self.config | {"decisions": ["select@2"]}),
        )
        report = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("judgment", self.codes(report))
        self.assertIn("assessment", self.run_cli("schema", "need")["data"]["optional"])

    def test_derived_requirement_needs_allocation_or_a_scoped_explanation(self):
        save(
            self,
            "silent",
            "constraint",
            "Dim the panel in night mode",
            uses=["read@1"],
            origin="Night variant brief",
        )
        report = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("unallocated", self.codes(report))
        exclude = {"silent@1": "This configuration has no night mode."}
        save(self, "unit", "configuration", "Reader", base="unit@1", exclude=exclude, **self.config)
        self.run_cli("check", "--config", "unit")
        self.assertEqual(self.run_cli("review", "unit")["data"]["exclude"], exclude)
        self.run_cli(
            "save",
            "-",
            "--reviewed-by",
            "teams",
            spec=dict(self.run_cli("edit", "silent")["data"], title="Dim by day too"),
        )
        self.assertIn("unallocated", self.codes(self.run_cli("check", "--config", "unit", code=1)))

    def test_draft_dropping_an_input_does_not_make_it_unregistered(self):
        draft = self.run_cli("edit", "firmware")["data"]
        self.run_cli("save", "-", spec=dict(draft, sources=[]))
        self.run_cli("check", "--config", "unit")


class Clarifications(Project):
    def setUp(self):
        super().setUp()
        self.config = software(self)
        save(self, "unit", "configuration", "Reader", **self.config)
        self.args = [
            "save",
            "-",
            "--reviewed-by",
            "reviewer",
            "--clarification",
            "Correct a spelling error. The acceptance check is unchanged.",
        ]

    def test_title_only_clarification_keeps_evidence_and_discloses_the_decision(self):
        from test_cli import commit, git

        git(self.root, "init", "-q")
        change = dict(
            self.run_cli("edit", "read")["data"], title="Show the selected channel number"
        )
        self.run_cli(*self.args, spec=change)
        report = self.run_cli("check", "--config", "unit")["data"]
        self.assertIn("read@1", report["pins"])
        self.assertEqual(report["matrix"][0]["passes"], ["run@1"])
        decisions = report["clarifications"]
        self.assertEqual(decisions[0]["pin"], "read@2")
        self.assertEqual(decisions[0]["base"], "read@1")
        self.assertEqual(decisions[0]["reviewer"], "reviewer")
        self.assertEqual(self.run_cli("review", "unit")["data"]["clarifications"], decisions)
        self.assertEqual(
            self.run_cli("why", "firmware", "--config", "unit")["data"]["clarifications"], decisions
        )
        commit(self.root)
        released = self.run_cli("release", "clarified", "unit@1")["data"]
        self.assertEqual(released["clarifications"], decisions)
        self.assertEqual(self.run_cli("verify", "clarified")["data"], released)
        change = dict(self.run_cli("edit", "read")["data"], criterion="Two digits")
        self.run_cli("save", "-", "--reviewed-by", "engineer", spec=change)
        self.assertIn("outdated", self.codes(self.run_cli("check", "--config", "unit", code=1)))

    def test_cannot_use_clarification_to_change_acceptance_or_refresh_a_source(self):
        change = dict(self.run_cli("edit", "read")["data"], title="Show both digits")
        self.run_cli(*self.args, spec=dict(change, criterion="Two digits"), code=2)
        self.run_cli("save", "-", "--clarification", "Just a typo", spec=change, code=2)
        edit = self.run_cli("edit", "firmware")["data"]
        self.write("design/main.c", "changed")
        self.run_cli(*self.args, spec=dict(edit, title="Updated firmware"), code=2)
        self.assertEqual(self.run_cli("show", "read")["data"]["pin"], "read@1")


class EvidenceScope(Project):
    def setUp(self):
        super().setUp()
        self.config = software(self)
        save(self, "unit", "configuration", "Reader", **self.config)

    def test_a_second_procedure_cannot_hide_a_contradictory_result_on_this_subject(self):
        save(
            self,
            "repeat",
            "test",
            "Repeat at power-up",
            mode="native",
            uses=["read@1"],
            method="Exercise every digit after reset",
            conditions="Host simulation",
        )
        self.write("design/reset.log", "The last digit failed")
        save(
            self,
            "reset",
            "evidence",
            "Power-up",
            test="repeat@1",
            subjects=["firmware@1"],
            observed="7/8",
            conditions="Host simulation",
            outcome="fail",
            sources=["design/reset.log"],
        )
        report = self.run_cli("check", "--config", "unit", code=1)
        self.assertIn("conflicting-evidence", self.codes(report))
        self.assertEqual(report["data"]["matrix"][0]["passes"], [])
        self.write("design/reset.log", "8/8 on repeat")
        edit = self.run_cli("edit", "reset")["data"]
        self.run_cli(
            "save", "-", "--reviewed-by", "tester", spec=dict(edit, outcome="pass", observed="8/8")
        )
        self.run_cli("check", "--config", "unit")

    def test_an_assembly_test_must_not_qualify_an_unrelated_implementation(self):
        save(
            self,
            "clock",
            "need",
            "Count ticks",
            origin="Timing brief",
            conditions="Host",
            criterion="Monotone",
            verification="calculation",
        )
        self.write("design/predict.py", "# Timing model")
        self.write("design/clock.c", "int tick;")
        save(
            self,
            "timing",
            "calculation",
            "Clock model",
            uses=["clock@1"],
            sources=["design/predict.py"],
        )
        save(
            self, "timer", "software", "Count ticks", uses=["timing@1"], sources=["design/clock.c"]
        )
        save(self, "set", "assembly", "Complete instrument", uses=["firmware@1", "timer@1"])
        save(
            self,
            "simulation",
            "test",
            "Model ticks",
            mode="calculation",
            uses=["clock@1"],
            method="Compute range",
            conditions="Host",
        )
        self.write("design/timing.log", "Monotone")
        save(
            self,
            "model",
            "evidence",
            "Check model",
            test="simulation@1",
            subjects=["timing@1"],
            observed="Monotone",
            conditions="Host",
            outcome="pass",
            sources=["design/timing.log"],
        )
        edit = self.run_cli("edit", "run")["data"]
        self.run_cli("save", "-", "--reviewed-by", "tester", spec=dict(edit, subjects=["set@1"]))
        save(
            self,
            "unit",
            "configuration",
            "Complete instrument",
            base="unit@1",
            **(self.config | {"roots": ["set@1"], "evidence": ["run@2", "model@1"]}),
        )
        report = self.run_cli("check", "--config", "unit", code=1)
        self.assertEqual(
            [d["pin"] for d in report["diagnostics"] if d["code"] == "untested-design"], ["timer@1"]
        )
