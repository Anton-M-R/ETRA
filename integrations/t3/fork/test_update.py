"""Exercise the updater on real Git repositories. Only the T3 build tools and the app are stand-ins."""

import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

UPDATE = Path(__file__).resolve().parent / "etra-update"

# Records each call. A build packages the current source as the app.
TOOL = """#!/bin/sh
echo "$(basename "$0") $*" >> "$HOME/calls"
[ "$(basename "$0")" != pnpm ] || echo "Homebrew entry" >> pnpm-lock.yaml
[ -z "$FAIL" ] || case "$*" in *"$FAIL"*) echo "$FAIL broke"; exit 1;; esac
case "$(basename "$0") $*" in
curl*) printf '{"tag_name":"%s"}' "$(cat "$HOME/release")";;
security*) echo '  1) ABC123 "Apple Development: test"';;
*dist:desktop:etra*)
  app=release/etra/mac-arm64/t3etra.app/Contents/MacOS
  mkdir -p "$app" && cp shared "$app/t3etra";;
esac
"""

# Migrates the profile like a new T3 version, then serves until it is stopped.
START = """#!/usr/bin/env -S python3 -I
import http.server, json, os, signal
from pathlib import Path
home = Path.home()
app = (home / "t3etra.app/Contents/MacOS/t3etra").read_text().strip()
state = home / "Library/Application Support/ETRA Fork/t3/userdata"
(state / "opened-by").open("a").write(app + "\\n")
if app == "broken":
    # A hung app, as behind a macOS password prompt. The updater must close it.
    program = home / "t3etra.app/Contents/MacOS/t3etra"
    os.execv("/bin/sh", [program, "-c", "sleep 60; true"])
class Reply(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.end_headers(); self.wfile.write(b"{}")
    def log_message(self, *args): pass
server = http.server.HTTPServer(("127.0.0.1", 0), Reply)
runtime = state / "server-runtime.json"
runtime.write_text(json.dumps({"pid": os.getpid(), "origin": f"http://127.0.0.1:{server.server_port}"}))
def stop(*_):
    runtime.unlink(); os._exit(0)
signal.signal(signal.SIGTERM, stop)
server.serve_forever()
"""


@unittest.skipUnless(sys.platform == "darwin", "t3etra runs on macOS")
class UpdateTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name).resolve()
        self.app = self.home / "t3etra.app"
        self.state = self.home / "Library/Application Support/t3etra"
        self.source = self.state / "source"
        self.profile = self.home / "Library/Application Support/ETRA Fork/t3/userdata"
        tools = self.home / "tools"
        for folder in (tools, self.state, self.profile):
            folder.mkdir(parents=True)
        for name in ("curl", "pnpm", "codesign", "security", "node"):
            self.program(tools / name, TOOL)
        self.program(self.state / "start", START)
        self.env = {
            "PATH": f"{tools}:{Path(sys.executable).parent}:/usr/bin:/bin:/usr/sbin",
            "HOME": str(self.home),
            "GIT_CONFIG_NOSYSTEM": "1",
        }
        self.git("config", "--global", "user.name", "Test")
        self.git("config", "--global", "user.email", "test@example.invalid")
        self.git("config", "--global", "uploadpack.allowFilter", "true")
        for name, url in (("upstream", "pingdotgg/t3code"), ("fork", "Anton-M-R/t3code")):
            self.git(
                "config",
                "--global",
                f"url.file://{self.home}/{name}.insteadOf",
                f"https://github.com/{url}.git",
            )
        self.git("init", "-q", "-b", "main", "upstream")
        self.release("v1.0.0", shared="base", **{"a.test.ts": "", "pnpm-lock.yaml": "lock"})
        self.git("clone", "-q", "upstream", "work")
        self.git("switch", "-qc", "etra", cwd="work")
        (self.home / "work/a.test.ts").write_text("fork")
        self.git("commit", "-qam", "fork", cwd="work")
        self.git("clone", "-q", "--bare", "work", "fork")
        with sqlite3.connect(self.profile / "statev2.sqlite") as db:
            db.execute("CREATE TABLE orchestration_v2_projection_runs (thread_id, status)")
        db.close()
        self.addCleanup(self.stop)

    def program(self, path, text):
        path.write_text(text)
        path.chmod(0o700)

    def git(self, *args, cwd="."):
        return subprocess.run(
            ["git", *args],
            cwd=self.home / cwd,
            env=self.env,
            check=True,
            text=True,
            capture_output=True,
        ).stdout.strip()

    def release(self, tag, **files):
        for name, text in files.items():
            (self.home / "upstream" / name).write_text(text + "\n")
        self.git("add", ".", cwd="upstream")
        self.git("commit", "-qm", tag, cwd="upstream")
        self.git("tag", "-am", tag, tag, cwd="upstream")
        (self.home / "release").write_text(tag)

    def update(self, *args, expect, code=0, **env):
        result = subprocess.run(
            [UPDATE, "--app", self.app, *args],
            check=False,
            env=self.env | env,
            text=True,
            capture_output=True,
            timeout=60,
            cwd=self.home,
        )
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)
        self.assertIn(expect, result.stdout + result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def running(self):
        return json.loads((self.profile / "server-runtime.json").read_text())["pid"]

    def stop(self):
        if (self.profile / "server-runtime.json").exists():
            os.kill(self.running(), 15)

    def opened_by(self):
        return (self.profile / "opened-by").read_text().split()

    def install(self):
        self.update("prepare", expect="READY")
        began = time.monotonic()
        self.update("switch", expect="now runs")
        return time.monotonic() - began

    def test_a_clean_release_is_checked_installed_and_can_be_undone(self):
        self.install()
        self.update("prepare", expect="UP TO DATE")
        self.release("v1.1.0", shared="new")
        (self.home / "calls").unlink()
        self.update("prepare", expect="READY")
        calls = (self.home / "calls").read_text()
        for step in ("install", "a.test.ts", "vp check", "dist:desktop", "--sign ABC123", "smoke"):
            self.assertIn(step, calls)
        # Nothing changes for the owner before the switch.
        self.assertEqual(self.opened_by(), ["base"])
        self.assertNotIn("v1.1.0", self.git("log", "etra", cwd="fork"))

        old = self.running()
        self.update("switch", expect="now runs")
        self.assertNotEqual(self.running(), old)
        self.assertEqual(self.opened_by(), ["base", "new"])
        self.assertIn("v1.1.0", self.git("log", "etra", cwd="fork"))

        self.update("rollback", expect="now runs")
        self.assertEqual(self.opened_by(), ["base", "base"])
        self.update("prepare", expect="READY")

    def test_a_conflict_or_failed_check_asks_for_work_and_installs_nothing(self):
        self.install()
        (self.home / "work/shared").write_text("fork")
        self.git("commit", "-qam", "edit", cwd="work")
        self.git("push", "-q", str(self.home / "fork"), "etra", cwd="work")
        self.release("v1.1.0", shared="new")
        self.update("prepare", expect="shared", code=1)
        self.update("prepare", expect="shared", code=1)
        self.update("switch", expect="prepare", code=1)
        (self.source / "shared").write_text("both\n")
        self.git("commit", "-qam", "merge", cwd=self.source)
        self.update("prepare", expect="vp check", code=1, FAIL="vp check")
        self.update("switch", expect="prepare", code=1)
        self.assertEqual(self.opened_by(), ["base"])
        self.update("prepare", expect="READY")
        self.update("switch", expect="now runs")
        self.assertEqual(self.opened_by(), ["base", "both"])

    def test_a_switch_waits_for_running_conversations(self):
        self.install()
        self.release("v1.1.0", shared="new")
        self.update("prepare", expect="READY")
        with sqlite3.connect(self.profile / "statev2.sqlite") as db:
            db.execute("INSERT INTO orchestration_v2_projection_runs VALUES ('t', 'running')")
        db.close()
        old = self.running()
        self.update("switch", expect="1 conversation", code=1)
        self.assertEqual(self.running(), old)

    def test_a_version_that_does_not_start_is_undone(self):
        limit = 2 + 2 * self.install()  # The previous version must start in time on a slow Mac too.
        self.release("v1.1.0", shared="broken")
        self.update("prepare", expect="READY")
        self.update(
            "switch", expect="previous version runs again", code=1, ETRA_START_TIMEOUT=str(limit)
        )
        self.assertEqual(self.opened_by(), ["base", "base"])
        self.running()
        processes = subprocess.check_output(["ps", "-axo", "command"], text=True)
        self.assertNotIn(f"{self.app}/Contents/MacOS/t3etra -c", processes)
        self.assertNotIn("v1.1.0", self.git("log", "etra", cwd="fork"))


if __name__ == "__main__":
    unittest.main()
