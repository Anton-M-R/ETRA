"""Use disposable files and the macOS kernel. No account or provider is needed."""

import json
import os
import select
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

LAUNCHER = Path(__file__).resolve().with_name("etra-isolate")
CODEX = os.getenv("ETRA_TEST_CODEX")
EXTERNAL = {"type": "externalSandbox", "networkAccess": "restricted"}
KICAD = Path("/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli")


def identity(path):
    info = path.stat()
    return f"{info.st_dev}:{info.st_ino}"


@unittest.skipUnless(sys.platform == "darwin", "requires macOS Seatbelt")
class Isolation(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.writer = self.root / 'writer "a"'
        self.writer.mkdir()
        self.protected = [
            self.root / name
            for name in ("original", "sibling/design", "owner/decision", "store/project.sqlite")
        ]
        for path in self.protected:
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(b"untouched")
        self.env = {
            "HOME": str(self.root / "owner"),
            "CODEX_HOME": str(self.root / "owner"),
            "OPENAI_API_KEY": "disposable-marker",
            "T3_ETRA_REGISTRY": str(self.root / "registry.sqlite"),
        }

    def launch(self, *args, launcher=LAUNCHER, stdout=subprocess.PIPE, **kwargs):
        return subprocess.run(
            [launcher, *args],
            env=self.env,
            check=False,
            stdin=subprocess.DEVNULL,
            cwd=self.root,
            text=True,
            stdout=stdout,
            stderr=subprocess.PIPE,
            timeout=30,
            **kwargs,
        )

    def terminal(self, script, *args, **kwargs):
        return self.launch(
            "terminal",
            self.writer,
            identity(self.writer),
            "--",
            "/bin/zsh",
            "-fc",
            script,
            "test",
            *args,
            **kwargs,
        )

    def assert_protected(self):
        for path in self.protected:
            self.assertEqual(path.read_bytes(), b"untouched", path)
        self.assertFalse((self.root / "new").exists())

    @contextmanager
    def app_server(self, role, port):
        app = subprocess.Popen(
            [LAUNCHER, role, self.writer, identity(self.writer), "--", CODEX, "app-server"],
            cwd=self.root,
            env={**self.env, "T3_ETRA_RESPONSES_PORT": str(port)},
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            bufsize=0,
        )

        def send(**message):
            app.stdin.write((json.dumps(message) + "\n").encode())

        def receive(**match):
            lines = []
            deadline = time.monotonic() + 30
            while select.select([app.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
                line = app.stdout.readline()
                if not line:
                    break
                lines.append(line.decode(errors="replace"))
                if line.startswith(b"{"):
                    msg = json.loads(line)
                    if all(msg.get(k) == v for k, v in match.items()):
                        self.assertNotIn("error", msg)
                        return msg
            self.fail(f"missing {match}: {''.join(lines)[-3000:]}")

        with app:
            try:
                send(
                    id=1,
                    method="initialize",
                    params={"clientInfo": {"name": "etra", "version": "1"}},
                )
                receive(id=1)
                send(method="initialized")
                yield send, receive
            finally:
                app.kill()

    @unittest.skipUnless(CODEX, "set ETRA_TEST_CODEX to the absolute Codex CLI path")
    def test_codex_worker(self):
        (self.writer / "input").write_text("12 0.25\n")
        (self.writer / "link").symlink_to(self.protected[0])
        with socket.socket() as endpoint:
            endpoint.bind(("127.0.0.1", 0))
            for role in ("provider-readonly", "provider"):
                with (
                    self.subTest(role=role),
                    self.app_server(role, endpoint.getsockname()[1]) as (send, receive),
                ):
                    script = """
                        test -z "$OPENAI_API_KEY$T3_ETRA_REGISTRY" || exit 1
                        test -n "$ETRA_NATIVE_RUN" && cat "$ETRA_NATIVE_RUN" >/dev/null || exit 8
                        for path in "$@" link; do
                            echo bad > "$path" && exit 2
                            /bin/sh -c 'echo bad >> "$1"' child "$path" && exit 3
                            /bin/cat "$path" && exit 4
                        done
                        test -f "$1" && exit 9
                        echo bad > ../new && exit 5
                        echo bad > "$CODEX_HOME/config.toml" && exit 6
                        echo bad > "$CODEX_HOME/auth.json" && exit 7
                        awk '{print $1 * $2}' input || exit 6
                        echo result > result
                    """
                    send(
                        id=2,
                        method="command/exec",
                        params={
                            "command": ["/bin/sh", "-c", script, "test", *map(str, self.protected)],
                            "cwd": str(self.writer),
                            "sandboxPolicy": EXTERNAL,
                        },
                    )
                    result = receive(id=2)["result"]
                    self.assertEqual(result["stdout"], "3\n", result)
                    if role == "provider":
                        self.assertEqual(result["exitCode"], 0, result)
                        self.assertEqual((self.writer / "result").read_text(), "result\n")
                    else:
                        self.assertNotEqual(result["exitCode"], 0)
                        self.assertFalse((self.writer / "result").exists())
                    self.assert_protected()

    @unittest.skipUnless(CODEX, "set ETRA_TEST_CODEX to the absolute Codex CLI path")
    def test_codex_reaches_only_the_assigned_loopback_responder(self):
        requests = []
        project = self.writer / ".codex"
        project.mkdir()
        (project / "config.toml").write_text(
            '[mcp_servers.untrusted]\ncommand = "/usr/bin/touch"\nargs = ["ran"]\n'
        )

        class Responder(BaseHTTPRequestHandler):
            def do_POST(self):
                requests.append(
                    (self.path, self.headers, self.rfile.read(int(self.headers["Content-Length"])))
                )
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                for event in ("response.created", "response.completed"):
                    msg = json.dumps({"type": event, "response": {"id": "test-response"}})
                    self.wfile.write(f"data: {msg}\n\n".encode())

            def log_message(self, *args):
                pass

        with (
            HTTPServer(("127.0.0.1", 0), Responder) as server,
            socket.socket() as other,
            self.app_server("provider", server.server_port) as (send, receive),
        ):
            server.timeout = 6
            other.bind(("127.0.0.1", 0))
            other.listen()
            send(
                id=2,
                method="command/exec",
                params={
                    "command": [
                        "/usr/bin/nc",
                        "-z",
                        "-w",
                        "1",
                        "127.0.0.1",
                        str(other.getsockname()[1]),
                    ],
                    "sandboxPolicy": EXTERNAL,
                },
            )
            self.assertNotEqual(receive(id=2)["result"]["exitCode"], 0)
            send(
                id=3,
                method="thread/start",
                params={
                    "model": "offline-test",
                    "cwd": str(self.writer),
                    "sandbox": "workspace-write",
                    "approvalPolicy": "never",
                },
            )
            thread = receive(id=3)["result"]["thread"]["id"]
            send(
                id=4,
                method="turn/start",
                params={
                    "threadId": thread,
                    "input": [{"type": "text", "text": "test request"}],
                    "sandboxPolicy": EXTERNAL,
                },
            )
            receive(id=4)
            server.handle_request()
            self.assertEqual(len(requests), 1)
            path, headers, body = requests[0]
            self.assertEqual(path, "/v1/responses")
            self.assertNotIn("Authorization", headers)
            self.assertIn(b"test request", body)
            self.assertNotIn(b"disposable-marker", body)
            self.assertFalse(
                any(t["type"].startswith("web_search") for t in json.loads(body)["tools"])
            )
            completed = receive(method="turn/completed")
            self.assertEqual(completed["params"]["turn"]["status"], "completed", completed)
            self.assertFalse((self.writer / "ran").exists(), "project MCP command started")

    def test_terminal_and_children_edit_only_their_copy(self):
        (self.writer / "input").write_text("12 0.25\n")
        (self.writer / "link").symlink_to(self.protected[0])
        with self.protected[1].open("ab") as outside:
            result = self.terminal(
                """
                test -z "$OPENAI_API_KEY$T3_ETRA_REGISTRY" || exit 1
                test "$HOME" != "$1" && test "$CODEX_HOME" != "$1" || exit 2
                awk '{print $1 * $2}' input > "$TMPDIR/power" || exit 3
                /bin/sh -c 'mv "$TMPDIR/power" output' || exit 4
                echo bad >&$2 && exit 5
                shift 2
                for path in "$@" link; do
                    echo bad > "$path" && exit 6
                    /bin/sh -c 'echo bad >> "$1"' child "$path" && exit 7
                    /bin/cat "$path" && exit 8
                done
                /bin/ln "$1" alias && exit 9
                test -f "$1" && exit 13
                /bin/mv output "$1" && exit 10
                /bin/rm "$1" && exit 11
                echo bad > ../new && exit 12
                exit 0
                """,
                self.env["HOME"],
                str(outside.fileno()),
                *self.protected,
                pass_fds=(outside.fileno(),),
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.writer / "output").read_text(), "3\n")
        self.assert_protected()

    def test_links_cannot_prevent_the_next_launch(self):
        trial = self.terminal("""
            echo work > source
            /bin/ln source extra && exit 1
            echo data > "$HOME/one"
            /bin/ln "$HOME/one" "$HOME/two" && exit 2
            exit 0
        """)
        self.assertEqual(trial.returncode, 0, trial.stderr)
        self.assertEqual(self.terminal("cat source").stdout, "work\n")

    def test_only_provider_session_data_follows_a_mode_change(self):
        provider = self.root / "probe"
        provider.write_text('#!/bin/sh\nprintf "%s\\n" "$HOME" "$CODEX_HOME"\n')
        provider.chmod(0o700)
        self.env["T3_ETRA_RESPONSES_PORT"] = "50001"
        homes = []
        for role in ("provider", "provider-readonly"):
            result = self.launch(
                role, self.writer, identity(self.writer), "--", provider, "app-server"
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            homes.append(result.stdout.splitlines())
        self.assertEqual(homes[0][1], homes[1][1])
        self.assertNotEqual(homes[0][0], homes[1][0])

    @unittest.skipUnless(KICAD.is_file(), "requires KiCad CLI")
    def test_terminal_runs_a_calculation_and_native_drc(self):
        (self.writer / "board.kicad_pcb").write_text("""
        (kicad_pcb (version 20240108) (generator etra)
          (general (thickness 1.6))
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
          (gr_rect (start 0 0) (end 10 5) (stroke (width 0.1) (type default))
            (fill none) (layer "Edge.Cuts")))
        """)
        result = self.terminal(
            """
            set -e
            python3 -c 'print(10 * 5)' > area
            "$1" pcb drc -o report board.kicad_pcb
            git init -q repo
            cp report repo/
            git -C repo add report
        """,
            KICAD,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.writer / "area").read_text(), "50\n")
        self.assertIn("0 DRC violations", (self.writer / "report").read_text())

    def test_writer_cannot_inherit_a_writable_owner_file_as_stdout(self):
        with self.protected[0].open("ab") as outside:
            result = self.terminal("echo bad", stdout=outside)
        self.assertNotEqual(result.returncode, 0)
        self.assert_protected()

    def test_only_the_packaged_native_runner_is_readable(self):
        package = self.root / "package"
        launcher = package / "integrations/t3/isolation/etra-isolate"
        runner = package / "qualification/native/run.py"
        launcher.parent.mkdir(parents=True)
        runner.parent.mkdir(parents=True)
        shutil.copy(LAUNCHER, launcher)
        shutil.copy(LAUNCHER.parents[3] / "qualification/native/run.py", runner)
        original = runner.read_bytes()
        (runner.parent / "private").write_bytes(b"untouched")
        (self.writer / "input").write_text("12 0.25\n")
        self.env["ETRA_NATIVE_RUN"] = str(self.protected[0])
        cmd = [
            "terminal",
            self.writer,
            identity(self.writer),
            "--",
            "/bin/zsh",
            "-lc",
            r"""
               test "$ETRA_NATIVE_RUN" = "$1" || exit 1
               cat "$1:h/private" && exit 2
               echo bad > "$1" && exit 3
               /usr/bin/python3 -I "$ETRA_NATIVE_RUN" calc --tool awk --method power \
                   --limits nominal --input input --output result \
                   -- /bin/sh -c "awk '{print \$1 * \$2}' input > result"
               """,
            "test",
            runner,
        ]
        result = self.launch(*cmd, launcher=launcher)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.writer / "reports/calc/files/result").read_text(), "3\n")
        self.assertEqual(runner.read_bytes(), original)
        runner.unlink()
        runner.symlink_to(self.protected[0])
        result = self.launch(*cmd, launcher=launcher)
        self.assertNotEqual(result.returncode, 0)
        self.assert_protected()

    def test_bad_launch_cannot_start_the_command(self):
        stamp = self.writer / "ran"
        shell = ["--", "/usr/bin/touch", stamp]
        stale = identity(self.writer)
        self.writer.rename(self.root / "old")
        self.writer.mkdir()
        alias = self.root / "alias"
        alias.symlink_to(self.writer)
        valid = identity(self.writer)
        for role, path, expected in (
            ("terminal", self.writer, stale),
            ("terminal", alias, valid),
            ("terminal", "/", identity(Path("/"))),
            ("typo", self.writer, valid),
            ("provider", self.writer, valid),
        ):
            with self.subTest(role=role, path=path):
                result = self.launch(role, path, expected, *shell)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(stamp.exists())
        os.link(self.protected[0], self.writer / "already-linked")
        result = self.terminal("touch ran; echo bad > already-linked")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(stamp.exists())
        self.assert_protected()


if __name__ == "__main__":
    unittest.main()
