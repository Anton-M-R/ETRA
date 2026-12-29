"""Generate a small KiCad routing fixture from the exported connectivity.

The pads are simple test shapes. This fixture is not a land pattern library.
"""

import itertools
import xml.etree.ElementTree as ET
from pathlib import Path

folder = Path("electrical")
root = ET.parse(folder / "sense_divider.xml").getroot()
locations = {
    "J1": (105, 100),
    "R1": (111, 100),
    "R2": (115, 100),
    "C1": (115, 104),
    "TP1": (114.2, 107),
    "H1": (121, 105),
}
nets, pins = {}, {}
board = [
    """(kicad_pcb (version 20221018) (generator "routing_fixture")
  (general (thickness 1.6))
  (paper "A4")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (setup (pad_to_mask_clearance 0))
  (net 0 "")"""
]
for net in root.findall("nets/net"):
    name = net.attrib["name"]
    nets[name] = len(nets) + 1
    board.append(f'  (net {nets[name]} "{name}")')
    for node in net.findall("node"):
        pins[node.attrib["ref"], node.attrib["pin"]] = name

for comp in root.findall("components/comp"):
    ref = comp.attrib["ref"]
    x, y = locations[ref]
    board.append(f'''  (footprint "{comp.findtext("footprint")}" (layer "F.Cu") (at {x} {y})
    (fp_text reference "{ref}" (at 0 -2) (layer "F.SilkS") hide (effects (font (size 1 1) (thickness 0.15))))
    (fp_text value "{comp.findtext("value")}" (at 0 2) (layer "F.Fab") hide (effects (font (size 1 1) (thickness 0.15))))''')
    for field in comp.findall("fields/field"):
        if field.attrib["name"] in ("Role", "Tolerance"):
            board.append(f'    (property "{field.attrib["name"]}" "{field.text}")')
    if ref == "H1":
        board.append(
            '    (pad "" np_thru_hole circle (at 0 0) (size 3.2 3.2) (drill 3.2) (layers "*.Cu" "*.Mask"))'
        )
    for (device, pin), name in pins.items():
        if device != ref:
            continue
        if ref == "J1":
            pad = f'thru_hole circle (at 0 {(int(pin) - 1) * 2.54}) (size 1.7 1.7) (drill 1) (layers "*.Cu" "*.Mask")'
        else:
            dx = 0 if ref == "TP1" else (-0.8 if pin == "1" else 0.8)
            pad = f'smd rect (at {dx} 0) (size 0.9 1) (layers "F.Cu" "F.Mask")'
        board.append(f'    (pad "{pin}" {pad} (net {nets[name]} "{name}"))')
    board.append("  )")

for net_name, points in {
    "/VBAT": [(105, 100), (110.2, 100)],
    "/SENSE": [(111.8, 100), (114.2, 100), (114.2, 104), (114.2, 107)],
    "/GND": [(115.8, 100), (115.8, 104), (115.8, 109), (105, 109), (105, 102.54)],
}.items():
    for (x, y), (xx, yy) in itertools.pairwise(points):
        board.append(
            f'  (segment (start {x} {y}) (end {xx} {yy}) (width 0.25) (layer "F.Cu") (net {nets[net_name]}))'
        )
board.append(
    '  (gr_rect (start 102 96) (end 125 112) (layer "Edge.Cuts") (width 0.1) (fill none))\n)'
)
(folder / "sense_divider.kicad_pcb").write_text("\n".join(board) + "\n")
