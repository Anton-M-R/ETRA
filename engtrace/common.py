"""Validation, deterministic JSON and project-relative paths."""

import hashlib
import json
import math
import os
import re
import tempfile
from pathlib import Path


class Error(ValueError):
    def __init__(self, message, code="invalid"):
        self.code = code
        super().__init__(message)


def require(ok, message, code="invalid"):
    if not ok:
        raise Error(message, code)


def string(value, label):
    require(isinstance(value, str) and value.strip(), f"{label} must be a nonempty string")
    return value


def fields(obj, allowed, required=(), label="record"):
    require(isinstance(obj, dict), f"{label} must be a JSON object")
    extra = obj.keys() - set(allowed)
    missing = set(required) - obj.keys()
    require(not extra, f"Unknown {label} fields: {sorted(extra)}")
    require(not missing, f"Missing {label} fields: {sorted(missing)}")


def array(value, label, *, nonempty=False):
    require(isinstance(value, list), f"{label} must be an array")
    require(value or not nonempty, f"{label} must have at least one entry")
    return value


def strings(value, label, *, nonempty=False):
    items = array(value, label, nonempty=nonempty)
    for item in items:
        string(item, label)
    require(len(items) == len(set(items)), f"Duplicate {label}")
    return items


ID = r"[a-z][a-z0-9_-]{0,62}"


def identifier(value):
    require(re.fullmatch(ID, string(value, "id")), f"Invalid ID {value!r}. Use {ID}")
    return value


def split_pin(value):
    match = re.fullmatch(rf"({ID})@([1-9][0-9]{{0,8}})", string(value, "pin"))
    require(match, f"Expected an exact id@revision, got {value!r}")
    return match[1], int(match[2])


def relative(value):
    string(value, "path")
    require(
        not any(s.lower() in ("", ".", "..", ".git", ".engtrace") for s in value.split("/"))
        and not any(c in value for c in ("\\", "\0", ":")),
        f"Expected a relative project path: {value!r}",
    )
    return value


def source_path(root, name):
    path = root
    for part in relative(name).split("/"):
        path /= part
        require(not path.is_symlink(), f"Symlink in source path: {name}", "symlink")
    return path


def _unique(items):
    result = {}
    for key, value in items:
        require(key not in result, f"Duplicate JSON key: {key}")
        result[key] = value
    return result


def _finite(value):
    number = float(value)
    require(math.isfinite(number), f"Invalid JSON number: {value}")
    return number


def load(raw):
    value = json.loads(raw, object_pairs_hook=_unique, parse_constant=_finite, parse_float=_finite)
    # Reject unpaired surrogates, including escaped ones, at the boundary.
    encode(value)
    return value


def encode(value):
    return (
        json.dumps(value, sort_keys=True, ensure_ascii=False, allow_nan=False, indent=2).encode()
        + b"\n"
    )


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def fingerprint(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def seal(data):
    return {**data, "digest": digest(encode(data))}


def unseal(data, label):
    require(isinstance(data, dict), f"Malformed {label}", "modified")
    body = {key: value for key, value in data.items() if key != "digest"}
    require(data == seal(body), f"{label} changed outside engtrace", "modified")


def publish(path: Path, data):
    """Publish a complete file, exclusively. A concurrent writer must rebase."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".pending-", delete=False) as tmp:
        name = tmp.name
        try:
            tmp.write(encode(data))
            tmp.flush()
            os.fsync(tmp.fileno())
            os.link(name, path)
        except FileExistsError:
            raise Error(
                f"{path.name} already exists. Read the current revision.", "conflict"
            ) from None
        finally:
            os.unlink(name)
