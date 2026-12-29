"""A design quantity is separate from cost, inventory and real installations."""

import json

from test_cli import Project, save
from test_release import reader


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

    def test_build_deviations_identify_a_short_quantity_and_substitution(self):
        save(
            self,
            "observed",
            "build",
            "Site unit",
            configuration="kit@1",
            serial="001",
            origin="Inspection",
            items=[{"path": "base", "item": "spare@1", "qty": 2}],
        )
        actual = self.run_cli("bom", "kit", "--built", "observed")["data"]["built"]
        self.assertEqual(
            actual["deviations"],
            [
                {
                    "path": "base",
                    "planned_item": "screw@1",
                    "planned_qty": 4,
                    "actual_item": "spare@1",
                    "actual_qty": 2,
                }
            ],
        )

    def test_price_refresh_retains_the_original_basis_and_stock_identity(self):
        save(self, "box", "stock", "Bin", origin="Count", items=[{"item": "screw@1", "qty": 6}])
        current = self.run_cli("edit", "screw")["data"]
        self.run_cli(
            "save",
            "-",
            "--reviewed-by",
            "buyer",
            spec=dict(current, unit_cost="0.14", origin="July offer", pack=2),
        )
        self.assertNotIn("outdated", self.codes(self.run_cli("check", "--config", "kit", code=1)))
        original = self.run_cli("bom", "kit")["data"]
        self.assertEqual(original["installed_cost"], {"EUR": "1.10"})
        priced = self.run_cli("bom", "kit", "--stock", "box", "--reprice")["data"]
        self.assertEqual(priced["purchase_cost"], {"EUR": "0.56"})
        self.assertEqual(priced["totals"][0]["price_basis"], "screw@2")
        save(
            self,
            "fresh",
            "bom",
            "Updated list",
            uses=["frame@1"],
            lines=[{"slot": "base", "item": "screw@2", "qty": 4, "role": "Anchor"}],
        )
        self.assertEqual(
            self.run_cli("bom", "fresh", "--stock", "box")["data"]["totals"][0]["on_hand"], 6
        )
        self.run_cli("retire", "screw@2", "--reason", "Supplier withdrew the quote")
        restored = self.run_cli("bom", "kit", "--reprice")["data"]
        self.assertEqual(restored["totals"][0]["price_basis"], "screw@1")
        self.run_cli(
            "save", "-", "--reviewed-by", "buyer", spec=dict(current, base="screw@2", sku="S-NEW")
        )
        self.assertIn("outdated", self.codes(self.run_cli("check", "--config", "kit", code=1)))

    def test_one_stock_count_serves_each_offer_of_a_part_once(self):
        save(self, "box", "stock", "Bin", origin="Count", items=[{"item": "screw@1", "qty": 6}])
        offer = dict(self.run_cli("edit", "screw")["data"], unit_cost="0.14", pack=2)
        self.run_cli("save", "-", "--reviewed-by", "buyer", spec=offer)
        lines = [
            {"slot": "old", "item": "screw@1", "qty": 4, "role": "Anchor"},
            {"slot": "new", "item": "screw@2", "qty": 4, "role": "Anchor"},
        ]
        save(self, "mixed", "bom", "Both offers", uses=["frame@1"], lines=lines)
        totals = self.run_cli("bom", "mixed", "--stock", "box")["data"]["totals"]
        self.assertEqual(
            [(row["item"], row["on_hand"], row["to_buy"]) for row in totals],
            [("screw@1", 6, 0), ("screw@2", 2, 2)],
        )

    def test_another_offer_of_the_planned_part_is_not_a_deviation(self):
        offer = dict(self.run_cli("edit", "screw")["data"], unit_cost="0.14", pack=2)
        self.run_cli("save", "-", "--reviewed-by", "buyer", spec=offer)
        items = [
            {"path": "base", "item": "screw@2", "qty": 4},
            {"path": "lid", "item": "frame@1", "qty": 1},
        ]
        save(
            self,
            "late",
            "build",
            "Later unit",
            configuration="kit@1",
            serial="002",
            origin="Inspection",
            items=items,
        )
        built = self.run_cli("bom", "kit", "--built", "late")["data"]["built"]
        self.assertEqual(built["deviations"], [])
        self.assertEqual(built["extra"], ["lid"])

    def test_a_bom_below_an_assembly_needs_a_root_bom_without_a_schematic(self):
        save(self, "box", "assembly", "Boxed kit", uses=["full@1"])
        save(
            self,
            "kit",
            "configuration",
            "Frame kit",
            base="kit@1",
            roots=["box@1"],
            variant="plain",
        )
        self.assertIn("bom-root", self.codes(self.run_cli("check", "--config", "kit", code=1)))

    def test_a_total_beyond_the_counting_range_is_an_error(self):
        lines = [{"slot": "kits", "item": "full@1", "qty": 2**62}]
        save(self, "bulk", "bom", "Bulk order", uses=["frame@1"], lines=lines)
        self.run_cli("bom", "bulk", "--variant", "plain", code=2)

    def test_selected_assembly_cannot_hide_a_second_unbilled_bom(self):
        save(
            self,
            "omitted",
            "bom",
            "Another BOM",
            uses=["frame@1"],
            lines=[{"slot": "foot", "item": "screw@1", "role": "Hold foot"}],
        )
        save(self, "box", "assembly", "Box", uses=["omitted@1"])
        save(
            self,
            "kit",
            "configuration",
            "Boxed kit",
            base="kit@1",
            roots=["full@1", "box@1"],
            variant="plain",
        )
        self.assertIn("bom-root", self.codes(self.run_cli("check", "--config", "kit", code=1)))

    def test_a_total_beyond_decimal_precision_must_not_be_rounded(self):
        save(
            self,
            "motor",
            "part",
            "Actuator",
            sku="LARGE",
            origin="Quote",
            currency="USD",
            unit_cost="99999999999999.999999999999",
        )
        save(
            self,
            "batch",
            "bom",
            "Production batch",
            uses=["frame@1"],
            lines=[{"item": "motor@1", "slot": "load", "qty": 1001, "role": "Adjust panel"}],
        )
        self.run_cli("bom", "batch", code=2)

    def test_routine_fasteners_share_a_justification_without_losing_usage(self):
        why = self.run_cli("why", "screw", "--config", "kit")["data"]
        self.assertEqual(
            {(p["slot"], p["per_assembly"], p["role"]) for p in why["placements"]},
            {("base", 4, "Anchor the frame"), ("edge", 3, "Hold one panel")},
        )


class Placement(Project):
    def gate(self, config, *refs):
        lines = [{"item": "res@1", "slot": r, "position": "circuit@3:" + r} for r in refs]
        base = self.run_cli("show", "parts")["data"]["pin"]
        save(self, "parts", "bom", "Reader parts", base=base, uses=["board@1"], lines=lines)
        roots = [self.run_cli("show", "parts")["data"]["pin"]]
        base = self.run_cli("show", "reader")["data"]["pin"]
        selection = config | {"roots": roots, "compatibility": ["reuse@2"]}
        save(self, "reader", "configuration", "Reader", base=base, **selection)
        return self.codes(self.run_cli("check", "--config", "reader", code=1))

    def test_a_reference_excluded_in_the_source_needs_no_line_and_takes_no_part(self):
        config, _ = reader(self)
        native = json.loads((self.root / "design/positions.json").read_text())
        hole = {"value": "Hole", "pins": {"1": "low"}, "fields": {"Role": "Mount the board"}}
        native["components"]["H1"] = hole | {"exclude_from_bom": True}
        self.write("design/positions.json", json.dumps(native))
        edit = self.run_cli("edit", "circuit")["data"]
        self.run_cli("save", "-", "--reviewed-by", "designer", spec=edit)
        edit = dict(self.run_cli("edit", "reuse")["data"], replacement="circuit@3")
        self.run_cli("save", "-", "--reviewed-by", "designer", spec=edit)
        codes = self.gate(config, "R1", "R2")
        self.assertFalse({"missing-line", "unknown-position", "excluded-position"} & codes)
        self.assertIn("excluded-position", self.gate(config, "R1", "R2", "H1"))

    def test_find_the_roles_of_a_purchased_item_and_the_owner_of_a_position(self):
        reader(self)
        why = self.run_cli("why", "res", "--config", "reader")["data"]
        self.assertIn("select@1", {row["pin"] for row in why["nodes"]})
        self.assertEqual(
            {row["position"]: row["role"] for row in why["placements"]},
            {"circuit@2:R1": "Bias high", "circuit@2:R2": "Bias low"},
        )
        self.assertEqual(why["placements"][0]["pins"]["1"], "high")
        single = self.run_cli("why", "circuit:R2", "--config", "reader")["data"]
        self.assertEqual(len(single["placements"]), 1)
        self.assertEqual(single["placements"][0]["item"], "res@1")
        self.assertEqual(single["placements"][0]["source"], "parts@1")
        circuit = next(row for row in single["nodes"] if row["pin"] == "circuit@2")
        self.assertEqual(circuit["read"]["path"], "design/positions.json")
