"""One need, two native implementations and two independent release histories."""

import shutil
import unittest
from pathlib import Path

from test_cli import Project, commit, git, save

FIXTURE = Path(__file__).parents[1] / "examples/firmware"


@unittest.skipUnless(shutil.which("cc"), "Requires a host C compiler")
class Alternatives(Project):
    def setUp(self):
        super().setUp()
        git(self.root, "init", "-q")
        self.init()
        save(
            self,
            "display",
            "need",
            "Map inputs to eight levels",
            origin="Fixture exercise",
            conditions="Host",
            criterion="Every 12-bit input maps to its bucket",
            verification="native",
        )
        save(self, "shift", "proposal", "Shift by nine bits", uses=["display@1"])
        save(self, "divide", "proposal", "Use integer division", uses=["display@1"])
        self.write("design/levels.h", (FIXTURE / "firmware/levels.h").read_text())
        self.write("design/host.c", (FIXTURE / "checks/host.c").read_text())
        self.write(
            "design/check.sh",
            """set -eu
out=$(mktemp -d)
trap 'rm -f "$out/host" && rmdir "$out"' EXIT
cc -std=c17 -Wall -Werror "design/$1.c" design/host.c -o "$out/host"
"$out/host"
""",
        )
        save(
            self,
            "host",
            "test",
            "Check all inputs",
            mode="native",
            conditions="Host",
            method="Exercise every 12-bit input",
            uses=["display@1"],
            sources=["design/host.c", "design/check.sh"],
        )
        for name, expr in [("shift", "code >> 9u"), ("divide", "code / 512u")]:
            self.write(
                f"design/{name}.c",
                '#include "levels.h"\nuint8_t level_for_adc(uint16_t code) {return '
                + expr
                + ";}\n",
            )
            key = name + "-fw"
            save(
                self,
                key,
                "software",
                "Display using " + name,
                uses=[name + "@1"],
                sources=["design/levels.h", f"design/{name}.c"],
            )
            save(
                self,
                name + "-choice",
                "decision",
                "Select " + name,
                choice=name + "@1",
                options=["shift@1", "divide@1"],
                reason="Compare generated instructions"
                if name == "shift"
                else "Keep the formula visible",
                assessment={
                    "without": "No mapping",
                    "existing": "Only the input exists",
                    "simpler": "A constant loses information",
                },
            )
            self.run_cli(
                "run",
                "--test",
                "host@1",
                "--subject",
                key + "@1",
                "--id",
                name + "-trial",
                "--tool",
                "Host cc",
                "--reviewed-by",
                "tester",
                "--",
                "sh",
                "design/check.sh",
                name,
            )
            save(
                self,
                name + "-kit",
                "configuration",
                "Bench variant " + name,
                variant=name,
                roots=[key + "@1"],
                decisions=[name + "-choice@1"],
                evidence=[name + "-trial@1"],
            )

    def test_release_both_and_keep_the_unselected_design_out_of_each_result(self):
        commit(self.root)
        released = {}
        for name, other in [("shift", "divide"), ("divide", "shift")]:
            selected = name + "-kit@1"
            released[name] = self.run_cli("release", name, selected)["data"]
            self.assertIn(name + "@1", released[name]["records"])
            self.assertNotIn(other + "@1", released[name]["records"])
            self.assertNotIn("design/" + other + ".c", released[name]["native"])
        commit(self.root)
        self.write("design/divide.c", "/* proposed change */")
        self.assertIn("stale", self.codes(self.run_cli("check", "--config", "divide-kit", code=1)))
        self.run_cli("check", "--config", "shift-kit")
        for name, manifest in released.items():
            self.assertEqual(self.run_cli("verify", name)["data"], manifest)

    def test_impact_rejects_an_explicit_pin_outside_the_selected_design(self):
        result = self.run_cli("impact", "divide-fw@1", "--config", "shift-kit", code=2)
        self.assertIn("unknown", self.codes(result))
        self.run_cli("impact", "divide-fw", "--config", "shift-kit", code=2)
