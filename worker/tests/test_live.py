"""Real jobs in real VMs. Set ETRAD_BIN. Run the tests in parallel with run_live.sh.

ETRA_WORKER_TEST_HOME selects a state directory that already has a default image.
"""

import contextlib
import errno
import json
import os
import shutil
import signal
import subprocess
import tempfile
import time
import unittest
import uuid
from pathlib import Path

WORKER = Path(__file__).resolve().parents[1] / "etra_worker.py"
ETRAD = os.environ.get("ETRAD_BIN")

ISOLATION = r"""#!/usr/bin/python3
import ctypes, json, os, socket, subprocess, threading
report = {}

def attempt(name, action):
    try:
        action()
        report[name] = "ALLOWED"
    except BaseException as e:
        report[name] = type(e).__name__

def connect(family, address):
    with socket.socket(family, socket.SOCK_STREAM) as s:
        s.settimeout(2)
        s.connect(address)

def vm_shell():
    subprocess.run(["sudo", "-n", "true"], check=True)

def unshare():
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.unshare(0x10000000):
        raise OSError(ctypes.get_errno(), "unshare")

def signal_supervisor():
    os.kill(1, 0)

attempt("host_gateway", lambda: connect(socket.AF_INET, ("192.168.5.2", 22)))
attempt("internet", lambda: connect(socket.AF_INET, ("1.1.1.1", 443)))
attempt("guest_ssh", lambda: connect(socket.AF_INET, ("127.0.0.1", 22)))
for cid in (1, 2, 3):
    for port in (22, 2222):
        address = (cid, port)
        attempt(f"vsock_{cid}_{port}", lambda: connect(socket.AF_VSOCK, address))
attempt("dbus", lambda: connect(socket.AF_UNIX, "/run/dbus/system_bus_socket"))
attempt("sudo", vm_shell)
attempt("user_namespace", unshare)
attempt("signal_pid_1", signal_supervisor)
attempt("setuid", lambda: os.chmod(__file__ if os.access(__file__, os.W_OK) else "own", 0o4755))
for path in ("/etc/x", "/usr/x", "/var/lib/x", "/srv/etra/x", "/srv/etra/log/x", "/run/x"):
    attempt("write " + path, lambda: open(path, "w"))
for path in ("/mnt/lima-cidata", "/var/lib/etra", "/home/supervisor", "/root", "/dev/vda",
             "/Users", "/srv/etra/log", "/run/systemd"):
    attempt("read " + path, lambda: os.listdir(path) if path != "/dev/vda" else open(path))
others = [p for p in os.listdir("/proc") if p.isdigit() and os.stat("/proc/" + p).st_uid != os.getuid()]
report["foreign_processes"] = len(others)
report["environment"] = sorted(os.environ)
# Positive control: a solver can use loopback inside its own namespace.
server = socket.create_server(("127.0.0.1", 0))
threading.Thread(target=server.accept, daemon=True).start()
connect(socket.AF_INET, server.getsockname())
json.dump(report, open("report.json", "w"))
"""

EDIT = r"""#!/bin/sh
set -eu
printf 'center=-7.25\n' > opening.txt
rm board/old.txt
mkdir out; printf '\000\377' > out/result.bin
echo saved; echo problem >&2
exit 3
"""


def setUpModule():
    global HOME
    if not ETRAD:
        raise unittest.SkipTest("ETRAD_BIN is not set")
    HOME = os.environ.get("ETRA_WORKER_TEST_HOME")
    if not HOME:
        # The path must be short because Lima puts Unix sockets below it.
        HOME = tempfile.mkdtemp(prefix="etra-", dir="/private/tmp")
        unittest.addModuleCleanup(shutil.rmtree, HOME)
        unittest.addModuleCleanup(worker, "remove-image", "default")
        code, reply = worker("setup")
        assert code == 0, reply


def environment():
    return {**os.environ, "ETRA_WORKER_HOME": HOME, "ETRA_WORKER_MAX_JOBS": "4"}


def worker(*args, program=WORKER, **env):
    command = [str(program), *map(str, args)]
    done = subprocess.run(
        command, check=False, env={**environment(), **env}, capture_output=True, text=True
    )
    return done.returncode, json.loads(done.stdout)


class Live(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(dir="/private/tmp")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.store = self.root / "store"
        tree = self.root / "tree"
        (tree / "board").mkdir(parents=True)
        (tree / "opening.txt").write_text("center=-7.75\n")
        (tree / "board/old.txt").write_text("old\n")
        self.etrad("create", self.store)
        self.base = self.open("capture", "base", tree, "--request-id", "base")["checkpoint"]

    def etrad(self, *args):
        return json.loads(subprocess.check_output([ETRAD, *map(str, args)]))

    def open(self, *args):
        return self.etrad("open", self.store, *args)

    def files(self, checkpoint):
        dest = self.root / uuid.uuid4().hex
        self.open("restore", checkpoint, dest)
        return {str(p.relative_to(dest)): p.read_bytes() for p in dest.rglob("*") if p.is_file()}

    def arguments(self, *args, base=None, script=None, options=()):
        job = "t-" + uuid.uuid4().hex[:10]
        self.addCleanup(worker, "discard", job)
        command = ["run", self.store, base or self.base, job, "--job", job]
        command += ["--memory-mib", 1024, "--workspace-mib", 64, *options]
        if script:
            path = self.root / job
            path.write_text(script)
            command += ["--script", path]
        return job, [*command, "--", *args]

    def run_job(self, *args, **kwargs):
        code, reply = worker(*self.arguments(*args, **kwargs)[1])
        self.assertEqual(code, 0, reply)
        self.assertEqual(self.open("list")["drafts"][-1]["checkpoint"], reply["checkpoint"])
        return reply

    def vm(self, job):
        return {j["job"]: j["vm"] for j in worker("status")[1]["jobs"]}[job]

    def limactl(self, *args):
        env = {**os.environ, "LIMA_HOME": HOME + "/lima"}
        subprocess.run(["limactl", *args], env=env, check=True, capture_output=True, timeout=60)

    def start_job(self, script, options=()):
        """Start a job in the background and wait until its file is in the workspace."""
        job, args = self.arguments(script=script, options=options)
        process = subprocess.Popen(
            [WORKER, *map(str, args)],
            env=environment(),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        self.addCleanup(process.stdout.close)
        self.addCleanup(process.stderr.close)
        for line in process.stderr:
            if json.loads(line)["event"] == "started":
                time.sleep(3)
                return job, process
        self.fail(process.stdout.read())

    def test_failed_command_keeps_direct_edits_and_a_successor_continues(self):
        reply = self.run_job(script=EDIT)
        self.assertEqual((reply["status"], reply["exit_code"]), ("exited", 3))
        self.assertTrue(reply["complete"])
        self.assertEqual(Path(reply["logs"]["stdout"]["path"]).read_text(), "saved\n")
        self.assertEqual(Path(reply["logs"]["stderr"]["path"]).read_text(), "problem\n")
        expected = {"opening.txt": b"center=-7.25\n", "out/result.bin": b"\0\xff"}
        self.assertEqual(self.files(reply["checkpoint"]), expected)
        self.assertEqual(self.files(self.base)["opening.txt"], b"center=-7.75\n")

        special = ["$HOME", "%n", "a b", "'\"\n", "--", "\\"]
        code = "import json,sys; json.dump(sys.argv[1:], open('args','w')); open('opening.txt')"
        second = self.run_job("python3", "-c", code, *special, base=reply["checkpoint"])
        self.assertEqual(second["exit_code"], 0)
        after = self.files(second["checkpoint"])
        self.assertEqual(json.loads(after.pop("args")), special)
        self.assertEqual(after, expected)
        self.assertEqual(worker("status")[1]["jobs"][-1]["vm"], None)

    def test_worker_cannot_reach_the_host_the_network_or_the_supervisor(self):
        reply = self.run_job(script=ISOLATION)
        self.assertEqual(reply["exit_code"], 0, Path(reply["logs"]["stderr"]["path"]).read_text())
        report = json.loads(self.files(reply["checkpoint"])["report.json"])
        self.assertEqual(report.pop("foreign_processes"), 0)
        names = set(report.pop("environment"))
        allowed = {"HOME", "TMPDIR", "LANG", "PATH", "USER", "LOGNAME", "SHELL", "INVOCATION_ID"}
        allowed |= {
            "SYSTEMD_EXEC_PID",
            "MEMORY_PRESSURE_WATCH",
            "MEMORY_PRESSURE_WRITE",
            "LC_CTYPE",
        }
        self.assertLessEqual(names, allowed)
        self.assertGreater(len(report), 25)
        self.assertEqual([k for k, v in report.items() if v == "ALLOWED"], [])

    def test_time_limit_stops_stubborn_children(self):
        script = "#!/bin/sh\ntrap '' TERM\necho 1 > saved\n(trap '' TERM; sleep 999) &\nsleep 999\n"
        reply = self.run_job(script=script, options=["--seconds", 2])
        self.assertEqual(reply["status"], "timeout")
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1\n")

    def test_memory_limit(self):
        code = "open('saved','w').write('1'); x = bytearray(3 << 30)"
        reply = self.run_job("python3", "-c", code)
        # Allocation fails or the kernel kills the job. Neither can use more memory.
        self.assertTrue(reply["status"] == "out_of_memory" or reply["exit_code"] == 1, reply)
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1")

    def test_storage_process_and_log_limits(self):
        script = r"""#!/usr/bin/python3
import os, sys, time
open("saved", "w").write("1")
sys.stdout.write("x" * 3000000)
children = 0
try:
    while children < 5000:
        if os.fork() == 0:
            time.sleep(60)
            os._exit(0)
        children += 1
except BlockingIOError:
    open("forks", "w").write(str(children))
try:
    with open("/tmp/fill", "wb") as f:
        while True:
            f.write(bytes(1 << 20))
except OSError as e:
    sys.exit(e.errno)
"""
        reply = self.run_job(script=script)
        self.assertEqual(reply["exit_code"], errno.ENOSPC)
        log = reply["logs"]["stdout"]
        self.assertEqual((log["bytes"], log["truncated"]), (3000000, True))
        self.assertEqual(Path(log["path"]).stat().st_size, 1 << 20)
        files = self.files(reply["checkpoint"])
        self.assertEqual(files["saved"], b"1")
        self.assertLess(int(files["forks"]), 1024)

    def test_interrupt_saves_the_files(self):
        _, process = self.start_job("#!/bin/sh\necho 1 > saved\nsleep 999\n")
        process.send_signal(signal.SIGTERM)
        reply = json.loads(process.communicate(timeout=60)[0])
        self.assertEqual((process.returncode, reply["status"]), (0, "interrupted"))
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1\n")

    def test_recovery_after_the_launcher_and_the_vm_die(self):
        script = "#!/bin/sh\necho 1 > saved\nsync saved\nsleep 999\n"
        job, process = self.start_job(script)
        process.kill()
        process.wait()
        state = {j["job"]: j["state"] for j in worker("status")[1]["jobs"]}
        self.assertEqual(state[job], "needs_recovery")
        self.limactl("stop", "-f", "job-" + job)
        code, reply = worker("recover", job)
        self.assertEqual((code, reply.get("status")), (0, "interrupted"), reply)
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1\n")
        self.assertEqual(worker("recover", job), (0, reply))
        self.assertEqual(
            self.run_job("test", "-f", "saved", base=reply["checkpoint"])["exit_code"], 0
        )

    def test_recovery_reports_a_command_that_ended_without_its_launcher(self):
        job, process = self.start_job("#!/bin/sh\nsleep 4\necho 1 > saved\nexit 7\n")
        process.kill()
        process.wait()
        time.sleep(4)
        code, reply = worker("recover", job)
        self.assertEqual(
            (code, reply.get("status"), reply.get("exit_code")), (0, "exited", 7), reply
        )
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1\n")

    def test_oversized_result_stays_recoverable(self):
        script = "#!/bin/sh\necho 1 > saved\ntruncate -s 100M large\n"  # No sync.
        job, args = self.arguments(script=script)
        code, reply = worker(*args)
        self.assertEqual((code, reply["recoverable"]), (1, True), reply)
        self.assertIn("limit", reply["error"])
        code, reply = worker("recover", job, "--collect-mib", 128)
        self.assertEqual((code, reply.get("exit_code")), (0, 0), reply)
        files = self.files(reply["checkpoint"])
        self.assertEqual((files["saved"], len(files["large"])), (b"1\n", 100 << 20))

    def test_incomplete_result_is_not_a_draft_until_the_owner_accepts_it(self):
        script = "#!/bin/sh\necho 1 > saved\nln -s saved link\nexit 4\n"
        job, args = self.arguments(script=script)
        code, reply = worker(*args)
        self.assertEqual((code, reply["recoverable"], reply["exit_code"]), (1, True, 4), reply)
        self.assertEqual(reply["omitted"], [{"path": "link", "reason": "symlink"}])
        self.assertEqual(Path(reply["files"], "saved").read_text(), "1\n")
        self.assertEqual(self.vm(job), "Stopped")
        self.assertFalse(worker("recover", job)[1]["ok"])
        self.assertEqual(len(self.open("list")["drafts"]), 2)  # The base and the branch.

        code, reply = worker("recover", job, "--accept-omissions")
        self.assertEqual(
            (code, reply.get("complete"), reply.get("exit_code")), (0, False, 4), reply
        )
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1\n")
        self.assertIsNone(self.vm(job))

    def etrad_wrapper(self, body):
        """Use the real etrad, but act at one exact operation. `$3` is the operation."""
        path = self.root / ("etrad-" + uuid.uuid4().hex)
        path.write_text(f'#!/bin/sh\n{body}\nexec "{ETRAD}" "$@"\n')
        path.chmod(0o755)
        return {"ETRAD_BIN": str(path)}

    def test_interrupt_during_the_branch_never_starts_the_command(self):
        wrapper = self.etrad_wrapper('[ "$3" = branch ] && kill -TERM $PPID')
        job, args = self.arguments("touch", "ran")
        code, reply = worker(*args, **wrapper)
        self.assertEqual((code, reply.get("recoverable")), (1, False), reply)
        self.assertIn("before the command started", reply["error"])
        self.assertIsNone(self.vm(job))
        self.assertEqual(len(self.open("list")["drafts"]), 2)  # The base and the branch.

    def test_concurrent_edit_moves_the_result_to_a_new_proposal(self):
        job, process = self.start_job("#!/bin/sh\necho 1 > saved\nsleep 999\n")
        head = self.open("list")["drafts"][-1]["checkpoint"]
        other = self.root / "tree"
        request = ["--expected", head, "--request-id", "other"]
        rival = self.open("capture", job, other, *request)["checkpoint"]
        process.send_signal(signal.SIGTERM)
        reply = json.loads(process.communicate(timeout=90)[0])
        self.assertEqual((reply["ok"], reply["recoverable"]), (False, True), reply)
        self.assertIn("--proposal", reply["error"])
        self.assertEqual(Path(reply["files"], "saved").read_text(), "1\n")
        self.assertFalse(worker("recover", job)[1]["ok"])

        # A failure between the branch and the capture must not block the same request.
        broken = self.etrad_wrapper('[ "$3" = capture ] && exit 1')
        self.assertFalse(worker("recover", job, "--proposal", job + "-b", **broken)[1]["ok"])
        code, reply = worker("recover", job, "--proposal", job + "-b")
        self.assertEqual((code, reply.get("proposal")), (0, job + "-b"), reply)
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1\n")
        drafts = {d["checkpoint"]: d for d in self.open("list")["drafts"]}
        self.assertEqual(drafts[reply["branch"]]["parent"], self.base)
        self.assertEqual(drafts[rival]["proposal"], job)

    def test_abandoned_vm_uses_capacity_until_it_is_recovered(self):
        job, process = self.start_job("#!/bin/sh\necho 1 > saved\nsleep 999\n")
        process.kill()
        process.wait()
        refused, args = self.arguments("true")
        one = {"ETRA_WORKER_MAX_JOBS": "1"}
        code, reply = worker(*args, **one)
        self.assertEqual((code, reply["recoverable"]), (1, False), reply)
        self.assertIn("job-" + job, reply["error"])
        self.assertNotIn(refused, [j["job"] for j in worker("status")[1]["jobs"]])
        code, reply = worker("setup", "--image", "extra", **one)
        self.addCleanup(worker, "remove-image", "extra")
        self.assertEqual(code, 1, reply)
        self.assertIn("job-" + job, reply["error"])
        code, reply = worker("recover", job, **one)
        self.assertEqual((code, reply.get("status")), (0, "interrupted"), reply)

    def test_guest_restart_ends_the_job_without_waiting_for_the_time_limit(self):
        job, process = self.start_job("#!/bin/sh\necho 1 > saved\nsync saved\nsleep 999\n")
        with contextlib.suppress(subprocess.SubprocessError):  # The reset cuts the session.
            self.limactl("shell", "--workdir=/", "job-" + job, "sudo", "reboot", "-ff")
        reply = json.loads(process.communicate(timeout=150)[0])
        self.assertEqual(reply.get("status"), "interrupted", reply)
        self.assertEqual(self.files(reply["checkpoint"])["saved"], b"1\n")

    def test_refuses_to_run_if_a_sandbox_control_is_absent(self):
        copy = self.root / "worker"
        shutil.copytree(WORKER.parent, copy, ignore=shutil.ignore_patterns("tests"))
        text = (copy / "guest.py").read_text()
        (copy / "guest.py").write_text(text.replace("PrivateNetwork=yes\n", ""))
        job, args = self.arguments("touch", "ran")
        code, reply = worker(*args, program=copy / WORKER.name)
        self.assertEqual((code, reply["recoverable"]), (1, False), reply)
        self.assertIn("network", reply["error"])
        self.assertEqual(worker("recover", job)[0], 1)

    def test_refuses_an_image_that_changed_after_setup(self):
        config = Path(HOME, "lima/image-default/lima.yaml")
        original = config.read_text()
        state = self.root / "state"
        shutil.copytree(Path(HOME, "images"), state / "images")
        state.chmod(0o700)
        (state / "lima/image-default").mkdir(parents=True)
        for path in Path(HOME, "lima/image-default").iterdir():
            subprocess.run(["cp", "-cp", path, state / "lima/image-default"], check=True)
        own = {"ETRA_WORKER_HOME": str(state)}
        self.assertTrue(worker("status", **own)[1]["ready"])
        changed = state / "lima/image-default/lima.yaml"
        changed.chmod(0o600)
        changed.write_text(original.replace('"mounts": []', '"mounts": [{"location": "~"}]'))
        self.assertNotEqual(changed.read_text(), original)
        self.assertFalse(worker("status", **own)[1]["ready"])
        code, reply = worker(*self.arguments("true")[1], **own)
        self.assertEqual((code, reply["recoverable"]), (1, False))
        self.assertIn("changed", reply["error"])
        self.assertEqual(len(self.open("list")["drafts"]), 1)

    def test_refuses_an_unknown_image_without_changing_the_project(self):
        _, args = self.arguments("true", options=["--image", "absent"])
        code, reply = worker(*args)
        self.assertEqual((code, reply["recoverable"]), (1, False))
        self.assertEqual(len(self.open("list")["drafts"]), 1)


if __name__ == "__main__":
    unittest.main()
