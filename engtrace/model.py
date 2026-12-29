"""The record vocabulary and its typed dependencies."""

from .common import fields, identifier, require, split_pin, string, strings
from .electronics import validate_positions
from .materials import MATERIALS, NEEDED, material_links, validate_material
from .sources import effective, files

QUESTIONS = {
    "without": "What fails if we remove this requirement or element?",
    "existing": "Does existing work already meet the need?",
    "simpler": "Could a simpler design remove this requirement or component?",
}
OBLIGATIONS = {"need", "function", "quality", "constraint"}
DESIGNS = {"schematic", "pcb", "mechanical", "assembly", "software"}
MODES = {"native", "inspection", "measurement", "calculation", "simulation"}
COMMON = {
    "id",
    "kind",
    "title",
    "uses",
    "sources",
    "reason",
    "origin",
    "conditions",
    "criterion",
    "open",
    "read",
    "outputs",
}
KINDS = {
    **{kind: {"verification", "assessment"} for kind in OBLIGATIONS},
    "assumption": set(),
    "preference": set(),
    "interface": {"verification", "datum", "parameters", "envelope"},
    "calculation": set(),
    "proposal": {"goal", "reopen"},
    "schematic": {"components", "roles"},
    "position": {"ref", "unit", "critical", "limits", "basis", "coupled", "tolerance"},
    **MATERIALS,
    "pcb": {"goal", "constraints"},
    "mechanical": {"goal", "constraints"},
    "assembly": set(),
    "software": set(),
    "decision": {"choice", "options", "reopen", "assessment"},
    "test": {"mode", "method"},
    "evidence": {"test", "subjects", "outcome", "observed", "uncertainty"},
    "configuration": {"roots", "variant", "decisions", "evidence", "compatibility", "exclude"},
    "compatibility": {"board", "previous", "replacement"},
}
REQUIRED = {
    **NEEDED,
    "decision": {"choice", "options", "reason"},
    "test": {"mode", "method", "conditions", "uses"},
    "evidence": {"test", "subjects", "outcome", "observed", "conditions"},
    "configuration": {"roots", "variant"},
    "compatibility": {"board", "previous", "replacement", "reason", "conditions"},
}
RELATIONS = {
    "configuration": {"configuration"},
    "roots": DESIGNS | {"bom"},
    "decisions": {"decision"},
    "evidence": {"evidence"},
    "basis": {"calculation"},
    "board": {"pcb"},
    "replacement": {"schematic"},
    "compatibility": {"compatibility"},
    "choice": {"proposal"},
    "test": {"test"},
    "subjects": DESIGNS | {"calculation", "interface"},
}


def links(spec, variant=None):
    """Yield only operative edges. A considered alternative is not an input."""
    yield from material_links(spec, variant)
    for pin in spec.get("uses", []):
        yield "uses", pin
    for role in spec.get("roles", []):
        if "basis" in role:
            yield "basis", role["basis"]
    for relation in RELATIONS:
        if relation in spec:
            value = spec[relation]
            for pin in value if isinstance(value, list) else [value]:
                yield relation, pin


def validate(spec):
    require(isinstance(spec, dict), "A record must be an object")
    kind = string(spec.get("kind"), "kind")
    require(kind in KINDS, f"Unknown kind: {kind}")
    fields(spec, COMMON | KINDS[kind], {"id", "title"} | REQUIRED.get(kind, set()))
    identifier(spec["id"])
    for key in (
        "title",
        "reason",
        "origin",
        "conditions",
        "criterion",
        "goal",
        "reopen",
        "variant",
        "datum",
        "method",
        "observed",
        "uncertainty",
        "test",
        "choice",
        "basis",
        "board",
        "previous",
        "replacement",
    ):
        if key in spec:
            string(spec[key], key)
    for key in (
        "uses",
        "open",
        "constraints",
        "subjects",
        "options",
        "roots",
        "decisions",
        "evidence",
        "compatibility",
    ):
        if key in spec:
            strings(spec[key], key, nonempty=key not in {"decisions", "evidence", "compatibility"})
    files(spec)
    validate_positions(spec)
    validate_material(spec)
    if "parameters" in spec:
        params = spec["parameters"]
        require(isinstance(params, dict) and params, "parameters must be a nonempty object")
        for key, entry in params.items():
            string(key, "parameter name")
            fields(entry, {"value", "unit", "tolerance"}, {"value", "unit"}, "parameter")
            string(entry["unit"], "unit")
            require(type(entry["value"]) in (int, float), "Expected a numeric parameter")
            if "tolerance" in entry:
                require(
                    type(entry["tolerance"]) in (int, float) and entry["tolerance"] >= 0,
                    "Expected a nonnegative absolute tolerance",
                )
    if "envelope" in spec:
        string(spec["envelope"], "envelope")
    for key in ("mode", "verification"):
        if key in spec:
            require(string(spec[key], key) in MODES, f"{key} must be one of {sorted(MODES)}")
    if kind in {"configuration", "decision", "evidence", "compatibility"}:
        require("uses" not in spec, f"Use the named links for {kind}")
    if "exclude" in spec:
        require(isinstance(spec["exclude"], dict), "Map excluded requirement pins to reasons")
        for pin, reason in spec["exclude"].items():
            split_pin(pin)
            string(reason, "exclusion reason")
    if "assessment" in spec:
        fields(spec["assessment"], QUESTIONS, label="assessment")
        for key, text in spec["assessment"].items():
            string(text, key)
    if kind == "decision":
        require(spec["choice"] in spec["options"], "choice must be one of options")
        for pin in spec["options"]:
            split_pin(pin)
    if kind == "evidence":
        require(spec["outcome"] in ("pass", "fail", "inconclusive"), "Invalid outcome")
    for relation, pin in links(spec):
        key, _ = split_pin(pin)
        require(key != spec["id"], f"Self reference in {relation}: {pin}")


def validate_links(spec, records):
    for relation, pin in links(spec):
        require(pin in records, f"Missing {relation} input: {pin}", "unknown")
        kind = records[pin]["spec"]["kind"]
        if relation == "uses":
            require(
                kind
                not in (
                    "configuration",
                    "decision",
                    "evidence",
                    "test",
                    "compatibility",
                    "stock",
                    "build",
                ),
                f"Unexpected {kind} input: {pin}",
            )
        elif relation == "contains":
            require(kind in {"part", "bom"}, f"Expected a part or BOM: {pin}")
        elif relation == "places":
            require(kind == "schematic", f"Expected a schematic: {pin}")
        elif relation == "observed":
            require(
                kind in {"part", "pcb", "mechanical", "assembly"},
                f"Expected a physical item: {pin}",
            )
        else:
            require(kind in RELATIONS[relation], f"{pin} is not valid for {relation}")
    for row in spec.get("lines", []):
        child_kind = records[row["item"]]["spec"]["kind"]
        require("position" not in row or child_kind == "part", "A position needs a part")
        for pin in row.get("alternatives", []):
            require(
                pin in records and records[pin]["spec"]["kind"] == child_kind,
                f"Expected an alternative {child_kind}: {pin}",
            )
    for pin in spec.get("options", []):
        require(
            pin in records and records[pin]["spec"]["kind"] == "proposal",
            f"Expected a proposal: {pin}",
        )

    if spec["kind"] == "compatibility":
        old, new = split_pin(spec["previous"]), split_pin(spec["replacement"])
        require(
            old[0] == new[0] and old[1] < new[1], "Expected a later revision of the same schematic"
        )
        board = effective(records[spec["board"]])
        require(
            spec["previous"] in board.get("uses", []),
            "The board does not pin the previous schematic",
        )
    if spec["kind"] == "configuration":
        for pin in spec.get("exclude", {}):
            require(
                pin in records and records[pin]["spec"]["kind"] in OBLIGATIONS,
                f"Expected an excluded requirement: {pin}",
            )
        boards = [effective(records[p])["board"] for p in spec.get("compatibility", [])]
        require(len(boards) == len(set(boards)), "Conflicting compatibility decisions")


def schema(kind=None):
    """Describe the same field sets used on write, including the graph vocabulary."""
    if kind:
        require(kind in KINDS, f"Unknown kind: {kind}")
        required = {"id", "kind", "title"} | REQUIRED.get(kind, set())
        allowed = COMMON | KINDS[kind]
        if kind in {"configuration", "decision", "evidence", "compatibility", "stock", "build"}:
            allowed = allowed - {"uses"}
        return {
            "kind": kind,
            "required": sorted(required),
            "optional": sorted(allowed - required),
            "relations": {
                key: sorted(targets) for key, targets in RELATIONS.items() if key in allowed
            },
        }
    return {
        "kinds": {name: schema(name) for name in sorted(KINDS)},
        "modes": sorted(MODES),
        "questions": QUESTIONS,
        "revision": "For an update include base with the exact current id@revision.",
        "pins": "Every input is an existing id@revision. A new ID starts at revision 1.",
    }
