"""Check the committed source tar and the finished archive before extraction."""

import os
from pathlib import PurePosixPath
import re
import sys
import tarfile


EXECUTABLES = {
    "integrations/t3/bridge/etra-t3",
    "integrations/t3/fork/etra-fork",
    "integrations/t3/fork/etra-update",
    "integrations/t3/fork/start",
    "integrations/t3/isolation/etra-isolate",
    "integrations/t3/setup/etra-t3-start",
    "migration/etra-migrate",
    "qualification/native/run.py",
}
REQUIRED = EXECUTABLES | {
    "service/Cargo.toml",
    "service/Cargo.lock",
    "mac/build.sh",
    "docs/specification/README.md",
    "docs/specification/requirements.md",
    "docs/specification/architecture.md",
    "docs/specification/verification.md",
    "docs/specification/acceptance.md",
    "docs/specification/roadmap.md",
    "integrations/t3/README.md",
    "integrations/t3/bridge/README.md",
    "integrations/t3/bridge/test_etra_t3.py",
    "integrations/t3/fork/README.md",
    "integrations/t3/fork/test_fork.py",
    "integrations/t3/fork/test_update.py",
    "integrations/t3/isolation/test_isolation.py",
    "integrations/t3/live/ETRALive.test.ts",
    "integrations/t3/live/ETRANormal.test.ts",
    "integrations/t3/live/local_model.py",
    "integrations/t3/live/test_live.py",
    "integrations/t3/setup/test_setup.py",
    "integrations/t3/trial/ETRAFixture.ts",
    "integrations/t3/trial/ETRAJourney.test.ts",
    "integrations/t3/t3-v0.1.18.patch",
    "migration/README.md",
    "migration/AGENT.md",
    "migration/tests/test_migration.py",
    "qualification/journey.py",
    "qualification/native/README.md",
    "qualification/native/test_native.py",
}
DIRECTORIES = (
    "src", "tests", "examples", "service/src", "service/tests",
    "service/docs", "service/examples", "agents", "worker",
)
LOCAL_DATA = re.compile(r"\.(?:py[co]|log|db|sqlite3?)(?:-(?:wal|shm|journal))?$", re.I)
PRIVATE_PATH = re.compile(r"/(?:Users|home)/[A-Za-z0-9._-]+|/(?:private/)?var/folders/[^/]+/")
SOURCE_DIRS = {PurePosixPath(path).parent for path in REQUIRED}


def check_text(path: str, data: bytes) -> None:
    if b"\0" in data:
        return
    text = data.decode("utf-8", errors="replace")
    if os.environ.get("HOME") and os.environ["HOME"] in text:
        sys.exit(f"Leaked HOME path in {path}")
    for match in PRIVATE_PATH.finditer(text):
        if match[0] == "/home/supervisor" and path.startswith("worker/"):
            continue
        if match[0] == "/Users/owner" and path == "service/tests/agents.rs":
            continue
        sys.exit(f"Leaked user path in {path}")


def check_contents(archive: str, prefix: str = ".") -> None:
    files = set()
    with tarfile.open(archive) as tar:
        for entry in tar:
            path = PurePosixPath(entry.name)
            if ".." in path.parts or not path.is_relative_to(prefix):
                sys.exit(f"Unsafe archive path: {path}")
            rel = path.relative_to(prefix)
            name = rel.as_posix()
            if any(
                part.startswith(".")
                or part in {"__pycache__", "node_modules", "target", "dist", "build"}
                or LOCAL_DATA.search(part)
                for part in rel.parts
            ):
                sys.exit(f"Forbidden archive entry: {path}")
            if entry.isdir():
                continue
            if not entry.isfile() or name in files:
                sys.exit(f"Unexpected archive entry: {path}")
            if name in EXECUTABLES and not entry.mode & 0o100:
                sys.exit(f"Missing execute permission: {name}")
            if name in REQUIRED and not entry.size:
                sys.exit(f"Empty required file: {name}")
            if name.startswith(("integrations/", "migration/", "qualification/native/")):
                # Only distribute source, tests and guides. Keep sessions and results local.
                if rel.parent not in SOURCE_DIRS or (
                    name not in REQUIRED and rel.suffix not in {".py", ".md", ".ts", ".sh"}
                ):
                    sys.exit(f"Unexpected tool data: {name}")
            files.add(name)
            if name not in {"etra", "etrad"} and not name.startswith("ETRA.app/Contents/MacOS/"):
                check_text(name, tar.extractfile(entry).read())
    missing = REQUIRED - files
    for directory in DIRECTORIES:
        if not any(path.startswith(directory + "/") for path in files):
            missing.add(directory)
    if missing:
        sys.exit("Missing required paths: " + ", ".join(sorted(missing)))


if __name__ == "__main__":
    check_contents(*sys.argv[1:])
