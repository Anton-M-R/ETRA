"""Public CLI contracts in disposable engineering projects."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class Project(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        command = (
            [os.environ["ENGTRACE_BIN"]]
            if "ENGTRACE_BIN" in os.environ
            else [sys.executable, "-m", "engtrace"]
        )
        self.command = [*command, "--root", str(self.root)]

    def run_cli(self, *args, spec=None, code=0):
        proc = subprocess.run(
            [*self.command, *args],
            input=json.dumps(spec) if spec is not None else None,
            capture_output=True,
            text=True,
            check=False,
            timeout=15,
        )
        self.assertEqual(proc.returncode, code, (args, proc.stdout, proc.stderr))
        self.assertEqual(proc.stderr, "")
        reply = json.loads(proc.stdout)
        self.assertEqual(reply["format"], 1)
        self.assertEqual(reply["ok"], code == 0)
        return reply

    def init(self):
        return self.run_cli("init", "--name", "Tilt stand", "--control", "design/**")

    def codes(self, reply):
        return {d["code"] for d in reply["diagnostics"]}

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
        return path


class Overlay(Project):
    def test_existing_tree_starts_uncovered_and_stays_intact(self):
        native = self.write("design/frame.step", "existing geometry")
        self.write("notes/ideas.txt", "try a spring")
        self.init()
        self.run_cli("init", "--name", "Other", "--control", "notes/**", code=2)
        report = self.run_cli("check", code=1)
        self.assertEqual(self.codes(report), {"empty", "uncovered"})
        self.assertEqual(report["data"]["uncovered"], ["design/frame.step"])
        self.assertEqual(native.read_text(), "existing geometry")
        self.assertEqual(self.run_cli("list")["data"], [])

    def test_two_writers_cannot_reuse_a_revision(self):
        self.init()
        need = {"id": "view", "kind": "need", "title": "Read the dial"}
        first = self.run_cli("save", "-", spec=need)["data"]
        self.assertEqual(first["pin"], "view@1")
        self.assertEqual(first["state"], "draft")
        edit = self.run_cli("edit", "view")["data"]
        self.assertEqual(edit, dict(need, base="view@1"))
        edit["title"] = "Read the dial from the aisle"
        self.run_cli("save", "-", spec=edit)
        failed = self.run_cli("save", "-", spec=edit, code=2)
        self.assertEqual(self.codes(failed), {"conflict"})
        self.assertEqual(self.run_cli("show", "view@1")["data"]["spec"], need)
        self.assertEqual(self.run_cli("show", "view")["data"]["pin"], "view@2")

    def test_invalid_input_is_a_structured_error_without_writes(self):
        self.init()
        for bad in (
            {"id": "../away"},
            {"id": "x", "kind": "other", "title": "x"},
            {"id": "x", "kind": "need", "title": "x", "sorces": []},
        ):
            self.run_cli("save", "-", spec=bad, code=2)
        self.assertEqual(self.run_cli("list")["data"], [])


class Sources(Project):
    def setUp(self):
        super().setUp()
        self.init()
        self.drawing = self.write("design/frame.step", "revision one")
        self.need = {
            "id": "space",
            "kind": "need",
            "title": "Fit inside the tray",
            "sources": ["design/frame.step"],
        }
        self.run_cli("save", "-", spec=self.need)

    def test_outside_edits_deletes_and_new_files(self):
        self.write("scratch/notes", "unrelated")
        self.assertEqual(self.run_cli("check")["data"]["uncovered"], [])
        self.drawing.write_text("revision two")
        self.write("design/new.kicad_sch", "new work")
        report = self.run_cli("check", code=1)
        self.assertEqual(self.codes(report), {"changed", "uncovered"})
        self.drawing.unlink()
        self.assertIn("missing", self.codes(self.run_cli("check", code=1)))

    def test_duplicate_keys_and_symlinks_are_rejected(self):
        bad = self.write("bad.json", '{"id":"item","id":"other","kind":"need","title":"A"}')
        self.run_cli("save", str(bad), code=2)
        (self.root / "link").symlink_to(self.drawing)
        reply = self.run_cli("save", "-", spec=dict(self.need, id="b", sources=["link"]), code=2)
        self.assertIn("symlink", self.codes(reply))

    def test_direct_modification_and_disappearing_history(self):
        self.run_cli("save", "-", spec=dict(self.need, base="space@1", title="Fit flush"))
        old = next((self.root / ".engtrace/records/space").glob("*1.json"))
        old.write_text(old.read_text().replace("tray", "tray2"))
        self.assertIn("modified", self.codes(self.run_cli("check", code=2)))
        old.unlink()
        self.assertIn("modified", self.codes(self.run_cli("check", code=2)))


def git(project, *args):
    return subprocess.run(
        ["git", "-C", str(project), *args], text=True, capture_output=True, check=True
    ).stdout.strip()


def commit(project, subject="Save design inputs"):
    git(project, "add", ".")
    git(
        project,
        "-c",
        "user.name=Builder",
        "-c",
        "user.email=builder@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        subject,
    )
    return git(project, "rev-parse", "HEAD")


class GitProtection(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.init()
        self.run_cli("save", "-", spec={"id": "view", "kind": "need", "title": "Read the dial"})
        self.base = commit(self.root)

    def test_base_catches_removed_history_even_after_commit(self):
        record = next((self.root / ".engtrace/records/view").glob("*.json"))
        record.unlink()
        self.run_cli("save", "-", spec={"id": "space", "kind": "need", "title": "Fit the tray"})
        commit(self.root)
        self.assertIn("history", self.codes(self.run_cli("check", "--base", self.base, code=1)))
        self.run_cli("check", "--base", "missing-ref", code=2)

    def test_base_catches_weaker_coverage_but_allows_appending_a_revision(self):
        self.run_cli("save", "-", spec=dict(self.run_cli("edit", "view")["data"], title="Read it"))
        self.run_cli("check", "--base", self.base)
        project = self.root / ".engtrace/project.json"
        project.write_text(project.read_text().replace("design/**", "narrow/**"))
        self.assertIn("policy", self.codes(self.run_cli("check", "--base", self.base, code=1)))


def save(project, key, kind, title, *, reviewed=True, **details):
    args = ["save", "-"]
    if reviewed:
        args.extend(["--reviewed-by", "bench-team"])
    return project.run_cli(*args, spec={"id": key, "kind": kind, "title": title, **details})["data"]


class Tracing(Project):
    def setUp(self):
        super().setUp()
        self.init()
        save(
            self,
            "view",
            "need",
            "Read the dial",
            criterion="Visible at one metre",
            origin="Operator brief",
            conditions="Indoor light",
        )
        save(
            self,
            "adjust",
            "function",
            "Set tilt",
            uses=["view@1"],
            criterion="Can lock by hand",
            origin="Operator brief",
            conditions="Gloved use",
        )
        self.source = self.write("design/joint.json", '{"pitch": 30}')
        save(
            self,
            "hinge",
            "interface",
            "Pivot spacing",
            uses=["adjust@1"],
            sources=["design/joint.json"],
            reason="Both sides must align",
        )
        for key in ["plate", "fork"]:
            self.write(f"design/{key}.py", "# Solid generator")
            save(
                self,
                key,
                "mechanical",
                f"Machine the {key}",
                uses=["hinge@1"],
                sources=[f"design/{key}.py"],
                goal="Minimize overhang",
                constraints=["Leave travel"],
            )
        save(self, "paint", "preference", "Use matte finish", uses=["view@1"])

    def test_follow_a_reason_and_shared_consumers(self):
        upstream = self.run_cli("why", "fork")["data"]
        self.assertEqual(
            {n["pin"] for n in upstream["nodes"]}, {"fork@1", "hinge@1", "adjust@1", "view@1"}
        )
        self.assertIn({"from": "fork@1", "relation": "uses", "to": "hinge@1"}, upstream["edges"])
        affected = self.run_cli("impact", "design/joint.json")["data"]
        self.assertEqual({n["pin"] for n in affected["nodes"]}, {"hinge@1", "fork@1", "plate@1"})
        self.source.write_text('{"pitch": 32}')
        report = self.run_cli("check", code=1)
        self.assertEqual(report["data"]["needs_review"], ["fork@1", "hinge@1", "plate@1"])

    def test_reviewed_revision_invalidates_both_consumers_and_explains_changes(self):
        edit = self.run_cli("edit", "hinge")["data"]
        edit["reason"] = "Allow clearance"
        self.run_cli("save", "-", spec=edit)
        self.run_cli("check")  # a proposed revision does not replace a reviewed input
        self.run_cli("save", "-", "--reviewed-by", "reviewer", spec=dict(edit, base="hinge@2"))
        report = self.run_cli("check", code=1)
        self.assertIn("outdated", self.codes(report))
        self.assertEqual(report["data"]["needs_review"], ["fork@1", "plate@1"])
        history = self.run_cli("history", "hinge")["data"]
        self.assertEqual([r["state"] for r in history], ["reviewed", "draft", "reviewed"])
        changes = self.run_cli("diff", "hinge@1", "hinge@3")["data"]
        self.assertEqual(changes["reason"]["after"], "Allow clearance")
        affected = self.run_cli("impact", "hinge")["data"]
        self.assertIn("fork@1", {n["pin"] for n in affected["nodes"]})

    def test_orphan_draft_can_be_saved_but_never_passes_check(self):
        save(self, "r8", "position", "Sense motion", reviewed=False)
        self.assertIn("orphan", self.codes(self.run_cli("check", code=1)))
        self.run_cli(
            "save", "-", spec={"id": "any", "kind": "part", "title": "x", "uses": ["view"]}, code=2
        )
        self.run_cli(
            "save", "-", spec={"id": "any", "kind": "part", "title": "x", "uses": ["no@1"]}, code=2
        )
