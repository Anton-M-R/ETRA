#!/usr/bin/env python3
"""Test the offline Python tools and qualification journeys with a real etrad."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys


def check_syntax(root: Path, groups: tuple[str, ...]) -> None:
    for group in groups:
        group_dir = root / group
        files = sorted(group_dir.rglob("*.py"))
        if not files:
            sys.exit(f"Expected Python files under {group}/")
        for path in files:
            compile(path.read_text(encoding="utf-8"), str(path), "exec")


def run_group_tests(root: Path, group: str) -> None:
    group_dir = root / group
    test_files = sorted(
        path for path in group_dir.rglob("test*.py") if path.name != "test_live.py"
    )
    if not test_files:
        sys.exit(f"Expected offline unit tests under {group}/")
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    for opt_in in (
        "ETRA_AGENTS_LIVE_HOME",
        "ETRA_T3_TEST_SOURCE",
        "ETRA_T3_TEST_FORK",
        "ETRA_TEST_CODEX",
    ):
        env.pop(opt_in, None)
    for path in test_files:
        # Run each test module in an isolated Python process with top-level set
        # to its parent directory so tests/ directories work with or without __init__.py.
        cmd = [
            sys.executable,
            "-B",
            "-m",
            "unittest",
            "discover",
            "-s",
            str(path.parent),
            "-t",
            str(path.parent),
            "-p",
            path.name,
            "-v",
        ]
        proc = subprocess.run(cmd, env=env, text=True, capture_output=True)
        sys.stdout.write(proc.stdout)
        sys.stderr.write(proc.stderr)
        combined = proc.stdout + proc.stderr
        if proc.returncode != 0 or not re.search(r"^Ran [1-9][0-9]* tests?", combined, re.M):
            sys.exit(f"Unit tests failed or ran 0 tests in {path.relative_to(root)}")


def run_qualification(root: Path, archive_default_binary: bool) -> None:
    journey = root / "qualification" / "journey.py"
    if not journey.is_file():
        sys.exit(f"Missing {journey}")
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    if archive_default_binary:
        env.pop("ETRAD_BIN", None)
    subprocess.run(
        [sys.executable, "-B", str(journey), "--full"],
        cwd=str(root),
        env=env,
        check=True,
    )


def main() -> int:
    if sys.version_info < (3, 11):
        sys.exit(f"Python 3.11 or later is required, got {sys.version}")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="Repository or unpacked archive root")
    parser.add_argument(
        "--archive-qualification",
        action="store_true",
        help="Unset ETRAD_BIN for qualification/journey.py to verify ../etrad resolution",
    )
    args = parser.parse_args()
    root = args.root.resolve()
    check_syntax(root, ("agents", "worker", "qualification", "integrations/t3", "migration"))
    for group in (
        "agents",
        "worker",
        "migration",
        "integrations/t3/bridge",
        "integrations/t3/fork",
        "integrations/t3/isolation",
        "integrations/t3/setup",
        "qualification/native",
    ):
        run_group_tests(root, group)
    run_qualification(root, args.archive_qualification)
    return 0


if __name__ == "__main__":
    sys.exit(main())
