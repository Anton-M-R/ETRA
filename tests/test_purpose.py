"""Routine features inherit purpose. A choice keeps the engineer's reasoning."""

import json

from test_cli import Project, save


class Purpose(Project):
    def setUp(self):
        super().setUp()
        self.init()
        save(self, "alarm", "need", "Signal a jam", origin="Operator")
        save(
            self,
            "indicate",
            "function",
            "Drive a visible indicator",
            uses=["alarm@1"],
            origin="Operator trial",
        )
        save(self, "lamp", "proposal", "Use a lamp", uses=["indicate@1"])
        save(self, "flag", "proposal", "Use a flag", uses=["indicate@1"], reviewed=False)
        save(
            self,
            "decide",
            "decision",
            "Select the lamp",
            options=["lamp@1", "flag@1"],
            choice="lamp@1",
            reason="The flag is hidden by the guard.",
            assessment={
                "without": "A jam could go unnoticed.",
                "existing": "No indicator is visible.",
                "simpler": "A passive flag is hidden by the guard.",
            },
        )
        save(
            self,
            "input",
            "constraint",
            "Define reset at startup",
            origin="Lamp driver interface",
            uses=["lamp@1"],
        )
        self.components = {
            "R1": {
                "value": "10k",
                "pins": {"1": "RESET", "2": "VCC"},
                "fields": {"Role": "Hold reset high", "Tolerance": "5%"},
            },
            "H1": {"value": "M3", "pins": {}},
            "H2": {"value": "M3", "pins": {}},
        }
        self.write("design/net.json", json.dumps({"components": self.components}))
        self.write("design/circuit.plan", "Synthetic lamp")
        save(
            self,
            "lamp-sch",
            "schematic",
            "Lamp circuit",
            uses=["lamp@1", "input@1"],
            sources=["design/circuit.plan"],
            read={"path": "design/net.json"},
            roles=[{"refs": ["H1", "H2"], "title": "Locate the board at the window"}],
        )
        save(
            self,
            "unit",
            "configuration",
            "Lamp",
            roots=["lamp-sch@1"],
            variant="red",
            decisions=["decide@1"],
        )

    def test_native_role_and_repeated_features_share_the_circuit_justification(self):
        self.run_cli("check")
        pullup = self.run_cli("why", "lamp-sch:R1", "--config", "unit")["data"]
        self.assertEqual(pullup["position"]["title"], "Hold reset high")
        self.assertEqual(pullup["position"]["pins"]["1"], "RESET")
        self.assertEqual(pullup["position"]["tolerance"], "5%")
        self.assertTrue(
            {"indicate@1", "input@1", "alarm@1", "decide@1"} <= {n["pin"] for n in pullup["nodes"]}
        )
        for ref in ["H1", "H2"]:
            hole = self.run_cli("why", "lamp-sch:" + ref)["data"]["position"]
            self.assertEqual(hole["title"], "Locate the board at the window")
            self.assertEqual(hole["ref"], ref)
        self.assertEqual(len(self.run_cli("list")["data"]), 8)

    def test_review_asks_about_removal_existing_work_and_a_simpler_option(self):
        review = self.run_cli("review", "unit")["data"]
        self.assertEqual(set(review["questions"]), {"without", "existing", "simpler"})
        self.assertEqual(
            review["decisions"][0]["assessment"]["existing"], "No indicator is visible."
        )
        self.assertEqual(review["decisions"][0]["options"], ["lamp@1", "flag@1"])
        self.assertFalse(review["necessity_verified"])

    def test_preference_alone_does_not_justify_a_design(self):
        save(self, "finish", "preference", "Use green", uses=["alarm@1"])
        self.write("design/bracket.py", "# Feature")
        save(
            self,
            "extra",
            "mechanical",
            "Add trim",
            uses=["finish@1"],
            sources=["design/bracket.py"],
            goal="Use green paint",
            constraints=["Light"],
        )
        self.assertIn("no-purpose", self.codes(self.run_cli("check", code=1)))
