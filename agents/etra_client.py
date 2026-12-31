"""Calls to the local etrad service, and the operations a worker can reach through a grant."""

import hashlib
import json
import os
import shutil
import subprocess
import time
from pathlib import Path


class EtraError(Exception):
    """A refused operation. The message starts with the service's error code."""

    @property
    def code(self):
        return str(self).split(":", 1)[0]


def find_etrad():
    installed = Path(__file__).resolve().parent.parent / "etrad"
    found = os.environ.get("ETRAD_BIN") or (
        str(installed) if installed.is_file() else shutil.which("etrad")
    )
    if not found or not Path(found).is_file():
        raise EtraError("missing_input: set ETRAD_BIN to the etrad executable")
    return str(Path(found).resolve())


class Client:
    def __init__(self, store):
        self.store = Path(store).absolute()
        self.etrad = find_etrad()

    def call(self, op, **fields):
        request = json.dumps({"op": op, **fields}).encode()
        deadline = time.monotonic() + 30
        while True:
            # An empty environment keeps provider keys away from the service process.
            done = subprocess.run(
                [self.etrad, "api", self.store], input=request, capture_output=True, env={}
            )
            if done.returncode == 0:
                return json.loads(done.stdout)
            error = done.stderr.decode(errors="replace").strip().removeprefix("Error: ")
            # The store was not opened, so nothing ran and a repeat is safe.
            if not error.startswith("store busy") or time.monotonic() > deadline:
                raise EtraError(" ".join(error.split()) or f"service exited {done.returncode}")
            time.sleep(0.05)


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


TEXT = {"type": "string"}
TEXTS = {"type": "array", "items": TEXT}
COUNT = {"type": "integer", "minimum": 0}


def tool(op, description, properties=None, required=(), read_only=True):
    return {
        "op": op,
        "description": description,
        "read_only": read_only,
        "schema": {
            "type": "object",
            "properties": properties or {},
            "required": list(required),
            "additionalProperties": False,
        },
    }


# The complete worker interface. Owner and host operations are absent on purpose.
TOOLS = {
    "etra_brief": tool(
        "agent.brief",
        "Get the current goal, assignment, limits, open concerns, earlier work and next check. "
        "Call it first, and again after new_records or refresh_required.",
    ),
    "etra_heartbeat": tool(
        "agent.heartbeat",
        "Keep a long assignment active and list new owner records that can change the answer.",
        {"lease_seconds": {"type": "integer", "minimum": 1, "maximum": 86400}},
    ),
    "etra_files": tool(
        "agent.files",
        "List the files you may read in a checkpoint. 'withheld' counts entries outside scope.",
        {"checkpoint": TEXT},
        ["checkpoint"],
    ),
    "etra_read_file": tool(
        "agent.read",
        "Read verified bytes of one permitted file. Continue at next_offset if it is not null.",
        {
            "checkpoint": TEXT,
            "path": TEXT,
            "offset": COUNT,
            "limit": {"type": "integer", "minimum": 1, "maximum": 65536},
        },
        ["checkpoint", "path"],
    ),
    "etra_propose": tool(
        "agent.propose",
        "Propose another approach, or an independent review of a result. The owner's delegation "
        "decides whether it can start.",
        {
            "question": TEXT,
            "approach": TEXT,
            "next_check": TEXT,
            "reason": TEXT,
            "role": {"type": "string", "enum": ["ordinary", "alternative", "review"]},
            "reviews": {"type": "string", "description": "Result ID, for a review only."},
            "known_gaps": TEXTS,
        },
        ["question", "approach", "next_check", "reason"],
        read_only=False,
    ),
    "etra_submit": tool(
        "agent.submit",
        "Record work. 'progress' keeps a partial result. 'answered', 'failed' and 'blocked' end "
        "the assignment. State limits plainly. A submission is not an approval.",
        {
            "outcome": {"type": "string", "enum": ["progress", "answered", "failed", "blocked"]},
            "summary": TEXT,
            "evidence": TEXTS,
            "limits": TEXTS,
            "next_check": TEXT,
            "files": {
                "type": "array",
                "description": "Complete proposed contents of changed text files.",
                "items": {
                    "type": "object",
                    "properties": {"path": TEXT, "text": TEXT},
                    "required": ["path", "text"],
                    "additionalProperties": False,
                },
            },
            "trigger": {
                "type": "object",
                "description": "For 'blocked': the record that would reopen the question.",
                "properties": {
                    "op": {"type": "string", "enum": ["observe", "resolve"]},
                    "checkpoint": TEXT,
                },
                "required": ["op"],
                "additionalProperties": False,
            },
            "reported_model": {
                "type": "string",
                "description": "Your exact model ID, only if your host shows it. Never guess.",
            },
        },
        ["outcome", "summary"],
        read_only=False,
    ),
}


class Worker:
    """One grant. It cannot send any operation that is missing from TOOLS."""

    def __init__(self, client, grant):
        self.client = client
        self.grant = grant

    def call(self, name, arguments):
        spec = TOOLS[name]
        if not isinstance(arguments, dict):
            raise EtraError("invalid_request: arguments must be an object")
        unknown = set(arguments) - set(spec["schema"]["properties"])
        if unknown:
            raise EtraError(f"invalid_request: unknown arguments {sorted(unknown)}")
        fields = {**arguments, "grant": self.grant}
        if not spec["read_only"]:
            # The same submission after a lost reply gets the first receipt.
            fields["request_id"] = digest([name, arguments])
        return self.client.call(spec["op"], **fields)
