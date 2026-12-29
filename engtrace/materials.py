"""Purchased parts, quantities, dated estimates and physical observations."""

import re
from decimal import Decimal

from .common import array, fields, require, split_pin, string, strings

MATERIALS = {
    "part": {"sku", "unit_cost", "currency", "pack"},
    "bom": {"lines", "variants", "omit"},
    "stock": {"items"},
    "build": {"serial", "configuration", "items"},
}
NEEDED = {
    "part": {"sku"},
    "bom": {"uses", "lines"},
    "stock": {"items", "origin"},
    "build": {"serial", "items", "configuration", "origin"},
}


def interval(value, *, cost=False):
    bounds = value if isinstance(value, list) else [value, value]
    require(len(bounds) == 2, "A range needs two endpoints")
    if cost:
        for x in bounds:
            require(
                re.fullmatch(r"[0-9]{1,14}(?:\.[0-9]{1,12})?", string(x, "unit_cost")),
                "Use a nonnegative decimal string for each unit cost",
            )
        bounds = [Decimal(x) for x in bounds]
    else:
        require(all(type(x) is int and x > 0 for x in bounds), "Use positive integer quantities")
    require(bounds[0] <= bounds[1], "Inverted range")
    return bounds


def included(line, variant):
    return not variant or variant in line.get("variants", [variant])


def material_links(spec, variant):
    for line in spec.get("lines", []):
        if included(line, variant):
            yield "contains", line["item"]
            if "position" in line:
                yield "places", line["position"].partition(":")[0]
    for entry in spec.get("omit", []):
        yield "places", entry["position"].partition(":")[0]
    for row in spec.get("items", []):
        yield "observed", row["item"]


def placement(value):
    pin, _, ref = string(value, "position").partition(":")
    split_pin(pin)
    string(ref, "reference")


def validate_material(spec):
    kind = spec["kind"]
    if kind == "part":
        string(spec["sku"], "sku")
        pack = spec.get("pack", 1)
        require(type(pack) is int and pack > 0, "Invalid pack size")
        if "unit_cost" in spec:
            interval(spec["unit_cost"], cost=True)
            require(
                re.fullmatch("[A-Z]{3}", string(spec.get("currency"), "currency")),
                "Use a three-letter currency code",
            )
            string(spec.get("origin"), "price origin")
    if kind == "bom":
        variants = strings(spec.get("variants", []), "variants")
        slots = set()
        for row in array(spec["lines"], "lines", nonempty=True):
            fields(
                row,
                {"item", "qty", "slot", "position", "variants", "role", "alternatives"},
                {"item", "slot"},
                "line",
            )
            split_pin(row["item"])
            slot = string(row["slot"], "slot")
            require("/" not in slot and slot not in slots, f"Invalid or duplicate slot: {slot}")
            slots.add(slot)
            interval(row.get("qty", 1))
            if "variants" in row:
                allowed = strings(row["variants"], "line variants", nonempty=True)
                require(set(allowed) <= set(variants), f"Undeclared variant at {slot}")
            if "role" in row:
                string(row["role"], "role")
            if "position" in row:
                placement(row["position"])
                require(row.get("qty", 1) == 1, "Use a board quantity for repeated positions")
            for pin in strings(row.get("alternatives", []), "alternatives"):
                split_pin(pin)
                require(pin != row["item"], "An alternative cannot be the selected item")
        for entry in array(spec.get("omit", []), "omit"):
            fields(entry, {"position", "reason"}, {"position", "reason"}, "omission")
            placement(entry["position"])
            string(entry["reason"], "reason")
    if kind in {"stock", "build"}:
        require("uses" not in spec, "Physical observations use items")
        if kind == "build":
            string(spec["serial"], "serial")
            split_pin(spec["configuration"])
        paths = set()
        for entry in array(spec["items"], "items", nonempty=True):
            allowed = {"item", "qty", "lot", "note"}
            if kind == "build":
                allowed.add("path")
            fields(entry, allowed, {"item", "qty"}, "observation")
            split_pin(entry["item"])
            require(type(entry["qty"]) is int and entry["qty"] > 0, "Invalid observed quantity")
            for key in ("lot", "note"):
                if key in entry:
                    string(entry[key], key)
            if kind == "build":
                path = string(entry.get("path"), "path")
                require(path not in paths, f"Duplicate built path: {path}")
                paths.add(path)
