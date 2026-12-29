"""Reproduce the selected trace from committed blobs, independent of today's native files."""

import tempfile
from fnmatch import fnmatchcase
from pathlib import Path

from .bom import bill
from .checks import check
from .common import identifier, publish, relative, require, seal, split_pin
from .graph import Graph, walk
from .repository import git, history, matches, revision, tree
from .store import Store


def register_path(name):
    return name == ".engtrace/project.json" or name.startswith(".engtrace/records/")


def inputs(store, entries, pins):
    selected = {name for p in pins for name in store.records[p]["hashes"]}
    controlled = {
        name
        for name in entries
        if not name.startswith(".engtrace/")
        and any(fnmatchcase(name, pattern) for pattern in store.policy["control"])
    }
    return selected | controlled


def manifest(store, name, config, commit, entries, report):
    pins = report["pins"]
    native = {path: entries[path][1] for p in pins for path in store.records[p]["hashes"]}
    has_bom = any(store.records[p]["spec"]["kind"] == "bom" for p in pins)
    return seal(
        {
            "name": name,
            "format": 1,
            "configuration": config,
            "commit": commit,
            "policy": entries[".engtrace/project.json"][1],
            "records": {p: store.records[p]["digest"] for p in pins},
            "reviews": {p: store.records[p]["reviewer"] for p in pins},
            "native": native,
            "matrix": report["matrix"],
            "physical_verification": False,
            "bom": bill(store, config) if has_bom else None,
        }
    )


def release(store, name, config, base):
    identifier(name)
    split_pin(config)
    require(name not in store.releases, f"Release already exists: {name}", "conflict")
    report, diagnostics = check(store, config)
    if base:
        diagnostics.extend(history(store, base))
    if diagnostics:
        return None, diagnostics
    commit = revision(store.root, "HEAD")
    entries = tree(store.root, commit)
    paths = {name for name in entries if register_path(name)}
    paths.update(p.relative_to(store.root).as_posix() for p in store.files.values())
    paths.add(".engtrace/project.json")
    paths.update(inputs(store, entries, report["pins"]))
    for path in sorted(paths):
        if not matches(store.root / path, entries.get(path)):
            diagnostics.append(
                {
                    "code": "uncommitted",
                    "path": path,
                    "message": "Commit the register and native bytes before release",
                }
            )
    if diagnostics:
        return None, diagnostics
    result = manifest(store, name, config, commit, entries, report)
    publish(store.folder / "releases" / f"{name}.json", result)
    return result, []


def restore(root, directory, entries, names):
    # Materialize regular blobs only. No checkout, filters, hooks or project executables.
    for name in sorted(names):
        relative(name.removeprefix(".engtrace/"))
        require(name in entries, f"Missing committed input: {name}")
        mode, oid = entries[name]
        require(mode in ("100644", "100755"), f"Not a regular Git file: {name}")
        dest = directory / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open("xb") as file:
            file.write(git(root, "cat-file", "blob", oid))


def verify(store, name):
    require(name in store.releases, f"Unknown release: {name}", "unknown")
    result = store.releases[name]
    config = result["configuration"]
    commit = revision(store.root, result["commit"])
    require(result["commit"] == commit, "Expected an exact commit")
    entries = tree(store.root, commit)
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        restore(store.root, root, entries, [p for p in entries if register_path(p)])
        archived = Store(root)
        graph = Graph(archived, config)
        pins = walk(graph.inputs, [config])
        restore(store.root, root, entries, inputs(archived, entries, pins))
        report, diagnostics = check(archived, config)
        if diagnostics:
            return None, diagnostics
        expected = manifest(archived, name, config, commit, entries, report)
        require(expected == result, "The release differs from its source commit", "modified")
    return result, []
