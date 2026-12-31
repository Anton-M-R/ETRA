"""Refusals that need no VM."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

WORKER = Path(__file__).resolve().parents[1] / "etra_worker.py"
CHECKPOINT = "00000000-0000-4000-8000-000000000000"


class Cli(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        decoy = self.root / "bin/etrad"
        decoy.parent.mkdir()
        decoy.write_text("#!/bin/sh\necho '{}'\n")
        decoy.chmod(0o755)
        self.env = {**os.environ, "ETRA_WORKER_HOME": str(self.root / "home")}
        self.env["PATH"] = f"{decoy.parent}:{os.environ['PATH']}"
        self.env.pop("ETRAD_BIN", None)

    def call(self, *args):
        done = subprocess.run(
            [WORKER, *args], check=False, env=self.env, capture_output=True, text=True
        )
        return done.returncode, json.loads(done.stdout) if done.stdout else None

    def test_etrad_must_be_explicit_and_absolute(self):
        for value in ("bin/etrad", str(self.root / "absent")):
            with self.subTest(value):
                self.env["ETRAD_BIN"] = value
                code, reply = self.call("run", "store", CHECKPOINT, "p", "--", "true")
                self.assertEqual((code, reply["ok"], reply["recoverable"]), (1, False, False))
                self.assertIn("etrad", reply["error"].lower())
                self.assertFalse(self.call("status")[1]["ready"])

    def test_unpacked_archive_uses_the_etrad_above_the_worker_directory(self):
        archive = self.root / "archive"
        shutil.copytree(WORKER.parent, archive / "worker")
        command = [archive / "worker" / WORKER.name, "status"]
        for present in (False, True):
            if present:
                shutil.copy(self.root / "bin/etrad", archive / "etrad")
            done = subprocess.run(
                command, check=False, env=self.env, capture_output=True, text=True
            )
            problems = json.loads(done.stdout)["problems"]
            self.assertEqual(any("etrad" in p for p in problems), not present, problems)

    def test_refuses_a_state_directory_that_others_can_read(self):
        (self.root / "home").mkdir()
        (self.root / "home").chmod(0o755)
        code, reply = self.call("status")
        self.assertEqual(code, 1)
        self.assertIn("0700", reply["error"])

    def test_invalid_names_and_limits_are_usage_errors(self):
        run = ["run", "store", CHECKPOINT, "p"]
        for args in (
            [*run, "--job", "../x", "--", "true"],
            [*run, "--seconds", "0", "--", "true"],
            ["run", "store", "head", "p", "--", "true"],
            ["recover", "a/b"],
        ):
            with self.subTest(args):
                self.assertEqual(self.call(*args), (2, None))


if __name__ == "__main__":
    unittest.main()
