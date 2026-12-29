"""Build the same C translation unit on the host. Optionally cross-compile it for Cortex-M0."""

import subprocess
import sys
import tempfile
from pathlib import Path

flags = ["-std=c17", "-Wall", "-Wextra", "-Werror", "-Ifirmware", "firmware/levels.c"]
with tempfile.TemporaryDirectory() as work:
    app = Path(work) / "host"
    subprocess.run(["cc", *flags, "checks/host.c", "-o", app], check=True)
    subprocess.run([app], check=True)
    if "--arm" in sys.argv:
        subprocess.run(
            [
                "clang",
                "--target=arm-none-eabi",
                "-mcpu=cortex-m0",
                "-mthumb",
                "-ffreestanding",
                "-c",
                *flags,
                "-o",
                Path(work) / "levels.o",
            ],
            check=True,
        )
        print("Compiled a freestanding Cortex-M0 object")
