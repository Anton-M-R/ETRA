"""Exercise the launcher as an owner. Set ETRA_T3_TEST_SOURCE for a full Mac build."""

import json
import os
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from urllib.request import urlopen

HERE = Path(__file__).resolve().parent
START = HERE / "etra-t3-start"
ROOT = HERE.parents[2]
ETRAD = Path(os.environ.get("ETRAD_BIN", ROOT / "etrad"))
if not ETRAD.is_file():
    ETRAD = ROOT / "service/target/debug/etrad"
SOURCE = os.environ.get("ETRA_T3_TEST_SOURCE")


class SetupTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.home = self.root / "ETRA T3"
        self.original = self.root / "original"
        self.original.mkdir()
        (self.original / "untouched").write_text("first\n")
        self.env = dict(
            os.environ,
            ETRAD_BIN=str(ETRAD.resolve()),
            T3CODE_HOME=str(self.original),
            T3CODE_HOST="0.0.0.0",
            T3CODE_LAN="true",
            T3CODE_AUTO_BOOTSTRAP_PROJECT_FROM_CWD="true",
            T3_ETRA_REGISTRY=str(self.original / "registry.sqlite"),
            T3_ETRA_PROJECT_IDS='["wrong"]',
        )
        self.env.pop("T3_ETRA_RESPONSES_PORT", None)
        self.env.pop("T3_ETRA_MODEL", None)

    def tearDown(self):
        self.assertEqual(list(self.original.iterdir()), [self.original / "untouched"])
        self.assertEqual((self.original / "untouched").read_text(), "first\n")

    def start(self, *args, home=None, error=None):
        done = subprocess.run(
            [START, "--home", home or self.home, *args],
            check=False,
            env=self.env,
            cwd=self.original,
            capture_output=True,
            text=True,
            timeout=2400,
        )
        if error is None:
            self.assertEqual(done.returncode, 0, done.stdout[-1000:] + done.stderr[-2000:])
        else:
            self.assertNotEqual(done.returncode, 0, done.stdout)
            self.assertIn(error, done.stderr)
            self.assertNotIn("Traceback", done.stderr)
        return done

    def test_refuses_existing_or_linked_home_and_checkout(self):
        self.start("install", home=self.original, error="already exists")
        self.home.symlink_to(self.original)
        self.start("install", error="already exists")
        self.home.unlink()
        (self.root / ".git").mkdir()
        self.start("install", error="Git")
        self.assertFalse(self.home.exists())

    def test_refuses_a_source_without_the_pinned_commit(self):
        empty = self.root / "empty"
        subprocess.run(["git", "init", "-q", empty], check=True)
        self.start("install", "--source", empty, error="v0.1.18")
        self.assertFalse(self.home.exists())

    def test_launch_requires_an_explicit_trusted_port_and_a_binding(self):
        for port in (None, "0", "0123", "65536", "127.0.0.1:42"):
            args = [] if port is None else ["--responses-port", port]
            self.start("launch", "--no-browser", *args, error="--responses-port")
        self.start("launch", "--no-browser", "--responses-port", "8080", error="--model-name")
        for invalid in ("Default", "abc\tdef"):
            self.start(
                "launch", "--responses-port", "8080", "--model-name", invalid, error="--model-name"
            )
        self.start(
            "launch",
            "--no-browser",
            "--responses-port",
            "8080",
            "--model-name",
            "local",
            error="install",
        )
        self.assertFalse(self.home.exists())

    def test_local_model_requires_a_file_and_cannot_override_a_port(self):
        model = self.root / "missing.gguf"
        self.start("launch", "--model", model, error="model file")
        self.start("launch", "--model", model, "--responses-port", "8080", error="not allowed")
        self.assertFalse(self.home.exists())

    @unittest.skipUnless(SOURCE and sys.platform == "darwin", "opt-in Mac build")
    def test_installs_binds_launches_and_reopens_a_real_project(self):
        store = self.root / "store"
        subprocess.run([ETRAD, "create", store], check=True, capture_output=True)
        request = {
            "op": "native.adopt",
            "source": str(self.original),
            "include": ["."],
            "destination": str(self.root / "copy"),
            "proposal": "owner",
            "request_id": "adopt",
        }
        adopted = subprocess.check_output([ETRAD, "api", store], input=json.dumps(request).encode())
        checkpoint = json.loads(adopted)["checkpoint"]
        self.start("install", "--source", SOURCE)
        state = self.home / "t3/userdata"
        # A first bind can stop after creating the state directory but before adding the project.
        state.mkdir()
        bind = ["bind", "--store", store, "--checkpoint", checkpoint]
        self.start(*bind)
        required = state / "etra-required"
        (project_id,) = json.loads(required.read_text())
        required.unlink()
        self.start(*bind)
        required.write_text('["')
        self.start(*bind)
        self.assertEqual(json.loads(required.read_text()), [project_id])
        registry = self.home / "registry.sqlite"
        with sqlite3.connect(registry) as db:
            self.assertEqual(
                db.execute("SELECT project_id, checkpoint FROM project").fetchall(),
                [(project_id, checkpoint)],
            )
        with sqlite3.connect(state / "statev2.sqlite") as db:
            self.assertEqual(
                db.execute("SELECT project_id, workspace_root FROM projection_projects").fetchall(),
                [(project_id, str(self.home / "project"))],
            )
        with socket.socket() as model:
            model.bind(("127.0.0.1", 0))
            model.listen()
            self.env["T3_ETRA_RESPONSES_PORT"] = str(model.getsockname()[1])
            self.env["T3_ETRA_MODEL"] = "local"
            (self.home / "project/.DS_Store").touch()
            for _ in range(2):
                self.launch_and_stop(state)
            with sqlite3.connect(state / "statev2.sqlite") as db:
                self.assertEqual(
                    db.execute(
                        "SELECT project_id, managed_only FROM etra_project_guard"
                    ).fetchall(),
                    [(project_id, 1)],
                )
            required.unlink()
            self.start("launch", "--no-browser", error="etra-required")
            required.write_text('["wrong"]')
            self.start("launch", "--no-browser", error="disagree")
            required.write_text(json.dumps([project_id]))
            registry.rename(registry.with_suffix(".missing"))
            self.start("launch", "--no-browser", error="registry")
            registry.with_suffix(".missing").rename(registry)
            placeholder = self.home / "project"
            placeholder.rename(self.home / "saved")
            placeholder.symlink_to(self.original)
            self.start("launch", "--no-browser", error="project")

    def launch_and_stop(self, state):
        with subprocess.Popen(
            [START, "--home", self.home, "launch", "--no-browser"],
            cwd=self.original,
            env=self.env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        ) as server:
            try:
                for _ in range(900):
                    if server.poll() is not None:
                        self.fail(server.stderr.read().decode()[-2000:])
                    runtime = state / "server-runtime.json"
                    if runtime.exists():
                        info = json.loads(runtime.read_text())
                        self.assertEqual(info["host"], "127.0.0.1")
                        self.assertFalse(info.get("privateNetworkOnly"))
                        with urlopen(info["origin"], timeout=20) as page:
                            self.assertIn(b"<html", page.read())
                        return
                    time.sleep(0.1)
                self.fail("T3 did not start")
            finally:
                server.terminate()
                server.wait(timeout=30)


if __name__ == "__main__":
    unittest.main()
