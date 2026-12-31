"""Run the bridge as T3 does, against a real etrad and disposable projects."""

from concurrent.futures import ThreadPoolExecutor
import fcntl
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest

HERE = Path(__file__).resolve().parent
BRIDGE = HERE / "etra-t3"
ETRAD = Path(os.environ.get("ETRAD_BIN", HERE.parents[2] / "service/target/debug/etrad")).resolve()
TEXT = b"first\n"
BINARY = bytes(range(256)) * 40

# Run the bind CLI with a Python audit hook. The filesystem calls and service are real.
BIND_FAULT = """
import os, runpy, signal, sys
fault, sys.argv = sys.argv[1], sys.argv[2:]
registry = os.environ["T3_ETRA_REGISTRY"]
workspaces = sys.argv[sys.argv.index("--workspaces") + 1]

def interrupt(event, args):
    if fault == "crash" and event == "shutil.rmtree" and os.path.exists(registry):
        os.kill(os.getpid(), signal.SIGKILL)
    if fault == "compete" and event == "os.mkdir" and args[0] == workspaces:
        with open(registry, "xb") as file:
            file.write(b"other owner")

sys.addaudithook(interrupt)
runpy.run_path(sys.argv[0], run_name="__main__")
"""

# Interrupt one exact call. All other calls reach the real service.
INTERRUPT = """#!{python} -I
import json, os, signal, subprocess, sys
body = sys.stdin.buffer.read()
op = json.loads(body).get("op") if body else None
hit = op == "{op}" and not os.path.exists("{once}")
if hit:
    open("{once}", "w").close()
if hit and "{when}" == "before":
    os.kill(os.getppid(), signal.SIGKILL)
    sys.exit(1)
done = subprocess.run(["{etrad}", *sys.argv[1:]], input=body, capture_output=True)
if hit:
    {after}
sys.stdout.buffer.write(done.stdout)
sys.stderr.buffer.write(done.stderr)
sys.exit(done.returncode)
"""


def files(root):
    root = Path(root)
    return {
        str(p.relative_to(root)): (p.read_bytes(), p.stat().st_mode & 0o111)
        for p in root.rglob("*")
        if p.is_file()
    }


def tree(root):
    folders = {str(p.relative_to(root)) for p in Path(root).rglob("*") if p.is_dir()}
    return files(root), folders


class BridgeTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.source = self.root / "original"
        (self.source / "cad").mkdir(parents=True)
        (self.source / "notes.txt").write_bytes(TEXT)
        (self.source / "cad/part.bin").write_bytes(BINARY)
        (self.source / "run.sh").write_text("#!/bin/sh\n")
        (self.source / "run.sh").chmod(0o755)
        self.original = files(self.source)
        self.untouched = tree(self.source)
        self.store = self.root / "store"
        subprocess.run([ETRAD, "create", self.store], check=True, capture_output=True)
        self.base = self.etrad(
            op="native.adopt",
            source=str(self.source),
            include=["."],
            proposal="owner",
            destination=str(self.root / "owner-copy"),
            request_id="adopt",
        )["checkpoint"]
        (self.root / "owner").mkdir()
        self.registry = self.root / "owner/registry.sqlite"
        self.workspaces = self.root / "workspaces"
        self.bind()

    def tearDown(self):
        self.assertEqual(tree(self.source), self.untouched, "the original changed")

    def etrad(self, **request):
        done = subprocess.run(
            [ETRAD, "api", self.store], input=json.dumps(request).encode(), capture_output=True
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads(done.stdout)

    def run_bridge(self, *args, stdin=b"", env=None, fault=None):
        env = {**os.environ, "T3_ETRA_REGISTRY": str(self.registry), **(env or {})}
        prefix = [sys.executable, "-I", "-c", BIND_FAULT, fault] if fault else []
        return subprocess.run([*prefix, BRIDGE, *args], input=stdin, capture_output=True, env=env)

    def bind(self, fails=False, fault=None, **changes):
        options = {
            "project-id": "p1",
            "store": self.store,
            "checkpoint": self.base,
            "workspaces": self.workspaces,
            "etrad": ETRAD,
            **{k.replace("_", "-"): v for k, v in changes.items()},
        }
        args = [str(a) for k, v in options.items() for a in (f"--{k}", v)]
        done = self.run_bridge("bind", *args, fault=fault)
        self.assertEqual(done.returncode != 0, fails, done.stderr)
        return done

    def request(self, op, thread="t1", project="p1", **extra):
        body = {"op": op, "project_id": project, "thread_id": thread, **extra}
        return self.run_bridge(stdin=json.dumps(body).encode())

    def result(self, op, thread="t1", **extra):
        done = self.request(op, thread, **extra)
        self.assertEqual(done.returncode, 0, done.stderr)
        reply = json.loads(done.stdout)
        self.assertIs(reply["managed"], True)
        fields = {"managed", "cwd", "checkpoint"}
        if op == "capture":
            fields.update({"changed", "changedCount", "interrupted"})
        elif not extra.get("terminal"):
            fields.add("brief")
        self.assertEqual(set(reply), fields)
        return reply

    def ok(self, op, thread="t1", **extra):
        reply = self.result(op, thread, **extra)
        return Path(reply["cwd"]), reply["checkpoint"]

    def refused(self, op="prepare", thread="t1", **extra):
        done = self.request(op, thread, **extra)
        self.assertNotEqual(done.returncode, 0, done.stdout)
        self.assertEqual(done.stdout, b"")
        self.assertTrue(done.stderr)
        return done.stderr.decode()

    def damage(self, content):
        for item in (self.store / "objects").rglob("*"):
            if item.is_file() and item.read_bytes() == content:
                item.chmod(0o600)
                item.write_bytes(content[::-1])
                item.chmod(0o400)

    def interrupt(self, op, when, after="os.kill(os.getppid(), signal.SIGKILL)"):
        wrapper = self.root / f"etrad-{op}-{when}"
        once = f"{wrapper}.once"
        wrapper.write_text(
            INTERRUPT.format(
                python=sys.executable, op=op, when=when, once=once, etrad=ETRAD, after=after
            )
        )
        wrapper.chmod(0o755)
        return wrapper

    def interrupted(self, checkpoint):
        return self.etrad(op="native.inspect", checkpoint=checkpoint)["interrupted"]

    # Normal turns

    def test_turn_briefs_compare_to_the_start_even_after_a_restore(self):
        first = self.result("prepare")
        self.assertTrue(first["brief"].strip())
        cwd = Path(first["cwd"])
        (cwd / "notes.txt").write_text("Changed target\n")
        (cwd / "control.c").write_text('#include "absent.h"\n')
        (cwd / ".env").write_text("DO_NOT_DISCLOSE=owner-private-value\n")
        saved = self.result("capture")
        self.assertEqual(saved["changedCount"], 2)
        self.assertEqual(saved["changed"], ["control.c", "notes.txt"])
        self.assertFalse(saved["interrupted"])
        self.assertNotIn("brief", self.result("prepare", terminal=True))
        shutil.rmtree(cwd)
        query = "Check control.c " + "x" * 500 + "outside-query-limit"
        resumed = self.request("prepare", resume=True, query=query)
        self.assertEqual(resumed.returncode, 0, resumed.stderr)
        reply = json.loads(resumed.stdout)
        self.assertEqual(reply["cwd"], first["cwd"])
        brief = reply["brief"]
        report = self.etrad(
            op="native.brief", checkpoint=reply["checkpoint"], previous=self.base, query=query[:500]
        )
        self.assertEqual(brief, report["brief"])
        self.assertIn("control.c", brief)
        self.assertIn("absent.h", brief)
        self.assertIn("notes.txt", self.result("prepare")["brief"])
        self.assertNotIn("outside-query-limit", brief)
        self.assertNotIn(query.encode(), resumed.stderr)
        for private in (self.registry, self.store, self.source, ETRAD, "owner-private-value"):
            self.assertNotIn(str(private), brief + resumed.stderr.decode())

    def test_capture_counts_the_whole_turn_including_a_child_save_and_retry(self):
        left, right = (self.result("prepare", name) for name in ("left", "right"))
        a, b = Path(left["cwd"]), Path(right["cwd"])
        git = {"HOME": str(self.root), "PATH": os.defpath, "GIT_CONFIG_NOSYSTEM": "1"}
        subprocess.run(["git", "init", "-q"], cwd=a, env=git, check=True)
        (a / ".git/info/exclude").write_text("*.bin\n")
        subprocess.run(["git", "check-ignore", "-q", "cad/part.bin"], cwd=a, env=git, check=True)
        (a / "notes.txt").write_text("left")
        (a / "cad/part.bin").write_bytes(BINARY[::-1])
        (b / "notes.txt").write_text("right")
        owner = self.root / "owner-copy/notes.txt"
        owner.write_text("owner")
        child = self.result("prepare", "child", parent_thread_id="left")
        c = Path(child["cwd"])
        self.assertEqual((c / "cad/part.bin").read_bytes(), BINARY[::-1])
        self.assertEqual((c / "notes.txt").read_text(), "left")
        self.assertFalse((c / ".git").exists())
        self.assertIn("notes.txt", child["brief"])
        self.assertIn("interrupt", child["brief"].lower())
        (c / "notes.txt").write_text("child")
        for n in range(10):
            (a / f"new-{n}.txt").write_text("added")
        with ThreadPoolExecutor(2) as pool:
            save_child = pool.submit(self.result, "capture", "child")
            saved = self.result("capture", "left", interrupted=True)
            self.assertEqual(save_child.result()["changed"], ["notes.txt"])
        self.assertTrue(saved["interrupted"])
        self.assertEqual(saved["changedCount"], 12)
        self.assertEqual(len(saved["changed"]), 8)
        self.assertIn("cad/part.bin", saved["changed"])
        self.assertEqual(self.result("capture", "left", interrupted=True), saved)
        shutil.rmtree(a)
        self.result("prepare", "left", resume=True)
        self.assertEqual((a / "cad/part.bin").read_bytes(), BINARY[::-1])
        self.assertEqual((a / "notes.txt").read_text(), "left")
        self.assertEqual((c / "notes.txt").read_text(), "child")
        self.assertEqual(owner.read_text(), "owner")
        self.assertEqual(self.result("capture", "right")["changed"], ["notes.txt"])
        self.assertEqual((b / "notes.txt").read_text(), "right")

    def test_failed_save_reports_receipt_and_resumes_surviving_work(self):
        first = self.result("prepare")
        cwd = Path(first["cwd"])
        (cwd / "notes.txt").write_text("first edit")
        saved = self.result("capture")
        self.result("prepare")
        (cwd / "notes.txt").write_text("unsaved edit")
        offline = self.root / "offline"
        self.store.rename(offline)
        for _ in range(2):
            message = self.refused("capture")
            self.assertIn(saved["checkpoint"], message)
            self.assertIn("resume", message.lower())
            self.assertNotIn(str(self.store), message)
        self.refused(terminal=True)
        offline.rename(self.store)
        recovered = self.result("prepare", resume=True)
        self.assertTrue(self.interrupted(recovered["checkpoint"]))
        self.assertIn("interrupt", recovered["brief"].lower())
        self.assertEqual((cwd / "notes.txt").read_text(), "unsaved edit")

    def test_owner_configuration_is_not_in_t3_errors(self):
        self.registry.rename(self.root / "moved")
        self.assertNotIn(str(self.registry), self.refused())

    def test_owner_pause_blocks_new_work_but_keeps_existing_edits(self):
        def pause(paused):
            self.etrad(
                op="pause",
                paused=paused,
                reason="Review the new files",
                expected_revision=self.etrad(op="overview")["revision"],
                request_id=f"pause-{paused}",
            )

        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_text("pending")
        pause(True)
        _, saved = self.ok("capture")
        for extra in ({}, {"terminal": True}, {"resume": True}, {"thread": "another"}):
            with self.subTest(extra):
                self.assertIn("paused", self.refused(**extra))
        pause(False)
        self.assertEqual(self.ok("prepare"), (cwd, saved))
        self.assertEqual((cwd / "notes.txt").read_text(), "pending")

    def test_turn_saves_ordinary_edits_and_keeps_one_folder(self):
        cwd, _ = self.ok("prepare")
        self.assertEqual(files(cwd), self.original)
        self.assertTrue(cwd.is_relative_to(self.workspaces))
        (cwd / "notes.txt").write_bytes(b"edited\n")
        (cwd / "cad/part.bin").write_bytes(BINARY[::-1])
        same, saved = self.ok("capture")
        self.assertEqual(same, cwd)
        self.assertFalse(self.interrupted(saved))
        self.assertEqual(self.ok("prepare"), (cwd, saved))
        self.assertFalse(self.interrupted(saved))

    def test_unbound_project_is_unmanaged(self):
        before = self.registry.read_bytes()
        done = self.request("prepare", project="other", thread="x", query="write notes")
        self.assertEqual((done.returncode, json.loads(done.stdout)), (0, {"managed": False}))
        self.assertEqual(self.registry.read_bytes(), before)

    def test_managed_conversation_cannot_become_unmanaged(self):
        self.ok("prepare")
        self.refused(project="other")
        self.refused(project="other", thread="t2", parent_thread_id="t1")

    def test_conversations_are_independent(self):
        with ThreadPoolExecutor(8) as pool:
            replies = list(pool.map(lambda i: self.ok("prepare", f"t{i}"), range(8)))
        self.assertEqual(len({cwd for cwd, _ in replies}), 8)
        (replies[0][0] / "notes.txt").write_bytes(b"mine\n")
        self.ok("capture", "t0")
        for cwd, _ in replies[1:]:
            self.assertEqual(files(cwd), self.original)

    def test_concurrent_calls_for_one_conversation_agree(self):
        with ThreadPoolExecutor(6) as pool:
            replies = list(pool.map(lambda _: self.ok("prepare"), range(6)))
        self.assertEqual(len(set(replies)), 1)

    # Children

    def test_child_starts_from_the_latest_parent_files(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"saved\n")
        self.ok("capture")
        (cwd / "cad/part.bin").write_bytes(b"\0during the turn")
        child, _ = self.ok("prepare", "t2", parent_thread_id="t1")
        self.assertNotEqual(child, cwd)
        self.assertEqual(files(child), files(cwd))
        (child / "notes.txt").write_bytes(b"child\n")
        self.ok("capture", "t2", parent_thread_id="t1")
        self.assertEqual((cwd / "notes.txt").read_bytes(), b"saved\n")

    def test_child_of_an_unchanged_parent_does_not_mark_it_partial(self):
        self.ok("prepare")
        _, saved = self.ok("capture")
        self.ok("prepare")
        _, child = self.ok("prepare", "t2", parent_thread_id="t1")
        self.assertFalse(self.interrupted(saved))
        self.assertFalse(self.interrupted(child))

    def test_child_stops_without_its_parent(self):
        self.refused(thread="t2", parent_thread_id="t1")
        cwd, _ = self.ok("prepare")
        shutil.rmtree(cwd)
        self.refused(thread="t2", parent_thread_id="t1")
        self.ok("prepare")
        self.ok("prepare", "t2", parent_thread_id="t1")
        self.ok("prepare", "t3")
        self.refused(thread="t2", parent_thread_id="t3")

    # Interruptions and recovery

    def test_interrupted_capture_is_marked_partial(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"half")
        _, saved = self.ok("capture", interrupted=True)
        self.assertTrue(self.interrupted(saved))

    def test_interrupted_turn_without_edits_leaves_the_checkpoint_complete(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"complete")
        _, saved = self.ok("capture")
        self.ok("prepare")
        captured = self.result("capture", interrupted=True)
        self.assertEqual((Path(captured["cwd"]), captured["checkpoint"]), (cwd, saved))
        self.assertFalse(captured["interrupted"])
        self.assertEqual((captured["changedCount"], captured["changed"]), (0, []))
        self.assertFalse(self.interrupted(saved))

    def test_restart_saves_partial_work_and_marks_it(self):
        cwd, before = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"half")
        same, saved = self.ok("prepare")
        self.assertEqual(same, cwd)
        self.assertNotEqual(saved, before)
        self.assertTrue(self.interrupted(saved))
        self.assertEqual((cwd / "notes.txt").read_bytes(), b"half")

    def test_lost_folder_returns_the_last_saved_bytes(self):
        def remove(cwd):
            shutil.rmtree(cwd)

        def empty(cwd):
            remove(cwd)
            cwd.mkdir()

        def clear(cwd):
            for item in cwd.iterdir():
                shutil.rmtree(item) if item.is_dir() else item.unlink()

        cwd, _ = self.ok("prepare")
        for n, lose in enumerate((remove, empty, clear)):
            with self.subTest(lose.__name__):
                (cwd / "notes.txt").write_bytes(b"saved %d\n" % n)
                (cwd / "cad/part.bin").write_bytes(BINARY + bytes([n]))
                self.ok("capture")
                expected = files(cwd)
                lose(cwd)
                self.refused("capture", interrupted=True)
                again, _ = self.ok("prepare")
                self.assertEqual(again, cwd)
                self.assertEqual(files(cwd), expected)

    def test_replaced_folder_is_refused_and_left_alone(self):
        cwd, _ = self.ok("prepare")
        moved = self.root / "moved"
        cwd.rename(moved)
        shutil.copytree(moved, cwd)
        (cwd / "notes.txt").write_bytes(b"foreign\n")
        self.refused()
        self.refused(terminal=True)
        self.refused("capture")
        self.assertEqual((cwd / "notes.txt").read_bytes(), b"foreign\n")
        shutil.rmtree(cwd)
        cwd.symlink_to(self.source)
        self.refused()
        self.refused(terminal=True)
        self.refused("capture")
        self.assertTrue(cwd.is_symlink())
        cwd.unlink()
        moved.rename(cwd)
        self.ok("prepare")

    def test_writer_replaced_after_status_is_never_returned(self):
        cwd, _ = self.ok("prepare", terminal=True)
        moved = self.root / "moved"
        after = f"os.rename({str(cwd)!r}, {str(moved)!r}); os.mkdir({str(cwd)!r})"
        self.bind(etrad=self.interrupt("native.status", "after", after))
        self.refused(terminal=True)
        self.assertEqual(list(cwd.iterdir()), [])
        self.assertEqual(files(moved), self.original)

    @unittest.skipIf(os.geteuid() == 0, "root can bypass file permissions")
    def test_prepare_stops_when_writer_access_is_revoked(self):
        cwd, saved = self.ok("prepare", terminal=True)
        previous = cwd.stat().st_mode
        cwd.chmod(0o500)
        try:
            self.refused(terminal=True)
            self.refused()
        finally:
            cwd.chmod(previous)
        self.assertEqual(self.ok("prepare", terminal=True), (cwd, saved))

    def test_folder_without_any_saved_file_is_not_saved(self):
        cwd, _ = self.ok("prepare")
        for path in [p for p in cwd.rglob("*") if p.is_file()]:
            path.unlink()
        self.refused("capture")
        self.refused()
        shutil.rmtree(cwd)
        self.ok("prepare")
        self.assertEqual(files(cwd), self.original)

    def test_total_loss_is_not_saved_when_other_paths_appear(self):
        def folder(cwd):
            (cwd / "new").mkdir()

        def file(cwd):
            (cwd / "new.log").write_bytes(b"new")

        def replaced(cwd):
            (cwd / "notes.txt").mkdir()

        cwd, _ = self.ok("prepare")
        for add in (folder, file, replaced):
            with self.subTest(add.__name__):
                for name in self.original:
                    (cwd / name).unlink()
                add(cwd)
                self.refused("capture")
                self.refused(thread="t2", parent_thread_id="t1")
                shutil.rmtree(cwd)
                self.ok("prepare")
                self.assertEqual(files(cwd), self.original)

    def test_owner_sync_does_not_save_for_the_bridge(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"half")
        self.etrad(op="native.sync")
        _, saved = self.ok("prepare")
        self.assertTrue(self.interrupted(saved))
        expected = files(cwd)
        shutil.rmtree(cwd)
        cwd.mkdir()
        self.etrad(op="native.sync")
        self.refused("capture")
        self.ok("prepare")
        self.assertEqual(files(cwd), expected)

    def test_terminal_does_not_mark_or_end_a_provider_turn(self):
        cwd, before = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"live")
        self.assertEqual(self.ok("prepare", terminal=True), (cwd, before))
        _, saved = self.ok("capture")
        self.assertFalse(self.interrupted(saved))
        self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"half")
        self.ok("prepare", terminal=True)
        _, saved = self.ok("prepare")
        self.assertTrue(self.interrupted(saved))

    def test_terminal_cannot_replace_the_folder_of_an_open_turn(self):
        cwd, _ = self.ok("prepare")
        inode = cwd.stat().st_ino
        for item in cwd.iterdir():
            shutil.rmtree(item) if item.is_dir() else item.unlink()
        self.refused(terminal=True)
        self.assertEqual((cwd.stat().st_ino, list(cwd.iterdir())), (inode, []))
        # The provider call can restore. A crash there must not let a terminal finish it.
        for op in ("native.detach", "native.fork"):
            self.bind(etrad=self.interrupt(op, "before"))
            self.assertEqual(self.request("prepare").returncode, -9)
            self.refused(terminal=True)
        self.ok("prepare")
        self.assertEqual(files(cwd), self.original)

    def test_resume_recovers_an_open_turn_without_starting_one(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"half")
        self.assertEqual(self.ok("prepare", resume=True)[0], cwd)
        _, partial = self.ok("prepare", terminal=True)
        self.assertTrue(self.interrupted(partial))
        # No turn is open now, so a terminal can restore and later edits are complete.
        shutil.rmtree(cwd)
        self.ok("prepare", terminal=True)
        self.assertEqual((cwd / "notes.txt").read_bytes(), b"half")
        (cwd / "notes.txt").write_bytes(b"between turns")
        self.assertFalse(self.interrupted(self.ok("prepare", resume=True)[1]))

        self.ok("prepare")
        shutil.rmtree(cwd)
        self.refused(terminal=True)
        self.assertEqual(self.ok("prepare", resume=True)[0], cwd)
        self.assertEqual((cwd / "notes.txt").read_bytes(), b"between turns")
        self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"next turn")
        self.assertFalse(self.interrupted(self.ok("capture")[1]))

    def test_warnings_stay_short_and_name_the_full_list(self):
        cwd, _ = self.ok("prepare")
        for n in range(200):
            (cwd / f"password-{n:03}-{'x' * 200}").touch()
            (cwd / f"broken-{n:03}-{'x' * 200}.md").write_bytes(b"\xff\0")
        (cwd / "password\netra-t3: forged").touch()
        for request in (("capture", "t1", {}), ("prepare", "t2", {"parent_thread_id": "t1"})):
            op, thread, extra = request
            done = self.request(op, thread, **extra)
            self.assertEqual(done.returncode, 0, done.stderr)
            text = done.stderr.decode()
            self.assertLess(len(text), 2048)
            self.assertIn("etra-t3: not saved: 201 paths", text)
            self.assertIn("password-000-", text)
            self.assertNotIn("\netra-t3: forged", text)
        proposal = text.split("native.status for proposal ")[1].split()[0]
        view = self.etrad(op="native.status", proposal=proposal)
        self.assertEqual(len(view["excluded"]), 201)

    def test_a_summary_changes_with_every_path_it_covers(self):
        cwd, _ = self.ok("prepare")
        names = [f"password-{n}" for n in range(5)]
        for name in names:
            (cwd / name).touch()
        lines = [self.request("capture").stderr for _ in range(2)]
        (cwd / names[-1]).rename(cwd / "password-9")
        lines.append(self.request("capture").stderr)
        self.assertIn(b"not saved: 5 paths", lines[2])
        self.assertEqual(lines[0], lines[1])
        self.assertNotEqual(lines[0], lines[2])

    def test_failure_with_many_gaps_shows_its_cause(self):
        cwd, _ = self.ok("prepare")
        for n in range(200):
            (cwd / f"broken-{n:03}-{'x' * 200}.md").write_bytes(b"\xff\0")
        self.damage(TEXT)
        message = self.refused("capture")
        self.assertLess(len(message), 2048)
        self.assertIn("integrity failure", message)

    def test_original_folder_that_returns_before_detach_is_used_again(self):
        cwd, _ = self.ok("prepare")
        moved = self.root / "moved"
        for thread_edit in (None, b"edited while away"):
            with self.subTest(edit=thread_edit):
                cwd.rename(moved)
                (self.root / "etrad-native.detach-before.once").unlink(missing_ok=True)
                self.bind(etrad=self.interrupt("native.detach", "before"))
                self.assertEqual(self.request("prepare").returncode, -9)
                if thread_edit:
                    (moved / "notes.txt").write_bytes(thread_edit)
                inode = moved.stat().st_ino
                moved.rename(cwd)
                self.assertEqual(self.ok("prepare")[0], cwd)
                self.assertEqual(cwd.stat().st_ino, inode)
                self.assertEqual(
                    (cwd / "notes.txt").read_bytes(), thread_edit or self.original["notes.txt"][0]
                )

    def test_bind_uses_the_spelling_on_disk(self):
        if not (self.root / "WORKSPACES").exists():
            self.skipTest("this file system is case-sensitive")
        self.registry.unlink()
        self.bind(workspaces=self.root / "WORKSPACES", store=self.root / "STORE")
        cwd, _ = self.ok("prepare")
        self.assertTrue(cwd.is_relative_to(self.workspaces))
        self.bind()
        self.bind(workspaces=self.root / "Workspaces")
        self.assertEqual(self.ok("prepare")[0], cwd)
        self.registry = self.root / "STORE" / "registry.sqlite"
        self.bind(fails=True)

    def test_terminal_edits_between_turns_are_saved_as_complete(self):
        cwd, _ = self.ok("prepare", terminal=True)
        for edit in (b"one", b"two"):
            (cwd / "notes.txt").write_bytes(edit)
            _, saved = self.ok("prepare", terminal=edit == b"one")
            self.assertFalse(self.interrupted(saved))
        self.ok("capture")
        shutil.rmtree(cwd)
        self.ok("prepare", terminal=True)
        self.assertEqual((cwd / "notes.txt").read_bytes(), b"two")

    def test_replaced_workspace_root_is_refused_until_the_owner_binds_again(self):
        cwd, saved = self.ok("prepare")
        # Keep the first folder, so the file system cannot reuse its inode number.
        kept = self.root / "kept-workspaces"
        self.workspaces.rename(kept)
        self.refused()
        self.assertIn(saved, self.refused("capture"))
        self.workspaces.symlink_to(kept)
        self.refused()
        self.workspaces.unlink()
        self.workspaces.mkdir()
        self.refused()
        self.bind()
        self.assertEqual(self.ok("prepare")[0], cwd)
        self.assertEqual(files(cwd), self.original)

    def test_recreated_workspace_root_is_refused_even_with_a_reused_inode(self):
        # Linux can give a new folder the old inode number. Python shows no birth time there.
        self.ok("prepare")
        shutil.rmtree(self.workspaces)
        self.workspaces.mkdir()
        info = self.workspaces.stat()
        birth = getattr(info, "st_birthtime", None)
        reused = f"{info.st_ino}:{birth!r}" if birth else f"{info.st_dev}:{info.st_ino}"
        db = sqlite3.connect(self.registry)
        try:
            db.execute("UPDATE project SET workspaces_identity=?", [reused])
            db.commit()
        finally:
            db.close()
        self.refused()

    def test_bind_cannot_move_a_working_copy_during_its_restore(self):
        cwd, _ = self.ok("prepare")
        shutil.rmtree(cwd)
        self.bind(etrad=self.interrupt("native.fork", "before"))
        self.assertEqual(self.request("prepare").returncode, -9)
        self.bind(fails=True, workspaces=self.root / "elsewhere")
        self.assertEqual(self.ok("prepare")[0], cwd)
        self.assertEqual(files(cwd), self.original)

    def test_damaged_history_is_not_restored(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"unique bytes")
        self.ok("capture")
        self.damage(b"unique bytes")
        self.refused()
        self.refused("capture")
        self.refused(thread="t2", parent_thread_id="t1")
        shutil.rmtree(cwd)
        self.assertNotIn("restored", self.refused())
        self.assertFalse(cwd.exists())

    def test_crash_at_each_step_resumes(self):
        steps = [
            (op, when)
            for op in ("native.fork", "native.rescan", "native.detach")
            for when in ("before", "after")
        ]
        for n, (op, when) in enumerate(steps):
            with self.subTest(op=op, when=when):
                thread, wrapper = f"crash{n}", self.interrupt(op, when)
                expected = dict(self.original)
                if op != "native.fork":
                    cwd, _ = self.ok("prepare", thread)
                    (cwd / "notes.txt").write_bytes(b"work")
                    expected["notes.txt"] = (b"work", 0)
                if op == "native.detach":
                    self.ok("capture", thread)
                    shutil.rmtree(cwd)
                self.bind(etrad=wrapper)
                self.assertEqual(self.request("prepare", thread).returncode, -9)
                cwd, _ = self.ok("prepare", thread)
                self.assertEqual(files(cwd), expected)

    # Authority

    def test_registry_failures_stop(self):
        self.ok("prepare")
        content = self.registry.read_bytes()
        cases = {
            "missing": lambda: self.registry.unlink(),
            "empty": lambda: self.registry.write_bytes(b""),
            "corrupt": lambda: self.registry.write_bytes(content[:4096] + b"x" * 4096),
            "writable by others": lambda: self.registry.chmod(0o666),
        }
        for name, damage in cases.items():
            with self.subTest(name):
                damage()
                self.refused()
                self.refused(project="other", thread="x")
                self.registry.write_bytes(content)
                self.registry.chmod(0o600)
        self.ok("prepare")
        for value in ("", "registry.sqlite"):
            done = self.run_bridge(
                stdin=b'{"op":"prepare","project_id":"p1","thread_id":"t1"}',
                env={"T3_ETRA_REGISTRY": value},
            )
            self.assertNotEqual(done.returncode, 0)

    def test_lost_registry_cannot_restart_a_conversation_from_the_baseline(self):
        self.ok("prepare")
        self.registry.unlink()
        self.bind()
        self.refused()
        self.ok("prepare", "t2")

    def test_changed_records_stop(self):
        self.ok("prepare")
        self.ok("prepare", "t2")
        content = self.registry.read_bytes()
        for statement in (
            "UPDATE project SET store_project='00000000-0000-0000-0000-000000000000'",
            "UPDATE writer SET base='00000000-0000-0000-0000-000000000000'",
            "UPDATE writer SET generation=1 WHERE thread_id='t1'",
            "UPDATE writer SET project_id='p9' WHERE thread_id='t1'",
            "DELETE FROM writer WHERE thread_id='t1'; UPDATE writer SET thread_id='t1', "
            "generation=2 WHERE thread_id='t2'",
        ):
            with self.subTest(statement):
                db = sqlite3.connect(self.registry)
                try:
                    db.executescript(statement)
                    db.commit()
                finally:
                    db.close()
                self.refused()
                self.refused(terminal=True)
                self.registry.write_bytes(content)

    def test_renamed_writer_record_cannot_reach_another_folder(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"private to t1")
        db = sqlite3.connect(self.registry)
        try:
            db.execute("UPDATE writer SET thread_id='t2'")
            db.commit()
        finally:
            db.close()
        self.refused(thread="t2")
        self.refused("capture", "t2")

    def test_replaced_store_is_refused(self):
        self.ok("prepare")
        self.store.rename(self.root / "old-store")
        subprocess.run([ETRAD, "create", self.store], check=True, capture_output=True)
        self.refused()

    def test_project_files_cannot_configure_the_bridge(self):
        cwd, _ = self.ok("prepare")
        (cwd / "json.py").write_text("raise SystemExit('loaded')")
        (cwd / "sqlite3.py").write_text("raise SystemExit('loaded')")
        done = subprocess.run(
            [BRIDGE],
            input=b'{"op":"prepare","project_id":"p1","thread_id":"t1"}',
            capture_output=True,
            cwd=cwd,
            env={**os.environ, "T3_ETRA_REGISTRY": str(self.registry), "PYTHONPATH": str(cwd)},
        )
        self.assertEqual(done.returncode, 0, done.stderr)

    def test_malformed_requests_stop(self):
        good = {"op": "prepare", "project_id": "p1", "thread_id": "t1"}
        for body in (
            b"",
            b"[]",
            b'{"op":"prepare","project_id":"p1","thread_id":"t1","thread_id":"t2"}',
            json.dumps({**good, "op": "bind"}).encode(),
            json.dumps({**good, "thread_id": ""}).encode(),
            json.dumps({**good, "store": "/tmp"}).encode(),
            json.dumps({**good, "interrupted": 1}).encode(),
            json.dumps({**good, "parent_thread_id": "t1"}).encode(),
            json.dumps({**good, "terminal": 1}).encode(),
            json.dumps({**good, "terminal": True, "interrupted": True}).encode(),
            json.dumps({**good, "op": "capture", "terminal": True}).encode(),
            json.dumps({**good, "resume": 1}).encode(),
            json.dumps({**good, "resume": True, "terminal": True}).encode(),
            json.dumps({**good, "resume": True, "interrupted": True}).encode(),
            json.dumps({**good, "op": "capture", "resume": True}).encode(),
            json.dumps({**good, "query": ["not a string"]}).encode(),
            json.dumps({**good, "query": "text", "terminal": True}).encode(),
            json.dumps({**good, "op": "capture", "query": "text"}).encode(),
        ):
            with self.subTest(body):
                done = self.run_bridge(stdin=body)
                self.assertNotEqual(done.returncode, 0)
                self.assertEqual(done.stdout, b"")
        self.refused("capture", "never-prepared")

    # Owner setup

    def test_bind_moves_only_the_start_of_new_conversations(self):
        cwd, _ = self.ok("prepare")
        (cwd / "notes.txt").write_bytes(b"newer\n")
        _, newer = self.ok("capture")
        old, _ = self.ok("prepare", "t2")
        self.bind(checkpoint=newer)
        new, _ = self.ok("prepare", "t3")
        self.assertEqual((new / "notes.txt").read_bytes(), b"newer\n")
        self.ok("prepare", "t2")
        self.assertEqual((old / "notes.txt").read_bytes(), TEXT)

    def test_bind_writes_nothing_inside_the_original(self):
        self.bind(fails=True, workspaces=self.source / "work")
        self.registry = self.source / "registry.sqlite"
        self.bind(fails=True, workspaces=self.root / "elsewhere")
        self.assertFalse((self.root / "elsewhere").exists())
        self.assertEqual(tree(self.source), self.untouched)

    def test_failed_first_bind_leaves_no_registry(self):
        self.ok("prepare")
        self.registry.unlink()
        self.bind(fails=True, workspaces=self.source / "notes.txt")
        (self.root / "file").touch()
        self.bind(fails=True, workspaces=self.root / "file")
        self.assertFalse(self.registry.exists())
        self.refused()
        self.refused("capture")

    def test_first_bind_can_retry_after_publication_before_cleanup(self):
        self.registry.unlink()
        done = self.bind(fails=True, fault="crash")
        self.assertEqual(done.returncode, -9, done.stderr)
        published = self.registry.stat()
        self.bind()
        self.assertTrue(os.path.samestat(published, self.registry.stat()))
        self.assertEqual(published.st_nlink, 1)
        self.assertEqual(files(self.ok("prepare")[0]), self.original)

    def test_first_bind_never_replaces_a_file_created_after_preflight(self):
        self.registry.unlink()
        self.bind(fails=True, fault="compete", workspaces=self.root / "other")
        self.assertEqual(self.registry.read_bytes(), b"other owner")

    def test_linked_registry_is_refused_without_changing_the_target(self):
        target = self.registry.rename(self.root / "other-registry")
        for link in (self.registry.hardlink_to, self.registry.symlink_to):
            with self.subTest(link=link.__name__):
                original = target.read_bytes()
                link(target)
                try:
                    self.bind(fails=True)
                    self.refused()
                    self.assertEqual(target.read_bytes(), original)
                finally:
                    self.registry.unlink()

    def test_registry_without_bindings_is_refused(self):
        db = sqlite3.connect(self.registry)
        try:
            db.execute("DELETE FROM project")
            db.commit()
        finally:
            db.close()
        self.refused()

    def test_bind_cannot_strand_a_fork_that_was_not_confirmed(self):
        self.bind(etrad=self.interrupt("native.fork", "after"))
        self.assertEqual(self.request("prepare").returncode, -9)
        self.bind(fails=True, workspaces=self.root / "elsewhere")
        self.assertTrue(self.ok("prepare")[0].is_relative_to(self.workspaces))

    def test_binding_change_during_prepare_cannot_split_a_conversation(self):
        folder = json.loads(self.bind().stdout)["workspaces"]
        fd = os.open(folder, os.O_RDONLY)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            with ThreadPoolExecutor(1) as pool:
                waiting = pool.submit(self.request, "prepare")
                time.sleep(1)
                self.bind(workspaces=self.root / "elsewhere")
                fcntl.flock(fd, fcntl.LOCK_UN)
                # On a slow machine the call can start after the change. It then uses it.
                done = waiting.result()
                if done.returncode == 0:
                    self.assertIn(str(self.root / "elsewhere"), json.loads(done.stdout)["cwd"])
        finally:
            os.close(fd)
        cwd, _ = self.ok("prepare")
        self.assertTrue(cwd.is_relative_to(self.root / "elsewhere"))
        self.assertEqual(self.ok("prepare")[0], cwd)

    def test_bind_refuses_unsafe_or_changed_associations(self):
        repo = self.root / "repo"
        (repo / ".git").mkdir(parents=True)
        self.bind(fails=True, checkpoint="00000000-0000-0000-0000-000000000000")
        self.ok("prepare")
        self.bind(fails=True, workspaces=self.root / "elsewhere")
        self.bind(fails=True, project_id="p2")
        self.bind(fails=True, project_id="p2", workspaces=repo / "work")
        self.bind(fails=True, project_id="p2", workspaces=self.store / "work")
        self.bind(fails=True, project_id="p2", workspaces=self.root / "owner")
        self.assertFalse((repo / "work").exists())


if __name__ == "__main__":
    unittest.main()
