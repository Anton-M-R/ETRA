"""Reopen a format-1 project and Git release written by the original Python CLI."""

import json
import os
import subprocess
from pathlib import Path

from test_cli import Project, git

FIXTURE = Path(__file__).parent / "fixtures/python-v1.json"


def restore(root, files):
    git(root, "init", "-q", "--object-format=sha1")
    for name, value in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        text = (
            value
            if isinstance(value, str)
            else json.dumps(value, sort_keys=True, ensure_ascii=False, indent=2) + "\n"
        )
        path.write_text(text, encoding="utf-8", newline="\n")
    git(root, "-c", "core.autocrlf=false", "add", ".")
    tree = git(root, "write-tree")
    env = os.environ.copy()
    for role in ("AUTHOR", "COMMITTER"):
        env[f"GIT_{role}_NAME"] = "Example"
        env[f"GIT_{role}_EMAIL"] = "fixture@example.invalid"
        env[f"GIT_{role}_DATE"] = "2026-01-01T00:00:00 +0000"
    commit = subprocess.run(
        ["git", "-C", str(root), "commit-tree", tree, "-m", "Synthetic inputs"],
        env=env,
        text=True,
        capture_output=True,
        check=True,
    ).stdout.strip()
    git(root, "update-ref", "HEAD", commit)
    return commit


class Migration(Project):
    def test_existing_revision_hashes_and_released_bom_survive(self):
        old = json.loads(FIXTURE.read_bytes())
        self.assertEqual(restore(self.root, old["files"]), old["release"]["commit"])
        self.write(
            ".engtrace/releases/original.json", json.dumps(old["release"], ensure_ascii=False)
        )
        self.assertEqual(self.run_cli("verify", "original")["data"], old["release"])
        self.assertEqual(
            self.run_cli("bom", "--release", "original")["data"], old["release"]["bom"]
        )
        for pin, digest in old["release"]["records"].items():
            self.assertEqual(self.run_cli("show", pin)["data"]["digest"], digest)
        self.assertEqual(self.run_cli("save", "-", spec=old["edit"])["data"], old["next"])
        self.write("design/sensor.c", "changed")
        self.assertIn("changed", self.codes(self.run_cli("check", "--config", "kit", code=1)))
        self.assertEqual(self.run_cli("verify", "original")["data"], old["release"])
