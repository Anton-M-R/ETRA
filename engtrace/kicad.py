"""Component positions from a KiCad schematic netlist export.

The input is the file that `kicad-cli sch export netlist --format kicadxml` writes.
Only export version "E" is accepted. The reader was checked against KiCad 10.0.0.

Limits:

- The reader reports what the export contains. It does not read the schematic.
- An explicit dnp property adds dnp=true. Exclusions from the BOM, board and
  simulation do not remove a component from this position inventory.
- KiCad merges all units of one reference into one component. Data for each unit is lost.
- One export holds one design variant. The reader does not know which variant it is,
  and it ignores variant data inside the export. Variant exports were not tested.
- KiCad omits power symbols and other references that start with "#".
- KiCad flattens hierarchical sheets. The sheet of a component is not returned.
- Net names are the names KiCad wrote. A local label has a sheet path prefix, for example
  "/SENSE". A pin without a connection can have a generated name such as "unconnected-(...)".
- A pin that is in no net is absent from "pins".
- "fields" omits the KiCad built-in fields. Datasheet and Description are not returned.
- Pin names, pin types, net classes and library data are ignored.
- References are not checked for annotation. "R?" is a valid key if it occurs once.
"""

from xml.etree.ElementTree import TreeBuilder
from xml.parsers import expat

from .common import require

BUILT_IN = {"Reference", "Value", "Footprint", "Datasheet", "Description"}


def _no_dtd(*_):
    require(False, "KiCad netlist must not contain a DTD")


def _tree(raw):
    # Entities need a DTD. Without one, expat rejects every entity that XML does not predefine.
    builder = TreeBuilder()
    parser = expat.ParserCreate()
    parser.StartDoctypeDeclHandler = _no_dtd
    parser.StartElementHandler = builder.start
    parser.EndElementHandler = builder.end
    parser.CharacterDataHandler = builder.data
    try:
        parser.Parse(raw, True)
    except expat.ExpatError as exc:
        require(False, f"KiCad netlist is not well-formed XML: {exc}")
    return builder.close()


def _only(parent, tag, *, optional=False):
    found = parent.findall(tag)
    require(len(found) == 1 or optional and not found, f"Expected one <{tag}> in <{parent.tag}>")
    return found[0] if found else None


def _text(parent, tag, *, optional=False):
    element = _only(parent, tag, optional=optional)
    return "" if element is None else element.text or ""


def _attribute(element, name):
    value = element.get(name)
    require(value and value.strip(), f"<{element.tag}> needs a nonempty {name}")
    return value


def positions(raw: bytes) -> dict[str, dict]:
    """Return each component of a kicadxml netlist by reference, with its pin-to-net map."""
    root = _tree(raw)
    require(
        root.tag == "export" and root.get("version") == "E",
        'Expected a KiCad netlist <export version="E">',
    )
    result = {}
    for comp in _only(root, "components").findall("comp"):
        ref = _attribute(comp, "ref")
        require(ref not in result, f"Duplicate component {ref}")
        fields = {}
        for field in comp.findall("fields/field"):
            name = _attribute(field, "name")
            require(name not in fields, f"Duplicate field {name!r} on {ref}")
            fields[name] = field.text or ""
        result[ref] = {
            "ref": ref,
            "value": _text(comp, "value"),
            "footprint": _text(comp, "footprint", optional=True),
            "pins": {},
            "fields": {name: text for name, text in fields.items() if name not in BUILT_IN},
        }
        if any(prop.get("name") == "dnp" for prop in comp.findall("property")):
            result[ref]["dnp"] = True
    nets = set()
    for net in _only(root, "nets").findall("net"):
        name = _attribute(net, "name")
        require(name not in nets, f"Duplicate net {name!r}")
        nets.add(name)
        for node in net.findall("node"):
            ref, pin = _attribute(node, "ref"), _attribute(node, "pin")
            require(ref in result, f"Net {name!r} connects unknown component {ref}")
            other = result[ref]["pins"].setdefault(pin, name)
            require(other == name, f"Pin {pin} of {ref} is on nets {other!r} and {name!r}")
    return result
