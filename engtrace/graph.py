"""Exact-revision graph and queries. Edges point from work to its inputs."""

from collections import defaultdict

from .common import require, split_pin
from .electronics import position, references
from .model import QUESTIONS, links
from .sources import effective


def walk(edges, seeds):
    found = set()
    todo = list(seeds)
    while todo:
        key = todo.pop()
        if key not in found:
            found.add(key)
            todo.extend(edges.get(key, ()))
    return found


class Graph:
    def __init__(self, store, config=None):
        self.store = store
        self.specs = {pin: effective(rec) for pin, rec in store.records.items()}
        self.config = store.resolve(config) if config else None
        variant = self.specs[self.config].get("variant") if self.config else None
        self.up = {pin: list(links(spec, variant)) for pin, spec in self.specs.items()}
        if self.config:
            selected = self.specs[self.config]
            require(selected["kind"] == "configuration", f"Not a configuration: {config}")
            for item in selected.get("compatibility", []):
                decision = self.specs[item]
                board = decision["board"]
                self.up[board] = [
                    ("compatible", decision["replacement"])
                    if target == decision["previous"]
                    else (rel, target)
                    for rel, target in self.up[board]
                ]
        self.inputs = {pin: {target for _, target in edges} for pin, edges in self.up.items()}
        self.consumers = defaultdict(set)
        self.reviewed = {}
        for pin, targets in self.inputs.items():
            for target in targets:
                self.consumers[target].add(pin)
            if store.records[pin]["state"] == "reviewed":
                key, rev = split_pin(pin)
                self.reviewed[key] = max(rev, self.reviewed.get(key, 0))

    def resolve(self, key):
        if not self.config or key in self.store.records:
            return self.store.resolve(key)
        matches = [p for p in walk(self.inputs, [self.config]) if self.specs[p]["id"] == key]
        require(len(matches) == 1, f"Expected one revision of {key} in {self.config}", "unknown")
        return matches[0]

    def latest(self, pin):
        key, rev = split_pin(pin)
        return f"{key}@{max(rev, self.reviewed.get(key, 0))}"

    def node(self, pin):
        spec = self.specs[pin]
        info = {
            k: spec[k]
            for k in (
                "kind",
                "title",
                "reason",
                "criterion",
                "origin",
                "conditions",
                "open",
                "choice",
                "options",
                "assessment",
                "goal",
                "constraints",
                "reopen",
                "previous",
                "replacement",
                "board",
            )
            if k in spec
        }
        return {"pin": pin, "state": self.store.records[pin]["state"], **info}

    def coupled(self, pins):
        peers = set()
        for pin in pins:
            if self.specs[pin]["kind"] != "position":
                continue
            for owner in self.consumers[pin]:
                if self.specs[owner]["kind"] == "schematic":
                    roles = references(self, owner)
                    for ref, target in roles.items():
                        if ref in self.specs[pin].get("coupled", []) or self.specs[pin].get(
                            "ref"
                        ) in self.specs[target].get("coupled", []):
                            peers.add(target)
        return peers

    def query(self, command, key=None):
        if key and ":" in key:
            role = position(self, key)
            return {**self.query(command, role["pin"]), "position": role}
        if (
            command != "impact"
            and key
            and not self.config
            and self.specs[self.store.resolve(key)]["kind"] == "configuration"
        ):
            return Graph(self.store, key).query(command, key)
        heads = [self.config] if self.config else self.store.head_pins()
        active = walk(self.inputs, heads)
        if command == "impact":
            if key in self.store.records:
                seeds = {key}
            elif key in self.store.heads:
                seeds = {p for p in active if self.specs[p]["id"] == key}
            else:
                seeds = {p for p in active if key in self.store.records[p]["hashes"]}
                require(seeds, f"No record or source matches {key!r}", "unknown")
            consumers = walk(self.consumers, seeds) & active
            pins = ((consumers | walk(self.consumers, self.coupled(consumers))) & active) | seeds
        else:
            seeds = [self.resolve(key)] if key else heads
            pins = walk(self.inputs, seeds)
            if command == "why":
                for part in seeds:
                    if self.specs[part]["kind"] == "part":
                        for parent in self.consumers[part] & active:
                            if self.specs[parent]["kind"] == "bom":
                                pins.add(parent)
                                pins.update(walk(self.inputs, self.specs[parent]["uses"]))
            if self.config:
                require(pins <= active, f"{key} is outside {self.config}")
                for decision in self.specs[self.config].get("decisions", []):
                    if self.specs[decision]["choice"] in pins:
                        pins.add(decision)
        return {
            "nodes": [self.node(p) for p in sorted(pins)],
            "edges": [
                {"from": p, "relation": rel, "to": target}
                for p in sorted(pins)
                for rel, target in sorted(self.up[p])
                if target in pins
            ],
        }


def review(store, config):
    graph = Graph(store, config)
    pins = walk(graph.inputs, [graph.config])
    return {
        "questions": QUESTIONS,
        "exclude": graph.specs[graph.config].get("exclude", {}),
        "objectives": [graph.node(p) for p in sorted(pins) if "goal" in graph.specs[p]],
        "necessity_verified": False,
        "decisions": [
            graph.node(pin)
            for pin in sorted(pins)
            if graph.specs[pin]["kind"] in {"decision", "compatibility"}
        ],
        "requirements": [
            graph.node(pin)
            for pin in sorted(pins)
            if graph.specs[pin]["kind"]
            in {"need", "function", "constraint", "quality", "assumption", "preference"}
        ],
    }


def differences(store, before, after):
    changes = {}
    a = store.records[store.resolve(before)]
    b = store.records[store.resolve(after)]
    require(a["spec"]["id"] == b["spec"]["id"], "Compare revisions of one ID")
    for section in ("spec", "hashes", "snapshot"):
        for key in a.get(section, {}).keys() | b.get(section, {}).keys():
            old, new = a.get(section, {}).get(key), b.get(section, {}).get(key)
            if old != new:
                label = key if section != "hashes" else f"source:{key}"
                changes[label] = {"before": old, "after": new}
    for key in ("state", "reviewer"):
        if a[key] != b[key]:
            changes[key] = {"before": a[key], "after": b[key]}
    return changes
