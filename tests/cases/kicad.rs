use crate::support::*;

pub(super) const EXPORT: &str = include_str!("../../examples/kicad/sense_divider.xml");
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

fn positions(text: &str, code: i32) -> Value {
    let p = Project::new();
    p.write("sample.xml", text);
    p.cli(&["kicad", "sample.xml"], None, code)["data"].take()
}

#[test]
fn real_export() {
    let resistor = "Resistor_SMD:R_0603_1608Metric";
    assert_eq!(
        positions(EXPORT, 0),
        json!({
            "C1":{"ref":"C1","value":"100n","footprint":"Capacitor_SMD:C_0603_1608Metric",
                  "pins":{"1":"/SENSE","2":"/GND"},"fields":{"Role":"Sense filter"}},
            "H1":{"ref":"H1","value":"M3","footprint":"MountingHole:MountingHole_3.2mm_M3","pins":{},"fields":{}},
            "J1":{"ref":"J1","value":"Battery","footprint":"Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical",
                  "pins":{"1":"/VBAT","2":"/GND"},"fields":{}},
            "R1":{"ref":"R1","value":"10k","footprint":resistor,"pins":{"1":"/VBAT","2":"/SENSE"},
                  "fields":{"Role":"Divider high side","Tolerance":"1%"}},
            "R2":{"ref":"R2","value":"10k","footprint":resistor,"pins":{"1":"/SENSE","2":"/GND"},
                  "fields":{"Role":"Divider low side","Tolerance":"1%"}},
            "TP1":{"ref":"TP1","value":"SENSE","footprint":"TestPoint:TestPoint_Pad_D1.0mm","pins":{"1":"/SENSE"},"fields":{}}
        })
    );
}

#[test]
fn optional_parts() {
    assert_eq!(
        positions(MINIMAL, 0),
        json!({
            "R1":{"ref":"R1","value":"10k","footprint":"","pins":{"1":"A","2":"B"},"fields":{"Role":"Pull-up"}},
            "R2":{"ref":"R2","value":"10k","footprint":"","pins":{"1":"B"},"fields":{}}
        })
    );
}

#[test]
fn fails_closed() {
    for invalid in ["(export (version E))", &MINIMAL[..MINIMAL.len() - 20]] {
        assert!(positions(invalid, 2).is_null());
    }
    for (from, to) in [
        (
            r#"<export version="E">"#,
            "<!DOCTYPE export [<!ENTITY v \"10k\">]>\n<export version=\"E\">",
        ),
        ("export", "netlist"),
        (r#"version="E""#, r#"version="F""#),
        ("components>", "parts>"),
        ("</nets>", "</nets><nets/>"),
        (r#"ref="R2"><value>"#, r#"ref="R1"><value>"#),
        (r#"<comp ref="R2">"#, r#"<comp ref="">"#),
        ("<value>10k</value></comp>", "</comp>"),
        ("</value></comp>", "</value><value>1k</value></comp>"),
        ("</field>", r#"</field><field name="Role"/>"#),
        (r#"ref="R2" pin="1""#, r#"ref="R1" pin="1""#),
        (r#"<node ref="R2""#, r#"<node ref="R3""#),
        (r#"<node ref="R2" pin="1"/>"#, r#"<node ref="R2"/>"#),
        (r#"name="B""#, r#"name="A""#),
    ] {
        let invalid = MINIMAL.replace(from, to);
        assert_ne!(invalid, MINIMAL, "fixture did not contain {from}");
        assert!(positions(&invalid, 2).is_null(), "{from} -> {to}");
    }
}
