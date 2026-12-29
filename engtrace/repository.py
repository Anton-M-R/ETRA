"""Read Git objects without modifying the index or running project commands."""

import hashlib
import subprocess

from .common import Error


def git(root, *args):
    result = subprocess.run(["git", "-C", str(root), *args], capture_output=True, check=False)
    if result.returncode:
        raise Error(result.stderr.decode(errors="replace").strip() or "Git command failed", "git")
    return result.stdout


def revision(root, ref):
    return (
        git(root, "rev-parse", "--verify", "--end-of-options", ref + "^{commit}").decode().strip()
    )


def tree(root, commit, scope="."):
    entries = {}
    for entry in git(root, "ls-tree", "-r", "-z", commit, "--", scope).split(b"\0"):
        if entry:
            header, name = entry.split(b"\t", 1)
            mode, _kind, oid = header.decode().split()
            entries[name.decode()] = (mode, oid)
    return entries


def matches(path, entry):
    if not entry or not path.is_file() or path.is_symlink():
        return False
    mode, oid = entry
    if mode not in ("100644", "100755"):
        return False
    obj = hashlib.new("sha1" if len(oid) == 40 else "sha256", usedforsecurity=False)
    obj.update(f"blob {path.stat().st_size}\0".encode())
    with path.open("rb") as file:
        while chunk := file.read(1024 * 1024):
            obj.update(chunk)
    return obj.hexdigest() == oid


def history(store, base):
    commit = revision(store.root, base)
    tracked = tree(store.root, commit, ".engtrace")
    findings = []
    for path, entry in tracked.items():
        if not matches(store.root / path, entry):
            policy = path == ".engtrace/project.json"
            findings.append(
                {
                    "code": "policy" if policy else "history",
                    "path": path,
                    "base": commit,
                    "message": "Review the coverage policy change"
                    if policy
                    else "Prior record removed or rewritten",
                }
            )
    return findings
