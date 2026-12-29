"""Append-only records. All indexes are rebuilt from the checkout."""

import os
from fnmatch import fnmatchcase
from graphlib import TopologicalSorter
from pathlib import Path

from .common import (
    Error,
    fields,
    identifier,
    load,
    publish,
    relative,
    require,
    seal,
    split_pin,
    string,
    strings,
    unseal,
)
from .model import links, validate, validate_links
from .sources import capture, effective, files


def policy(name, control):
    string(name, "project name")
    for pattern in strings(control, "control", nonempty=True):
        relative(pattern)
    return {"format": 1, "name": name, "control": control}


def init(root, name, control):
    data = policy(name, control)
    require(root.is_dir(), f"Project directory does not exist: {root}")
    folder = root / ".engtrace"
    require(not folder.is_symlink() and not folder.exists(), ".engtrace already exists", "conflict")
    folder.mkdir()
    publish(folder / "project.json", data)
    return data


def controlled(root, patterns):
    """Match the actual tree, including untracked and ignored native files."""

    def fail(error):
        raise error

    for folder, dirs, names in os.walk(root, onerror=fail):
        base = Path(folder)
        dirs[:] = [d for d in dirs if d not in (".git", ".engtrace")]
        for name in sorted(names + [d for d in dirs if (base / d).is_symlink()]):
            rel = (base / name).relative_to(root).as_posix()
            if any(fnmatchcase(rel, pattern) for pattern in patterns):
                yield rel


def pinned(spec, records):
    """Include alternatives in the historical record without making them design inputs."""
    refs = {target for _, target in links(spec)}
    refs.update(spec.get("options", []))
    refs.update(spec.get("exclude", {}))
    if spec["kind"] == "compatibility":
        refs.add(spec["previous"])
    for row in spec.get("lines", []):
        refs.update(row.get("alternatives", []))
    return {p: records[p]["digest"] for p in sorted(refs)}


class Store:
    def __init__(self, root):
        self.root = root
        self.folder = root / ".engtrace"
        project = self.folder / "project.json"
        require(
            not self.folder.is_symlink() and not project.is_symlink() and project.is_file(),
            "No .engtrace/project.json here. Use --root or init.",
            "project",
        )
        self.policy = load(project.read_bytes())
        keys = ("format", "name", "control")
        fields(self.policy, keys, keys, "project")
        require(
            type(self.policy["format"]) is int and self.policy["format"] == 1,
            "Unsupported project format",
        )
        policy(self.policy["name"], self.policy["control"])
        self.records = {}
        self.heads = {}
        self.files = {}
        self.releases = {}
        for file in sorted(self.folder.rglob("*")):
            require(not file.is_symlink(), f"Symlink under .engtrace: {file.name}", "symlink")
            if (
                file.is_dir()
                or file == project
                or file.name == ".DS_Store"
                or file.name.startswith(".pending-")
            ):
                continue
            require(
                file.is_file() and file.suffix == ".json",
                f"Unexpected file: {file.relative_to(root)}",
                "unexpected",
            )
            data = load(file.read_bytes())
            unseal(data, file.relative_to(root))
            if file.parent == self.folder / "releases":
                name = identifier(file.stem)
                require(data.get("name") == name, f"Wrong release path: {name}")
                split_pin(data.get("configuration"))
                string(data.get("commit"), "commit")
                self.releases[name] = data
                continue
            required = {"pin", "previous", "state", "reviewer", "spec", "hashes", "digest"}
            fields(data, required | {"snapshot", "execution", "inputs"}, required, "envelope")
            require(
                isinstance(data["spec"], dict) and isinstance(data["hashes"], dict),
                f"Malformed record {file.name}",
            )
            key, rev = split_pin(data.get("pin"))
            require(self.location(key, rev) == file, f"Wrong path for {data['pin']}", "modified")
            self.records[data["pin"]] = data
            self.files[data["pin"]] = file
            self.heads[key] = max(rev, self.heads.get(key, 0))

        for pin, record in self.records.items():
            key, rev = split_pin(pin)
            prev = self.records.get(f"{key}@{rev - 1}")
            require(rev == 1 or prev, f"Missing predecessor of {pin}", "modified")
            require(
                record.get("previous") == (prev and prev["digest"]),
                f"Broken revision chain for {pin}",
                "modified",
            )
            merged = effective(record)
            validate(merged)
            require(set(files(merged)) == set(record["hashes"]), f"Invalid sources for {pin}")
            require(not prev or prev["spec"]["kind"] == merged["kind"], f"Kind changed for {pin}")
            require(record["spec"]["id"] == key, f"Wrong ID for {pin}", "modified")

            validate_links(merged, self.records)
            expected = pinned(merged, self.records)
            require(
                isinstance(record.get("inputs"), dict) or not expected and "inputs" not in record,
                f"{pin} lacks input fingerprints. Recreate this revision from its reviewed inputs.",
                "pin-content",
            )
            if expected != record.get("inputs", {}):
                changed = sorted(p for p in expected if expected[p] != record["inputs"].get(p))
                raise Error(
                    f"{pin} was saved against different input content: {changed}", "pin-content"
                )
            require(record["state"] in ("reviewed", "draft"), f"Invalid state for {pin}")
            if record["state"] == "reviewed":
                string(record["reviewer"], "reviewer")
        TopologicalSorter(
            {pin: {target for _, target in links(effective(r))} for pin, r in self.records.items()}
        ).prepare()

    def location(self, key, rev):
        return self.folder / "records" / key / f"{rev:09}.json"

    def resolve(self, key):
        if key in self.heads:
            key = f"{key}@{self.heads[key]}"
        require(key in self.records, f"Unknown record: {key}", "unknown")
        return key

    def head_pins(self):
        return [self.resolve(k) for k in sorted(self.heads)]

    def save(self, data, reviewer=None, *, dry_run=False, execution=None):
        require(isinstance(data, dict), "Expected a JSON record")
        spec = data.copy()
        base = spec.pop("base", None)
        hashes, snapshot = capture(self.root, spec)
        merged = effective({"spec": spec, "snapshot": snapshot})
        validate(merged)
        validate_links(merged, self.records)
        if reviewer is not None:
            string(reviewer, "reviewer")
        key = spec["id"]
        prev = self.records[self.resolve(key)] if key in self.heads else None
        require(
            base == (prev and prev["pin"]),
            f"Expected base {prev and prev['pin']} for {key}. Read the current revision.",
            "conflict",
        )
        require(not prev or prev["spec"]["kind"] == spec["kind"], "Cannot change a record's kind")
        rev = self.heads.get(key, 0) + 1
        record = seal(
            {
                "pin": f"{key}@{rev}",
                "previous": prev and prev["digest"],
                "state": "reviewed" if reviewer else "draft",
                "reviewer": reviewer,
                "spec": spec,
                "hashes": hashes,
                "inputs": pinned(merged, self.records),
                **({"execution": execution} if execution else {}),
                **({"snapshot": snapshot} if snapshot else {}),
            }
        )
        if not dry_run:
            publish(self.location(key, rev), record)
        return record
