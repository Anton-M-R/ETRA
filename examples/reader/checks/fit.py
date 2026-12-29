"""Check the radial clearance analytically and optionally check the native solids."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path("mechanical").resolve()))
from model import clearance, solids

gap = clearance()
print(f"Worst case radial clearance: {gap:.4f} mm")
if gap < 0.1:
    raise SystemExit("Require at least 0.10 mm")

if "--solids" in sys.argv:
    from build123d import import_step

    def check(a, b):
        if not (a.is_valid and b.is_valid) or min(a.volume, b.volume) <= 0:
            raise SystemExit("Invalid solid")
        if (a & b).volume > 1e-6:
            raise SystemExit("Interference")

    check(*solids(worst=True))
    for name, nominal in zip(("carrier", "cover"), solids()):
        exported = import_step(f"mechanical/{name}.step")
        if (
            not exported.is_valid
            or (exported - nominal).volume + (nominal - exported).volume > 1e-6
        ):
            raise SystemExit("STEP no longer matches the generator")
    print("Both STEP shapes match. The solids do not interfere at the specified limits.")
