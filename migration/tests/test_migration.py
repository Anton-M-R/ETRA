"""Public CLI trials with the real owner service and disposable projects."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

TOOL = Path(__file__).resolve().parents[1] / "etra-migrate"
ETRAD = os.environ.get("ETRAD_BIN", str(TOOL.parents[1] / "etrad"))


def snapshot(root):
    return {str(p.relative_to(root)): p.read_bytes() for p in root.rglob("*") if p.is_file()}


class Migration(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.source = self.root / "source"
        self.source.mkdir()
        (self.source / "notes.md").write_text("original")
        subprocess.run(
            [ETRAD, "create", "store"], cwd=self.root, check=True, stdout=subprocess.PIPE
        )

    def cli(self, *args, error=None, binary=None):
        proc = subprocess.run(
            [TOOL, *args],
            cwd=self.root,
            text=True,
            capture_output=True,
            check=False,
            env=dict(os.environ, ETRAD_BIN=str(binary)) if binary else None,
        )
        if error is not None:
            self.assertNotEqual(proc.returncode, 0)
            self.assertEqual(proc.stdout, "")
            self.assertNotIn("Traceback", proc.stderr)
            self.assertIn(error, proc.stderr)
            return
        self.assertEqual(proc.returncode, 0, proc.stderr)
        return json.loads(proc.stdout)

    def plan(self, *args, **kwargs):
        return self.cli("plan", "store", "source", "work", "session", *args, **kwargs)

    def copy(self, plan):
        return self.cli("copy", "session", "--approve", plan["copy_id"])

    def mixed_project(self):
        def git(repo, *args):
            subprocess.run(
                ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                cwd=repo,
                env={"PATH": "/usr/bin:/bin", "GIT_CONFIG_NOSYSTEM": "1"},
                check=True,
                capture_output=True,
            )

        project = self.source / ".engtrace"
        project.mkdir()
        (project / "project.json").write_text('{"format":1,"name":"fixture"}')

        def record(name, rev, kind, **fields):
            path = project / "records" / name / f"{rev:09d}.json"
            path.parent.mkdir(parents=True, exist_ok=True)
            data = {
                "pin": f"{name}@{rev}",
                "digest": f"declaration-{rev}",
                "spec": {"kind": kind, "id": name},
                "state": "accepted",
                **fields,
            }
            path.write_text(json.dumps(data))
            return path

        record("board", 1, "design")
        record("board", 2, "design")
        record("machine", 1, "configuration", inputs={"board@2": "declaration-2", "lost@1": "?"})
        (self.source / ".gitignore").write_text("*.FCStd\n")
        git(self.source, "init", "-q")
        git(self.source, "add", ".")
        git(self.source, "commit", "-qm", "base")
        (self.source / "notes.md").write_text("staged")
        git(self.source, "add", "notes.md")
        (self.source / "notes.md").write_text("latest")
        direction = record("direction", 1, "decision", state="draft")
        (self.source / "case.FCStd").write_bytes(b"\x00\xff")
        (self.source / "other.xyz").write_bytes(b"opaque")
        (self.source / ".env").write_text("do not copy")
        nested = self.source / "firmware"
        nested.mkdir()
        (nested / "main.c").write_text('#include "missing.h"')
        git(nested, "init", "-q")
        git(nested, "add", ".")
        git(nested, "commit", "-qm", "base")
        return direction

    def test_inventory_and_recovery_of_local_history_then_rollback(self):
        direction = self.mixed_project()
        before = snapshot(self.source)
        plan = self.plan()
        self.assertEqual(plan["authority"], "original")
        self.assertEqual(plan["revisions"], 4)
        self.assertEqual(plan["references"], 2)
        # This partial configuration has only an input map. One board revision is selected.
        self.assertEqual(plan["standalone"], 2)
        self.assertEqual(plan["untracked_revisions"], 1)
        review = json.loads(Path(plan["review"]).read_text())
        self.assertIn(str(direction.relative_to(self.source)), review["standalone"])
        self.assertIn("other.xyz", review["unknown"])
        self.assertIn(".env", {f["path"] for f in review["excluded"]})
        self.assertIn("lost@1", {m["target"] for m in review["missing"]})
        self.assertTrue(all(r["authority"] == "historical" for r in review["records"]))
        self.assertIn("inputs", {d["basis"] for d in review["dependencies"]})
        self.assertEqual({r["root"] for r in review["repositories"]}, {".", "firmware"})
        self.assertTrue(review["repositories"][0]["staged"])
        self.assertFalse((self.root / "work").exists())
        self.assertEqual(snapshot(self.source), before)

        copied = self.copy(plan)
        self.assertEqual(copied["authority"], "original")
        self.assertEqual(copied["stage"], "verified")
        self.assertIn("lost@1", {m["target"] for m in copied["missing"]})
        working = Path(copied["destination"])
        expected = {p: b for p, b in before.items() if ".git" not in Path(p).parts and p != ".env"}
        self.assertEqual(snapshot(working), expected)
        self.assertEqual(snapshot(Path(copied["restore"])), expected)
        self.cli("transfer", "session", "--approve", plan["copy_id"], error="approval")
        self.cli("transfer", "session", "--approve", copied["transfer_id"])
        handoff = self.cli("status", "session")
        self.assertEqual(handoff["authority"], "etra")
        self.assertEqual(handoff["verified_checkpoint"], copied["checkpoint"])
        self.assertEqual(handoff["destination"], str(working))
        self.assertTrue(handoff["gaps"])
        (working / "case.FCStd").write_bytes(b"changed")
        exported = self.cli("export", "session", "first")
        self.assertNotEqual(exported["checkpoint"], copied["checkpoint"])
        self.assertEqual(snapshot(self.root / "first"), snapshot(working))
        (working / "later.txt").write_text("after first export")
        (working / ".env").write_text("keep local")
        self.cli("rollback", "session", "last", error="excluded")
        self.assertEqual(self.cli("status", "session")["authority"], "etra")
        (working / ".env").unlink()
        result = self.cli("rollback", "session", "last")
        self.assertEqual(result["authority"], "original")
        self.assertTrue(result["detached"])
        self.assertEqual(snapshot(self.root / "last"), snapshot(working))
        self.assertEqual(snapshot(self.source), before)
        self.assertEqual(self.cli("status", "session")["stage"], "rolled_back")
        workspaces = subprocess.check_output(
            [ETRAD, "api", "store"], cwd=self.root, input=b'{"op":"native.list"}'
        )
        self.assertEqual(json.loads(workspaces)["workspaces"], [])

    def test_narrow_selection_and_conflicting_reimport(self):
        direction = self.mixed_project()
        plan = self.plan("--include", ".engtrace", "case.FCStd")
        review = json.loads(Path(plan["review"]).read_text())
        self.assertIn("notes.md", review["omitted"])
        self.copy(plan)
        self.assertFalse((self.root / "work" / "notes.md").exists())
        self.assertTrue((self.root / "work" / "case.FCStd").exists())
        direction.write_text(direction.read_text() + "\n")
        other = self.cli("plan", "store", "source", "alternative", "second")
        self.assertEqual(other["collisions"][0]["pin"], "direction@1")
        self.cli("copy", "second", "--approve", plan["copy_id"], error="approval")
        self.assertFalse((self.root / "alternative").exists())

    def test_decision_keeps_the_rejected_option_in_standalone_history(self):
        def revision(root, name, kind, inputs=(), **spec):
            path = root / ".engtrace" / "records" / name / "000000001.json"
            path.parent.mkdir(parents=True)
            path.write_text(
                json.dumps(
                    {
                        "pin": name + "@1",
                        "digest": name,
                        "inputs": {pin: pin.split("@")[0] for pin in inputs},
                        "spec": {"kind": kind, "id": name, **spec},
                    }
                )
            )
            return str(path.relative_to(self.source))

        # The chosen proposal has a historical reference but no selected inputs.
        chosen = revision(self.source, "first", "proposal", ["second@1"], changes=["second@1"])
        rejected = revision(self.source, "second", "proposal")
        other = revision(self.source / "nested", "first", "proposal")
        options = ["first@1", "second@1"]
        decision = revision(
            self.source, "pick", "decision", options, choice="first@1", options=options
        )
        revision(self.source, "kit", "configuration", ["pick@1"], roots=["pick@1"])
        review = json.loads(Path(self.plan()["review"]).read_text())
        self.assertEqual(set(review["standalone"]), {rejected, other})
        self.assertEqual(review["references"], 4)
        links = {e["from"] for e in review["dependencies"] if e["to"] == decision}
        self.assertEqual(links, {chosen, rejected})

    def test_nested_pin_conflict_is_reviewed_before_copy_and_stays_stable(self):
        paths = set()
        for root, value in [("first", 1), ("second", 2)]:
            register = self.source / root / ".engtrace"
            record = register / "records" / "board" / "000000001.json"
            record.parent.mkdir(parents=True)
            (register / "project.json").write_text('{"format":1,"name":"lab"}')
            record.write_text(
                json.dumps({"pin": "board@1", "digest": "same", "spec": {"value": value}})
            )
            paths.add(str(record.relative_to(self.source)))
        plan = self.plan()
        self.assertEqual(len(plan["collisions"]), 1)
        conflict = plan["collisions"][0]
        self.assertEqual(conflict["pin"], "board@1")
        self.assertEqual({conflict["path"], conflict["previous_path"]}, paths)
        self.assertNotEqual(conflict["sha256"], conflict["previous_sha256"])
        verified = self.copy(plan)
        self.assertEqual(verified["collisions"], plan["collisions"])
        active = self.cli("transfer", "session", "--approve", verified["transfer_id"])
        self.assertEqual(active["authority"], "etra")
        self.assertEqual(snapshot(self.source), snapshot(self.root / "work"))

    def test_retry_after_lost_detach_reply_rechecks_the_export(self):
        verified = self.copy(self.plan())
        self.cli("transfer", "session", "--approve", verified["transfer_id"])
        (self.root / "work" / "notes.md").write_text("new work")
        (self.root / "work" / "empty").mkdir()
        wrapper = self.root / "drop-reply"
        wrapper.write_text(f"""#!/usr/bin/env python3
import json, subprocess, sys
body = sys.stdin.buffer.read()
reply = subprocess.check_output([{ETRAD!r}, *sys.argv[1:]], input=body)
if body and json.loads(body)["op"] == "native.detach":
    sys.exit("dropped detach reply")
sys.stdout.buffer.write(reply)
""")
        wrapper.chmod(0o700)
        rollback = ("rollback", "session", "final")
        self.cli(*rollback, binary=wrapper, error="dropped detach reply")
        output = self.root / "final"
        moved = output.rename(self.root / "moved")
        self.cli(*rollback, error="export")
        moved.rename(output)
        (output / "notes.md").write_text("old work")
        self.cli(*rollback, error="export")
        (output / "notes.md").write_text("new work")
        (output / "empty").rmdir()
        self.cli(*rollback, error="export")
        self.assertEqual(self.cli("status", "session")["authority"], "etra")
        (output / "empty").mkdir()
        result = self.cli(*rollback)
        self.assertTrue(result["detached"])
        self.assertEqual(result["authority"], "original")

    def test_only_the_nearest_index_decides_if_a_revision_is_untracked(self):
        direction = self.mixed_project()
        nested = self.source / "firmware"
        tracked = nested / direction.relative_to(self.source)
        tracked.parent.mkdir(parents=True)
        tracked.write_bytes(direction.read_bytes())
        subprocess.run(["git", "add", ".engtrace"], cwd=nested, check=True)
        plan = self.plan()
        self.assertEqual(plan["revisions"], 5)
        self.assertEqual(plan["untracked_revisions"], 1)

    def test_revision_remains_visible_beyond_the_native_text_limit(self):
        record = self.source / ".engtrace/records/oversize/000000002.json"
        record.parent.mkdir(parents=True)
        with record.open("wb") as file:
            file.write(b'{"pin":"oversize@2","state":"accepted","inputs":{"other@1":"abc"}}')
            file.write(b" " * (16 * 1024 * 1024))
        plan = self.plan()
        self.assertEqual(plan["revisions"], 1)
        self.assertEqual(plan["unread_revisions"], 1)
        review = json.loads(Path(plan["review"]).read_text())
        self.assertEqual(review["records"][0]["pin"], "oversize@2")
        self.assertEqual(review["records"][0]["basis"], "filename only")
        self.assertIsNone(review["records"][0]["inputs"])
        self.assertTrue(plan["gaps"])

    def test_cancel_blocks_transfer_even_if_a_local_file_delays_detach(self):
        verified = self.copy(self.plan())
        local = self.root / "work" / ".env"
        local.touch()
        self.cli("cancel", "session", error="excluded")
        status = self.cli("status", "session")
        self.assertEqual(status["authority"], "original")
        self.assertNotIn("transfer_id", status)
        local.unlink()
        self.cli("transfer", "session", "--approve", verified["transfer_id"], error="cancelling")
        self.assertTrue(self.cli("cancel", "session")["detached"])

    def test_export_of_a_later_draft_cannot_offer_the_prior_transfer(self):
        verified = self.copy(self.plan())
        (self.root / "work" / "notes.md").write_text("before handoff")
        result = self.cli("export", "session", "separate")
        self.assertEqual(result["authority"], "original")
        self.assertNotEqual(result["checkpoint"], verified["checkpoint"])
        self.assertNotIn("transfer_id", result)
        self.assertEqual(self.cli("status", "session")["stage"], "changed")
        self.cli("transfer", "session", "--approve", verified["transfer_id"], error="changed")
        self.assertTrue(self.cli("cancel", "session")["detached"])
        self.assertEqual((self.root / "separate" / "notes.md").read_text(), "before handoff")

    def test_consent_covers_the_review_and_destination_parent(self):
        output = self.root / "output"
        output.mkdir()
        plan = self.cli("plan", "store", "source", "output/work", "session")
        output.rename(self.root / "moved")
        output.mkdir()
        self.cli("copy", "session", "--approve", plan["copy_id"], error="changed")
        self.assertFalse((output / "work").exists())
        review = Path(plan["review"])
        data = json.loads(review.read_text())
        data["destination"] = str(self.root / "different")
        review.write_text(json.dumps(data))
        self.cli("copy", "session", "--approve", plan["copy_id"], error="review changed")

    def test_refuse_copy_or_transfer(self):
        plan = self.plan()
        self.cli("copy", "session", "--approve", plan["inventory"], error="approval")
        self.assertEqual(self.cli("cancel", "session")["authority"], "original")
        self.cli("copy", "session", "--approve", plan["copy_id"], error="cancelled")
        self.assertFalse((self.root / "work").exists())
        again = self.cli("plan", "store", "source", "work", "again")
        verified = self.cli("copy", "again", "--approve", again["copy_id"])
        cancelled = self.cli("cancel", "again")
        self.assertEqual(cancelled["authority"], "original")
        self.assertTrue(cancelled["detached"])
        self.cli("transfer", "again", "--approve", verified["transfer_id"], error="cancelled")
        self.assertEqual(snapshot(self.source), snapshot(self.root / "work"))

    def test_drift_even_outside_selection_stops_copy(self):
        plan = self.plan("--include", "notes.md")
        (self.source / "later").touch()
        self.cli("copy", "session", "--approve", plan["copy_id"], error="inventory_changed")
        self.assertFalse((self.root / "work").exists())
        self.assertEqual(self.cli("cancel", "session")["authority"], "original")

    def test_transfer_requires_unchanged_source_restore_and_working_copy(self):
        verified = self.copy(self.plan())
        for folder in ("source", "work", verified["restore"]):
            file = self.root / folder / "notes.md"
            file.write_text("modified")
            self.cli("transfer", "session", "--approve", verified["transfer_id"], error="changed")
            self.assertEqual(self.cli("status", "session")["authority"], "original")
            file.write_text("original")

    def test_failed_restore_cannot_switch(self):
        plan = self.plan()
        Path(plan["restore"]).mkdir()
        (Path(plan["restore"]) / "extra").touch()
        self.cli("copy", "session", "--approve", plan["copy_id"], error="restore")
        state = self.cli("status", "session")
        self.assertEqual(state["authority"], "original")
        self.assertNotIn("transfer_id", state)
        self.cli("transfer", "session", "--approve", plan["copy_id"], error="staged")
        self.assertTrue(self.cli("cancel", "session")["detached"])

    def test_refuse_overlap_and_unsafe_selections_before_writing(self):
        for dest, session in [("source/copy", "safe"), ("work", "source/plan"), ("same", "same")]:
            self.cli("plan", "store", "source", dest, session, error="overlap")
        self.assertEqual(snapshot(self.source), {"notes.md": b"original"})
        self.assertFalse((self.root / "safe").exists())
        for name in (".env", "../source", "", "/"):
            self.plan("--include", name, error="selection")
        plan = self.plan()
        self.copy(plan)
        self.cli("export", "session", "source/export", error="overlap")
        self.assertFalse((self.source / "export").exists())


if __name__ == "__main__":
    unittest.main()
