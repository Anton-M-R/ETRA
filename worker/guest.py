"""Guest supervisor and the tree transfer that both sides share.

The host passes this file to `python3 -I -c` as root inside the VM. The host also
imports it for `send` and `receive`. The guest end of a transfer is untrusted.
"""

import base64
import errno
import json
import os
import pwd
import stat
import subprocess
import sys
import time

HEADER_LIMIT = 32768
CHUNK = 1 << 20
LOG_TAIL = 1 << 20

VOLUME = "/srv/etra"  # Worker-writable space. Its size is the storage limit.
STATE = "/var/lib/etra"  # Only root can read this.
RESULT = STATE + "/result.json"
STOPPED = STATE + "/stopped"
UNIT = "etra-job.service"
USER = "etra-worker"


class TransferError(Exception):
    pass


def send(root, out):
    """Write a tree as JSON headers and file bytes. Never follow a link."""

    def emit(**header):
        out.write(json.dumps(header).encode() + b"\n")

    pending = [""]
    while pending:
        directory = pending.pop()
        try:
            names = sorted(os.listdir(os.path.join(root, directory)))
        except OSError as e:
            emit(path=directory, omitted=e.strerror)
            continue
        for name in names:
            path = os.path.join(directory, name)
            try:
                name.encode()
            except UnicodeEncodeError:
                emit(path=ascii(path), omitted="name is not UTF-8")
                continue
            if "\\" in name:
                emit(path=path, omitted="name contains a backslash")
                continue
            try:
                info = os.lstat(os.path.join(root, path))
                if stat.S_ISDIR(info.st_mode):
                    emit(path=path, kind="directory")
                    pending.append(path)
                    continue
                if not stat.S_ISREG(info.st_mode):
                    link = stat.S_ISLNK(info.st_mode)
                    emit(path=path, omitted="symlink" if link else "special file")
                    continue
                flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
                source = open(os.open(os.path.join(root, path), flags), "rb")
            except OSError as e:
                emit(path=path, omitted=e.strerror)
                continue
            with source:
                info = os.fstat(source.fileno())
                emit(path=path, kind="file", size=info.st_size, execute=info.st_mode & 0o111)
                copy(source, out, info.st_size)
    emit(end=True)
    out.flush()


def copy(source, out, size):
    while size:
        data = source.read(min(size, CHUNK))
        if not data:
            raise TransferError("unexpected end of data")
        if out:
            out.write(data)
        size -= len(data)


def valid_path(path):
    if not isinstance(path, str) or "\\" in path or "\0" in path:
        return False
    try:
        path.encode()
    except UnicodeEncodeError:
        return False
    return all(part not in ("", ".", "..") for part in path.split("/"))


def receive(stream, dest, max_bytes, max_entries):
    """Build a tree from an untrusted stream. Return the entries that are absent.

    `dest` must be an empty directory that no other process writes to. This function
    creates only directories and new regular files, so no link can redirect a path.
    """
    directories, rejected, omitted = {""}, set(), []
    for _ in range(max_entries + 1):
        line = stream.readline(HEADER_LIMIT)
        try:
            header = json.loads(line) if line.endswith(b"\n") else None
        except (ValueError, RecursionError):
            header = None
        if not isinstance(header, dict):
            raise TransferError("invalid or incomplete transfer")
        if header.get("end") is True:
            return omitted
        path, kind = header.get("path"), header.get("kind")
        if "omitted" in header:
            omitted.append({"path": str(path), "reason": str(header["omitted"])[:200]})
            continue
        if not valid_path(path) or kind not in ("directory", "file"):
            raise TransferError("unsafe entry in transfer")
        parent = path.rpartition("/")[0]
        if parent not in directories and parent not in rejected:
            raise TransferError("entry without a parent directory")
        size, execute = header.get("size", 0), header.get("execute", 0)
        if type(size) is not int or type(execute) is not int or size < 0 or execute & ~0o111:
            raise TransferError("unsafe entry in transfer")
        if size > max_bytes:
            raise TransferError("transfer exceeds the byte limit")
        max_bytes -= size
        out = reason = None
        target = os.path.join(dest, path)
        if parent in rejected:
            reason = "parent directory omitted"
        else:
            try:
                if kind == "directory":
                    os.mkdir(target, 0o700)
                else:
                    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
                    out = open(os.open(target, flags, 0o600), "wb")
            except OSError as e:
                if e.errno not in (errno.EEXIST, errno.ENAMETOOLONG, errno.EILSEQ):
                    raise
                reason = "name cannot be stored: " + e.strerror
        if reason:
            omitted.append({"path": path, "reason": reason})
        if kind == "directory":
            # A path that was accepted before stays accepted.
            if not reason:
                directories.add(path)
            elif path not in directories:
                rejected.add(path)
            continue
        if out:
            with out:
                copy(stream, out, size)
                os.fchmod(out.fileno(), 0o600 | execute)
        else:
            copy(stream, None, size)
    raise TransferError("transfer exceeds the entry limit")


# The remaining code runs only inside the VM.

# Runs in the sandbox before the command. README.md lists these checks.
CHECK = r"""
import ctypes, os, socket
status = dict(l.split(":", 1) for l in open("/proc/self/status") if ":" in l)
assert os.getuid() != 0 and os.getgroups() in ([], [os.getgid()]), "identity"
for name in ("CapInh", "CapPrm", "CapEff", "CapBnd", "CapAmb"):
    assert int(status[name], 16) == 0, name
assert status["NoNewPrivs"].strip() == "1", "no_new_privs"
assert status["Seccomp"].strip() == "2", "seccomp"
interfaces = [l.split(":")[0].strip() for l in open("/proc/net/dev") if ":" in l]
assert interfaces == ["lo"], "network"
for family in (socket.AF_VSOCK, socket.AF_NETLINK, socket.AF_PACKET):
    try:
        socket.socket(family, socket.SOCK_RAW if family != socket.AF_VSOCK else socket.SOCK_STREAM)
    except OSError:
        continue
    raise AssertionError("socket family")
for path in ("/mnt", "/home", "/root", "/var/lib/etra"):
    try:
        assert not os.listdir(path), path
    except PermissionError:
        pass
assert not os.listdir("/run"), "/run"
for path in ("/", "/usr", "/etc", "/var"):
    assert os.statvfs(path).f_flag & os.ST_RDONLY, path + " is writable"
assert os.statvfs(".").f_flag & os.ST_NOSUID, "workspace allows setuid"
libc = ctypes.CDLL(None)
for namespace in (0x10000000, 0x20000, 0x40000000):  # user, mount, network
    assert libc.unshare(namespace) == -1, "new namespace"
group = "/sys/fs/cgroup" + open("/proc/self/cgroup").read().strip().split("::")[1]
read = lambda name: open(f"{group}/{name}").read().strip()
assert read("memory.max") != "max" and read("pids.max") != "max", "memory or process limit"
assert read("memory.swap.max") == "0", "swap limit"
"""

# systemd kills the whole job before it runs this as root.
RECORD = r"""
import json, os
keys = ("SERVICE_RESULT", "EXIT_CODE", "EXIT_STATUS")
with open("/var/lib/etra/result.tmp", "w") as f:
    json.dump({k: os.environ.get(k) for k in keys}, f)
    f.flush()
    os.fsync(f.fileno())
os.rename("/var/lib/etra/result.tmp", "/var/lib/etra/result.json")
os.sync()
"""

SANDBOX = f"""
Type=exec
User={USER}
Group={USER}
WorkingDirectory={VOLUME}/work
Environment=HOME={VOLUME}/home TMPDIR=/tmp LANG=C.UTF-8
StandardInput=null
StandardOutput=append:{VOLUME}/log/stdout
StandardError=append:{VOLUME}/log/stderr
ExecStartPre=/usr/bin/python3 -I {VOLUME}/check.py
ExecStopPost=+/usr/bin/python3 -I {STATE}/record.py
TimeoutStopSec=10
OOMPolicy=kill
MemorySwapMax=0
TasksMax=1024
LimitCORE=0
UMask=0077
NoNewPrivileges=yes
CapabilityBoundingSet=
PrivateNetwork=yes
PrivateDevices=yes
PrivateIPC=yes
PrivateUsers=yes
ProtectSystem=strict
ProtectHome=yes
ProtectProc=invisible
ProtectClock=yes
ProtectHostname=yes
ProtectKernelLogs=yes
ProtectKernelModules=yes
ProtectKernelTunables=yes
ProtectControlGroups=yes
ReadWritePaths={VOLUME}/work {VOLUME}/home
BindPaths={VOLUME}/tmp:/tmp {VOLUME}/tmp:/var/tmp
TemporaryFileSystem=/run:ro
InaccessiblePaths=/mnt {STATE}
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
KeyringMode=private
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM
""".strip().splitlines()

FIREWALL = """
flush ruleset
table inet etra {
  chain input { type filter hook input priority 0; policy drop; iif lo accept; }
  chain forward { type filter hook forward priority 0; policy drop; }
  chain output { type filter hook output priority 0; policy drop; oif lo accept; }
}
"""


def run(*command, **kwargs):
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, **kwargs).stdout


def write(path, text, mode):
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, mode)


def image(script):
    """Prepare a tool image. This is the only operation with network access."""
    timers = ["apt-daily.timer", "apt-daily-upgrade.timer", "unattended-upgrades.service"]
    run("systemctl", "mask", "--now", *timers)
    run("useradd", "--system", "--user-group", "--shell", "/usr/sbin/nologin", USER)
    if script:
        write("/root/provision", script, 0o700)
        env = {"PATH": os.environ["PATH"], "HOME": "/root", "DEBIAN_FRONTEND": "noninteractive"}
        subprocess.run(["/root/provision"], check=True, stdout=sys.stderr, env=env, cwd="/root")
    return {"packages": run("dpkg-query", "-W")}


def prepare(workspace_bytes):
    with open("/proc/mounts") as f:
        shared = {"virtiofs", "9p", "fuse.sshfs"} & {line.split()[2] for line in f}
    if shared:
        raise RuntimeError("the VM has a shared host mount")
    run("nft", "-f", "-", input=FIREWALL)
    os.mkdir(STATE, 0o700)
    disk = STATE + "/volume"
    run("fallocate", "-l", str(workspace_bytes), disk)
    run("mkfs.ext4", "-q", "-m", "0", disk)
    mount()
    account = pwd.getpwnam(USER)
    for name in ("work", "home", "tmp"):
        os.mkdir(f"{VOLUME}/{name}", 0o700)
        os.chown(f"{VOLUME}/{name}", account.pw_uid, account.pw_gid)
    os.mkdir(VOLUME + "/log", 0o700)
    write(VOLUME + "/check.py", CHECK, 0o444)
    write(STATE + "/record.py", RECORD, 0o400)
    return {}


def mount():
    if not os.path.ismount(VOLUME):
        os.makedirs(VOLUME, exist_ok=True)
        run("mount", "-o", "loop,nosuid,nodev", STATE + "/volume", VOLUME)


def put():
    omitted = receive(sys.stdin.buffer, VOLUME + "/work", 1 << 62, 1 << 62)
    if omitted:
        raise RuntimeError(f"cannot store input: {omitted[0]}")
    run("chown", "-R", f"{USER}:{USER}", VOLUME + "/work")
    run("sync")
    return {}


def start(argv, script, seconds, memory_bytes):
    if script is not None:
        write(VOLUME + "/script", script, 0o555)
        argv = [VOLUME + "/script", *argv]
    properties = [f"--property={p}" for p in SANDBOX]
    properties += [f"--property=RuntimeMaxSec={seconds}", f"--property=MemoryMax={memory_bytes}"]
    options = ["--quiet", "--no-block", "--collect", "--expand-environment=no", "--unit=" + UNIT]
    # env gives the usual 127 for a missing command instead of a launch error.
    run("systemd-run", *options, *properties, "--", "/usr/bin/env", "--", *argv)
    deadline = time.monotonic() + 60
    while not active() and not result():
        if time.monotonic() > deadline:
            raise RuntimeError("systemd did not start the job")
        time.sleep(0.05)
    return {}


def result():
    try:
        with open(RESULT) as f:
            return json.load(f)
    except FileNotFoundError:
        return None


def active():
    state = run("systemctl", "show", "--property=ActiveState", "--value", UNIT).strip()
    return state not in ("inactive", "failed")


def wait(seconds):
    """`start` saw the unit active, so an inactive unit has ended or the VM restarted."""
    deadline = time.monotonic() + seconds
    while active():
        if time.monotonic() > deadline:
            return {"done": False}
        time.sleep(0.1)
    return {"done": True}


def stop():
    """End the job and report how it ended. A repeat gives the same answer."""
    if active():
        write(STOPPED, "", 0o400)
        run("systemctl", "stop", UNIT)
    left = subprocess.run(["pgrep", "-u", USER], check=False, stdout=subprocess.PIPE).returncode
    if active() or left != 1:
        raise RuntimeError("job processes are still running")
    mount()
    os.sync()  # The host can stop the VM after this reply.
    logs = {}
    for name in ("stdout", "stderr"):
        try:
            with open(f"{VOLUME}/log/{name}", "rb") as f:
                size = f.seek(0, os.SEEK_END)
                f.seek(max(0, size - LOG_TAIL))
                logs[name] = {"bytes": size, "tail": base64.b64encode(f.read()).decode()}
        except FileNotFoundError:
            logs[name] = {"bytes": 0, "tail": ""}
    return {"stopped": os.path.exists(STOPPED), "result": result(), "logs": logs}


def main():
    operation = sys.argv[1]
    if operation == "get":
        send(VOLUME + "/work", sys.stdout.buffer)
        return
    if operation == "put":
        reply = put()
    else:
        operations = {f.__name__: f for f in (image, prepare, start, wait, stop)}
        reply = operations[operation](**json.load(sys.stdin))
    json.dump(reply, sys.stdout)


if __name__ == "__main__":
    main()
