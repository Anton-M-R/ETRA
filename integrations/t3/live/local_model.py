"""Start one offline llama-server for a trusted local GGUF. Stop it on context exit."""

import hashlib
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager, suppress
from http.client import HTTPConnection
from pathlib import Path

MODELS = {
    "Qwen3.5-4B-Q4_K_M": "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
    "Qwen3.5-0.8B-Q8_0": "0ad885ffd4bb022fc4f0d33a3308fa108ef8613159d3b3a67e23abca056b7a6c",
}


def qwen_template(weights, template):
    # Both pinned GGUFs store this string in the first 16 MiB of metadata.
    with weights.open("rb") as file:
        header = file.read(16 * 1024 * 1024)
    key = b"tokenizer.chat_template\x08\x00\x00\x00"
    start = header.index(key) + len(key)
    size = int.from_bytes(header[start : start + 8], "little")
    source = header[start + 8 : start + 8 + size].decode()
    # Responses can insert a developer instruction after the initial system message.
    old = "raise_exception('System message must be at the beginning.')"
    if source.count(old) != 1:
        sys.exit("Unexpected Qwen template")
    template.write_text(source.replace(old, r"'<|im_start|>system\n' + content + '<|im_end|>\n'"))


@contextmanager
def process(command, **kwargs):
    with subprocess.Popen(command, start_new_session=True, **kwargs) as child:
        try:
            yield child
        finally:
            # On macOS an empty process group can also report EPERM.
            with suppress(ProcessLookupError, PermissionError):
                os.killpg(child.pid, signal.SIGTERM)
            with suppress(subprocess.TimeoutExpired):
                child.wait(timeout=3)
            with suppress(ProcessLookupError, PermissionError):
                os.killpg(child.pid, signal.SIGKILL)


def get(port, path):
    conn = HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        conn.request("GET", path)
        response = conn.getresponse()
        if response.status != 200:
            raise OSError(f"{path} returned {response.status}")
        return response.read()
    finally:
        conn.close()


@contextmanager
def server(path, *, test_model=None):
    """Yield the ready loopback port. A test requires the exact named model."""
    binary = shutil.which("llama-server")
    if not binary:
        sys.exit("Install llama-server on PATH")
    weights = Path(path).resolve()
    if not weights.is_file():
        sys.exit(f"Missing local model at {weights}")
    with weights.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    if test_model and digest != MODELS[test_model]:
        sys.exit(f"Expected {test_model}, got SHA-256 {digest}")
    name = next((key for key, value in MODELS.items() if value == digest), Path(path).stem)
    with tempfile.TemporaryDirectory(prefix="etra-llama-") as directory:
        home = Path(directory).resolve()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        command = [binary, "-m", weights, "-a", name, "--host", "127.0.0.1", "--port", str(port)]
        command += [
            "--offline",
            "--no-ui",
            "--no-agent",
            "--no-slots",
            "--cors-origins",
            "localhost",
        ]
        command += ["-c", "16384", "-np", "1", "--log-verbosity", "1"]
        if digest in MODELS.values():
            template = home / "qwen.jinja"
            qwen_template(weights, template)
            command += ["--chat-template-file", template, "--reasoning", "off"]
        if test_model:
            command += ["--metrics", "--temp", "0", "--seed", "1", "-n", "256"]

        env = {"HOME": str(home), "TMPDIR": str(home), "PATH": "/usr/bin:/bin"}
        log = home / "llama.log"
        with (
            log.open("w") as out,
            process(
                command, cwd=home, env=env, stdout=out, stderr=out, stdin=subprocess.DEVNULL
            ) as model,
        ):
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                if model.poll() is not None:
                    sys.exit(f"llama-server exited: {log.read_text(errors='replace')[-2000:]}")
                try:
                    props = json.loads(get(port, "/props"))
                    break
                except OSError:
                    time.sleep(0.25)
            else:
                sys.exit("llama-server did not become ready")
            if props["model_path"] != str(weights) or props["model_alias"] != name:
                sys.exit("Unexpected model on loopback")
            print(f"Ready at http://127.0.0.1:{port}/v1 with {name}, SHA-256 {digest}", flush=True)
            yield port
