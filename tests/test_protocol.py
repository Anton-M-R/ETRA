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
