"""One protocol for command-line clients and agents."""

import argparse
import json
import sys
from pathlib import Path

from .checks import check
from .common import Error, load, source_path
from .electronics import position, screen
from .graph import Graph, differences, review
from .kicad import positions
from .repository import history
from .store import Store, init


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise Error(message, "usage")


def parser():
    cli = Parser(prog="engtrace", description="Trace engineering work in a project directory.")
    cli.add_argument("--root", type=Path, default=Path.cwd(), help="project root (default: cwd)")
    sub = cli.add_subparsers(dest="command", required=True)
    p = sub.add_parser("init", help="start an empty register without adopting existing files")
    p.add_argument("--name", required=True)
    p.add_argument("--control", action="append", required=True, metavar="GLOB")
    p = sub.add_parser("kicad", help="read a project-relative KiCad XML netlist")
    p.add_argument("file")
    p = sub.add_parser("fit", help="screen a candidate interval against one position")
    p.add_argument("key", metavar="SCHEMATIC:REF")
    p.add_argument("--nominal", required=True)
    p.add_argument("--unit", required=True)
    p.add_argument("--tolerance", required=True)
    sub.add_parser("list", help="list current revisions")
    for name, help_text in (
        ("show", "read a record"),
        ("edit", "export an editable specification"),
    ):
        p = sub.add_parser(name, help=help_text)
        p.add_argument("key", metavar="ID[@REV]")
    p = sub.add_parser("save", help="append a record from a JSON file or stdin (-)")
    p.add_argument("file")
    p.add_argument("--reviewed-by", metavar="NAME", help="record an explicit review")
    for name, help_text in (
        ("why", "trace upstream reasons"),
        ("impact", "find downstream work"),
        ("history", "list all revisions of an ID"),
    ):
        p = sub.add_parser(name, help=help_text)
        p.add_argument("key")
        if name != "history":
            p.add_argument("--config", help="use selected revisions and decisions")
    p = sub.add_parser("graph", help="export the dependency graph")
    p.add_argument("key", nargs="?")
    p.add_argument("--config", help="use selected revisions and decisions")
    p = sub.add_parser("diff", help="compare two revisions")
    p.add_argument("before")
    p.add_argument("after")
    p = sub.add_parser("review", help="inspect open engineering judgments")
    p.add_argument("config")
    p = sub.add_parser("matrix", help="show evidence for the selected requirements")
    p.add_argument("config")
    p = sub.add_parser("check", help="inspect current coverage and review needs")
    p.add_argument("--config", help="apply the full configuration gate")
    p.add_argument("--base", help="compare immutable history and policy to a trusted Git commit")
    return cli


def run(args):
    root = args.root.resolve()
    if args.command == "init":
        return init(root, args.name, args.control), []
    if args.command == "kicad":
        return positions(source_path(root, args.file).read_bytes()), []
    store = Store(root)
    if args.command == "fit":
        role = position(Graph(store), args.key)
        result = screen(role, args.nominal, args.unit, args.tolerance)
        return result, [] if result["within_limits"] else [
            {"code": "range", "message": "Tolerance interval exceeds the allowed range"}
        ]
    if args.command == "list":
        return store.head_pins(), []
    if args.command in ("show", "edit"):
        record = store.records[store.resolve(args.key)]
        if args.command == "edit":
            return {**record["spec"], "base": record["pin"]}, []
        return record, []
    if args.command == "save":
        raw = sys.stdin.buffer.read() if args.file == "-" else Path(args.file).read_bytes()
        return store.save(load(raw), args.reviewed_by), []
    if args.command in ("why", "impact", "graph"):
        return Graph(store, args.config).query(args.command, args.key), []
    if args.command == "review":
        return review(store, args.config), []
    if args.command == "history":
        key = store.resolve(args.key).split("@")[0]
        return [store.records[f"{key}@{rev}"] for rev in range(1, store.heads[key] + 1)], []
    if args.command == "diff":
        return differences(store, args.before, args.after), []
    data, diagnostics = check(store, args.config)
    if args.command == "matrix":
        return data["matrix"], []
    if args.base:
        diagnostics.extend(history(store, args.base))
    return data, diagnostics


def main():
    try:
        data, diagnostics = run(parser().parse_args())
        code = int(bool(diagnostics))
    except (ValueError, OSError, RecursionError) as exc:
        data = None
        diagnostics = [{"code": getattr(exc, "code", "invalid"), "message": str(exc)}]
        code = 2
    print(
        json.dumps(
            {"format": 1, "ok": not code, "data": data, "diagnostics": diagnostics},
            indent=2,
            sort_keys=True,
        )
    )
    return code
