"""Public contract of the KiCad netlist reader."""

import unittest
from pathlib import Path

from test_cli import Project

EXPORT = Path(__file__).parent.parent / "examples/kicad/sense_divider.xml"

MINIMAL = b"""<?xml version="1.0" encoding="UTF-8"?>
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
"""


class Positions(Project):
    def positions(self, data, code=0):
        (self.root / "sample.xml").write_bytes(data)
        return self.run_cli("kicad", "sample.xml", code=code)["data"]

    def test_real_export(self):
        resistor = "Resistor_SMD:R_0603_1608Metric"
        self.assertEqual(
            self.positions(EXPORT.read_bytes()),
            {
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
            },
        )

    def test_optional_parts(self):
        self.assertEqual(
            self.positions(MINIMAL),
            {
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
            },
        )

    def test_fails_closed(self):
        doctype = b'<!DOCTYPE export [<!ENTITY v "10k">]>\n<export version="E">'
        cases = {
            "not XML": b"(export (version E))",
            "truncated": MINIMAL[:-20],
            "DTD and entity": MINIMAL.replace(b'<export version="E">', doctype),
            "other root": MINIMAL.replace(b"export", b"netlist"),
            "unknown version": MINIMAL.replace(b'version="E"', b'version="F"'),
            "no components section": MINIMAL.replace(b"components>", b"parts>"),
            "two nets sections": MINIMAL.replace(b"</nets>", b"</nets><nets/>"),
            "duplicate ref": MINIMAL.replace(b'ref="R2"><value>', b'ref="R1"><value>'),
            "empty ref": MINIMAL.replace(b'<comp ref="R2">', b'<comp ref="">'),
            "no value": MINIMAL.replace(b"<value>10k</value></comp>", b"</comp>"),
            "two values": MINIMAL.replace(b"</value></comp>", b"</value><value>1k</value></comp>"),
            "duplicate field": MINIMAL.replace(b"</field>", b'</field><field name="Role"/>'),
            "pin on two nets": MINIMAL.replace(b'ref="R2" pin="1"', b'ref="R1" pin="1"'),
            "node without component": MINIMAL.replace(b'<node ref="R2"', b'<node ref="R3"'),
            "node without pin": MINIMAL.replace(b'<node ref="R2" pin="1"/>', b'<node ref="R2"/>'),
            "duplicate net name": MINIMAL.replace(b'name="B"', b'name="A"'),
        }
        for label, raw in cases.items():
            with self.subTest(label):
                self.assertNotEqual(raw, MINIMAL)
                self.assertIsNone(self.positions(raw, code=2))


if __name__ == "__main__":
    unittest.main()
