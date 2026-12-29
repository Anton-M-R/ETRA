"""Read data, never project code. Snapshot exact facts once per revision."""

import re

from .common import digest, fields, fingerprint, load, relative, require, source_path, strings


def selection(raw, binding):
    if binding.get("format", "json") == "kicad":
        from .kicad import positions

        return {"components": positions(raw)}
    result = load(raw)
    pointer = binding.get("pointer", "")
    require(
        isinstance(pointer, str) and (not pointer or pointer.startswith("/")),
        "Expected an empty pointer or /path/to/fields",
    )
    for part in pointer.split("/")[1:]:
        require(not re.search(r"~(?![01])", part), f"Invalid pointer: {pointer}")
        key = part.replace("~1", "/").replace("~0", "~")
        if (
            isinstance(result, list)
            and re.fullmatch("0|[1-9][0-9]*", key)
            and int(key) < len(result)
        ):
            result = result[int(key)]
        else:
            require(isinstance(result, dict) and key in result, f"Missing pointer: {pointer}")
            result = result[key]
    require(isinstance(result, dict) and result, "The selected value must be a nonempty object")
    return result


def files(spec):
    names = []
    for key in ("sources", "outputs"):
        names.extend(strings(spec.get(key, []), key))
    if "read" in spec:
        fields(spec["read"], {"path", "pointer", "format"}, {"path"}, "read")
        fmt = spec["read"].get("format", "json")
        require(fmt in ("kicad", "json"), "Unsupported source format")
        if fmt == "kicad":
            require("pointer" not in spec["read"], "KiCad reads the complete export")
        names.append(spec["read"]["path"])
    for name in names:
        relative(name)
    require(len(names) == len(set(names)), "Declare each file once per record")
    return names


def effective(record):
    spec = record["spec"]
    snapshot = record.get("snapshot", {})
    require(isinstance(snapshot, dict), "Invalid source snapshot")
    require(bool(snapshot) == ("read" in spec), "Missing or unexpected snapshot")
    require(
        not snapshot.keys() & (spec.keys() | {"id", "kind", "read", "base", "sources", "outputs"}),
        "A source field cannot override the record, or vice versa",
    )
    return {**spec, **snapshot}


def capture(root, spec):
    hashes = {}
    snapshot = {}
    for name in files(spec):
        path = source_path(root, name)
        require(path.is_file(), f"Missing source: {name}", "missing")
        if name == spec.get("read", {}).get("path"):
            raw = path.read_bytes()
            hashes[name] = digest(raw)
            snapshot = selection(raw, spec["read"])
        else:
            hashes[name] = fingerprint(path)
    return hashes, snapshot
