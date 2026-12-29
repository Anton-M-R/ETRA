"""Bindings to authoritative generator data and native outputs."""

import json

from test_cli import Project, save


class Bindings(Project):
    def setUp(self):
        super().setUp()
        self.init()
        save(self, "align", "need", "Locate tooling")
        self.table = {
            "joint": {"datum": "base corner", "parameters": {"pitch": {"value": 20, "unit": "mm"}}},
            "other": {"datum": "top edge", "parameters": {"pitch": {"value": 18, "unit": "mm"}}},
        }
        self.write("design/layout.json", json.dumps(self.table))

    def test_import_only_recorded_slice_without_copying_into_edit(self):
        for key in ["joint", "other"]:
            save(
                self,
                key,
                "interface",
                "Hole locations",
                uses=["align@1"],
                read={"path": "design/layout.json", "pointer": "/" + key},
            )
        data = self.run_cli("show", "joint")["data"]
        self.assertEqual(data["snapshot"], self.table["joint"])
        self.assertNotIn("parameters", self.run_cli("edit", "joint")["data"])
        self.table["other"]["parameters"]["pitch"]["value"] = 19
        self.write("design/layout.json", json.dumps(self.table))
        report = self.run_cli("check", code=1)
        self.assertEqual(report["data"]["needs_review"], ["other@1"])
        self.assertEqual(
            report["data"]["other_edits"], [{"pin": "joint@1", "path": "design/layout.json"}]
        )
        self.assertEqual(
            self.run_cli("show", "other")["data"]["snapshot"]["parameters"]["pitch"]["value"], 18
        )
        self.write("design/layout.json", "not-json")
        self.assertIn("changed", self.codes(self.run_cli("check", code=1)))

    def test_no_overrides_or_missing_pointer(self):
        spec = {
            "id": "joint",
            "kind": "interface",
            "title": "Hole locations",
            "uses": ["align@1"],
            "read": {"path": "design/layout.json", "pointer": "/joint"},
        }
        self.run_cli("save", "-", spec=dict(spec, datum="overwrite"), code=2)
        spec["read"]["pointer"] = "/missing"
        self.run_cli("save", "-", spec=spec, code=2)

    def test_generator_and_output_are_both_controlled(self):
        self.write("design/model.py", "# generator")
        output = self.write("design/shape.step", "solid")
        save(
            self,
            "plate",
            "mechanical",
            "Tooling plate",
            uses=["align@1"],
            goal="Use less stock",
            constraints=["Keep hole spacing"],
            sources=["design/model.py", "design/layout.json"],
            outputs=["design/shape.step"],
        )
        self.run_cli("check")
        output.write_text("changed")
        self.assertEqual(self.run_cli("check", code=1)["data"]["needs_review"], ["plate@1"])
