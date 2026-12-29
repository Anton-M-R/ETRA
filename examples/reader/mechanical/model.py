"""A synthetic pin-and-hole interface. All lengths are in mm."""

import json
from pathlib import Path

params = json.loads(Path("mechanical/interface.json").read_text())["parameters"]


def dimension(name, side=0):
    field = params[name]
    if field["unit"] != "mm":
        raise ValueError(f"{name} must be in mm")
    return field["value"] + side * field["tolerance"]


def clearance():
    # The post row expands and the hole row contracts about the same midpoint.
    offset = (dimension("pitch", 1) - dimension("pitch", -1)) / 2
    return (dimension("hole", -1) - dimension("post", 1)) / 2 - offset


def solids(worst=False):
    from build123d import Box, Cylinder, Pos

    sign = 1 if worst else 0
    carrier = Pos(0, 0, -2) * Box(44, 18, 4)
    cover = Pos(0, 0, 1) * Box(44, 18, 2)
    for side in (-1, 1):
        x = side * dimension("pitch", sign) / 2
        y = side * dimension("pitch", -sign) / 2
        carrier += Pos(x, 0, 1) * Cylinder(dimension("post", sign) / 2, 2)
        cover -= Pos(y, 0, 1) * Cylinder(dimension("hole", -sign) / 2, 4)
    return carrier, cover


if __name__ == "__main__":
    from build123d import export_step

    for name, part in zip(("carrier", "cover"), solids()):
        export_step(part, f"mechanical/{name}.step")
