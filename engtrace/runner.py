"""Run only a command supplied directly by the operator. Record its exit status."""

import subprocess

from .common import Error, digest, require, split_pin, string
from .graph import Graph, walk
from .sources import capture
from .store import Store


def inputs(store, test, subjects):
    graph = Graph(store)
    pins = walk(graph.inputs, [test, *subjects])
    for pin in sorted(pins):
        record = store.records[pin]
        require(graph.latest(pin) == pin, f"Review superseded input {pin}", "stale")
        hashes, snapshot = capture(store.root, record["spec"])
        if snapshot == record.get("snapshot") and snapshot:
            path = record["spec"]["read"]["path"]
            hashes[path] = record["hashes"][path]
        require(hashes == record["hashes"], f"Check changed input {pin}", "stale")
    return {p: store.records[p]["digest"] for p in pins}


def execute(store, args):
    require(len(args.argv) > 1 and args.argv[0] == "--", "Put the command after --")
    argv = args.argv[1:]
    string(args.tool, "tool and version")
    split_pin(args.test)
    test = Graph(store).specs[store.resolve(args.test)]
    require(
        test["kind"] == "test" and test["mode"] in ("calculation", "simulation", "native"),
        "A process cannot attest a measurement or inspection",
    )
    spec = {
        "id": args.id,
        "base": args.base,
        "kind": "evidence",
        "title": test["title"],
        "test": args.test,
        "subjects": args.subject,
        "conditions": test["conditions"],
        "observed": "Pending execution",
        "outcome": "inconclusive",
    }
    store.save(spec, args.reviewed_by, dry_run=True)
    before = inputs(store, args.test, args.subject)
    try:
        result = subprocess.run(
            argv,
            cwd=store.root,
            capture_output=True,
            check=False,
            stdin=subprocess.DEVNULL,
            timeout=args.timeout,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise Error(f"Check did not complete: {exc}", "skipped") from exc
    current = Store(store.root)
    require(
        before == inputs(current, args.test, args.subject), "Inputs changed during check", "stale"
    )
    code = result.returncode
    execution = {
        "argv": argv,
        "tool": args.tool,
        "exit": code,
        "stdout_sha256": digest(result.stdout),
        "stderr_sha256": digest(result.stderr),
        "inputs": before,
    }
    spec.update(outcome="pass" if code == 0 else "fail", observed=f"Process exit {code}")
    record = current.save(spec, args.reviewed_by, execution=execution)
    return record, [
        {"code": "failed", "pin": record["pin"], "message": spec["observed"]}
    ] if code else []
