"""Run a local owner rehearsal or the full offline software qualification."""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import unittest
from hashlib import sha256
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HOST = ROOT / "agents" / "etra_host.py"
BINARY = Path(os.environ.get("ETRAD_BIN", ROOT / "etrad")).resolve()


def contents(folder):
    return {str(p.relative_to(folder)): p.read_bytes() for p in folder.rglob("*") if p.is_file()}


def slot(folder, center, width):
    """Write an OpenSCAD input and its declared quantities. Never execute the input."""
    drawing = f"translate([0, {center}, 0]) cube([18, {width}, 4], center=true);\n"
    (folder / "slot.scad").write_text(drawing)
    length = {"kind": "length", "unit": "mm", "basis": "estimate"}
    term = dict(length, mode="nominal", uses=["file:slot.scad"])
    limit = dict(length, op="sum", modes=["nominal"])
    document = {
        "schema": "etra.engineering/1",
        "quantities": {
            "center": dict(term, value=str(center)),
            "half_width": dict(term, value=str(width // 2)),
        },
        "checks": {
            "edge": dict(limit, inputs=["center", "half_width"], lower="37", upper="37"),
            "size": dict(limit, inputs=["half_width"], lower="3", upper="3"),
        },
        "records": {
            "beam": {"kind": "claim", "uses": ["edge"]},
            "trigger": {"kind": "test", "uses": ["beam"]},
            "finish": {"kind": "test"},
        },
    }
    (folder / "etra.json").write_text(json.dumps(document, indent=2))


def plate(folder, pin, datum):
    """Declare one locating pin in machine coordinates and the drawing's local datum."""
    (folder / "pin.scad").write_text(f"translate([{pin}, 8, 0]) cylinder(h=7, r=2);\n")
    (folder / "datum.txt").write_text(f"x_mm={datum}\n")
    axis = {"kind": "position", "unit": "mm", "basis": "estimate"}
    document = {
        "schema": "etra.engineering/1",
        "quantities": {
            "pin": dict(axis, mode="setup", value=str(pin), uses=["file:pin.scad"]),
            "origin": dict(axis, mode="setup", value=str(datum), uses=["file:datum.txt"]),
        },
        "checks": {
            "fit": dict(
                axis,
                op="difference",
                inputs=["pin", "origin"],
                modes=["setup"],
                lower="45",
                upper="45",
            )
        },
        "records": {
            "drawing": {"kind": "claim", "uses": ["fit", "file:holes.csv"]},
            "jig": {"kind": "test", "uses": ["drawing"]},
        },
    }
    (folder / "etra.json").write_text(json.dumps(document, indent=2))


class Journey(unittest.TestCase):
    def setUp(self):
        self.root = Path(
            self.enterContext(tempfile.TemporaryDirectory(prefix="etra trial "))
        ).resolve()
        self.env = {
            "HOME": str(self.root),
            "TMPDIR": str(self.root),
            "PATH": os.environ.get("PATH", os.defpath),
            "ETRAD_BIN": str(BINARY),
            "PYTHONDONTWRITEBYTECODE": "1",
        }
        self.source = self.root / "source"
        self.source.mkdir()
        self.store = "history"
        self.project = self.command("create", self.store)["project"]

    def invoke(self, label, args, body, refused=None):
        proc = subprocess.run(
            args,
            check=False,
            cwd=self.root,
            env=self.env,
            text=True,
            capture_output=True,
            timeout=30,
            input=json.dumps(body) if body else "",
        )
        if refused:
            self.assertGreater(proc.returncode, 0, f"{label} should refuse {refused}")
            self.assertEqual(proc.stdout, "")
            self.assertIn(refused, proc.stderr)
            return
        self.assertEqual(proc.returncode, 0, f"{label} failed. {proc.stderr.strip()}")
        return json.loads(proc.stdout)

    def command(self, *args, body=None, refused=None):
        label = body["op"] if body else args[0]
        reply = self.invoke(label, [BINARY, *args], body, refused)
        if refused:
            return
        self.assertEqual(reply["protocol"], 1)
        if args[0] != "create":
            self.assertEqual(reply["project"], self.project)
        return reply

    def api(self, op, refused=None, **fields):
        return self.command("api", self.store, body=dict(op=op, **fields), refused=refused)

    def host(self, *args, body=None):
        return self.invoke(f"host {args[0]}", [sys.executable, "-B", HOST, self.store, *args], body)

    def decision(self, op, reason, **fields):
        rev = self.api("status")["revision"]
        return self.api(
            op, request_id=f"{op}-{rev}", expected_revision=rev, reason=reason, **fields
        )

    def adopt(self):
        before = contents(self.source)
        inventory = self.api("native.inventory", source="source")
        adopted = self.api(
            "native.adopt",
            source="source",
            include=["."],
            inventory=inventory["inventory"],
            proposal="original",
            destination="original",
            request_id="adopt",
        )
        self.assertEqual(contents(self.source), before)
        self.assertEqual(contents(self.root / "original"), before)
        return adopted["checkpoint"]

    def fork(self, base, name):
        receipt = self.api(
            "native.fork",
            checkpoint=base,
            proposal=name,
            destination=name,
            request_id=name,
        )
        self.assertEqual(self.api("compare", left=base, right=receipt["checkpoint"])["changes"], [])
        return self.root / name

    def restore(self, checkpoint, expected, destination="restored"):
        reply = self.command("open", self.store, "restore", checkpoint, destination)
        self.assertEqual(reply["checkpoint"], checkpoint)
        self.assertEqual(contents(self.root / destination), expected)

    def capture(self, name, parent=None):
        opts = ["--request-id", f"capture-{name}"]
        if parent:
            branch = self.command(
                "open", self.store, "branch", name, parent, "--request-id", f"branch-{name}"
            )
            self.assertEqual(branch["parent"], parent)
            opts.extend(["--expected", branch["checkpoint"]])
        receipt = self.command("open", self.store, "capture", name, "source", *opts)
        return receipt["checkpoint"]

    def test_handoff(self):
        """A new offline worker sees a direct edit and the previous worker's late answer."""
        self.assertTrue(HOST.is_file(), f"Missing {HOST}. Unpack agents/ alongside qualification/.")
        self.decision("goal", "Limit stray light.", text="Narrow the slot to 6 mm.")
        slot(self.source, 31, 12)
        (self.source / "notes.txt").write_text("Outside this assignment.\n")
        base = self.capture("initial")
        stop = "Stop after one layout comparison."
        next_check = "Calculate the top edge of the slot."

        def handoff(name, model):
            provider = f"offline-{name}"
            terms = {
                "mode": "assess",
                "purpose": "Review the light gate.",
                "questions": ["Where is the top edge?"],
                "deliverable": "A coordinate in mm.",
                "stop_rule": stop,
                "checkpoints": [base],
                "read_paths": ["slot.scad", "etra.json"],
                "models": [{"provider": provider, "model": model}],
            }
            delegation = self.host("delegate", "-", body=terms)["delegation"]
            return self.host(
                "handoff",
                delegation,
                "--provider",
                provider,
                "--model",
                model,
                "--out",
                name,
                "--base",
                base,
                "--approach",
                "Calculate from the slot dimensions.",
                "--next-check",
                next_check,
            )

        first = handoff("first", "reed")
        summary = "At a center of 31 mm, a 6 mm slot ends at 34 mm."
        (self.root / "first/result.json").write_text(
            json.dumps({"outcome": "answered", "summary": summary})
        )
        goal = "Use a 6 mm slot and keep the original upper edge."
        self.decision("goal", "Preserve optical alignment.", text=goal)
        late = self.host("collect", "first")
        self.assertEqual(late["standing"], "late")
        self.api(
            "agent.evaluate",
            request_id="reject-late",
            assignment=first["assignment"],
            result=late["result"],
            disposition="accepted",
            reason="Old answer.",
            refused="not_ready",
        )
        revised = self.fork(base, "revised")
        slot(revised, 34, 6)
        # Do not call native.sync here. The real host must detect the new work at handoff.
        second = handoff("second", "larch")
        self.assertNotEqual(second["attempt"], first["attempt"])
        package = self.root / "second"
        brief = json.loads((package / "brief.json").read_text())
        self.assertEqual(brief["owner"]["goal"], goal)
        self.assertEqual(brief["owner"]["stop_rule"], stop)
        self.assertEqual(brief["assignment"]["next_check"], next_check)
        self.assertEqual(brief["basis"]["base"], base)
        (earlier,) = brief["predecessor"]["results"]
        self.assertEqual((earlier["standing"], earlier["summary"]), ("late", summary))
        (workspace,) = brief["basis"]["native"]["workspaces"]
        self.assertEqual(workspace["relation"], "later_draft_of_base")
        self.assertEqual(
            workspace["checkpoint"], self.api("native.status", proposal="revised")["checkpoint"]
        )
        self.assertEqual({x["path"] for x in workspace["changes"]}, {"slot.scad", "etra.json"})
        self.assertNotIn("notes.txt", json.dumps(brief))
        self.assertEqual(
            contents(package / "files"),
            {name: (self.source / name).read_bytes() for name in ["slot.scad", "etra.json"]},
        )

        # Snapshot while the grant is live. It must still work on the original project.
        self.api("recovery.backup", destination="active")
        answer = {
            "outcome": "answered",
            "summary": "The original upper edge is at 37 mm.",
            "limits": ["The later draft needs its own review."],
            "reported_model": "larch",
        }
        (package / "result.json").write_text(json.dumps(answer))
        result = self.host("collect", "second")
        self.assertEqual(result["standing"], "current")
        replay = self.host("collect", "second")
        self.assertEqual(replay["result"], result["result"])
        self.assertIs(replay["replayed"], True)
        accepted = self.api(
            "agent.evaluate",
            request_id="accept",
            assignment=second["assignment"],
            result=result["result"],
            disposition="accepted",
            reason="31 + 12 / 2 = 37.",
        )
        self.assertIs(accepted["engineering_credit"], False)
        self.assertEqual(accepted["delegation_state"], "completed")
        self.assertIsNone(self.api("status")["intent"])
        self.assertEqual(self.api("agent.status")["effects"], [])
        self.restore(workspace["checkpoint"], contents(revised))
        self.api("recovery.restore", backup="active", destination="clone")
        self.store = "clone"
        agents = self.api("agent.status")
        self.assertNotIn("live", [a["state"] for a in agents["attempts"]])
        self.assertNotIn("active", [d["state"] for d in agents["delegations"]])
        self.assertEqual(self.api("native.sync")["workspaces"], [])
        self.assertEqual(self.api("agent.result", result=late["result"])["summary"], summary)

    def test_plate(self):
        """Recover an interrupted drawing edit, then check a locating pin in local coordinates."""
        self.decision("goal", "Reuse the jig.", text="Keep the locating pin at local x = 45 mm.")
        plate(self.source, 59, 14)
        (self.source / "holes.csv").write_text("x_mm,y_mm\n45,8\n")
        original = contents(self.source)
        base = self.adopt()
        move = self.fork(base, "move")
        plate(move, 54, 14)
        moved = self.api("native.rescan", proposal="move")["checkpoint"]
        changed = self.api("engineering", checkpoint=moved, previous=base)
        fit = changed["checks"]["fit"]["modes"]["setup"]
        self.assertEqual((fit["max"], fit["criterion"]), ("40", "violated"))
        paths = [item["path"] for item in changed["impact"]]
        self.assertIn(["file:pin.scad", "pin", "fit", "drawing", "jig"], paths)
        self.assertNotIn(["file:holes.csv"], paths)  # The old export did not move with the pin.

        (move / "holes.csv").write_text("x_mm,y_mm\n41,8\n")
        (move / "shim.txt").write_text("Check the origin.\n")
        (move / "datum.txt").unlink()
        unfinished = contents(move)
        partial = self.api("native.rescan", proposal="move", interrupted=True)
        self.assertEqual(partial["state"], "partial")
        snapshot = partial["checkpoint"]
        delta = self.api("compare", left=moved, right=snapshot)
        self.assertEqual(
            {c["path"]: c["kind"] for c in delta["changes"]},
            {"holes.csv": "modified", "datum.txt": "removed", "shim.txt": "added"},
        )
        report = self.api("engineering", checkpoint=snapshot, previous=moved)
        self.assertEqual(report["checks"]["fit"]["criterion"], "unresolved")
        self.assertIn(
            ["file:datum.txt", "origin", "fit", "drawing", "jig"],
            [x["path"] for x in report["impact"] if x["change"] == "removed"],
        )
        regen = self.fork(snapshot, "regen")
        plate(regen, 54, 9)
        (regen / "holes.csv").write_bytes(original["holes.csv"])
        corrected = self.api("native.rescan", proposal="regen")["checkpoint"]
        (regen / "holes.csv").write_bytes(original["holes.csv"])
        same = self.api("native.rescan", proposal="regen")
        self.assertEqual(same["checkpoint"], corrected)
        self.assertIs(same["saved"], False)
        fit = self.api("engineering", checkpoint=corrected)["checks"]["fit"]["modes"]["setup"]
        self.assertEqual((fit["min"], fit["criterion"]), ("45", "met"))
        self.decision(
            "select", "The revised datum restores the local position.", checkpoint=corrected
        )
        self.restore(snapshot, unfinished, "edited")
        self.restore(self.api("status")["intent"], contents(regen))
        (regen / "label.txt").write_text("Locator north\n")
        labeled = self.api("native.rescan", proposal="regen")["checkpoint"]
        report = self.api("engineering", checkpoint=labeled, previous=corrected)
        self.assertEqual([x["path"] for x in report["impact"]], [["file:label.txt"]])
        self.assertEqual(contents(self.source), original)

    def test_merge(self):
        """Two acceptable changes to a carrier can exceed its mass limit together."""
        self.decision("goal", "Limit moving mass.", text="Keep the carrier at or below 80 g.")
        mass = {"unit": "g", "kind": "mass", "basis": "estimate"}
        document = {
            "schema": "etra.engineering/1",
            "quantities": {},
            "checks": {
                "total": dict(
                    mass, op="sum", inputs=["shoe", "clamp"], modes=["travel"], upper="80"
                )
            },
        }

        def candidate(name, parent, shoe, clamp, profile):
            document["quantities"] = {
                "shoe": dict(mass, mode="travel", value=str(shoe)),
                "clamp": dict(mass, mode="travel", value=str(clamp)),
            }
            (self.source / "etra.json").write_text(json.dumps(document))
            (self.source / "profile.bin").write_bytes(profile)
            return self.capture(name, parent)

        base = candidate("initial", None, 28, 25, b"\x00\x01")
        a = candidate("wide", base, 42, 25, b"\x00\x02")
        b = candidate("both", a, 42, 46, b"\x00\x03")
        c = candidate("long", base, 28, 46, b"\x00\x04")
        for draft, total, criterion in [(a, "67", "met"), (c, "74", "met"), (b, "88", "violated")]:
            report = self.api("engineering", checkpoint=draft, previous=base)
            result = report["checks"]["total"]["modes"]["travel"]
            self.assertEqual((result["max"], result["criterion"]), (total, criterion))
        for ours, theirs in [(a, c), (c, a)]:
            preview = self.api("recovery.merge", ours=ours, theirs=theirs, dry_run=True)
            self.assertEqual(preview["status"], "conflict")
            self.assertIs(preview["committed"], False)
            self.assertEqual(
                {x["path"] for x in preview["conflicts"]}, {"etra.json", "profile.bin"}
            )
        merge = self.api(
            "recovery.merge",
            ours=a,
            theirs=c,
            proposal="resolved",
            request_id="resolve",
            resolutions={"etra.json": "theirs", "profile.bin": "theirs"},
        )
        self.assertIs(merge["committed"], True)
        self.assertIs(merge["evaluation_required"], True)
        resolved = merge["checkpoint"]
        self.assertEqual(self.api("compare", left=c, right=resolved)["changes"], [])
        self.assertEqual(
            self.api("engineering", checkpoint=resolved)["checks"]["total"]["criterion"], "met"
        )
        self.decision("select", "Retain the longer clamp.", checkpoint=resolved)
        choice = self.decision("select", "Review the wider shoe.", checkpoint=a)
        note = self.decision(
            "observe", "Recheck the combined load.", text="Over limit.", checkpoint=b
        )
        self.decision("undo", "Keep the clamp instead.", target=choice["id"])
        state = self.api("status")
        self.assertEqual(state["intent"], resolved)
        self.assertEqual([x["id"] for x in state["concerns"]], [note["id"]])
        self.restore(resolved, contents(self.source))

    def test_recovery(self):
        """Replay a decision and recover the verified cutoff with the old store offline."""
        payload = b"\xff\x00\xa5\x17"
        (self.source / "lens.bin").write_bytes(payload)
        draft = self.capture("optics")
        request = {
            "checkpoint": draft,
            "expected_revision": self.api("status")["revision"],
            "request_id": "choice",
            "reason": "Keep this lens profile.",
        }
        self.api("select", **request)  # Lose the receipt before the client records it.
        check = self.decision(
            "check", "Read the retained lens.", purpose="source-review", checkpoint=draft
        )
        selection = self.api("select", **request)
        self.api(
            "select", **(request | {"reason": "Different intent."}), refused="request_mismatch"
        )
        release = {"checkpoint": draft, "purpose": "source-review", "check": check["id"]}
        self.decision("release", "Record the local source review.", **release)
        self.decision(
            "observe", "Check the profile.", checkpoint=draft, text="Revision mark missing."
        )
        self.decision("release", "Try the old check.", **release, refused="pending")
        cutoff = self.api("status")
        self.assertEqual(
            [d["id"] for d in cutoff["decisions"] if d["op"] == "select"], [selection["id"]]
        )
        self.assertIs(cutoff["releases"][0]["current"], False)
        backup = self.api("recovery.backup", destination="backup")
        self.assertIs(backup["verified"], True)
        self.decision("pause", "Recorded after the cutoff.", paused=True)
        (self.root / self.store).rename(self.root / "offline")
        project = self.project
        self.store = "empty"
        self.project = self.command("create", self.store)["project"]
        verified = self.api("recovery.verify", backup="backup")
        self.assertEqual(verified["backup_id"], backup["backup_id"])
        self.assertIs(verified["verified"], True)
        # Lose one object, then put it back and repeat the same restore.
        (blob,) = (self.root / "backup").rglob(sha256(payload).hexdigest())
        blob.rename(self.root / "missing")
        self.api("recovery.restore", backup="backup", destination="recovered", refused="object")
        self.assertFalse((self.root / "recovered").exists())
        (self.root / "missing").rename(blob)
        receipt = self.api("recovery.restore", backup="backup", destination="recovered")
        self.assertIs(receipt["verified"], True)
        self.assertEqual(receipt["restored_project"], project)
        self.assertEqual(receipt["authority_generation"], backup["source_authority_generation"] + 1)
        self.store, self.project = "recovered", project
        state = self.api("status")
        for key in ["drafts", "intent", "decisions", "checks", "concerns", "releases", "paused"]:
            self.assertEqual(state[key], cutoff[key], key)
        self.restore(state["intent"], {"lens.bin": payload})

    def test_owner(self):
        """Narrow a light gate and keep the upper edge in place."""
        goal = "Narrow the slot to 6 mm. Keep the upper edge at 37 mm."
        print(f"Light gate. {goal}", flush=True)
        self.decision("goal", "Keep the beam aligned.", text=goal)
        slot(self.source, 31, 12)
        (self.source / "profile.bin").write_bytes(b"\x00\xff\x11\x0a")
        original = contents(self.source)
        base = self.adopt()
        fixed = self.fork(base, "fixed")
        shifted = self.fork(base, "shifted")
        slot(fixed, 31, 6)
        slot(shifted, 34, 6)
        expected = contents(shifted)

        # A new service process must find both edits without any save hints.
        work = {w["proposal"]: w for w in self.api("native.sync")["workspaces"]}
        left, right = (work[n]["checkpoint"] for n in ("fixed", "shifted"))
        self.assertNotEqual(left, right)
        for draft, edge, criterion in [(left, "34", "violated"), (right, "37", "met")]:
            comparison = self.api("compare", left=base, right=draft)
            changes = {c["path"]: c["kind"] for c in comparison["changes"]}
            self.assertEqual(changes, {"slot.scad": "modified", "etra.json": "modified"})
            report = self.api("engineering", checkpoint=draft, previous=base)
            self.assertIs(report["physical_credit"], False)
            self.assertEqual(report["checks"]["size"]["criterion"], "met")
            result = report["checks"]["edge"]["modes"]["nominal"]
            self.assertEqual(
                (result["min"], result["max"], result["criterion"]), (edge, edge, criterion)
            )
            paths = [item["path"] for item in report["impact"]]
            self.assertTrue(
                any(
                    ["file:slot.scad", q, "edge", "beam", "trigger"] in paths
                    for q in ["center", "half_width"]
                ),
                paths,
            )
            self.assertNotIn("finish", [path[-1] for path in paths])
        print(
            "Keeping the center puts the edge at 34 mm. Moving it by 3 mm keeps the edge at 37 mm."
        )

        choice = self.decision(
            "select", "The shifted slot keeps the beam aligned.", checkpoint=right
        )
        for draft in (left, right):
            self.decision("check", "Verify retained bytes.", checkpoint=draft, purpose="restore")
        viewed = self.api("status")
        note = "The optical trigger has no test record for the shifted slot."
        issue = self.decision("observe", "Review before use.", text=note, checkpoint=right)
        self.api(
            "select",
            checkpoint=left,
            expected_revision=viewed["revision"],
            request_id="stale",
            reason="Use the previous view.",
            refused="refresh_required",
        )
        current = self.api("status")
        self.assertEqual(current["goal"], goal)
        self.assertEqual(current["intent"], right)
        self.assertIn(choice["id"], [d["id"] for d in current["decisions"]])
        self.assertEqual([c["text"] for c in current["concerns"]], [note])
        checks = {c["checkpoint"]: c for c in current["checks"]}
        self.assertIs(checks[left]["current"], True)
        self.assertIs(checks[right]["current"], False)
        self.assertEqual(checks[right]["invalidated_by"], [issue["id"]])
        self.assertEqual(current["releases"], [])
        print("ETRA kept the shifted slot and refused a stale choice. Only its check needs review.")
        shifted.rename(self.root / "offline")
        self.restore(current["intent"], expected)
        self.assertEqual(contents(self.source), original)
        print("Restored every selected file. The optical trigger still needs a physical test.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true", help="also run handoff and recovery tests")
    args = parser.parse_args()
    if sys.version_info < (3, 11):  # noqa: UP036 - Archive users may have an older interpreter.
        parser.error("Use Python 3.11 or later.")
    if not BINARY.is_file() or not os.access(BINARY, os.X_OK):
        parser.error(
            f"Cannot run {BINARY}. Unpack the whole archive or set ETRAD_BIN to the etrad executable. "
            "In a checkout, run cargo build --locked --manifest-path service/Cargo.toml first."
        )
    tests = (
        unittest.defaultTestLoader.loadTestsFromTestCase(Journey)
        if args.full
        else unittest.TestSuite([Journey("test_owner")])
    )
    result = unittest.TextTestRunner(stream=sys.stdout, verbosity=2 if args.full else 0).run(tests)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
