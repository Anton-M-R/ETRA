"""Join native positions to their roles. Screen a numeric interval, not a physical part."""

import re
from decimal import Decimal

from .common import Error, array, fields, require, string, strings

SCALE = {"p": -12, "n": -9, "u": -6, "µ": -6, "m": -3, "": 0, "k": 3, "K": 3, "M": 6, "G": 9}


def number(value):
    return type(value) in (float, int)


def quantity(text, *, prefixes=False):
    match = re.fullmatch(
        r"([+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[Ee][+-]?[0-9]{1,3})?)([a-zA-Zµ]?)", str(text)
    )
    require(
        match and match[2] in SCALE and (prefixes or not match[2]),
        f"Unsupported numeric value {text!r}",
    )
    return Decimal(match[1]).scaleb(SCALE[match[2]])


def grouped(group, ref):
    if group.get("coupled") is True:
        return {**group, "coupled": [r for r in group["refs"] if r != ref]}
    return group


def validate_positions(spec):
    for role in array(spec.get("roles", []), "roles"):
        fields(
            role,
            {
                "refs",
                "title",
                "unit",
                "critical",
                "limits",
                "tolerance",
                "basis",
                "conditions",
                "coupled",
            },
            {"refs"},
            "role",
        )
        if "title" in role:
            string(role["title"], "role title")
        if "conditions" in role:
            string(role["conditions"], "conditions")
        for ref in strings(role["refs"], "refs", nonempty=True):
            validate_positions({**grouped(role, ref), "kind": "position", "ref": ref})
    if spec["kind"] == "schematic" and "components" in spec:
        components = spec["components"]
        require(isinstance(components, dict) and components, "Expected a nonempty component map")
        for ref, comp in components.items():
            string(ref, "component ref")
            fields(
                comp,
                {"ref", "pins", "fields", "footprint", "value", "dnp"},
                {"pins", "value"},
                "component",
            )
            require(comp.get("ref", ref) == ref, f"Conflicting reference: {ref}")
            require(isinstance(comp["value"], str), f"Invalid value on {ref}")
            require(type(comp.get("dnp", False)) is bool, f"Invalid dnp on {ref}")
            for key in ("pins", "fields"):
                items = comp.get(key, {})
                require(isinstance(items, dict), f"Expected a {key} map on {ref}")
                for label, value in items.items():
                    string(label, key)
                    require(
                        isinstance(value, str) and (value.strip() or key == "fields"),
                        f"Expected a string for {label} on {ref}",
                    )
    if spec["kind"] != "position":
        return
    if "ref" in spec:
        string(spec["ref"], "ref")
    require(type(spec.get("critical", False)) is bool, "critical must be boolean")
    peers = strings(spec.get("coupled", []), "coupled")
    require(spec.get("ref") not in peers, "A position cannot be coupled to itself")
    if "unit" in spec:
        string(spec["unit"], "unit")
    if "tolerance" in spec:
        tolerance = spec["tolerance"]
        if isinstance(tolerance, str) and tolerance.endswith("%"):
            require(quantity(tolerance[:-1]) >= 0, "Negative tolerance")
        else:
            require(number(tolerance) and tolerance >= 0, "Use an absolute number or a percent")
    if "limits" in spec:
        string(spec.get("unit"), "unit")
        limits = spec["limits"]
        fields(limits, {"min", "max"}, label="limits")
        require(
            limits and all(x is None or number(x) for x in limits.values()),
            "Use numbers for limits, null for unknown, or omit an unbounded side",
        )
        low, high = limits.get("min"), limits.get("max")
        require(low is None or high is None or low <= high, "Inverted limits")


def references(graph, schematic):
    require(graph.specs[schematic]["kind"] == "schematic", f"Not a schematic: {schematic}")
    result = {}
    for pin in graph.specs[schematic].get("uses", []):
        spec = graph.specs[pin]
        if spec["kind"] == "position" and "ref" in spec:
            ref = spec["ref"]
            require(ref not in result, f"Duplicate {ref} in {schematic}")
            result[ref] = pin
    for group in graph.specs[schematic].get("roles", []):
        for ref in group["refs"]:
            require(ref not in result, f"Two roles for {ref} in {schematic}")
            result[ref] = schematic
    for ref, comp in graph.specs[schematic].get("components", {}).items():
        if comp.get("fields", {}).get("Role", "").strip():
            result.setdefault(ref, schematic)
    return result


def position(graph, key):
    owner, sep, ref = key.partition(":")
    require(sep and ref, "Expected schematic[@revision]:reference")
    schematic = graph.resolve(owner)
    parts = references(graph, schematic)
    require(ref in parts, f"No role for {ref} in {schematic}", "unknown")
    pin = parts[ref]
    spec = graph.specs[pin]
    native = graph.specs[schematic].get("components", {}).get(ref, {})
    if pin == schematic:
        spec = next(
            (grouped(role, ref) for role in spec.get("roles", []) if ref in role["refs"]),
            {"title": native.get("fields", {}).get("Role")},
        )
    result = {
        "title": native.get("fields", {}).get("Role"),
        **spec,
        **native,
        "ref": ref,
        "pin": pin,
        "schematic": schematic,
    }
    tolerance = native.get("fields", {}).get("Tolerance")
    if tolerance:
        require("tolerance" not in spec, f"Two tolerance sources for {ref}")
        result["tolerance"] = tolerance
    return result


def screen(role, nominal, unit, tolerance, *, native=False):
    limits = role.get("limits")
    require(limits and None not in limits.values(), "Resolve the limits first", "open-limit")
    require(unit == role["unit"], f"Expected unit {role['unit']}", "unit")
    value = quantity(nominal, prefixes=native)
    if str(tolerance).endswith("%"):
        delta = abs(value) * quantity(str(tolerance)[:-1]) / 100
    else:
        delta = quantity(tolerance)
    require(delta >= 0, "Negative tolerance")
    fits = ("min" not in limits or value - delta >= Decimal(str(limits["min"]))) and (
        "max" not in limits or value + delta <= Decimal(str(limits["max"]))
    )
    return {
        "minimum": str(value - delta),
        "maximum": str(value + delta),
        "unit": unit,
        "limits": limits,
        "within_limits": fits,
        "coupled": role.get("coupled", []),
    }


def check_circuits(graph, active, selected, issue):
    specs = graph.specs
    owned = set()
    for pin in sorted(active):
        spec = specs[pin]
        if spec["kind"] == "pcb":
            schematics = [s for s in graph.inputs[pin] if specs[s]["kind"] == "schematic"]
            if len(schematics) != 1:
                issue("schematic", pin, "A PCB needs one exact schematic")
        if spec["kind"] in {"pcb", "mechanical"} and not (
            spec.get("goal") and spec.get("constraints")
        ):
            issue("objective", pin, "Set a goal and constraints")
        if spec["kind"] != "schematic":
            continue
        if not any(specs[t]["kind"] == "proposal" for t in graph.inputs[pin]):
            issue("concept", pin, "Pin the circuit proposal")
        roles = references(graph, pin)
        native = spec.get("components", {})
        if not native:
            issue("inventory", pin, "No native position inventory")
        if selected and "components" not in graph.store.records[pin].get("snapshot", {}):
            issue("inventory", pin, "Bind components to an exported netlist or generator")
        for ref in sorted(native.keys() - roles.keys()):
            issue("untraced-position", pin, f"No role for {ref}", ref=ref)
        for ref, role_pin in roles.items():
            owned.add(role_pin)
            role = position(graph, f"{pin}:{ref}")
            if not (role.get("title") or "").strip():
                issue("no-role", role_pin, f"State the function of {ref}", ref=ref)
            if ref not in native:
                issue("missing-position", pin, f"{ref} is absent from the source", ref=ref)
            if role_pin != pin and not any(
                specs[p]["kind"] == "function" for p in graph.inputs[role_pin]
            ):
                issue("no-function", role_pin, "Pin the function of this position")
            if role.get("critical") and not role.get("basis"):
                issue("no-basis", role_pin, "Pin the calculation for this critical limit")
            if role.get("critical") and not role.get("limits"):
                issue("open-limit", role_pin, "Define the critical range")
            for peer in role.get("coupled", []):
                if peer not in roles:
                    issue("coupled", role_pin, f"Unknown coupled position: {peer}")
            if role.get("limits"):
                try:
                    require(None not in role["limits"].values(), "Unresolved limit", "open-limit")
                    require(
                        "tolerance" in role and role.get("conditions"),
                        "Define tolerance and operating conditions",
                        "incomplete",
                    )
                    result = screen(
                        role, role.get("value"), role["unit"], role["tolerance"], native=True
                    )
                    if not result["within_limits"]:
                        issue(
                            "range",
                            role_pin,
                            "Tolerance interval exceeds the allowed range",
                            **result,
                        )
                except Error as exc:
                    issue(exc.code, role_pin, str(exc))
    for pin in sorted(active - owned):
        if specs[pin]["kind"] == "position":
            issue("unplaced", pin, "No schematic owns this position")
