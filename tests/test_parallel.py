"""Revisions bind to content even when two Git branches use the same local number."""

import json
import subprocess
from concurrent.futures import ThreadPoolExecutor

from test_cli import Project, commit, git, save


class Parallel(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.init()
        save(self, "view", "need", "Read a dial")
        commit(self.root)

    def test_merge_cannot_attach_a_review_to_different_input_content(self):
        original = git(self.root, "branch", "--show-current")
        git(self.root, "switch", "-c", "option")
        save(self, "view", "need", "Read at the desk", base="view@1")
        save(self, "face", "proposal", "Use a small display", uses=["view@2"])
        commit(self.root)
        git(self.root, "switch", original)
        save(self, "view", "need", "Read across the room", base="view@1")
        base = commit(self.root)
        merged = subprocess.run(
            [
                "git",
                "-C",
                str(self.root),
                "-c",
                "user.name=Merge",
                "-c",
                "user.email=test@example.invalid",
                "merge",
                "--no-edit",
                "option",
            ],
            capture_output=True,
            check=False,
        )
        self.assertEqual(merged.returncode, 1)
        git(self.root, "checkout", "--ours", "--", ".engtrace/records/view")
        commit(self.root, "Resolve a conflict on the requirement")
        result = self.run_cli("check", "--base", base, code=2)
        self.assertIn("pin-content", self.codes(result))
        self.assertIn("face@1", result["diagnostics"][0]["message"])
        self.assertIn("view@2", result["diagnostics"][0]["message"])

    def test_concurrent_appends_publish_one_complete_revision(self):
        def append(title):
            return subprocess.run(
                [*self.command, "save", "-"],
                input=json.dumps({"id": "view", "kind": "need", "title": title, "base": "view@1"}),
                text=True,
                capture_output=True,
                check=False,
            )

        with ThreadPoolExecutor(2) as pool:
            writes = list(pool.map(append, ["one", "two"]))
        self.assertEqual(sorted(p.returncode for p in writes), [0, 2])
        loser = next(p for p in writes if p.returncode)
        self.assertEqual(self.codes(json.loads(loser.stdout)), {"conflict"})
        self.assertEqual(len(self.run_cli("history", "view")["data"]), 2)
