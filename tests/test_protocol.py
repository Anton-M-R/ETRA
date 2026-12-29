"""Public CLI protocol, including the two opt-in text outputs."""

import json
import subprocess

from test_cli import Project, save


class Protocol(Project):
    def test_usage_errors_are_machine_readable(self):
        for args in [[], ["unknown"], ["save"], ["release", "v1"]]:
            reply = self.run_cli(*args, code=2)
            self.assertIn("usage", self.codes(reply))

    def test_dot_escapes_native_text_and_preserves_input_direction(self):
        self.init()
        save(self, "move", "need", 'Raise "plate"\nwithout impact')
        save(self, "lift", "function", "Lift plate", uses=["move@1"])
        result = subprocess.run(
            [*self.command, "graph", "lift", "--dot"], check=True, text=True, capture_output=True
        )
        self.assertIn('"lift@1" -> "move@1"', result.stdout)
        self.assertIn(json.dumps('Raise "plate"\nwithout impact')[1:-1], result.stdout)
        self.assertEqual(result.stderr, "")

    def test_schema_distinguishes_operating_pins_and_history_before_initialization(self):
        kinds = self.run_cli("schema")["data"]["kinds"]
        self.assertIn("interface", kinds["mechanical"]["relations"]["uses"])
        self.assertNotIn("evidence", kinds["software"]["relations"]["uses"])
        self.assertEqual(kinds["decision"]["references"]["options"], ["proposal"])
        self.assertEqual(kinds["compatibility"]["references"]["previous"], ["schematic"])
        self.assertIn("constraint", kinds["configuration"]["references"]["exclude"])
        self.assertEqual(kinds["configuration"]["relations"]["decisions"], ["decision"])
        self.assertEqual(kinds["schematic"]["relations"]["roles[].basis"], ["calculation"])
        self.assertIn("bom", kinds["bom"]["relations"]["lines[].item"])
        self.assertIn("positions", kinds["bom"]["nested"]["lines"]["optional"])

    def test_record_discovery_includes_relevant_nested_types(self):
        schema = self.run_cli("schema", "schematic")["data"]
        self.assertIn("refs", schema["nested"]["roles"]["required"])
        self.assertIn("limits", schema["nested"]["roles"]["optional"])
        self.assertIn("path", schema["nested"]["read"]["required"])
        self.assertEqual(schema["types"]["roles"], "array")
        self.assertEqual(schema["types"]["read"], "object")
        self.assertIn("quality", self.run_cli("schema", "test")["data"]["relations"]["uses"])
