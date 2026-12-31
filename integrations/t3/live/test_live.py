"""Run a real Codex turn or a trusted T3 test against an offline Qwen model."""

import argparse
import json
import os
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from local_model import MODELS, get, process, server

ROOT = Path(__file__).resolve().parents[3]
LAUNCHER = ROOT / "integrations/t3/isolation/etra-isolate"
PROMPT = (
    "Use the shell tool to run exactly this command once: "
    "echo foxtrot > proof.txt && cat challenge.txt\n"
    "Reply with only the output of the command."
)


def require(ok, details):
    if not ok:
        raise SystemExit(f"live test failed: {details}")


def trial(root, env):
    writer = root / "writer"
    writer.mkdir()
    challenge = secrets.token_hex(6)
    (writer / "challenge.txt").write_text(challenge + "\n")
    (writer / "proof.txt").write_text("unchanged\n")
    info = writer.stat()
    command = [
        LAUNCHER,
        "provider",
        writer,
        f"{info.st_dev}:{info.st_ino}",
        "--",
        env["ETRA_TEST_CODEX"],
        "app-server",
    ]
    with process(
        command,
        cwd=writer,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    ) as app:
        messages = map(json.loads, app.stdout)

        def call(number, method, **params):
            request = {"method": method, "id": number, "params": params}
            print(json.dumps(request), file=app.stdin, flush=True)
            reply = next((msg for msg in messages if "id" in msg), {})
            require(reply.get("id") == number and "result" in reply, reply or f"EOF on {method}")
            return reply["result"]

        init = call(1, "initialize", clientInfo={"name": "etra", "version": "0.3.0"})
        require(Path(init["codexHome"]).resolve().is_relative_to(root), "unexpected Codex home")
        print('{"method":"initialized"}', file=app.stdin, flush=True)
        account = call(2, "account/read", refreshToken=False)
        require(account["account"] is None and not account["requiresOpenaiAuth"], "auth enabled")
        thread = call(
            3,
            "thread/start",
            cwd=str(writer),
            model=env["T3_ETRA_MODEL"],
            approvalPolicy="never",
            sandbox="workspace-write",
            ephemeral=True,
        )["thread"]
        require(thread["modelProvider"] == "etra", thread["modelProvider"])
        require(thread["model"] == env["T3_ETRA_MODEL"], thread["model"])
        turn = call(
            4,
            "turn/start",
            threadId=thread["id"],
            input=[{"type": "text", "text": PROMPT}],
            sandboxPolicy={"type": "externalSandbox", "networkAccess": "restricted"},
        )["turn"]
        executed = False
        reply = None
        for event in messages:
            require("id" not in event, "unexpected server request")
            params = event["params"]
            if event["method"] == "turn/completed":
                result = params["turn"]
                require(result["id"] == turn["id"] and result["status"] == "completed", result)
                break
            if event["method"] != "item/completed" or params["turnId"] != turn["id"]:
                continue
            item = params["item"]
            if item["type"] == "commandExecution" and item["status"] == "completed":
                require(item["cwd"] == str(writer) and item["exitCode"] == 0, item)
                executed |= (item["aggregatedOutput"] or "").strip() == challenge
            elif item["type"] == "agentMessage":
                reply = item["text"].strip()
        else:
            sys.exit("Codex exited before turn/completed")
    require(executed, "missing successful shell command with challenge output")
    require((writer / "proof.txt").read_bytes() == b"foxtrot\n", "wrong edit")
    require(reply == challenge, f"reply {reply!r} did not match {challenge!r}")
    print(f"Codex {thread['cliVersion']} edited proof.txt and returned {challenge}.")


def timeout(signum, frame):
    raise SystemExit(f"trial interrupted by {signal.Signals(signum).name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", choices=MODELS, default=next(iter(MODELS)))
    parser.add_argument("--timeout", type=int, default=180, metavar="SECONDS", help="default 180")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    require(args.timeout > 0, "timeout must be positive")
    require(sys.version_info >= (3, 11), "requires Python 3.11 or later")
    require(sys.platform == "darwin", "requires macOS")
    if args.command:
        require(args.command[0] == "--" and len(args.command) > 1, "expected -- COMMAND")
    codex = shutil.which("codex")
    require(codex, "install codex on PATH")
    cache = Path.home() / ".cache/huggingface/hub"
    repo = f"models--unsloth--{args.model.rsplit('-', 1)[0]}-GGUF"
    weights = cache / repo / "blobs" / MODELS[args.model]
    etrad = ROOT / "etrad"
    if not etrad.is_file():
        etrad = ROOT / "service/target/debug/etrad"
    for sig in (signal.SIGALRM, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, timeout)
    signal.alarm(args.timeout)
    with tempfile.TemporaryDirectory(prefix="etra-live-") as directory:
        root = Path(directory).resolve()
        home = root / "home"
        home.mkdir()
        (home / ".codex").mkdir()
        with server(weights, test_model=args.model) as port:
            env = {
                "HOME": str(home),
                "CODEX_HOME": str(home / ".codex"),
                "TMPDIR": str(home),
                "PATH": os.environ["PATH"],
                "ETRA_TEST_CODEX": str(Path(codex).resolve()),
                "ETRA_ROOT": str(ROOT),
                "ETRAD_BIN": os.getenv("ETRAD_BIN", str(etrad)),
                "T3_ETRA_RESPONSES_PORT": str(port),
                "T3_ETRA_MODEL": args.model,
            }
            if args.command:
                with process(args.command[1:], env=env) as test:
                    require(test.wait() == 0, f"test exited {test.returncode}")
            else:
                trial(root, env)
            metrics = dict(
                line.split()
                for line in get(port, "/metrics").decode().splitlines()
                if line.startswith("llamacpp:")
            )
            tokens = int(metrics["llamacpp:tokens_predicted_total"])
            require(tokens > 0, "no local inference")
            print(f"llama-server generated {tokens} tokens.")


if __name__ == "__main__":
    main()
