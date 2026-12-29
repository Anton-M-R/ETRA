//! Component positions from a KiCad schematic netlist export.
//!
//! The input is the file that `kicad-cli sch export netlist --format kicadxml` writes.
//! Only export version "E" is accepted. The reader was checked against KiCad 10.0.0.
//!
//! Limits:
//!
//! - The reader reports what the export contains. It does not read the schematic.
//! - The input is decoded as UTF-8. The encoding declaration is not checked. Names in an XML
//!   namespace are not recognized. KiCad writes UTF-8 without namespaces.
//! - Native `dnp` and `exclude_from_bom` properties have no value attribute. A user field
//!   of the same name has a value attribute and cannot change the installed quantity.
//! - No flag removes a component from this position inventory. Exclusions from the board and from
//!   position files are ignored. KiCad does not export the exclusion from simulation.
//! - KiCad merges all units of one reference into one component. Data for each unit is lost.
//! - One export holds one design variant. The reader does not know which variant it is,
//!   and it ignores variant data inside the export. Variant exports were not tested.
//! - KiCad omits power symbols and other references that start with "#".
//! - KiCad flattens hierarchical sheets. The sheet of a component is not returned.
//! - Net names are the names KiCad wrote. A local label has a sheet path prefix, for example
//!   "/SENSE". A pin without a connection can have a generated name such as "unconnected-(...)".
//! - A pin that is in no net is absent from "pins".
//! - "fields" omits the KiCad built-in fields. Datasheet and Description are not returned.
//! - Pin names, pin types, net classes and library data are ignored.
//! - References are not checked for annotation. "R?" is a valid key if it occurs once.

use crate::error::{Error, Result};
use roxmltree::{Document, Node};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

const BUILT_IN: [&str; 5] = [
    "Reference",
    "Value",
    "Footprint",
    "Datasheet",
    "Description",
];

macro_rules! require {
    ($ok:expr, $($message:tt)+) => {
        if !$ok {
            return Err(Error::invalid(format!($($message)+)));
        }
    };
}

fn children<'a, 'i>(parent: Node<'a, 'i>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    parent
        .children()
        .filter(move |node| node.tag_name() == tag.into())
}

fn only<'a, 'i>(
    parent: Node<'a, 'i>,
    tag: &'static str,
    optional: bool,
) -> Result<Option<Node<'a, 'i>>> {
    let mut found = children(parent, tag);
    let first = found.next();
    require!(
        found.next().is_none() && (optional || first.is_some()),
        "Expected one <{tag}> in <{}>",
        parent.tag_name().name()
    );
    Ok(first)
}

/// The character data before the first child element. A comment does not end it.
fn text(element: Option<Node>) -> String {
    let nodes = element.into_iter().flat_map(|element| element.children());
    nodes
        .take_while(|node| !node.is_element())
        .filter(|node| node.is_text())
        .filter_map(|node| node.text())
        .collect()
}

fn attribute<'a>(element: Node<'a, '_>, name: &str) -> Option<&'a str> {
    element
        .attributes()
        .find(|a| a.namespace().is_none() && a.name() == name)
        .map(|a| a.value())
}

fn nonempty<'a>(element: Node<'a, '_>, name: &str) -> Result<&'a str> {
    let value = attribute(element, name).unwrap_or_default();
    require!(
        !value.trim().is_empty(),
        "<{}> needs a nonempty {name}",
        element.tag_name().name()
    );
    Ok(value)
}

/// Return each component of a kicadxml netlist by reference, with its pin-to-net map.
pub fn positions(raw: &[u8]) -> Result<Value> {
    let malformed =
        |error: String| Error::invalid(format!("KiCad netlist is not well-formed XML: {error}"));
    let source = std::str::from_utf8(raw).map_err(|error| malformed(error.to_string()))?;
    // roxmltree rejects each DTD by default. Without a DTD, only the predefined entities exist.
    let document = Document::parse(source).map_err(|error| match error {
        roxmltree::Error::DtdDetected => Error::invalid("KiCad netlist must not contain a DTD"),
        error => malformed(error.to_string()),
    })?;
    let root = document.root_element();
    require!(
        root.tag_name() == "export".into() && attribute(root, "version") == Some("E"),
        "Expected a KiCad netlist <export version=\"E\">"
    );
    let mut result = Map::new();
    for comp in only(root, "components", false)?
        .into_iter()
        .flat_map(|section| children(section, "comp"))
    {
        let reference = nonempty(comp, "ref")?;
        require!(
            !result.contains_key(reference),
            "Duplicate component {reference}"
        );
        let mut fields = Map::new();
        for field in children(comp, "fields").flat_map(|group| children(group, "field")) {
            let name = nonempty(field, "name")?;
            require!(
                !fields.contains_key(name),
                "Duplicate field '{name}' on {reference}"
            );
            fields.insert(name.into(), text(Some(field)).into());
        }
        fields.retain(|name, _| !BUILT_IN.contains(&name.as_str()));
        let mut entry = json!({
            "ref": reference,
            "value": text(only(comp, "value", false)?),
            "footprint": text(only(comp, "footprint", true)?),
            "pins": {},
            "fields": fields,
        });
        for property in children(comp, "property") {
            match (attribute(property, "name"), attribute(property, "value")) {
                (Some("dnp"), None) => entry["dnp"] = true.into(),
                // A user field with this name has a value. The native flag has none.
                (Some("exclude_from_bom"), None) => entry["exclude_from_bom"] = true.into(),
                _ => {}
            }
        }
        result.insert(reference.into(), entry);
    }
    let mut nets = HashSet::new();
    for net in only(root, "nets", false)?
        .into_iter()
        .flat_map(|section| children(section, "net"))
    {
        let name = nonempty(net, "name")?;
        require!(nets.insert(name), "Duplicate net '{name}'");
        for node in children(net, "node") {
            let (reference, pin) = (nonempty(node, "ref")?, nonempty(node, "pin")?);
            let pins = result
                .get_mut(reference)
                .and_then(|comp| comp["pins"].as_object_mut());
            let Some(pins) = pins else {
                return Err(Error::invalid(format!(
                    "Net '{name}' connects unknown component {reference}"
                )));
            };
            let other = pins
                .entry(pin)
                .or_insert_with(|| name.into())
                .as_str()
                .unwrap_or_default();
            require!(
                other == name,
                "Pin {pin} of {reference} is on nets '{other}' and '{name}'"
            );
        }
    }
    Ok(result.into())
}

#[cfg(test)]
mod tests {
    use super::positions;
    use serde_json::{Value, json};

    const EXPORT: &[u8] = include_bytes!("../examples/kicad/sense_divider.xml");

    const MINIMAL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<export version="E">
  <components>
    <comp ref="R1">
      <value>10k</value>
      <fields><field name="Role">Pull-up</field></fields>
    </comp>
    <comp ref="R2"><value>10k</value></comp>
  </components>
  <nets>
    <net code="1" name="A"><node ref="R1" pin="1"/></net>
    <net code="2" name="B"><node ref="R1" pin="2"/><node ref="R2" pin="1"/></net>
  </nets>
</export>
"#;

    fn read(raw: &str) -> Option<Value> {
        positions(raw.as_bytes()).ok()
    }

    fn minimal() -> Value {
        json!({
            "R1": {
                "ref": "R1",
                "value": "10k",
                "footprint": "",
                "pins": {"1": "A", "2": "B"},
                "fields": {"Role": "Pull-up"},
            },
            "R2": {
                "ref": "R2",
                "value": "10k",
                "footprint": "",
                "pins": {"1": "B"},
                "fields": {},
            },
        })
    }

    #[test]
    fn real_export() {
        let resistor = "Resistor_SMD:R_0603_1608Metric";
        let expected = json!({
            "C1": {
                "ref": "C1",
                "value": "100n",
                "footprint": "Capacitor_SMD:C_0603_1608Metric",
                "pins": {"1": "/SENSE", "2": "/GND"},
                "fields": {"Role": "Sense filter"},
            },
            "H1": {
                "ref": "H1",
                "value": "M3",
                "footprint": "MountingHole:MountingHole_3.2mm_M3",
                "pins": {},
                "fields": {},
            },
            "J1": {
                "ref": "J1",
                "value": "Battery",
                "footprint": "Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical",
                "pins": {"1": "/VBAT", "2": "/GND"},
                "fields": {},
            },
            "R1": {
                "ref": "R1",
                "value": "10k",
                "footprint": resistor,
                "pins": {"1": "/VBAT", "2": "/SENSE"},
                "fields": {"Role": "Divider high side", "Tolerance": "1%"},
            },
            "R2": {
                "ref": "R2",
                "value": "10k",
                "footprint": resistor,
                "pins": {"1": "/SENSE", "2": "/GND"},
                "fields": {"Role": "Divider low side", "Tolerance": "1%"},
            },
            "TP1": {
                "ref": "TP1",
                "value": "SENSE",
                "footprint": "TestPoint:TestPoint_Pad_D1.0mm",
                "pins": {"1": "/SENSE"},
                "fields": {},
            },
        });
        assert_eq!(positions(EXPORT).ok(), Some(expected));
    }

    #[test]
    fn optional_parts() {
        assert_eq!(read(MINIMAL), Some(minimal()));
    }

    #[test]
    fn native_flags() {
        // KiCad 10.0.0 wrote these properties for (dnp yes), (in_bom no) and for a user field
        // with the name of the BOM flag.
        let native = r#"<property name="exclude_from_bom"/><property name="dnp"/></comp>"#;
        let user = r#"<property name="exclude_from_bom" value="user text"/><property name="dnp" value=""/></comp>"#;
        let raw = MINIMAL
            .replacen("</comp>", native, 1)
            .replace("</value></comp>", &format!("</value>{user}"));
        let mut expected = minimal();
        expected["R1"]["dnp"] = true.into();
        expected["R1"]["exclude_from_bom"] = true.into();
        assert_eq!(read(&raw), Some(expected));
    }

    #[test]
    fn text_stops_at_first_child_element() {
        let raw = MINIMAL.replace(
            "<value>10k</value>\n",
            "<value>1<!-- note -->0k<x/>tail</value>\n",
        );
        assert_ne!(raw, MINIMAL);
        assert_eq!(read(&raw), Some(minimal()));
    }

    #[test]
    fn fails_closed() {
        let doctype = "<!DOCTYPE export [<!ENTITY v \"10k\">]>\n<export version=\"E\">";
        let prefixed = r#"<comp ref="R2" xmlns:k="urn:k"><k:value>10k</k:value></comp>"#;
        let cases = [
            ("not XML", "(export (version E))".to_string()),
            ("truncated", MINIMAL[..MINIMAL.len() - 20].to_string()),
            (
                "DTD and entity",
                MINIMAL.replace(r#"<export version="E">"#, doctype),
            ),
            ("other root", MINIMAL.replace("export", "netlist")),
            (
                "unknown version",
                MINIMAL.replace(r#"version="E""#, r#"version="F""#),
            ),
            (
                "no components section",
                MINIMAL.replace("components>", "parts>"),
            ),
            (
                "two nets sections",
                MINIMAL.replace("</nets>", "</nets><nets/>"),
            ),
            (
                "duplicate ref",
                MINIMAL.replace(r#"ref="R2"><value>"#, r#"ref="R1"><value>"#),
            ),
            (
                "empty ref",
                MINIMAL.replace(r#"<comp ref="R2">"#, r#"<comp ref="">"#),
            ),
            (
                "no value",
                MINIMAL.replace("<value>10k</value></comp>", "</comp>"),
            ),
            (
                "two values",
                MINIMAL.replace("</value></comp>", "</value><value>1k</value></comp>"),
            ),
            (
                "value in a namespace",
                MINIMAL.replace(r#"<comp ref="R2"><value>10k</value></comp>"#, prefixed),
            ),
            (
                "duplicate field",
                MINIMAL.replace("</field>", r#"</field><field name="Role"/>"#),
            ),
            (
                "pin on two nets",
                MINIMAL.replace(r#"ref="R2" pin="1""#, r#"ref="R1" pin="1""#),
            ),
            (
                "node without component",
                MINIMAL.replace(r#"<node ref="R2""#, r#"<node ref="R3""#),
            ),
            (
                "node without pin",
                MINIMAL.replace(r#"<node ref="R2" pin="1"/>"#, r#"<node ref="R2"/>"#),
            ),
            (
                "duplicate net name",
                MINIMAL.replace(r#"name="B""#, r#"name="A""#),
            ),
        ];
        for (label, raw) in cases {
            assert_ne!(raw, MINIMAL, "{label}");
            assert_eq!(read(&raw), None, "{label}");
        }
        assert!(
            positions(b"<export version=\"E\">\xff</export>").is_err(),
            "not UTF-8"
        );
    }
}
