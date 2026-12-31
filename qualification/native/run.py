#!/usr/bin/python3 -I
"""Run one explicitly selected command on staged files in an assigned worker."""

import argparse
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path


def relative(name):
    path = Path(name)
    if (
        path.is_absolute()
        or not path.parts
        or ".." in path.parts
        or str(path) != name
        or "\\" in name
    ):
        raise argparse.ArgumentTypeError(f"expected a project-relative file: {name}")
    return path


def arguments():
    parser = argparse.ArgumentParser(
        description=__doc__, epilog="End options with -- /absolute/tool ARG..."
    )
    parser.add_argument("name", help="new directory name under reports/")
    parser.add_argument("--input", type=relative, action="append", required=True)
    parser.add_argument("--output", type=relative, action="append", required=True)
    parser.add_argument("--tool", required=True, help="tool name and version")
    parser.add_argument("--method", required=True, help="purpose and analysis method")
    parser.add_argument("--limits", required=True, help="limits of interpretation")
    parser.add_argument("--defaults", default="unknown", help="known tool or model defaults")
    parser.add_argument("--seconds", type=int, default=120)
    parser.add_argument("--kind", choices=("simulation", "build", "export"), default="simulation")
    parser.add_argument("--target", help="build target")
    parser.add_argument("--frame", help="export coordinate system")
    parser.add_argument("--units", help="export units")
    args = sys.argv[1:]
    split = args.index("--") if "--" in args else len(args)
    job = parser.parse_args(args[:split])
    job.argv = args[split + 1 :]
    if not job.argv or not Path(job.argv[0]).is_absolute():
        parser.error("supply -- followed by an absolute tool path and its arguments")
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._-]*", job.name):
        parser.error("use one simple run name")
    if job.seconds < 1:
        parser.error("--seconds must be positive")
    if job.kind == "build" and not job.target:
        parser.error("specify --target for a build")
    if job.kind == "export" and not (job.units and job.frame):
        parser.error("specify --units and --frame for an export")
    if len(set(job.input + job.output)) != len(job.input + job.output):
        parser.error("use distinct input and output paths")
    return job


def digest(path):
    if not path.is_file():
        raise ValueError(f"expected a regular file: {path}")
    sha = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1024 * 1024):
            sha.update(chunk)
    return sha.hexdigest()


def regular(path):
    if path.resolve(strict=True) != path or not path.is_file() or path.stat().st_nlink != 1:
        raise ValueError(f"expected a regular file without links: {path}")
    return path


def copy_file(source, dest):
    regular(source)
    dest.parent.mkdir(parents=True, exist_ok=True)
    with source.open("rb") as src, dest.open("xb") as dst:
        shutil.copyfileobj(src, dst)
    return digest(dest)


def execute(job, scratch, folder, record):
    home = scratch / "home"
    home.mkdir()
    env = {
        "PATH": str(Path(job.argv[0]).parent) + os.pathsep + os.defpath,
        "HOME": str(home),
        "TMPDIR": str(scratch),
        "KICAD_CONFIG_HOME": str(home / "kicad"),
        "LC_ALL": "C",
    }
    system = os.uname()
    record["environment"] = {
        "system": system.sysname,
        "release": system.release,
        "machine": system.machine,
        "variables": env,
    }
    with (folder / "stdout.log").open("xb") as out, (folder / "stderr.log").open("xb") as err:
        try:
            record["settings"]["executable_sha256"] = digest(Path(job.argv[0]))
            with subprocess.Popen(
                job.argv,
                cwd=scratch / "job",
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=err,
                start_new_session=True,
            ) as process:
                try:
                    record["exit_code"] = process.wait(timeout=job.seconds)
                    record["status"] = "exited" if process.returncode == 0 else "failed"
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGKILL)
                    record["status"] = "timeout"
        except (OSError, ValueError) as error:
            record["status"] = "unavailable"
            record["diagnostics"].append(str(error))


def run(job):
    root = Path.cwd()
    folder = root / "reports" / job.name
    if folder.parent.is_symlink():
        raise ValueError("reports must not be a link")
    with tempfile.TemporaryDirectory(prefix="etra-job-") as tmp:
        scratch = Path(tmp).resolve()
        work = scratch / "job"
        inputs = {str(Path("../..") / p): copy_file(root / p, work / p) for p in job.input}
        folder.mkdir(parents=True)
        record = {
            "kind": job.kind,
            "tool": job.tool,
            "method": job.method,
            "limits": job.limits,
            "defaults": job.defaults,
            "inputs": inputs,
            "diagnostics": [],
            "settings": {
                "argv": job.argv,
                "seconds": job.seconds,
                "outputs": list(map(str, job.output)),
            },
        }
        if job.kind == "export":
            record.update(units=job.units, frame=job.frame)
        if job.kind == "build":
            record.update(target=job.target, toolchain=job.tool, dependencies=list(inputs))
        execute(job, scratch, folder, record)
        # Explicit record-relative names prevent fallback to a same-named project file.
        artifacts = {
            f"./{log}": digest(regular(folder / log)) for log in ("stdout.log", "stderr.log")
        }
        for p in job.output:
            try:
                artifacts[f"./files/{p}"] = copy_file(work / p, folder / "files" / p)
            except (ValueError, OSError) as error:
                record["diagnostics"].append(f"output {p}: {error}")
        for p in job.input:
            try:
                pin = inputs[str(Path("../..") / p)]
                if digest(regular(work / p)) != pin or digest(regular(root / p)) != pin:
                    record["diagnostics"].append(f"changed input: {p}")
            except (ValueError, OSError) as error:
                record["diagnostics"].append(f"input {p}: {error}")
        if record["diagnostics"] and record["status"] == "exited":
            record["status"] = "failed"
        record["raw" if job.kind == "simulation" else "outputs"] = artifacts
        path = folder / "run.json"
        with path.open("x") as f:
            json.dump({"schema": "etra.native/1", "records": [record]}, f, indent=2)
            f.write("\n")
        print(json.dumps({"record": str(path.relative_to(root)), "status": record["status"]}))
        return 0 if record["status"] == "exited" else 1


if __name__ == "__main__":
    try:
        sys.exit(run(arguments()))
    except (ValueError, OSError) as failure:
        sys.exit(f"Job not recorded: {failure}")
