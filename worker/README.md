# ETRA protected worker 0.2.0

`etra_worker.py` runs one command against a new copy of an exact `etrad` checkpoint. The command runs in a new Linux VM. The worker saves the complete resulting tree as a new proposal, including after a failure, a timeout or an interruption.

There are two parts with different authority:

- **The protected command** runs in the VM. It has only the files of the checkpoint and an optional script.
- **The launcher**, `etra_worker.py`, runs on the host with your full authority. It opens the store, sends the entire checkpoint and script to the VM, and records drafts. It does not check grants, read scopes or approvals. Give it to a trusted broker or to the owner, never to an agent.

It needs macOS on Apple silicon, Python, Lima 2.x and `etrad`. Use Python 3.11 or later, which the full ETRA toolset requires. The worker alone also runs with the macOS system Python 3.9. It uses only the Python standard library. There is no unprotected mode. If a required part is missing, the command fails.

## Quick start

```sh
export ETRAD_BIN=/absolute/path/to/etrad
worker/etra_worker.py setup
worker/etra_worker.py status
worker/etra_worker.py run STORE CHECKPOINT my-proposal -- python3 simulate.py --flow 0.75
```

In an unpacked release archive, omit `ETRAD_BIN`. The worker then uses `../etrad`, relative to its own directory. If you set `ETRAD_BIN`, it must be an absolute path. The worker never searches `PATH` for `etrad`.

## Required setup

1. Install Lima 2.x, for example with `brew install lima`. The worker looks for `limactl` on `PATH`, then in `/opt/homebrew/bin` and `/usr/local/bin`.
2. Run `setup` once with a network connection. It downloads a pinned Ubuntu 26.04 image of about 1 GB and checks its SHA-256. Later jobs work offline.
3. Check that `status` returns `"ready":true`.

The state is in `~/.etra-worker`. Set `ETRA_WORKER_HOME` to move it. Keep the path short, because Lima puts Unix sockets below it. The worker uses a private `LIMA_HOME` there and does not touch other Lima VMs. Lima keeps downloads in `~/Library/Caches/lima`.

At most two VMs run at the same time. Set `ETRA_WORKER_MAX_JOBS` to change this. An abandoned VM and an image build also count. If there is no capacity, `run`, `recover` and a new `setup` fail and name what uses it. You can always recover a job whose VM still runs. Each job reserves its full `--memory-mib`.

## Tool images

The default image has Python 3 without numerical packages. To add tools, supply a provision script that starts with `#!`. The script runs as root in the VM with network access. It never sees project files. Review it as you review any installer.

```sh
worker/etra_worker.py setup --image engineering --provision worker/images/engineering.sh
worker/etra_worker.py run STORE CHECKPOINT board-check --image engineering -- \
    kicad-cli pcb drc -o drc.rpt board.kicad_pcb
```

We validated `engineering.sh` on 31 December 2026 with Lima 2.2.1 on macOS 26. It installed KiCad 10.0.9, CadQuery 2.8.0 (as `cad-python`), NumPy 2.3.5 and SciPy 1.16.3. One offline job created a small synthetic board, ran DRC, exported STEP, read it back in CadQuery and solved an equation with SciPy. This does not qualify the tools for your design files. Check an actual open, export and import of a representative file first.

A custom simulation can live in the checkpoint, or you can send it with `--script`. Make one image for each trial that needs other tools. Each result names the image ID. `images/NAME.packages` lists its Debian packages and `images/NAME.log` has the build output. Provision scripts use live repositories, so a second build can differ. Do not use `--replace` if you must repeat old results.

## Commands

| Command | Effect |
| --- | --- |
| `setup [--image NAME] [--provision FILE] [--replace]` | Build a stopped tool image. An identical repeat returns the existing image. |
| `status` | List the usable images and the jobs. `ready` is true if `run` can work with a listed image. `problems` also names unusable images. |
| `run STORE CHECKPOINT PROPOSAL [options] [-- ARG...]` | Run a command, or `--script FILE` with optional arguments. `PROPOSAL` must be new. |
| `recover JOB [--collect-mib N] [--proposal NAME] [--accept-omissions]` | Stop an abandoned job, save its files and delete its VM. A repeat returns the saved result. |
| `discard JOB` | Delete the VM and the local record of a job. This loses any files that were not captured. |
| `remove-image NAME` | Delete a tool image. |

The `run` options are `--image`, `--job`, `--seconds`, `--cpus`, `--memory-mib`, `--workspace-mib` and `--script`. See `run --help` for the defaults.

## Machine interface

Stdout has exactly one JSON object. Stderr has progress as one JSON object per line, for example `{"event":"started","job":"..."}`. Supply `--job ID` (lowercase letters, digits and hyphens, at most 24 characters) so that the caller knows the ID before the launch.

| Exit code | Meaning |
| --- | --- |
| 0 | The operation finished. For `run` and `recover`, a draft was captured. **Read `status` for the result of the command itself.** |
| 1 | `{"ok":false,"error":"...","job":"...","recoverable":true}`. If `recoverable` is true, the worker kept the VM disk. Read `error`, then call `recover`. |
| 2 | Invalid arguments. There is no JSON object. |

A successful `run` or `recover` returns:

```json
{
  "protocol": 1, "ok": true, "job": "9f0c...", "status": "exited", "exit_code": 3, "signal": null,
  "project": "...", "base": "...", "proposal": "my-proposal", "branch": "...", "checkpoint": "...",
  "manifest": "...", "complete": true, "omitted_count": 0, "omitted": [],
  "logs": {"stdout": {"path": "...", "bytes": 12, "truncated": false}, "stderr": {}},
  "image": {}, "limits": {}, "command": {}, "seconds": 1.4
}
```

- `status` is `exited`, `signaled`, `timeout`, `out_of_memory` or `interrupted`. Only `exited` with `exit_code` 0 is a normal end.
- `checkpoint` is the captured draft. `branch` is the unchanged starting point on the new proposal.
- `complete` is true, except after `--accept-omissions`.
- The worker keeps the last 1 MiB of each log on the host. Treat logs and captured files as untrusted data.

## Incomplete results and conflicts

`etrad` treats an absent file as a deletion. Therefore the worker does not capture a tree that has entries it cannot represent, such as symlinks. The reply has `"ok":false,"recoverable":true` with these fields: `status`, `exit_code`, `signal`, `logs`, `complete`, `omitted_count`, `omitted` (path and reason, at most 100) and `files`. `files` is a host directory with the entries that the worker could copy. The full list is in `omitted.json` beside it. The VM stays on disk.

- To correct the result, run again with a command that writes regular files.
- To record it as it is, call `recover JOB --accept-omissions`. **This deletes the VM and the omitted entries.** The project history does not record the omissions. Only the reply and the job record do.

The other recoverable errors:

- **The proposal has other changes.** Someone added a draft to the proposal during the job. Call `recover JOB --proposal NEW-NAME`. Repeat the same command if it fails. The new proposal starts from the original base. The other draft does not change.
- **The transfer exceeds the byte limit.** Call `recover JOB --collect-mib N` with a higher limit.

## Interruption and handoff

Send SIGINT or SIGTERM to the `run` process to interrupt a job. It stops the command, captures the files and returns `interrupted`. If the signal arrives before the command starts, the command never runs, and the reply is an error with `"recoverable":false`. The new proposal can then exist without a result, so use another name for the next attempt. If the `run` process itself dies, `status` shows `needs_recovery` for that job.

To continue, a successor calls `run` with the returned `checkpoint` and a new proposal name. It gets a new VM.

## Protection

Each job uses a new clone of the image, and the worker deletes the clone after the capture. Files enter and leave as a byte stream over vsock. There is no shared mount, forwarded port, SSH agent or host environment.

Inside the VM the command runs as an unprivileged account in a systemd sandbox. `SANDBOX` in `guest.py` has the full configuration. A firewall drops all VM network traffic other than loopback and vsock.

Before each command, a check runs in the same sandbox. The command does not start unless the check confirms all of these:

- an unprivileged account with no extra groups, no capabilities and `no_new_privs`
- an active system call filter that blocks vsock, netlink and packet sockets, and new user, mount and network namespaces
- a network namespace with only loopback
- no access to the Lima, supervisor, home and `/run` directories
- a read-only system and a workspace without setuid
- limits on memory, swap and process count

Other settings, such as the time limit and the kernel protection options, are configured but not checked at each start. The live tests exercise the time limit.

Before each clone, the launcher checks the platform, and that the image is stopped, has the expected Lima configuration, and has the disk size and modification time that `setup` recorded. It does not hash the image disk.

The host treats the returned stream as hostile. It accepts only new directories and regular files with safe relative paths, within the byte and entry limits. It does not unpack an archive or run anything from the guest.

The VM never receives the store, host credentials or an approval operation. The worker calls `etrad` on the host.

## Limits of this version

- The boundary covers the command only. **An agent that has a host shell can bypass it.** The caller must give an agent no other route to the host.
- A worker that gains root in the guest kernel could remove the firewall and reach the Lima user network. That network includes services on the host loopback address. We did not test exploits.
- `etrad` stores no links, special files or names with a backslash. The host file system usually ignores case, so `A` and `a` collide. All of these make a result incomplete.
- A capture can contain a half-written file if the command was stopped. It proves which bytes existed, not that they are valid.
- The worker captures only at the end. Until then the files exist only on the VM disk. For long work, use several shorter runs and start each from the last checkpoint.
- If the connection to the VM breaks, the launcher reconnects. After five failures, which can take three minutes, it keeps the disk and returns a recoverable error. If the VM itself restarted, the launcher saves the files that reached the disk.
- A Mac that sleeps should pause the VM and the time limit. We did not test this. The maximum for `--seconds` is seven days.
- If the launcher dies, the command continues until its time limit, and the VM keeps its memory until you call `recover`. Nothing does this automatically. The VM uses capacity during that time.
- A run needs free disk space of three times `--workspace-mib` plus 2 GiB. A run can transfer at most 200,000 entries.
- There is no interactive session. Each command costs a new VM boot.

## Checks

```sh
python3 worker/tests/test_transfer.py
python3 worker/tests/test_cli.py
ETRAD_BIN=/absolute/path/to/etrad worker/tests/run_live.sh
```

The first two need no VM. The last one runs real jobs, one at a time with 1 GiB each. Set `ETRA_WORKER_TEST_JOBS` to run more. Arguments select tests by name. It builds and removes its own image unless `ETRA_WORKER_TEST_HOME` names a prepared state directory.
