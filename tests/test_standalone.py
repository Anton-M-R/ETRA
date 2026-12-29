"""Use an independent checkout and a PATH with Git and the installed executable only."""

import os
import shutil
import tempfile
from pathlib import Path

from test_cli import Project, commit, git, save
from test_configuration import software


class Standalone(Project):
    def test_create_inspect_release_and_verify_with_no_python_in_path(self):
        self.assertEqual(len(self.command), 3, "The client must be a standalone executable")
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            (folder / "git").symlink_to(shutil.which("git"))
            (folder / "engtrace").symlink_to(Path(self.command[0]).resolve())
            self.command[0] = "engtrace"
            self.addCleanup(os.environ.__setitem__, "PATH", os.environ["PATH"])
            os.environ["PATH"] = work
            self.assertIsNone(shutil.which("python3"))
            git(self.root, "init", "-q")
            config = software(self)
            save(self, "unit", "configuration", "Reader", **config)
            head = commit(self.root)
            why = self.run_cli("why", "firmware", "--config", "unit")["data"]
            self.assertIn("read@1", {row["pin"] for row in why["nodes"]})
            self.run_cli("check", "--config", "unit", "--base", head)
            released = self.run_cli("release", "starter", "unit@1")["data"]
            self.assertEqual(self.run_cli("verify", "starter")["data"], released)
