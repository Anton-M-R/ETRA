#!/usr/bin/env python3
"""Run a command on a copy of an etrad checkpoint in a disposable VM. See README.md."""

import argparse
import base64
import contextlib
import fcntl
import hashlib
import json
import os
import platform
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import guest

MIB = 1 << 20
MAX_ENTRIES = 200_000
UBUNTU = {
    "location": "https://cloud-images.ubuntu.com/releases/resolute/release-20260927/"
    "ubuntu-26.04-server-cloudimg-arm64.img",
    "arch": "aarch64",
    "digest": "sha256:63a93bd5a8d76e33b15ceb5daa3657bd79be804748051ab178e643b0f5da22e7",
}
# Lima accepts JSON as YAML. Each value here closes a default that shares host state.
TEMPLATE = {
    "minimumLimaVersion": "2.0.0",
    "vmType": "vz",
    "arch": "aarch64",
    "images": [UBUNTU],
    "cpus": 4,
    "memory": "4GiB",
    "disk": "40GiB",
    "mounts": [],
    "containerd": {"system": False, "user": False},
    "ssh": {
        "overVsock": True,
        "loadDotSSHPubKeys": False,
        "forwardAgent": False,
        "forwardX11": False,
    },
    "user": {
        "name": "supervisor",
        "comment": "supervisor",
        "uid": 1000,
        "home": "/home/supervisor",
    },
    "timezone": "UTC",
    "propagateProxyEnv": False,
    "portForwards": [
        {
            "guestIP": "0.0.0.0",
            "guestIPMustBeZero": False,
            "guestPortRange": [1, 65535],
            "proto": "any",
            "ignore": True,
        }
    ],
    "param": {"internal_netplanOptional": "true"},
}


class WorkerError(Exception):
    pass


def home():
    path = Path(
        os.path.realpath(os.environ.get("ETRA_WORKER_HOME") or Path.home() / ".etra-worker")
    )
    path.mkdir(mode=0o700, exist_ok=True)
    info = path.stat()
    if info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise WorkerError(f"{path} must belong to you and have mode 0700")
    for name in ("lima", "images", "jobs"):
        (path / name).mkdir(mode=0o700, exist_ok=True)
    return path


def event(name, **fields):
    print(json.dumps({"event": name, **fields}), file=sys.stderr, flush=True)


def save(path, value):
    temporary = path.with_suffix(".tmp")
    with open(temporary, "w") as f:
        json.dump(value, f, indent=1)
        f.flush()
        os.fsync(f.fileno())
    os.replace(temporary, path)


def load(path):
    try:
        return json.loads(path.read_text())
    except FileNotFoundError:
        return None


@contextlib.contextmanager
def locked(path, busy, shared=False, wait=1):
    """The wait hides the short locks that `status` and other launchers take."""
    deadline = time.monotonic() + wait
    with open(path, "a") as f:
        while True:
            try:
                fcntl.flock(f, (fcntl.LOCK_SH if shared else fcntl.LOCK_EX) | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                if time.monotonic() >= deadline:
                    raise WorkerError(busy) from None
                time.sleep(0.02)
        yield


def is_held(path, wait=0):
    try:
        with locked(path, "busy", shared=True, wait=wait):
            return False
    except WorkerError:
        return True


@contextlib.contextmanager
def admitted(root, lima, machine, lock):
    """Hold `lock`. Refuse to start `machine` when other VMs use all the capacity.

    A VM without a launcher still uses memory, so it counts until it is recovered.
    A held lock also counts, because its launcher can be about to start a VM.
    """
    with contextlib.ExitStack() as stack:
        with locked(root / "admission.lock", "another launcher is stuck", wait=30):
            stack.enter_context(lock)
            machines = lima.machines()
            used = {name for name, state in machines.items() if state != "Stopped"}
            used |= {
                "job-" + path.parent.name
                for path in (root / "jobs").glob("*/lock")
                if is_held(path)
            }
            # The wait hides a `setup` that only looks up an existing image.
            used |= {
                "image-" + path.stem
                for path in (root / "images").glob("*.lock")
                if is_held(path, wait=0.5)
            }
            used.discard(machine)
            capacity = int(os.environ.get("ETRA_WORKER_MAX_JOBS", "2"))
            if machines.get(machine) != "Running" and len(used) >= capacity:
                raise WorkerError(f"no capacity. In use: {', '.join(sorted(used))}")
        yield


# Host programs


def limactl():
    candidates = [shutil.which("limactl"), "/opt/homebrew/bin/limactl", "/usr/local/bin/limactl"]
    for path in candidates:
        if path and os.access(path, os.X_OK):
            return os.path.abspath(path)
    raise WorkerError("limactl is not installed")


def etrad():
    configured = os.environ.get("ETRAD_BIN")
    path = Path(configured) if configured else Path(__file__).resolve().parents[1] / "etrad"
    if not path.is_absolute():
        raise WorkerError("ETRAD_BIN must be an absolute path")
    if not path.is_file() or not os.access(path, os.X_OK):
        raise WorkerError(f"etrad is not an executable file: {path}")
    return str(path)


def call_etrad(*args):
    deadline = time.monotonic() + 60
    while True:
        done = subprocess.run([etrad(), *args], check=False, capture_output=True, text=True)
        if done.returncode == 0:
            reply = json.loads(done.stdout)
            if reply.get("protocol") != 1:
                raise WorkerError("etrad uses an unsupported protocol")
            return reply
        if "store busy" not in done.stderr or time.monotonic() > deadline:
            raise WorkerError(f"etrad {args[2]} failed: {done.stderr.strip()[-2000:]}")
        time.sleep(0.2)


class Lima:
    def __init__(self, root):
        self.program = limactl()
        # Withhold agent sockets, tokens and proxy settings from Lima and SSH.
        self.env = {k: os.environ[k] for k in ("HOME", "USER", "TMPDIR") if k in os.environ}
        self.env["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
        self.env["LIMA_HOME"] = str(root / "lima")

    def popen(self, *args, **kwargs):
        # A new session keeps a terminal interrupt away from the VM process.
        command = [self.program, "--tty=false", "--log-level=error", *args]
        return subprocess.Popen(command, env=self.env, cwd="/", start_new_session=True, **kwargs)

    def __call__(self, *args, timeout=300):
        with tempfile.TemporaryFile() as log:
            process = self.popen(*args, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
            try:
                code = process.wait(timeout)
            except subprocess.TimeoutExpired:
                raise WorkerError(f"limactl {args[0]} timed out") from None
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()
            log.seek(0)
            text = log.read().decode(errors="replace")
        if code:
            raise WorkerError(f"limactl {args[0]} failed: {text.strip()[-2000:]}")
        return text

    def machines(self):
        lines = self("list", "--json").splitlines()
        rows = [json.loads(line) for line in lines if line.startswith("{")]
        return {row["name"]: row["status"] for row in rows}

    def delete(self, name):
        if name in self.machines():
            self("delete", "--force", name)

    @contextlib.contextmanager
    def guest(self, name, operation, timeout, stderr, reconnect=False):
        """Run one supervisor operation and yield its pipes. Kill it after the timeout."""
        code = Path(guest.__file__).read_text()
        remote = ["sudo", "/usr/bin/python3", "-I", "-c", code, operation]
        pipe = subprocess.PIPE
        shell = ["shell", "--workdir=/", *(["--reconnect"] if reconnect else []), name, *remote]
        process = self.popen(*shell, stdin=pipe, stdout=pipe, stderr=stderr)

        def kill():
            # ssh is a child of limactl. If it survives, it holds the pipes open.
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(process.pid, signal.SIGKILL)

        timer = threading.Timer(timeout, kill)
        timer.start()
        try:
            yield process
        finally:
            timer.cancel()
            kill()
            process.wait()
            for stream in (process.stdin, process.stdout):
                with contextlib.suppress(OSError):
                    stream.close()

    def ask(self, name, operation, timeout=120, log=None, tree=None, reconnect=False, **arguments):
        with contextlib.ExitStack() as stack:
            log = log or stack.enter_context(tempfile.TemporaryFile())
            reply = b""
            with self.guest(name, operation, timeout, log, reconnect) as process:
                with contextlib.suppress(BrokenPipeError):
                    if tree:
                        guest.send(str(tree), process.stdin)
                    else:
                        process.stdin.write(json.dumps(arguments).encode())
                    process.stdin.close()
                reply = process.stdout.read(16 * MIB)
            try:
                value = json.loads(reply)
                if isinstance(value, dict):
                    return value
            except (ValueError, RecursionError):
                pass
            log.seek(max(0, log.seek(0, os.SEEK_END) - 2000))
            detail = log.read().decode(errors="replace").strip()
            raise WorkerError(f"guest operation {operation} failed: {detail}")

    def collect(self, name, dest, max_bytes):
        with tempfile.TemporaryFile() as log, self.guest(name, "get", 3600, log) as process:
            return guest.receive(process.stdout, str(dest), max_bytes, MAX_ENTRIES)


# Images


def require_platform():
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        raise WorkerError("the protected worker supports only macOS on Apple silicon")


def disk_state(root, image):
    info = (root / "lima" / f"image-{image}" / "disk").stat()
    return [info.st_size, info.st_mtime_ns]


def check_image(root, image, machines):
    """Return the record of an image that is exactly as `setup` left it."""
    record = load(root / "images" / f"{image}.json")
    machine = "image-" + image
    if not record or machine not in machines:
        raise WorkerError(f"no tool image {image!r}. Run setup")
    config = json.loads((root / "lima" / machine / "lima.yaml").read_text())
    if config != TEMPLATE or disk_state(root, image) != record["disk"]:
        raise WorkerError(f"the tool image {image!r} changed after setup. Use setup --replace")
    if machines[machine] != "Stopped":
        raise WorkerError(f"the tool image {image!r} is not stopped")
    return record


def setup(args, root):
    require_platform()
    script = args.provision.read_text() if args.provision else None
    if script is not None and not script.startswith("#!"):
        raise WorkerError("the provision script must start with #!")
    digest = hashlib.sha256((script or "").encode()).hexdigest()
    lima, machine = Lima(root), "image-" + args.image
    record = root / "images" / f"{args.image}.json"
    with contextlib.ExitStack() as stack:
        stack.enter_context(locked(record.with_suffix(".lock"), "the image is in use"))
        current = load(record)
        machines = lima.machines()
        if current and machine in machines and not args.replace:
            if current["provision_sha256"] != digest:
                raise WorkerError("the image has a different provision script. Use --replace")
            return {"image": check_image(root, args.image, machines)}
        stack.enter_context(admitted(root, lima, machine, contextlib.nullcontext()))
        record.unlink(missing_ok=True)
        lima.delete(machine)
        log = record.with_suffix(".log")
        try:
            event("image_boot", image=args.image)
            with tempfile.NamedTemporaryFile("w", suffix=".yaml") as template:
                json.dump(TEMPLATE, template)
                template.flush()
                lima("start", "--timeout=20m", "--name=" + machine, template.name, timeout=1500)
            event("image_provision", image=args.image, log=str(log))
            with open(log, "w+b") as f:
                reply = lima.ask(machine, "image", timeout=7200, log=f, script=script)
            lima("stop", machine)
        except BaseException:
            lima.delete(machine)
            raise
        packages = record.with_suffix(".packages")
        packages.write_text(reply["packages"])
        current = {
            "name": args.image,
            "id": str(uuid.uuid4()),
            "ubuntu": UBUNTU["digest"],
            "provision_sha256": digest,
            "packages": str(packages),
            "packages_sha256": hashlib.sha256(reply["packages"].encode()).hexdigest(),
            "disk": disk_state(root, args.image),
        }
        save(record, current)
    return {"image": current}


def remove_image(args, root):
    record = root / "images" / f"{args.image}.json"
    with locked(record.with_suffix(".lock"), "the image is in use"):
        record.unlink(missing_ok=True)
        Lima(root).delete("image-" + args.image)
        for suffix in (".log", ".packages"):
            record.with_suffix(suffix).unlink(missing_ok=True)
    return {"removed": args.image}


def status(args, root):
    problems, machines, images = [], {}, []
    for check in (require_platform, etrad):
        try:
            check()
        except WorkerError as e:
            problems.append(str(e))
    try:
        machines = Lima(root).machines()
    except WorkerError as e:
        problems.append(str(e))
    ready = not problems
    for path in sorted((root / "images").glob("*.json")):
        try:
            images.append(check_image(root, path.stem, machines))
        except (WorkerError, OSError) as e:
            problems.append(str(e))
    if not images:
        problems.append("no usable tool image. Run setup")
    jobs = []
    for path in sorted((root / "jobs").glob("*/job.json")):
        job = load(path)
        if not job:
            continue
        state = job["phase"]
        if is_held(path.with_name("lock")):
            state = "running"
        elif state in ("preparing", "started", "collected"):
            state = "needs_recovery"
        fields = {k: job[k] for k in ("job", "proposal", "created")}
        jobs.append({**fields, "state": state, "vm": machines.get("job-" + job["job"])})
    return {"ready": ready and bool(images), "problems": problems, "images": images, "jobs": jobs}


# Jobs


class Job:
    """One job directory. `phase` says what a later process may assume.

    preparing: no worker code has run. started: the VM can hold unsaved work.
    collected: `output` is a complete transfer, and the VM still has the original.
    captured: `result` is final. failed: no worker code ran and there is no work to save.
    """

    def __init__(self, root, name):
        self.root, self.lima = root, Lima(root)
        self.directory = root / "jobs" / name
        self.machine = "job-" + name
        self.record = load(self.directory / "job.json") or {}

    def update(self, **fields):
        self.record.update(fields)
        save(self.directory / "job.json", self.record)

    def lock(self):
        return locked(self.directory / "lock", "the job is still running")

    def admitted(self):
        return admitted(self.root, self.lima, self.machine, self.lock())

    def park(self):
        """Keep the VM disk and release its memory."""
        if self.lima.machines().get(self.machine) != "Running":
            return
        try:
            self.lima("stop", self.machine, timeout=60)
        except WorkerError:
            self.lima("stop", "--force", self.machine)

    def clean(self):
        self.lima.delete(self.machine)
        for name in ("input", "output"):
            path = self.directory / name
            if path.exists():
                shutil.rmtree(path)

    def prepare(self, script, stopping):
        record, limits = self.record, self.record["limits"]

        def step(name):
            if stopping():
                raise WorkerError("interrupted before the command started")
            event(name, job=record["job"])

        step("restore")
        source = self.directory / "input"
        call_etrad("open", record["store"], "restore", record["base"], str(source))
        step("boot")
        image = self.root / "images" / f"{record['image_name']}.json"
        with locked(image.with_suffix(".lock"), "the image is in use", shared=True):
            current = check_image(self.root, record["image_name"], self.lima.machines())
            self.update(image=current)
            size = [f"--cpus={limits['cpus']}", f"--memory={limits['memory_mib'] / 1024}"]
            self.lima("clone", "image-" + current["name"], self.machine, *size)
        self.lima("start", "--timeout=3m", self.machine)
        step("load")
        self.lima.ask(
            self.machine, "prepare", workspace_bytes=limits["workspace_mib"] * MIB, timeout=600
        )
        self.lima.ask(self.machine, "put", tree=source, timeout=3600)
        shutil.rmtree(source)
        step("branch")
        self.branch()
        step("start")  # The caller can revoke the job while etrad works.
        self.update(phase="started", started=time.time())
        self.lima.ask(
            self.machine,
            "start",
            argv=record["command"]["argv"],
            script=script,
            seconds=limits["seconds"],
            # Leave memory for the guest supervisor.
            memory_bytes=(limits["memory_mib"] - 512) * MIB,
        )
        event("started", job=record["job"])

    def branch(self):
        r = self.record
        request = ["--request-id", f"worker-{r['request']}-branch"]
        return call_etrad("open", r["store"], "branch", r["proposal"], r["base"], *request)

    def wait(self, stopping):
        """Return when the command ends. The guest enforces the time limit."""
        deadline = time.monotonic() + self.record["limits"]["seconds"] + 60
        failures = 0
        while time.monotonic() < deadline and not stopping():
            try:
                if self.lima.ask(
                    self.machine, "wait", timeout=30, reconnect=failures > 0, seconds=2
                ).get("done"):
                    return
                failures = 0
            except WorkerError:
                failures += 1
                if failures == 5:
                    raise
                time.sleep(1)

    def finish(self, collect_mib=None, proposal=None, accept_omissions=False):
        """Save the files, then delete the VM. Safe to repeat after any failure."""
        try:
            if self.record["phase"] == "started":
                self.collect(collect_mib)
            result = self.capture(proposal, accept_omissions)
        except BaseException:
            with contextlib.suppress(WorkerError):
                self.park()
            raise
        self.update(phase="captured", result=result)
        self.clean()
        return result

    def collect(self, collect_mib):
        record = self.record
        event("collect", job=record["job"])
        if self.lima.machines().get(self.machine) != "Running":
            self.lima("start", "--timeout=3m", self.machine)
        end = self.lima.ask(self.machine, "stop")
        logs = {}
        for stream in ("stdout", "stderr"):
            path = self.directory / stream
            tail = base64.b64decode(end["logs"][stream]["tail"])
            path.write_bytes(tail)
            size = end["logs"][stream]["bytes"]
            logs[stream] = {"path": str(path), "bytes": size, "truncated": size > len(tail)}
        outcome = describe(end["result"], end["stopped"])
        if outcome["status"] == "sandbox_failed":
            detail = Path(logs["stderr"]["path"]).read_text(errors="replace")[-1000:]
            self.update(phase="failed", error="the sandbox check failed: " + detail)
            self.clean()
            raise WorkerError(self.record["error"])

        output = self.directory / "output"
        if output.exists():
            shutil.rmtree(output)  # A partial transfer. The VM has the original.
        output.mkdir(mode=0o700)
        limit = (collect_mib or record["limits"]["workspace_mib"]) * MIB
        omitted = self.lima.collect(self.machine, output, limit)
        flush(output)
        save(self.directory / "omitted.json", omitted)
        collected = {
            **outcome,
            "complete": not omitted,
            "omitted_count": len(omitted),
            "omitted": omitted[:100],
            "logs": logs,
            "seconds": round(time.time() - record["started"], 1),
        }
        self.update(phase="collected", collected=collected)

    def capture(self, proposal, accept_omissions):
        record, output = self.record, self.directory / "output"
        # An earlier capture can have succeeded without an acknowledgment.
        listed = call_etrad("open", record["store"], "list")
        request = f"worker-{record['request']}-capture"
        draft = next((d for d in listed["drafts"] if d["request_id"] == request), None)
        if not draft:
            missing = record["collected"]["omitted"]
            if missing and not accept_omissions:
                raise WorkerError(
                    f"the result is incomplete, for example {missing[0]}. A draft would record "
                    "the absent entries as deletions. See README.md, Incomplete results"
                )
            if proposal and proposal != record["proposal"]:
                self.update(proposal=proposal, request=str(uuid.uuid4()))
            event("capture", job=record["job"])
            head = self.branch()["checkpoint"]
            identity = ["--expected", head, "--request-id", f"worker-{record['request']}-capture"]
            save_tree = ["capture", record["proposal"], str(output), *identity]
            try:
                draft = call_etrad("open", record["store"], *save_tree)
            except WorkerError as e:
                if "head_changed" in str(e):
                    raise WorkerError(
                        f"proposal {record['proposal']!r} has other changes. "
                        "Use recover with --proposal and a new name"
                    ) from None
                raise
        return {
            "job": record["job"],
            **record["collected"],
            "project": listed["project"],
            "base": record["base"],
            "proposal": record["proposal"],
            "branch": draft["parent"],
            "checkpoint": draft["checkpoint"],
            "manifest": draft["manifest"],
            "image": record["image"],
            "limits": record["limits"],
            "command": record["command"],
        }


def flush(tree):
    for directory, _, files in os.walk(tree):
        for path in [directory, *(os.path.join(directory, f) for f in files)]:
            descriptor = os.open(path, os.O_RDONLY)
            os.fsync(descriptor)
            os.close(descriptor)


def describe(end, stopped):
    """Translate the systemd result. A VM that went down leaves no result."""
    outcome = {"status": "interrupted", "exit_code": None, "signal": None}
    if stopped or not end:
        return outcome
    service, code, value = end["SERVICE_RESULT"], end["EXIT_CODE"], end["EXIT_STATUS"]
    if service in ("timeout", "oom-kill"):
        outcome["status"] = {"timeout": "timeout", "oom-kill": "out_of_memory"}[service]
    elif code == "exited":
        outcome.update(status="exited", exit_code=int(value))
    elif code in ("killed", "dumped"):
        outcome.update(status="signaled", signal=value)
    else:
        outcome["status"] = "sandbox_failed"  # The command never started.
    return outcome


def run(args, root):
    script = None
    if args.script:
        script = args.script.read_text()
        if not script.startswith("#!") or len(script) > MIB:
            raise WorkerError("the script must start with #! and be at most 1 MiB")
    elif not args.argv or "=" in args.argv[0]:
        raise WorkerError("supply a command after --, without '=' in its name, or --script")
    etrad()
    require_platform()
    limits = {k: getattr(args, k) for k in ("seconds", "cpus", "memory_mib", "workspace_mib")}
    # The guest disk, the collected copy and the store can each need this much.
    if shutil.disk_usage(root).free < 3 * limits["workspace_mib"] * MIB + 2048 * MIB:
        raise WorkerError("not enough free disk space for this workspace limit")

    stopped = []
    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, lambda *_: stopped.append(True))
    job = Job(root, args.job)
    try:
        job.directory.mkdir(mode=0o700)
    except FileExistsError:
        raise WorkerError("this job ID already exists") from None
    with contextlib.ExitStack() as stack:
        try:
            stack.enter_context(job.admitted())
        except WorkerError:
            shutil.rmtree(job.directory)
            raise
        digest = hashlib.sha256(script.encode()).hexdigest() if script else None
        job.update(
            job=args.job,
            request=str(uuid.uuid4()),
            phase="preparing",
            created=time.time(),
            store=os.path.abspath(args.store),
            base=args.checkpoint,
            proposal=args.proposal,
            image_name=args.image,
            limits=limits,
            command={"argv": args.argv, "script_sha256": digest},
        )
        event("job", job=args.job)
        try:
            job.prepare(script, lambda: stopped)
            job.wait(lambda: stopped)
        except Exception as e:
            if job.record["phase"] == "preparing":
                job.update(phase="failed", error=str(e))
                job.clean()
            else:
                job.park()
            raise
        return job.finish()


def existing(args, root):
    job = Job(root, args.job)
    if not job.record:
        raise WorkerError("no such job")
    return job


def recover(args, root):
    job = existing(args, root)
    with job.lock():
        job.record = load(job.directory / "job.json")
        if job.record["phase"] == "preparing":
            job.update(phase="failed", error="the launcher ended before the command started")
        if job.record["phase"] == "failed":
            job.clean()
            raise WorkerError(job.record["error"])
        if job.record["phase"] == "captured":
            job.clean()
            return job.record["result"]
    with job.admitted():
        job.record = load(job.directory / "job.json")
        return job.finish(args.collect_mib, args.proposal, args.accept_omissions)


def discard(args, root):
    job = existing(args, root)
    with job.lock():
        job.clean()
        shutil.rmtree(job.directory)
    return {"discarded": args.job}


def name(value):
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,23}", value):
        raise argparse.ArgumentTypeError("use at most 24 lowercase letters, digits and hyphens")
    return value


def checkpoint(value):
    try:
        return str(uuid.UUID(value))
    except ValueError:
        raise argparse.ArgumentTypeError("use an exact checkpoint UUID") from None


def between(low, high):
    def parse(value):
        if not low <= int(value) <= high:
            raise argparse.ArgumentTypeError(f"use a value from {low} to {high}")
        return int(value)

    return parse


def parse():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    p = commands.add_parser("setup")
    p.add_argument("--image", type=name, default="default")
    p.add_argument("--provision", type=Path, metavar="FILE")
    p.add_argument("--replace", action="store_true")
    commands.add_parser("status")
    p = commands.add_parser("run", formatter_class=argparse.ArgumentDefaultsHelpFormatter)
    p.add_argument("store")
    p.add_argument("checkpoint", type=checkpoint)
    p.add_argument("proposal")
    p.add_argument("--image", type=name, default="default")
    p.add_argument("--job", type=name, default=uuid.uuid4().hex[:12])
    p.add_argument("--script", type=Path, metavar="FILE")
    p.add_argument("--seconds", type=between(1, 7 * 86400), default=600)
    p.add_argument("--cpus", type=between(1, 16), default=2)
    p.add_argument("--memory-mib", type=between(1024, 65536), default=4096)
    p.add_argument("--workspace-mib", type=between(16, 20480), default=4096)
    p = commands.add_parser("recover")
    p.add_argument("job", type=name)
    p.add_argument("--collect-mib", type=between(16, 1 << 20))
    p.add_argument("--proposal")
    p.add_argument("--accept-omissions", action="store_true")
    p = commands.add_parser("discard")
    p.add_argument("job", type=name)
    p = commands.add_parser("remove-image")
    p.add_argument("image", type=name)

    argv = sys.argv[1:]
    split = argv.index("--") if "--" in argv else len(argv)
    args = parser.parse_args(argv[:split])
    args.argv = argv[split + 1 :]
    return args


def main():
    args = parse()
    operations = {
        "setup": setup,
        "status": status,
        "run": run,
        "recover": recover,
        "discard": discard,
        "remove-image": remove_image,
    }
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    root = None
    try:
        root = home()
        reply = {"protocol": 1, "ok": True, **operations[args.operation](args, root)}
    except Exception as e:  # A hostile guest reply can fail anywhere. Always answer in JSON.
        reply = {"protocol": 1, "ok": False, "error": str(e) or type(e).__name__}
        if root and args.operation in ("run", "recover"):
            record = load(root / "jobs" / args.job / "job.json") or {}
            phase = record.get("phase")
            reply.update(job=args.job, recoverable=phase in ("started", "collected"))
            if phase == "collected":
                reply.update(record["collected"], files=str(root / "jobs" / args.job / "output"))
    print(json.dumps(reply))
    return 0 if reply["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
