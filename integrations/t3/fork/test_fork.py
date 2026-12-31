"""Exercise the owner CLI without starting a desktop or a provider."""

import fcntl
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
START = HERE / "etra-fork"
BRIDGE = HERE.parent / "bridge/etra-t3"
ETRAD = Path(os.environ.get("ETRAD_BIN", ROOT / "etrad"))
if not ETRAD.is_file():
    ETRAD = ROOT / "service/target/debug/etrad"
FORK = os.environ.get("ETRA_T3_TEST_FORK")
CLI = "apps/server/dist/bin.mjs"
START_FILE = HERE / "start"

# Only the external desktop is a stand-in. Never start a provider or read login data.
# Like the packaged app, it runs its own server code when it starts as Node.
DESKTOP = """#!/usr/bin/env -S python3 -I
import json, os, sys
from pathlib import Path
if os.environ.pop("ELECTRON_RUN_AS_NODE", None):
    os.execvp("node", ["node", *sys.argv[1:]])
Path(os.environ["HOME"], "launch.json").write_text(json.dumps(dict(os.environ)))
"""


class ForkTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.app = self.root / "t3etra.app"
        self.cli = self.app / "Contents/Resources/app.asar" / CLI
        self.home = self.root / "ETRA Fork"
        self.state = self.home / "t3/userdata"
        self.marker = self.state / "etra-required"
        self.profile = self.root / ".t3"
        self.profile.mkdir()
        (self.profile / "keep").touch()
        self.env = {
            "PATH": os.environ["PATH"],
            "HOME": str(self.root),
            "ETRAD_BIN": str(ETRAD.resolve()),
            "SSH_AUTH_SOCK": "/run/agent",
            "ELECTRON_RUN_AS_NODE": "1",
            "NODE_OPTIONS": "--max-old-space-size=4096",
            "VITE_DEV_SERVER_URL": "http://localhost:5173",
            "T3CODE_HOME": str(self.profile),
            "T3CODE_HOST": "0.0.0.0",
            "T3CODE_AUTO_BOOTSTRAP_PROJECT_FROM_CWD": "true",
            "T3_ETRA_MANAGED_ONLY": "1",
            "T3_ETRA_MODEL": "stale",
            "T3_ETRA_RESPONSES_PORT": "1234",
            "T3_ETRA_PROJECT_IDS": '["wrong"]',
            "T3_ETRA_REGISTRY": str(self.profile / "registry.sqlite"),
        }
        self.project = "Test project"
        self.store, self.checkpoint = self.adopt("one")
        self.args = [
            "bind",
            "--name",
            self.project,
            "--store",
            self.store,
            "--checkpoint",
            self.checkpoint,
        ]
        program = self.app / "Contents/MacOS/t3etra"
        program.parent.mkdir(parents=True)
        program.write_text(DESKTOP)
        program.chmod(0o700)
        self.cli.parent.mkdir(parents=True)
        if FORK:
            self.cli.symlink_to((Path(FORK) / CLI).resolve(strict=True))
        else:
            self.cli.write_text("process.exit(1)")

    def tearDown(self):
        self.assertEqual(list(self.profile.iterdir()), [self.profile / "keep"])
        self.assertEqual((self.root / "one/original").read_text(), "one")

    def adopt(self, name):
        original = self.root / name
        original.mkdir()
        (original / "original").write_text(name)
        store = self.root / (name + "-store")
        subprocess.run([ETRAD, "create", store], check=True, env=self.env, capture_output=True)
        result = self.request(
            [ETRAD, "api", store],
            self.env,
            op="native.adopt",
            proposal="owner",
            source=str(original),
            include=["."],
            destination=str(self.root / (name + "-copy")),
            request_id="adopt",
        )
        return store, result["checkpoint"]

    def request(self, cmd, env, **body):
        result = subprocess.run(
            cmd,
            check=False,
            input=json.dumps(body),
            text=True,
            capture_output=True,
            env=env,
            cwd=self.root,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def start(self, *args, error=None, home=None):
        result = subprocess.run(
            [START, "--home", home or self.home, "--app", self.app, *args],
            check=False,
            env=self.env,
            cwd=self.root,
            capture_output=True,
            text=True,
            timeout=90,
        )
        if error is None:
            self.assertEqual(result.returncode, 0, result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr)
            self.assertNotIn("Traceback", result.stderr)
            self.assertFalse((self.root / "launch.json").exists())
        return result

    def launch(self):
        self.start("launch")
        capture = self.root / "launch.json"
        fields = json.loads(capture.read_text())
        capture.unlink()
        return fields

    def test_requires_an_explicit_project_checkpoint_and_private_home(self):
        self.start("launch", error="bind")
        self.start(*self.args[:-2], error="--checkpoint")
        self.start(*self.args, home=self.profile, error="home")
        self.start(*self.args, home=self.profile / "child", error="home")
        self.home.symlink_to(self.profile)
        self.start(*self.args, error="home")
        self.home.unlink()
        self.start(*self.args, home=self.root / "one/nested", error="source")
        self.assertFalse((self.root / "one/nested").exists())
        self.start(*self.args, "--name", "../outside", error="name")
        self.start(*self.args, "--checkpoint", "missing", error="checkpoint")
        self.assertFalse(self.home.exists())

    def test_refuses_a_store_in_git_before_creating_a_project(self):
        (self.store / ".git").mkdir()
        self.start(*self.args, error="Git")
        self.assertFalse(self.home.exists())

    def test_refuses_a_home_inside_an_official_desktop_profile(self):
        alias = self.root / "alias"
        # The same folders as resolveEtraHome in the fork's etraBuild.ts.
        for name in ("t3code-v2", "t3code", "T3 Code (Alpha)"):
            profile = self.root / "Library/Application Support" / name
            profile.mkdir(parents=True)
            alias.symlink_to(profile)
            with self.subTest(name):
                self.start(*self.args, home=alias / "child", error="home")
                self.assertEqual(list(profile.iterdir()), [])
            alias.unlink()
            profile.rmdir()
            with self.subTest(name, case="other, before the app creates it"):
                parent = profile.with_name(name.swapcase())
                parent.mkdir()
                self.start(*self.args, home=parent / "child", error="home")
                parent.rmdir()

    def test_refuses_a_relocated_t3_profile(self):
        destination = self.profile.rename(self.root / "relocated")
        self.profile.symlink_to(destination)
        self.start(*self.args, home=destination / "child", error="home")

    @unittest.skipUnless(FORK, "set ETRA_T3_TEST_FORK to a built checkout")
    def test_normal_launch_rebind_and_another_project_keep_their_own_files(self):
        self.start(*self.args)
        (pid,) = json.loads(self.marker.read_text())
        env = self.launch()
        self.assertEqual(env["HOME"], str(self.root))
        self.assertEqual(env["SSH_AUTH_SOCK"], "/run/agent")
        self.assertEqual(env["T3CODE_HOME"], str(self.home / "t3"))
        self.assertEqual(env["T3CODE_AUTO_BOOTSTRAP_PROJECT_FROM_CWD"], "false")
        self.assertEqual(env["T3_ETRA_PROVIDER_MODE"], "normal")
        self.assertEqual(env["T3_ETRA_BRIDGE"], str(BRIDGE))
        self.assertEqual(env["T3_ETRA_ISOLATE"], str(HERE.parent / "isolation/etra-isolate"))
        self.assertEqual(env["T3_ETRA_REGISTRY"], str(self.home / "registry.sqlite"))
        self.assertEqual(json.loads(env["T3_ETRA_PROJECT_IDS"]), [pid])
        for key in (
            "T3_ETRA_MANAGED_ONLY",
            "T3_ETRA_MODEL",
            "T3_ETRA_RESPONSES_PORT",
            "T3CODE_HOST",
            "ELECTRON_RUN_AS_NODE",
            "NODE_OPTIONS",
            "VITE_DEV_SERVER_URL",
        ):
            self.assertNotIn(key, env)

        def writer(project, thread):
            reply = self.request(
                [BRIDGE], env, op="prepare", project_id=project, thread_id=thread, terminal=True
            )
            return Path(reply["cwd"])

        first = writer(pid, "first")
        self.assertEqual((first / "original").read_text(), "one")
        (self.root / "one-copy/original").write_text("updated")
        updated = self.request(
            [ETRAD, "api", self.store], self.env, op="native.rescan", proposal="owner"
        )["checkpoint"]
        self.start(*self.args[:-1], updated)
        self.assertEqual(writer(pid, "first"), first)
        self.assertEqual((first / "original").read_text(), "one")
        self.assertEqual((writer(pid, "later") / "original").read_text(), "updated")

        plain = self.root / "ordinary"
        plain.mkdir()
        subprocess.run(
            ["node", self.cli, "project", "add", plain],
            env=env,
            check=True,
            cwd=self.root,
            capture_output=True,
        )
        store, checkpoint = self.adopt("two")
        self.start(
            "bind",
            "--name",
            self.project,
            "--store",
            store,
            "--checkpoint",
            checkpoint,
            error="another store",
        )
        self.start("bind", "--name", "Second", "--store", store, "--checkpoint", checkpoint)
        env = self.launch()
        ids = json.loads(env["T3_ETRA_PROJECT_IDS"])
        self.assertEqual(ids, json.loads(self.marker.read_text()))
        self.assertEqual(len(ids), 2)
        ids.remove(pid)
        self.assertEqual((writer(ids[0], "other") / "original").read_text(), "two")
        self.assertEqual(list(plain.iterdir()), [])
        self.assertEqual(list((self.home / "projects" / self.project).iterdir()), [])

    @unittest.skipUnless(FORK, "set ETRA_T3_TEST_FORK to a built checkout")
    def test_guard_a_running_server_and_linked_desktop_profile(self):
        self.start(*self.args)
        # T3 holds an exclusive SQLite lock while it owns this state directory.
        with (self.state / "server-owner.sqlite").open("r+b") as owner:
            fcntl.lockf(owner, fcntl.LOCK_EX)
            self.start(*self.args, error="quit")
            self.start("launch", error="quit")
        desktop = self.home / "t3/desktop"
        desktop.symlink_to(self.profile)
        self.start("launch", error="desktop")
        desktop.unlink()
        self.launch()

    @unittest.skipUnless(FORK, "set ETRA_T3_TEST_FORK to a built checkout")
    def test_a_failed_second_project_leaves_the_first_usable_and_can_be_retried(self):
        self.start(*self.args)
        store, checkpoint = self.adopt("two")
        second = ["bind", "--name", "Second", "--store", store, "--checkpoint", checkpoint]
        cli = self.cli
        built = cli.rename(cli.with_suffix(".built"))
        cli.write_text("process.exit(2)")
        self.start(*second, error="t3etra failed")
        built.replace(cli)
        self.launch()
        path = self.env["PATH"]
        self.env["PATH"] = str(Path(sys.executable).parent) + ":/usr/bin:/bin"
        self.start(*second, error="t3etra failed")
        self.env["PATH"] = path
        self.launch()
        self.start(*second)
        self.assertEqual(len(json.loads(self.launch()["T3_ETRA_PROJECT_IDS"])), 2)

    @unittest.skipUnless(FORK, "set ETRA_T3_TEST_FORK to a built checkout")
    def test_a_profile_restored_from_copied_files_needs_a_rebind(self):
        self.start(*self.args)
        store, checkpoint = self.adopt("two")
        second = ["bind", "--name", "Second", "--store", store, "--checkpoint", checkpoint]
        self.start(*second)
        env = self.launch()
        pid = json.loads(env["T3_ETRA_PROJECT_IDS"])[0]
        turn = {"project_id": pid, "thread_id": "first"}
        writer = Path(self.request([BRIDGE], env, op="prepare", **turn)["cwd"])
        (writer / "original").write_text("saved")
        self.request([BRIDGE], env, op="capture", **turn)

        shutil.copytree(self.home.rename(self.root / "kept"), self.home, symlinks=True)
        self.start("launch", error="repeat bind")
        self.start(*self.args)
        self.start("launch", error="Second")
        self.start(*second)
        env = self.launch()
        # The bridge never adopts a copied working folder. It restores the last save instead.
        writer.rename(self.root / "copied writer")
        self.assertEqual(self.request([BRIDGE], env, op="prepare", **turn)["cwd"], str(writer))
        self.assertEqual((writer / "original").read_text(), "saved")

    @unittest.skipUnless(FORK, "set ETRA_T3_TEST_FORK to a built checkout")
    def test_missing_or_changed_registration_never_recreates_a_binding(self):
        self.start(*self.args)
        marker = self.marker.read_text()
        self.marker.write_text('["another"]')
        for args in (self.args, ["launch"]):
            self.start(*args, error="etra-required")
            self.assertEqual(self.marker.read_text(), '["another"]')
        self.marker.write_text(marker)
        for path in (
            self.marker,
            self.home / "registry.sqlite",
            self.state / "statev2.sqlite",
            self.home / "fork.json",
        ):
            saved = path.rename(path.with_suffix(".missing"))
            for args in (self.args, ["launch"]):
                self.start(*args, error=path.name)
                self.assertFalse(path.exists())
            saved.rename(path)
        dummy = self.home / "projects" / self.project
        (dummy / "file").touch()
        self.start("launch", error="empty")
        (dummy / "file").unlink()
        dummy.rmdir()
        dummy.symlink_to(self.profile)
        self.start(*self.args, error="project")
        self.start("launch", error="project")


if __name__ == "__main__":
    unittest.main()
