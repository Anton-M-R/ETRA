"""A design quantity is separate from cost, inventory and real installations."""

from test_cli import Project, save


def fasteners(project):
    project.init()
    save(project, "secure", "need", "Keep the panels in place")
    save(project, "frame", "assembly", "Window", uses=["secure@1"])
    save(
        project,
        "screw",
        "part",
        "Short fastener",
        sku="S-01",
        unit_cost="0.11",
        currency="EUR",
        origin="May quotation",
        pack=5,
    )
    save(project, "spare", "part", "Alternate fastener", sku="S-02", reviewed=False)
    save(
        project,
        "coat",
        "part",
        "Finish",
        sku="FIN",
        unit_cost=["1.00", "2.50"],
        currency="USD",
        origin="Planning allowance",
        reviewed=False,
    )
    save(
        project,
        "pair",
        "bom",
        "Inner panel",
        uses=["frame@1"],
        lines=[
            {
                "slot": "edge",
                "item": "screw@1",
                "qty": 3,
                "alternatives": ["spare@1"],
                "role": "Hold one panel",
            }
        ],
    )
    save(
        project,
        "full",
        "bom",
        "Two panels",
        uses=["frame@1"],
        variants=["plain", "blue"],
        lines=[
            {"slot": "panels", "item": "pair@1", "qty": 2},
            {"slot": "base", "item": "screw@1", "qty": 4, "role": "Anchor the frame"},
            {
                "slot": "paint",
                "item": "coat@1",
                "qty": [1, 2],
                "variants": ["blue"],
                "role": "Hide seams",
            },
        ],
    )
    save(project, "kit", "configuration", "Frame kit", roots=["full@1"], variant="plain")


class Bill(Project):
    def setUp(self):
        super().setUp()
        fasteners(self)

    def test_rollup_keeps_roles_and_inactive_choices_out_of_a_configuration(self):
        bom = self.run_cli("bom", "kit")["data"]
        self.assertEqual(
            {line["path"]: line["quantity"] for line in bom["lines"]}, {"panels/edge": 6, "base": 4}
        )
        self.assertEqual(bom["totals"][0]["installed"], 10)
        self.assertEqual(bom["installed_cost"], {"EUR": "1.10"})
        self.assertEqual(len(bom["totals"]), 1)
        self.assertEqual(bom["lines"][1]["alternatives"], ["spare@1"])
        self.assertEqual(bom["lines"][1]["source"], "pair@1")
        self.assertEqual(bom["lines"][1]["role"], "Hold one panel")
        report = self.run_cli("check", "--config", "kit", code=1)
        self.assertNotIn("draft", self.codes(report))
        self.assertNotIn("coat@1", report["data"]["pins"])
        self.assertNotIn("spare@1", report["data"]["pins"])
        self.assertIn("secure@1", {n["pin"] for n in self.run_cli("why", "screw")["data"]["nodes"]})

    def test_estimate_has_ranges_and_separate_currencies(self):
        bom = self.run_cli("bom", "full", "--variant", "blue")["data"]
        self.assertEqual(bom["installed_cost"], {"EUR": "1.10", "USD": ["1.00", "5.00"]})
        self.assertTrue(bom["estimated"])
        self.run_cli("bom", "full", "--variant", "unknown", code=2)
        self.run_cli("bom", "kit", "--variant", "blue", code=2)

    def test_lot_and_deviation_do_not_rewrite_the_design(self):
        save(
            self,
            "bin",
            "stock",
            "Sealed stock",
            origin="Bin count",
            items=[{"item": "screw@1", "qty": 6, "lot": "batch-1"}],
        )
        save(
            self,
            "serial",
            "build",
            "Stand 1",
            configuration="kit@1",
            serial="ST-1",
            origin="Assembly log",
            items=[{"path": "base", "item": "spare@1", "qty": 4, "note": "Different head"}],
        )
        view = self.run_cli("bom", "kit", "--stock", "bin", "--built", "serial")["data"]
        self.assertEqual(view["totals"][0]["installed"], 10)
        self.assertEqual(view["totals"][0]["on_hand"], 6)
        self.assertEqual(view["totals"][0]["to_buy"], 5)
        self.assertEqual(view["purchase_cost"], {"EUR": "0.55"})
        self.assertEqual(view["built"]["serial"], "ST-1")
        self.assertEqual(view["built"]["items"][0]["item"], "spare@1")
        self.assertEqual(view["built"]["unrecorded"], ["panels/edge"])
        self.assertEqual(view["lines"][0]["item"], "screw@1")
        self.assertIn(
            "serial@1", {n["pin"] for n in self.run_cli("impact", "screw")["data"]["nodes"]}
        )

    def test_missing_prices_and_invalid_quantities(self):
        save(
            self,
            "unknown",
            "bom",
            "Rough quote",
            uses=["frame@1"],
            lines=[{"slot": "margin", "qty": 1, "item": "spare@1", "role": "Contingency"}],
        )
        self.assertEqual(self.run_cli("bom", "unknown")["data"]["unpriced"], ["spare@1"])
        for qty in [0, -1, True, 2.5, [3, 2], [1, 2, 3]]:
            self.run_cli(
                "save",
                "-",
                spec={
                    "id": "bad",
                    "kind": "bom",
                    "title": "Bad",
                    "uses": ["frame@1"],
                    "lines": [{"slot": "x", "item": "screw@1", "qty": qty}],
                },
                code=2,
            )
