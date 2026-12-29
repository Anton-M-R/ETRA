"""Use the documented setup through the public CLI."""

import importlib.util
import os
import shutil
import subprocess
import sys
import unittest
from pathlib import Path

from test_cli import Project, commit, git

CREATE = Path(__file__).parents[1] / "examples/create.py"


class Examples(Project):
    def create(self, profile, *flags):
        self.root /= profile
        self.command[-1] = str(self.root)
        subprocess.run(
            [sys.executable, str(CREATE), profile, str(self.root), *flags],
            check=True,
            timeout=90,
            env=dict(os.environ, ENGTRACE_BIN=self.command[0]),
        )
        git(self.root, "init", "-q")
        commit(self.root)
        self.run_cli("release", "baseline", "kit@1")

    @unittest.skipUnless(shutil.which("cc"), "Requires a host C compiler")
    def test_firmware(self):
        self.create("firmware")
        result = self.run_cli("show", "host-run")["data"]
        self.assertEqual(result["execution"]["exit"], 0)
        self.write("firmware/levels.c", "/* changed */")
        self.assertIn("stale", self.codes(self.run_cli("check", "--config", "kit", code=1)))

    def test_reader(self):
        self.create("reader")
        high = self.run_cli("why", "circuit:R1", "--config", "kit")["data"]
        self.assertEqual(high["position"]["title"], "Divider high side")
        self.assertIn("architecture@1", {n["pin"] for n in high["nodes"]})
        self.assertEqual(self.run_cli("bom", "--release", "baseline")["data"]["variant"], "bench")
        self.write("mechanical/interface.json", "{}")
        changed = self.run_cli("check", "--config", "kit", code=1)["data"]
        self.assertTrue({"carrier@1", "cover@1", "fit-run@1"} <= set(changed["needs_review"]))
        self.assertNotIn("circuit@1", changed["needs_review"])

    @unittest.skipUnless(
        shutil.which("kicad-cli") and importlib.util.find_spec("build123d"),
        "Optional KiCad and build123d integration",
    )
    def test_native_scope(self):
        self.create("reader", "--native")
        impacted = self.run_cli("impact", "mechanical/interface.json", "--config", "kit")["data"]
        pins = {n["pin"] for n in impacted["nodes"]}
        self.assertIn("fit-run@1", pins)
        self.assertNotIn("rules-run@1", pins)
        result = self.run_cli("show", "rules-run")["data"]
        self.assertEqual(result["execution"]["exit"], 0)
