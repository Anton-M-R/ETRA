"""Public interface tests: the host command, the stdio MCP server and a loopback provider.

Nothing here leaves the machine. Set ETRAD_BIN to an etrad build with the agent operations.
"""

import http.server
import json
import os
import signal
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

AGENTS = Path(__file__).resolve().parent.parent
ETRAD = os.environ["ETRAD_BIN"]
KEY = "test-key-never-stored"
MARKER = "SYNTHETIC-MARKER"


class Provider(http.server.BaseHTTPRequestHandler):
    """A local stand-in for both provider APIs. The server's script decides each reply."""

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.seen.append((self.path, dict(self.headers), body))
        reply = self.server.script(len(self.server.seen), body)
        if reply is None:  # Accept the request, then lose the connection.
            self.connection.close()
            return
        status, value = reply
        data = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


def openai_call(name, arguments, model="model-a", usage=(100, 20)):
    return 200, {
        "id": "resp_1",
        "model": model,
        "status": "completed",
        "output": [
            {"type": "reasoning", "id": "rs_1", "encrypted_content": "opaque", "summary": []},
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": name,
                "arguments": json.dumps(arguments),
            },
        ],
        "usage": {"input_tokens": usage[0], "output_tokens": usage[1]},
    }


def anthropic_call(name, arguments, model="model-a"):
    return 200, {
        "id": "msg_1",
        "model": model,
        "stop_reason": "tool_use",
        "content": [
            {"type": "thinking", "thinking": "", "signature": "opaque"},
            {"type": "tool_use", "id": "toolu_1", "name": name, "input": arguments},
        ],
        "usage": {"input_tokens": 100, "output_tokens": 20},
    }


ANSWER = {"outcome": "answered", "summary": "2.5 mm fits."}


class Case(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.store = self.root / "store"
        tree = self.root / "tree"
        (tree / "private").mkdir(parents=True)
        (tree / "opening.txt").write_text("width_mm=3.5\n")
        (tree / "private/marker.txt").write_text(MARKER)
        subprocess.run([ETRAD, "create", self.store], check=True, capture_output=True)
        self.base = json.loads(
            subprocess.run(
                [ETRAD, "open", self.store, "capture", "main", tree, "--request-id", "base"],
                check=True,
                capture_output=True,
            ).stdout
        )["checkpoint"]
        self.decide(op="goal", text="Keep the upper edge fixed.")

    def api(self, **request):
        done = subprocess.run(
            [ETRAD, "api", self.store], input=json.dumps(request).encode(), capture_output=True
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads(done.stdout)

    def decide(self, **request):
        revision = self.api(op="status")["revision"]
        return self.api(
            request_id=f"owner-{revision}", expected_revision=revision, reason="test", **request
        )

    def host(self, *args, fails=None, env=None, stdin=None):
        done = subprocess.run(
            [sys.executable, AGENTS / "etra_host.py", self.store, *args],
            env={**os.environ, "OPENAI_API_KEY": KEY, "ANTHROPIC_API_KEY": KEY, **(env or {})},
            input=stdin,
            capture_output=True,
            text=True,
        )
        self.assertNotIn(KEY, done.stdout + done.stderr)
        if fails:
            self.assertEqual(done.returncode, 1, done)
            self.assertIn(f"error: {fails}", done.stderr)
            return None
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads(done.stdout)

    def delegate(self, **extra):
        terms = {
            "purpose": "Check the inlet",
            "mode": "pursue",
            "deliverable": "A supported width",
            "stop_rule": "Stop at a supported width.",
            "questions": ["Which width fits?"],
            "models": [{"provider": "external", "model": "model-a"}],
            "checkpoints": [self.base],
            "read_paths": ["opening.txt"],
            **extra,
        }
        return self.host("delegate", "-", stdin=json.dumps(terms))["delegation"]

    def paid(self, provider, **extra):
        return self.delegate(
            models=[{"provider": provider, "model": "model-a"}],
            destinations=[provider],
            budget={"unit": "usd_micros", "limit": 10_000_000},
            **extra,
        )

    def handoff(self, delegation, name="package", **options):
        return self.host(
            *("handoff", delegation, "--provider", "external", "--model", "model-a"),
            *("--out", self.root / name),
            **options,
        )

    def provider(self, script):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        server.script, server.seen = script, []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        return server

    def run_model(self, delegation, adapter, server, *more, **options):
        return self.host(
            *("run", delegation, "--adapter", adapter, "--model", "model-a", "--allow-network"),
            *("--price-input", "2", "--price-output", "10", "--max-output-tokens", "1000"),
            *("--base-url", f"http://127.0.0.1:{server.server_port}", *more),
            **options,
        )


class Mcp:
    def __init__(self, case, package):
        config = json.loads((package / "mcp.json").read_text())["mcpServers"]["etra"]
        self.process = subprocess.Popen(
            [config["command"], *config["args"]],
            env={**os.environ, **config["env"]},
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )
        case.addCleanup(self.close)
        self.count = 0

    def close(self):
        self.process.stdin.close()
        code = self.process.wait(timeout=10)
        self.process.stdout.close()
        return code

    def raw(self, line):
        self.process.stdin.write(line + "\n")
        self.process.stdin.flush()
        return json.loads(self.process.stdout.readline())

    def ask(self, method, **params):
        self.count += 1
        reply = self.raw(
            json.dumps({"jsonrpc": "2.0", "id": self.count, "method": method, "params": params})
        )
        assert reply["id"] == self.count
        return reply

    def tool(self, name, **arguments):
        result = self.ask("tools/call", name=name, arguments=arguments)["result"]
        text = result["content"][0]["text"]
        return text if result["isError"] else json.loads(text)


class McpTests(Case):
    def setUp(self):
        super().setUp()
        self.delegation = self.delegate()
        self.package = Path(self.handoff(self.delegation)["directory"])
        self.mcp = Mcp(self, self.package)

    def test_handshake_versions_and_malformed_input(self):
        ready = self.mcp.ask("initialize", protocolVersion="2025-06-18", capabilities={})
        self.assertEqual(ready["result"]["protocolVersion"], "2025-06-18")
        version = subprocess.check_output([ETRAD, "--version"], text=True).split()[1]
        server = {"name": "etra-worker", "version": version}
        self.assertEqual(ready["result"]["serverInfo"], server)
        self.mcp.process.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
        self.assertEqual(self.mcp.ask("ping")["result"], {})
        future = self.mcp.ask("initialize", protocolVersion="1900-01-01", capabilities={})
        self.assertEqual(future["result"]["protocolVersion"], "2025-11-25")
        meta = {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        }
        found = self.mcp.ask("server/discover", _meta=meta)["result"]
        self.assertIn("2026-07-28", found["supportedVersions"])
        self.assertEqual(found["_meta"]["io.modelcontextprotocol/serverInfo"], server)
        self.assertEqual(self.mcp.ask("tools/list", _meta=meta)["result"]["resultType"], "complete")
        meta["io.modelcontextprotocol/protocolVersion"] = "1900-01-01"
        self.assertEqual(self.mcp.ask("tools/list", _meta=meta)["error"]["code"], -32022)
        self.assertEqual(self.mcp.raw("{not json")["error"]["code"], -32700)
        self.assertEqual(self.mcp.raw("[]")["error"]["code"], -32600)
        self.assertEqual(self.mcp.ask("resources/list")["error"]["code"], -32601)
        self.assertEqual(self.mcp.close(), 0)

    def test_worker_tools_are_a_read_and_propose_subset(self):
        names = {t["name"] for t in self.mcp.ask("tools/list")["result"]["tools"]}
        self.assertEqual(
            names,
            {
                *("etra_brief", "etra_heartbeat", "etra_files"),
                *("etra_read_file", "etra_propose", "etra_submit"),
            },
        )
        brief = self.mcp.tool("etra_brief")["brief"]
        self.assertEqual(brief["owner"]["goal"], "Keep the upper edge fixed.")
        read = self.mcp.tool("etra_read_file", checkpoint=self.base, path="opening.txt")
        self.assertEqual(read["text"], "width_mm=3.5\n")
        hidden = self.mcp.tool("etra_read_file", checkpoint=self.base, path="private/marker.txt")
        self.assertIn("denied", hidden)
        self.assertEqual(self.mcp.ask("tools/call", name="agent.evaluate")["error"]["code"], -32602)
        # An argument cannot replace the operation or the grant.
        for extra in ({"op": "goal"}, {"grant": "x"}, {"request_id": "x"}):
            reply = self.mcp.ask("tools/call", name="etra_brief", arguments=extra)
            self.assertIn("invalid_request", reply["result"]["content"][0]["text"])

    def test_submission_is_idempotent_and_late_work_is_kept(self):
        first = self.mcp.tool("etra_submit", outcome="progress", summary="Halfway")
        again = self.mcp.tool("etra_submit", outcome="progress", summary="Halfway")
        self.assertEqual((again["result"], again["replayed"]), (first["result"], True))
        self.decide(op="pause", paused=True)
        self.decide(op="pause", paused=False)
        self.assertIn("revoked", self.mcp.tool("etra_brief"))
        self.assertEqual(self.mcp.tool("etra_submit", **ANSWER)["standing"], "late")


class HandoffTests(Case):
    def test_offline_package_and_collection(self):
        delegation = self.delegate()
        made = self.handoff(delegation)
        package = Path(made["directory"])
        self.assertEqual(made["files"], ["opening.txt"])
        self.assertEqual(stat.S_IMODE((package / "grant").stat().st_mode), 0o600)
        self.assertNotIn((package / "grant").read_text(), json.dumps(made))
        self.assertIn("Keep the upper edge fixed.", (package / "BRIEF.md").read_text())
        self.assertEqual((package / "files/opening.txt").read_text(), "width_mm=3.5\n")
        self.assertNotIn(MARKER, "".join(p.read_text() for p in package.rglob("*") if p.is_file()))
        self.handoff(delegation, name="second", fails="stopped: an attempt is live")
        self.assertFalse((self.root / "second").exists())

        self.host("collect", package, fails="missing_input")
        (package / "result.json").symlink_to(self.root / "tree/private/marker.txt")
        self.host("collect", package, fails="invalid_request")
        (package / "result.json").unlink()
        (package / "result.json").write_text(json.dumps({**ANSWER, "op": "goal"}))
        self.host("collect", package, fails="invalid_request")
        proposal = [{"path": "opening.txt", "text": "width_mm=2.5\n"}]
        (package / "result.json").write_text(json.dumps({**ANSWER, "files": proposal}))
        kept = self.host("collect", package)
        self.assertEqual(kept["standing"], "current")
        self.assertTrue(self.host("collect", package)["replayed"])
        self.handoff(delegation, name="third", fails="stopped: awaiting_owner")

        draft = self.host("draft", kept["result"], "narrow", self.root / "narrow")
        self.host("draft", kept["result"], "narrow", self.root / "narrow", fails="invalid_request")
        shown = self.api(op="compare", left=self.base, right=draft["checkpoint"])
        self.assertEqual([c["path"] for c in shown["changes"]], ["opening.txt"])
        self.assertIsNone(self.api(op="status")["intent"])

    def test_a_swapped_brief_does_not_close_another_attempt(self):
        mine = self.handoff(self.delegate())
        other = self.handoff(self.delegate(questions=["Which height fits?"]), name="other")
        package = Path(mine["directory"])
        (package / "brief.json").write_text((Path(other["directory"]) / "brief.json").read_text())
        (package / "result.json").write_text(json.dumps(ANSWER))
        kept = self.host("collect", package)
        self.assertTrue(self.host("collect", package)["replayed"])
        result = self.api(op="agent.result", result=kept["result"])
        self.assertEqual(result["attempt"], mine["attempt"])
        process = {a["id"]: a["process"] for a in self.api(op="agent.status")["attempts"]}
        self.assertEqual(process[mine["attempt"]], "exited")
        self.assertNotEqual(process[other["attempt"]], "exited")
        Mcp(self, Path(other["directory"])).tool("etra_brief")["brief"]

    def test_collection_after_an_intervention_has_no_decision_rights(self):
        package = Path(self.handoff(self.delegate())["directory"])
        self.decide(op="goal", text="Keep the lower edge fixed.")
        (package / "result.json").write_text(json.dumps(ANSWER))
        self.assertEqual(self.host("collect", package)["standing"], "late")
        # A fresh external worker sees the new goal and the retained work.
        successor = Path(self.handoff(self.delegate(), name="next")["directory"])
        brief = json.loads((successor / "brief.json").read_text())
        self.assertEqual(brief["owner"]["goal"], "Keep the lower edge fixed.")
        earlier = brief["predecessor"]["results"][0]
        self.assertEqual(earlier["goal"], "Keep the upper edge fixed.")
        self.assertEqual(earlier["summary"], "2.5 mm fits.")


class BrokerTests(Case):
    def test_both_providers_complete_the_same_assignment(self):
        steps = [
            ("etra_read_file", {"checkpoint": self.base, "path": "opening.txt"}),
            ("etra_read_file", {"checkpoint": self.base, "path": "private/marker.txt"}),
            ("etra_submit", ANSWER),
        ]
        for adapter, call in (("openai", openai_call), ("anthropic", anthropic_call)):
            with self.subTest(adapter):
                server = self.provider(lambda n, _, call=call: call(*steps[n - 1]))
                delegation = self.paid(adapter)
                done = self.run_model(delegation, adapter, server)
                self.assertEqual(done["reason"], "awaiting_owner")
                status = self.api(op="agent.status", delegation=delegation)
                self.assertEqual(status["attempts"][0]["model_status"], "confirmed")
                self.assertEqual({e["actual"] for e in status["effects"]}, {400})
                self.assertEqual({e["state"] for e in status["effects"]}, {"settled"})
                sent = json.dumps([body for _, _, body in server.seen])
                self.assertNotIn(MARKER, sent)
                self.assertIn("width_mm=3.5", sent)
                self.assertIn("opaque", sent)  # Reasoning is returned unchanged.
                self.assertEqual({b["model"] for _, _, b in server.seen}, {"model-a"})
                self.decide(op="goal", text="Keep the upper edge fixed.")

    def test_network_use_needs_every_opt_in(self):
        server = self.provider(lambda *_: openai_call("etra_submit", ANSWER))
        free = self.delegate(models=[{"provider": "openai", "model": "model-a"}])
        self.run_model(free, "openai", server, fails="denied")
        self.api(op="agent.stop", request_id="q", delegation=free, reason="done")
        paid = self.paid("openai")
        base = ("run", paid, "--adapter", "openai", "--model", "model-a")
        self.host(*base, fails="denied: add --allow-network")
        self.host(*base, "--allow-network", fails="missing_input: --price-input")
        self.run_model(paid, "openai", server, env={"OPENAI_API_KEY": ""}, fails="missing_input")
        prices = ("--price-input", "2", "--price-output", "10")
        elsewhere = ("--base-url", "https://example.com")
        self.host(*base, "--allow-network", *prices, *elsewhere, fails="denied")
        self.assertEqual(server.seen, [])
        self.assertEqual(self.api(op="agent.status")["attempts"], [])

    def test_a_lost_reply_is_not_sent_again(self):
        server = self.provider(lambda *_: None)
        delegation = self.paid("openai")
        done = self.run_model(delegation, "openai", server)
        self.assertEqual((done["action"], done["reason"]), ("stop", "effect_unknown"))
        self.run_model(delegation, "openai", server)
        self.assertEqual(len(server.seen), 1)
        effect = self.api(op="agent.status")["effects"][0]
        self.assertEqual(effect["state"], "unknown")
        self.assertEqual(effect["held"], effect["maximum"])

    def test_a_substituted_model_stops_the_work(self):
        server = self.provider(lambda *_: openai_call("etra_submit", ANSWER, model="model-b"))
        done = self.run_model(self.paid("openai"), "openai", server)
        self.assertEqual(done["reason"], "blocked")
        status = self.api(op="agent.status")
        self.assertEqual(status["attempts"][0]["model_status"], "mismatch")
        self.assertEqual(status["results"], [])
        self.assertEqual(len(server.seen), 1)

    def test_a_pause_during_a_call_prevents_the_next_one(self):
        def script(*_):
            self.decide(op="pause", paused=True)
            return openai_call("etra_submit", ANSWER)

        server = self.provider(script)
        done = self.run_model(self.paid("openai"), "openai", server)
        self.assertEqual(done["reason"], "revoked")
        status = self.api(op="agent.status")
        self.assertEqual(len(server.seen), 1)
        self.assertEqual(status["results"][0]["standing"], "late")
        self.assertEqual(status["effects"][0]["state"], "settled")

    def test_the_budget_stops_before_a_call(self):
        server = self.provider(lambda *_: openai_call("etra_submit", ANSWER))
        delegation = self.delegate(
            models=[{"provider": "openai", "model": "model-a"}],
            destinations=["openai"],
            budget={"unit": "usd_micros", "limit": 100},
        )
        done = self.run_model(delegation, "openai", server)
        self.assertEqual(done["reason"], "budget_exceeded")
        self.assertEqual(server.seen, [])

    def test_text_without_a_submission_is_kept_and_not_repeated(self):
        reply = {
            "id": "msg_1",
            "model": "model-a",
            "stop_reason": "end_turn",
            "content": [{"type": "text", "text": "I think it fits."}],
            "usage": {"input_tokens": 10, "output_tokens": 5},
        }
        server = self.provider(lambda *_: (200, reply))
        done = self.run_model(self.paid("anthropic"), "anthropic", server)
        self.assertEqual(done["reason"], "no_submission")
        self.assertEqual(self.api(op="agent.status")["results"][0]["summary"], "I think it fits.")
        self.assertEqual(len(server.seen), 1)


class GuestTests(Case):
    """The stand-in follows worker/README.md. LiveGuestTests uses the real worker."""

    WORKER = """#!/usr/bin/env python3
import json, os, signal, sys, time
argv = sys.argv[1:]
stopped = []
signal.signal(signal.SIGINT, lambda *_: stopped.append(1))
open(argv[1] + "/../started", "w").write(json.dumps([argv, dict(os.environ)]))
deadline = time.time() + (60 if "sleep" in argv else 0)
while time.time() < deadline and not stopped:
    time.sleep(0.05)
log = argv[1] + "/../log"
open(log, "w").write("clearance=0.5")
print(json.dumps({"protocol": 1, "ok": True, "job": "j", "status": "interrupted" if stopped else
    "exited", "exit_code": None if stopped else 0, "signal": None, "checkpoint": argv[2],
    "complete": True, "omitted": [], "logs": {"stdout": {"path": log, "bytes": 13,
    "truncated": False}, "stderr": {"path": log, "bytes": 13, "truncated": False}}}))
"""

    def setUp(self):
        super().setUp()
        self.worker = self.root / "worker.py"
        self.worker.write_text(self.WORKER)

    def test_model_commands_run_only_in_the_guest(self):
        def script(n, _):
            if n == 1:
                return openai_call("etra_guest_run", {"argv": ["python3", "sim.py"]})
            return openai_call("etra_submit", ANSWER)

        server = self.provider(script)
        guest = ("--guest", "--worker", self.worker)
        self.run_model(self.paid("openai"), "openai", server, *guest, fails="denied")
        delegation, home = self.paid("openai", read_paths=[""]), str(self.root / "guest-home")
        done = self.run_model(
            *(delegation, "openai", server, *guest),
            env={"ETRA_WORKER_HOME": home, "ETRA_WORKER_MAX_JOBS": "3"},
        )
        self.assertEqual(done["reason"], "awaiting_owner")
        argv, environment = json.loads((self.root / "started").read_text())
        self.assertEqual(environment.get("ETRA_WORKER_HOME"), home)
        self.assertEqual(environment.get("ETRA_WORKER_MAX_JOBS"), "3")
        self.assertNotIn("OPENAI_API_KEY", environment)
        self.assertEqual((argv[0], argv[2]), ("run", self.base))
        self.assertEqual(argv[-3:], ["--", "python3", "sim.py"])
        self.assertIn("clearance=0.5", json.dumps(server.seen[1][2]))

    def test_a_guest_needs_a_base_before_any_attempt_or_request(self):
        server = self.provider(lambda *_: openai_call("etra_guest_run", {"argv": ["true"]}))
        guest = ("--guest", "--worker", self.worker)
        empty = self.paid("openai", read_paths=[""], checkpoints=[])
        self.run_model(empty, "openai", server, *guest, fails="missing_input")
        self.assertEqual(self.api(op="agent.status")["assignments"], [])
        unbased = self.paid("openai", read_paths=[""])
        self.api(
            **{"op": "agent.assign", "request_id": "no-base", "delegation": unbased},
            **{"question": "Which width fits?", "approach": "Simulate", "next_check": "Run it"},
        )
        self.run_model(unbased, "openai", server, *guest, fails="missing_input")
        self.assertEqual(self.api(op="agent.status")["attempts"], [])
        self.assertEqual(server.seen, [])

    def test_a_pause_interrupts_the_guest_command(self):
        server = self.provider(lambda *_: openai_call("etra_guest_run", {"argv": ["sleep"]}))
        delegation = self.paid("openai", read_paths=[""])

        def pause():
            while not (self.root / "started").exists():
                time.sleep(0.05)
            self.decide(op="pause", paused=True)

        thread = threading.Thread(target=pause)
        thread.start()
        began = time.time()
        done = self.run_model(
            delegation, "openai", server, "--guest", "--worker", self.worker, "--poll", "0.2"
        )
        thread.join()
        self.assertLess(time.time() - began, 30)
        self.assertEqual(done["reason"], "revoked")
        self.assertIn("interrupted", self.api(op="agent.status")["results"][0]["summary"])


LIVE_HOME = os.environ.get("ETRA_AGENTS_LIVE_HOME")


@unittest.skipUnless(LIVE_HOME, "ETRA_AGENTS_LIVE_HOME names no prepared worker home")
class LiveGuestTests(Case):
    """The real worker and VMs. Only the provider is simulated, on the loopback interface."""

    NARROW = """
import os, pathlib, platform
path = pathlib.Path("opening.txt")
print("SAW", platform.system(), path.read_text().strip(), sorted(os.environ))
path.write_text("width_mm=2.5\\n")
"""
    PARTIAL = """
import pathlib, time
pathlib.Path("partial.txt").write_text("half")
time.sleep(600)
"""

    def live(self, delegation, server):
        return self.run_model(
            *(delegation, "openai", server, "--guest", "--poll", "0.5"),
            env={"ETRA_WORKER_HOME": LIVE_HOME},
        )

    def jobs(self):
        found = Path(LIVE_HOME).glob("jobs/*/job.json")
        return {path: json.loads(path.read_text()) for path in found}

    def files(self, checkpoint, name):
        target = self.root / name
        command = [ETRAD, "open", self.store, "restore", checkpoint, target]
        subprocess.run(command, check=True, capture_output=True)
        return {p.name: p.read_text() for p in target.rglob("*") if p.is_file()}

    def finished(self, before):
        """Return the result of each new job, after its VM is gone."""
        records = [r for path, r in self.jobs().items() if path not in before]
        for record in records:
            self.assertFalse((Path(LIVE_HOME) / "lima" / f"job-{record['job']}").exists())
        return [r.get("result") for r in sorted(records, key=lambda r: r["created"])]

    def test_commands_build_on_each_other_and_keep_drafts(self):
        def script(n, _):
            if n <= 2:
                return openai_call("etra_guest_run", {"argv": ["python3", "-c", self.NARROW]})
            return openai_call("etra_submit", ANSWER)

        before, server = self.jobs(), self.provider(script)
        done = self.live(self.paid("openai", read_paths=[""]), server)
        self.assertEqual(done["reason"], "awaiting_owner")
        self.assertIn("SAW Linux width_mm=3.5", json.dumps(server.seen[1][2]))
        self.assertIn("SAW Linux width_mm=2.5", json.dumps(server.seen[2][2]))
        self.assertNotIn("API_KEY", json.dumps(server.seen[2][2]))
        first, second = self.finished(before)
        self.assertEqual(second["base"], first["checkpoint"])
        self.assertEqual(
            self.files(second["checkpoint"], "draft"),
            {"opening.txt": "width_mm=2.5\n", "marker.txt": MARKER},
        )
        self.assertEqual(self.files(self.base, "original")["opening.txt"], "width_mm=3.5\n")

    def pause_in(self, phase, delay):
        call = {"argv": ["python3", "-c", self.PARTIAL]}
        before, server = self.jobs(), self.provider(lambda *_: openai_call("etra_guest_run", call))
        delegation = self.paid("openai", read_paths=[""])

        def pause():
            deadline = time.time() + 120
            while time.time() < deadline:
                if any(r["phase"] == phase for p, r in self.jobs().items() if p not in before):
                    break
                time.sleep(0.1)
            time.sleep(delay)
            self.decide(op="pause", paused=True)

        thread = threading.Thread(target=pause)
        thread.start()
        done = self.live(delegation, server)
        thread.join()
        self.assertEqual(done["reason"], "revoked")
        self.assertEqual(len(server.seen), 1)
        return self.finished(before)

    def test_a_pause_stops_the_command_and_keeps_partial_files(self):
        (result,) = self.pause_in("started", 5)
        self.assertEqual(result["status"], "interrupted")
        self.assertEqual(self.files(result["checkpoint"], "draft")["partial.txt"], "half")
        self.assertIn("interrupted", self.api(op="agent.status")["results"][0]["summary"])

    def test_a_pause_during_boot_prevents_the_command(self):
        self.assertEqual(self.pause_in("preparing", 0), [None])


if __name__ == "__main__":
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    unittest.main()
