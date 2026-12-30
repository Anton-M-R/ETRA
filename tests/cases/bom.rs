//! A design quantity is separate from cost, inventory and real installations.

use crate::support::*;

fn rows(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

/// A two-level fastener BOM with a draft alternative, a variant line and one configuration.
pub(super) fn fasteners() -> Project {
    let p = Project::new();
    p.init();
    p.save("secure", "need", "Keep the panels in place", json!({}));
    p.save("frame", "assembly", "Window", json!({"uses": ["secure@1"]}));
    p.save(
        "screw",
        "part",
        "Short fastener",
        json!({
            "sku": "S-01",
            "unit_cost": "0.11",
            "currency": "EUR",
            "origin": "May quotation",
            "pack": 5,
        }),
    );
    p.draft(
        "spare",
        "part",
        "Alternate fastener",
        json!({"sku": "S-02"}),
    );
    p.draft(
        "coat",
        "part",
        "Finish",
        json!({
            "sku": "FIN",
            "unit_cost": ["1.00", "2.50"],
            "currency": "USD",
            "origin": "Planning allowance",
        }),
    );
    p.save(
        "pair",
        "bom",
        "Inner panel",
        json!({
            "uses": ["frame@1"],
            "lines": [{
                "slot": "edge",
                "item": "screw@1",
                "qty": 3,
                "alternatives": ["spare@1"],
                "role": "Hold one panel",
            }],
        }),
    );
    p.save(
        "full",
        "bom",
        "Two panels",
        json!({
            "uses": ["frame@1"],
            "variants": ["plain", "blue"],
            "lines": [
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
        }),
    );
    p.save(
        "kit",
        "configuration",
        "Frame kit",
        json!({"roots": ["full@1"], "variant": "plain"}),
    );
    p
}

#[test]
fn rollup_keeps_roles_and_inactive_choices_out_of_a_configuration() {
    let p = fasteners();
    let bom = p.ok(&["bom", "kit"]);
    let quantities: BTreeMap<&str, i64> = rows(&bom["lines"])
        .iter()
        .map(|line| {
            (
                line["path"].as_str().unwrap(),
                line["quantity"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        quantities,
        BTreeMap::from([("panels/edge", 6), ("base", 4)])
    );
    assert_eq!(bom["totals"][0]["installed"], 10);
    assert_eq!(bom["installed_cost"], json!({"EUR": "1.10"}));
    assert_eq!(rows(&bom["totals"]).len(), 1);
    assert_eq!(bom["lines"][1]["alternatives"], json!(["spare@1"]));
    assert_eq!(bom["lines"][1]["source"], "pair@1");
    assert_eq!(bom["lines"][1]["role"], "Hold one panel");
    let report = p.fail(&["check", "--config", "kit"], 1);
    assert!(!codes(&report).contains("draft"));
    let pins = strings(&report["data"]["pins"]);
    assert!(!pins.contains("coat@1"));
    assert!(!pins.contains("spare@1"));
    assert!(nodes(&p.ok(&["why", "screw"])).contains("secure@1"));
}

#[test]
fn estimate_has_ranges_and_separate_currencies() {
    let p = fasteners();
    let bom = p.ok(&["bom", "full", "--variant", "blue"]);
    assert_eq!(
        bom["installed_cost"],
        json!({"EUR": "1.10", "USD": ["1.00", "5.00"]})
    );
    assert_eq!(bom["estimated"], true);
    p.fail(&["bom", "full", "--variant", "unknown"], 2);
    p.fail(&["bom", "kit", "--variant", "blue"], 2);
}

#[test]
fn lot_and_deviation_do_not_rewrite_the_design() {
    let p = fasteners();
    p.save(
        "bin",
        "stock",
        "Sealed stock",
        json!({
            "origin": "Bin count",
            "items": [{"item": "screw@1", "qty": 6, "lot": "batch-1"}],
        }),
    );
    p.save(
        "serial",
        "build",
        "Stand 1",
        json!({
            "configuration": "kit@1",
            "serial": "ST-1",
            "origin": "Assembly log",
            "items": [{"path": "base", "item": "spare@1", "qty": 4, "note": "Different head"}],
        }),
    );
    let view = p.ok(&["bom", "kit", "--stock", "bin", "--built", "serial"]);
    assert_eq!(view["stock_state"], "reviewed");
    assert_eq!(view["stock_origin"], "Bin count");
    assert_eq!(view["built"]["state"], "reviewed");
    assert_eq!(view["built"]["origin"], "Assembly log");
    assert_eq!(view["totals"][0]["installed"], 10);
    assert_eq!(view["totals"][0]["on_hand"], 6);
    assert_eq!(view["totals"][0]["to_buy"], 5);
    assert_eq!(view["purchase_cost"], json!({"EUR": "0.55"}));
    assert_eq!(view["built"]["serial"], "ST-1");
    assert_eq!(view["built"]["items"][0]["item"], "spare@1");
    assert_eq!(view["built"]["unrecorded"], json!(["panels/edge"]));
    assert_eq!(view["lines"][0]["item"], "screw@1");
    assert!(nodes(&p.ok(&["impact", "screw"])).contains("serial@1"));
    for pin in ["bin", "serial"] {
        p.cli(
            &["save", "-"],
            Some(merge(p.edit(pin), json!({"origin":"Unconfirmed"}))),
            0,
        );
    }
    let preview = p.ok(&[
        "bom",
        "kit",
        "--stock",
        "bin",
        "--built",
        "serial",
        "--reprice",
    ]);
    assert_eq!(preview["stock_state"], "draft");
    assert_eq!(preview["stock_origin"], "Unconfirmed");
    assert_eq!(preview["built"]["state"], "draft");
    assert_eq!(preview["built"]["origin"], "Unconfirmed");
}

#[test]
fn a_bill_with_multiple_populations_still_needs_an_explicit_variant() {
    let p = fasteners();
    p.save(
        "unselected",
        "configuration",
        "Trial",
        json!({"roots":["full@1"]}),
    );
    let response = p.fail(&["check", "--config", "unselected"], 1);
    let finding = rows(&response["diagnostics"])
        .iter()
        .find(|r| r["code"] == "variant")
        .unwrap();
    assert_eq!(finding["candidates"], json!(["plain", "blue"]));
    p.fail(&["bom", "unselected"], 2);
}

#[test]
fn missing_prices_and_invalid_quantities() {
    let p = fasteners();
    p.save(
        "unknown",
        "bom",
        "Rough quote",
        json!({
            "uses": ["frame@1"],
            "lines": [{"slot": "margin", "qty": 1, "item": "spare@1", "role": "Contingency"}],
        }),
    );
    assert_eq!(p.ok(&["bom", "unknown"])["unpriced"], json!(["spare@1"]));
    let invalid = [
        json!(0),
        json!(-1),
        json!(true),
        json!(2.5),
        json!([3, 2]),
        json!([1, 2, 3]),
    ];
    for qty in invalid {
        let spec = json!({
            "id": "bad",
            "kind": "bom",
            "title": "Bad",
            "uses": ["frame@1"],
            "lines": [{"slot": "x", "item": "screw@1", "qty": qty}],
        });
        p.cli(&["save", "-"], Some(spec), 2);
    }
}

#[test]
fn counted_zero_is_distinct_from_an_unchecked_bin_or_an_uninspected_path() {
    let p = fasteners();
    p.save(
        "empty",
        "stock",
        "Checked the empty bin",
        json!({"origin":"Count","items":[{"item":"screw@1","qty":0}]}),
    );
    p.save(
        "unit",
        "build",
        "No anchors fitted",
        json!({
            "configuration":"kit@1","serial":"001","origin":"Inspection",
            "items":[{"path":"base","item":"screw@1","qty":0}]
        }),
    );
    let bill = p.ok(&["bom", "kit", "--stock", "empty", "--built", "unit"]);
    let counted = &bill["totals"][0];
    assert_eq!(counted["on_hand"], 0);
    assert!(counted.get("stock_assumed").is_none());
    assert_eq!(counted["to_buy"], 10);
    assert_eq!(bill["built"]["deviations"][0]["actual_qty"], 0);
    assert_eq!(bill["built"]["unrecorded"], json!(["panels/edge"]));
}

#[test]
fn build_deviations_identify_a_short_quantity_and_substitution() {
    let p = fasteners();
    p.save(
        "observed",
        "build",
        "Site unit",
        json!({
            "configuration": "kit@1",
            "serial": "001",
            "origin": "Inspection",
            "items": [{"path": "base", "item": "spare@1", "qty": 2}],
        }),
    );
    let view = p.ok(&["bom", "kit", "--built", "observed"]);
    assert_eq!(
        view["built"]["deviations"],
        json!([{
            "path": "base",
            "planned_item": "screw@1",
            "planned_qty": 4,
            "actual_item": "spare@1",
            "actual_qty": 2,
        }])
    );
}

#[test]
fn price_refresh_retains_the_original_basis_and_stock_identity() {
    let p = fasteners();
    p.save(
        "box",
        "stock",
        "Bin",
        json!({"origin": "Count", "items": [{"item": "screw@1", "qty": 6}]}),
    );
    let current = p.edit("screw");
    let offer = json!({"unit_cost": "0.14", "origin": "July offer", "pack": 2});
    p.review(merge(current.clone(), offer));
    assert!(!codes(&p.fail(&["check", "--config", "kit"], 1)).contains("outdated"));
    let original = p.ok(&["bom", "kit"]);
    assert_eq!(original["installed_cost"], json!({"EUR": "1.10"}));
    let priced = p.ok(&["bom", "kit", "--stock", "box", "--reprice"]);
    assert_eq!(priced["purchase_cost"], json!({"EUR": "0.56"}));
    assert_eq!(priced["totals"][0]["item"], "screw@1");
    assert_eq!(priced["totals"][0]["price_basis"], "screw@2");
    p.save(
        "fresh",
        "bom",
        "Updated list",
        json!({
            "uses": ["frame@1"],
            "lines": [{"slot": "base", "item": "screw@2", "qty": 4, "role": "Anchor"}],
        }),
    );
    let fresh = p.ok(&["bom", "fresh", "--stock", "box"]);
    assert_eq!(fresh["totals"][0]["on_hand"], 6);
    p.ok(&[
        "retire",
        "screw@2",
        "--reason",
        "Supplier withdrew the quote",
    ]);
    let restored = p.ok(&["bom", "kit", "--reprice"]);
    assert_eq!(restored["totals"][0]["price_basis"], "screw@1");
    p.review(merge(current, json!({"base": "screw@2", "sku": "S-NEW"})));
    assert!(codes(&p.fail(&["check", "--config", "kit"], 1)).contains("outdated"));
}

#[test]
fn a_missing_price_identifies_the_actual_offer_and_why_it_needs_review() {
    let p = fasteners();
    let mut withdrawn = p.edit("screw");
    let offer = withdrawn.as_object_mut().unwrap();
    offer.remove("unit_cost");
    offer.remove("currency");
    withdrawn["origin"] = json!("Quote expired");
    p.review(withdrawn);
    let latest = p.ok(&["bom", "kit", "--reprice"]);
    assert_eq!(latest["unpriced"], json!(["screw@2"]));
    assert_eq!(latest["totals"][0]["origin"], "Quote expired");
    assert_eq!(latest["totals"][0]["item"], "screw@1");
    assert_eq!(latest["totals"][0]["price_basis"], "screw@2");
    assert_eq!(
        p.ok(&["bom", "kit"])["totals"][0]["origin"],
        "May quotation"
    );
}

#[test]
fn repricing_two_drawings_to_one_offer_rounds_packs_only_once() {
    let p = fasteners();
    p.revise("screw", json!({"unit_cost":"0.14","origin":"July quote"}));
    p.save(
        "mixed",
        "bom",
        "New frame with an existing panel",
        json!({
            "uses":["frame@1"],
            "lines":[
                {"slot":"panel","item":"pair@1"},
                {"slot":"base","item":"screw@2","qty":[2,3],"role":"Anchor the frame"}
            ]
        }),
    );
    p.save(
        "bin",
        "stock",
        "One spare",
        json!({"origin":"Count","items":[{"item":"screw@1","qty":1}]}),
    );
    let original = p.ok(&["bom", "mixed"]);
    assert_eq!(rows(&original["totals"]).len(), 2);
    let combined = p.ok(&["bom", "mixed", "--reprice", "--stock", "bin"]);
    assert_eq!(combined["lines"], original["lines"]);
    assert_eq!(combined["purchase_cost"], json!({"EUR":"0.70"}));
    let [order] = rows(&combined["totals"]) else {
        panic!("Expected one order for the shared offer");
    };
    assert_eq!(order["item"], "screw@2");
    assert_eq!(order["price_basis"], "screw@2");
    assert_eq!(order["design_items"], json!(["screw@1", "screw@2"]));
    assert_eq!(order["installed"], json!([5, 6]));
    assert_eq!(order["on_hand"], 1);
    assert_eq!(order["to_buy"], 5);
    let no_stock = p.ok(&["bom", "mixed", "--reprice"]);
    assert_eq!(no_stock["totals"][0]["to_buy"], json!([5, 10]));
}

#[test]
fn one_stock_count_serves_each_offer_of_a_part_once() {
    let p = fasteners();
    p.revise("screw", json!({"unit_cost": "0.14", "pack": 2}));
    p.revise("screw", json!({"sku":"S-NEW"}));
    p.save(
        "box",
        "stock",
        "Bin",
        json!({"origin": "Count", "items": [
            {"item":"spare@1","qty":10},
            {"item":"screw@1","qty":3,"lot":"A"},
            {"item":"screw@3","qty":20},
            {"item":"screw@2","qty":3,"lot":"B"}
        ]}),
    );
    p.save(
        "mixed",
        "bom",
        "Both offers",
        json!({
            "uses": ["frame@1"],
            "lines": [
                {"slot": "old", "item": "screw@1", "qty": 4, "role": "Anchor"},
                {"slot": "new", "item": "screw@2", "qty": 4, "role": "Anchor"},
            ],
        }),
    );
    let view = p.ok(&["bom", "mixed", "--stock", "box"]);
    let totals: Vec<Value> = rows(&view["totals"])
        .iter()
        .map(|row| json!([row["item"], row["on_hand"], row["to_buy"]]))
        .collect();
    assert_eq!(totals, [json!(["screw@1", 6, 0]), json!(["screw@2", 2, 2])]);
    // A counted part used up on an earlier line differs from an absent count.
    p.save(
        "partial",
        "stock",
        "First bin",
        json!({"origin":"Partial count",
        "items":[{"item":"screw@1","qty":4}]}),
    );
    let used = p.ok(&["bom", "mixed", "--stock", "partial"]);
    assert_eq!(used["totals"][1]["on_hand"], 0);
    assert!(used["totals"][1].get("stock_assumed").is_none());
    let plan = p.ok(&["bom", "full", "--variant", "blue", "--stock", "partial"]);
    let coating = &plan["totals"][0];
    assert_eq!(coating["item"], "coat@1");
    assert_eq!(coating["on_hand"], 0);
    assert_eq!(coating["stock_assumed"], true);
    assert_eq!(coating["to_buy"], json!([1, 2]));
    let no_stock = p.ok(&["bom", "full", "--variant", "blue"]);
    assert!(no_stock["totals"][0]["on_hand"].is_null());
    assert!(no_stock["totals"][0].get("stock_assumed").is_none());
}

#[test]
fn another_offer_of_the_planned_part_is_not_a_deviation() {
    let p = fasteners();
    p.revise("screw", json!({"unit_cost": "0.14", "pack": 2}));
    p.save(
        "late",
        "build",
        "Later unit",
        json!({
            "configuration": "kit@1",
            "serial": "002",
            "origin": "Inspection",
            "items": [
                {"path": "base", "item": "screw@2", "qty": 4},
                {"path": "lid", "item": "frame@1", "qty": 1},
            ],
        }),
    );
    let view = p.ok(&["bom", "kit", "--built", "late"]);
    assert_eq!(view["built"]["deviations"], json!([]));
    assert_eq!(view["built"]["extra"], json!(["lid"]));
}

#[test]
fn a_bom_below_an_assembly_needs_a_root_bom_without_a_schematic() {
    let p = fasteners();
    p.save("box", "assembly", "Boxed kit", json!({"uses": ["full@1"]}));
    p.save(
        "kit",
        "configuration",
        "Frame kit",
        json!({"base": "kit@1", "roots": ["box@1"], "variant": "plain"}),
    );
    assert!(codes(&p.fail(&["check", "--config", "kit"], 1)).contains("bom-root"));
}

#[test]
fn a_total_beyond_the_counting_range_is_an_error() {
    let p = fasteners();
    p.save(
        "bulk",
        "bom",
        "Bulk order",
        json!({
            "uses": ["frame@1"],
            "lines": [{"slot": "kits", "item": "full@1", "qty": 1u64 << 62}],
        }),
    );
    p.fail(&["bom", "bulk", "--variant", "plain"], 2);
}

#[test]
fn selected_assembly_cannot_hide_a_second_unbilled_bom() {
    let p = fasteners();
    p.save(
        "omitted",
        "bom",
        "Another BOM",
        json!({
            "uses": ["frame@1"],
            "lines": [{"slot": "foot", "item": "screw@1", "role": "Hold foot"}],
        }),
    );
    p.save("box", "assembly", "Box", json!({"uses": ["omitted@1"]}));
    p.save(
        "kit",
        "configuration",
        "Boxed kit",
        json!({"base": "kit@1", "roots": ["full@1", "box@1"], "variant": "plain"}),
    );
    assert!(codes(&p.fail(&["check", "--config", "kit"], 1)).contains("bom-root"));
}

#[test]
fn a_total_beyond_decimal_precision_must_not_be_rounded() {
    let p = fasteners();
    p.save(
        "motor",
        "part",
        "Actuator",
        json!({
            "sku": "LARGE",
            "origin": "Quote",
            "currency": "USD",
            "unit_cost": "99999999999999.999999999999",
        }),
    );
    p.save(
        "batch",
        "bom",
        "Production batch",
        json!({
            "uses": ["frame@1"],
            "lines": [{"item": "motor@1", "slot": "load", "qty": 1001, "role": "Adjust panel"}],
        }),
    );
    p.fail(&["bom", "batch"], 2);
}

#[test]
fn routine_fasteners_share_a_justification_without_losing_usage() {
    let p = fasteners();
    let why = p.ok(&["why", "screw", "--config", "kit"]);
    let placements: BTreeSet<(&str, i64, &str)> = rows(&why["placements"])
        .iter()
        .map(|row| {
            (
                row["slot"].as_str().unwrap(),
                row["per_assembly"].as_i64().unwrap(),
                row["role"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        placements,
        BTreeSet::from([
            ("base", 4, "Anchor the frame"),
            ("edge", 3, "Hold one panel")
        ])
    );
}

#[test]
fn a_part_without_a_role_does_not_inherit_the_assembly_purpose() {
    let p = fasteners();
    p.save("trim", "part", "Optional badge", json!({"sku":"DECAL"}));
    let mut bill = p.edit("full");
    bill["lines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"slot":"badge","item":"trim@1","qty":1}));
    p.review(bill);
    p.revise("kit", json!({"roots":["full@2"]}));
    let why = p.ok(&["why", "trim", "--config", "kit"]);
    assert_eq!(nodes(&why), BTreeSet::from(["trim@1", "full@2"]));
    assert_eq!(why["placements"][0]["slot"], "badge");
    assert!(why["placements"][0]["role"].is_null());
    assert!(nodes(&p.ok(&["why", "screw", "--config", "kit"])).contains("secure@1"));
}

/// Bill the given references of the third schematic revision. Return the release check.
fn gate(p: &Project, config: &Value, refs: &[&str]) -> Value {
    let lines: Vec<Value> = refs
        .iter()
        .map(|r| json!({"item": "res@1", "slot": r, "position": format!("circuit@3:{r}")}))
        .collect();
    let base = p.ok(&["show", "parts"])["pin"].take();
    p.save(
        "parts",
        "bom",
        "Reader parts",
        json!({"base": base, "uses": ["board@1"], "lines": lines}),
    );
    let root = p.ok(&["show", "parts"])["pin"].take();
    let base = p.ok(&["show", "reader"])["pin"].take();
    let selection = json!({"base": base, "roots": [root], "compatibility": ["reuse@2"]});
    p.save(
        "reader",
        "configuration",
        "Reader",
        merge(config.clone(), selection),
    );
    p.fail(&["check", "--config", "reader"], 1)
}

#[test]
fn a_reference_excluded_in_the_source_needs_no_line_and_takes_no_part() {
    let p = Project::new();
    let (config, _) = reader(&p);
    let positions = fs::read_to_string(p.root.join("design/positions.json")).unwrap();
    let mut native: Value = serde_json::from_str(&positions).unwrap();
    native["components"]["H1"] = json!({
        "value": "Hole",
        "pins": {"1": "low"},
        "fields": {"Role": "Mount the board"},
        "exclude_from_bom": true,
    });
    native["components"]["R3"] = json!({
        "value": "0R", "pins": {"1":"out","2":"low"}, "dnp":true,
        "fields": {"Role":"Optional link"}
    });
    p.write("design/positions.json", native.to_string());
    p.review(p.edit("circuit"));
    p.revise("reuse", json!({"replacement": "circuit@3"}));
    let report = gate(&p, &config, &["R1", "R2"]);
    let found = codes(&report);
    for code in [
        "missing-line",
        "unknown-position",
        "excluded-position",
        "dnp",
        "critical-omission",
    ] {
        assert!(!found.contains(code), "{code}");
    }
    let report = gate(&p, &config, &["R1", "R2", "H1", "R3"]);
    assert!(codes(&report).contains("excluded-position"));
    assert!(codes(&report).contains("dnp"));
}

#[test]
fn find_the_roles_of_a_purchased_item_and_the_owner_of_a_position() {
    let p = Project::new();
    reader(&p);
    let why = p.ok(&["why", "res", "--config", "reader"]);
    assert!(nodes(&why).contains("select@1"));
    let roles: BTreeMap<&str, &str> = rows(&why["placements"])
        .iter()
        .map(|row| {
            (
                row["position"].as_str().unwrap(),
                row["role"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        roles,
        BTreeMap::from([("circuit@2:R1", "Bias high"), ("circuit@2:R2", "Bias low")])
    );
    assert_eq!(why["placements"][0]["pins"]["1"], "high");
    let single = p.ok(&["why", "circuit:R2", "--config", "reader"]);
    assert_eq!(rows(&single["placements"]).len(), 1);
    assert_eq!(single["placements"][0]["item"], "res@1");
    assert_eq!(single["placements"][0]["source"], "parts@1");
    let circuit = rows(&single["nodes"])
        .iter()
        .find(|row| row["pin"] == "circuit@2")
        .unwrap();
    assert_eq!(circuit["read"]["path"], "design/positions.json");
}

#[test]
fn an_all_excluded_sheet_has_no_lines_but_stays_in_the_configured_bill() {
    let p = Project::new();
    let (config, _) = reader(&p);
    p.write("design/socket.json",json!({"components":{"J1":{
        "value":"Socket","pins":{"1":"out"},"fields":{"Role":"Connect the probe"},"exclude_from_bom":true
    }}}).to_string());
    p.save(
        "socket",
        "schematic",
        "Socket",
        json!({
            "uses":["divider@1"],"read":{"path":"design/socket.json"}
        }),
    );
    p.revise(
        "result",
        json!({"subjects":["board@1","circuit@2","socket@1"]}),
    );
    p.revise(
        "reader",
        merge(
            config,
            json!({"roots":["parts@1","socket@1"],"evidence":["result@2"]}),
        ),
    );
    p.ok(&["check", "--config", "reader"]);
    let bill = p.ok(&["bom", "reader"]);
    assert_eq!(bill["native_omissions"][0]["position"], "socket@1:J1");
    assert_eq!(
        bill["native_omissions"],
        p.ok(&["review", "reader"])["native_omissions"]
    );
    assert_eq!(p.ok(&["bom", "parts"])["native_omissions"], json!([]));
}

#[test]
fn one_bill_can_install_or_omit_a_position_by_variant() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let (config, _) = reader(&p);
    let mut spec = p.edit("parts");
    spec["variants"] = json!(["normal", "fixture"]);
    spec["lines"][1]["variants"] = json!(["normal"]);
    spec["omit"].as_array_mut().unwrap().push(json!({
        "position":"circuit@2:R2","variants":["other"],"reason":"Fixture supplies low side"
    }));
    p.cli(&["save", "-"], Some(spec.clone()), 2);
    spec["omit"][1]["variants"] = json!(["fixture"]);
    p.review(spec);
    let mut unresolved = merge(config.clone(), json!({"roots":["parts@2"]}));
    unresolved.as_object_mut().unwrap().remove("variant");
    p.save(
        "pending",
        "configuration",
        "Choose a population",
        unresolved,
    );
    p.revise("pending", json!({"variant":"other"}));
    for rejected in ["pending@1", "pending@2"] {
        let report = p.fail(&["check", "--config", rejected], 1);
        assert_eq!(codes(&report), BTreeSet::from(["variant"]));
        assert_eq!(
            report["diagnostics"][0]["candidates"],
            json!(["normal", "fixture"])
        );
    }
    p.revise("reader", json!({"roots":["parts@2"]}));
    p.save(
        "socket",
        "configuration",
        "Test fixture",
        merge(config, json!({"roots":["parts@2"],"variant":"fixture"})),
    );
    let normal = p.ok(&["review", "reader"]);
    let fixture = p.ok(&["review", "socket"]);
    // Installing and omitting the same position in distinct variants is valid.
    p.ok(&["check"]);
    assert_eq!(rows(&normal["omissions"]).len(), 1);
    assert_eq!(normal["omissions"][0]["design"], "board@1");
    assert_eq!(rows(&fixture["omissions"]).len(), 2);
    let role = &fixture["omissions"][1];
    assert_eq!(role["position"], "circuit@2:R2");
    assert_eq!(role["role"], "Bias low");
    assert_eq!(role["source"], "parts@2");
    assert_eq!(role["reason"], "Fixture supplies low side");
    // Neither the supplied board nor a routine role needs a critical warning.
    for selection in ["reader", "socket"] {
        assert_eq!(
            p.ok(&["check", "--config", selection])["critical_omissions"],
            json!([])
        );
    }
    let delta = p.ok(&["diff", "reader", "socket"]);
    assert_eq!(
        delta["variant"],
        json!({"before":"normal","after":"fixture"})
    );
    assert!(delta.get("selection").is_none());
    p.commit("Describe both variants in one bill");
    for (name, selection, qty) in [("standard", "reader@2", 2), ("trial", "socket@1", 1)] {
        let baseline = p.ok(&["release", name, selection]);
        assert_eq!(baseline["bom"]["totals"][0]["installed"], qty);
        assert_eq!(rows(&baseline["bom"]["omissions"]).len(), 3 - qty);
        assert_eq!(p.ok(&["verify", name]), baseline);
        assert_eq!(p.ok(&["bom", "--release", name]), baseline["bom"]);
    }
    let mut conflicting = p.edit("parts");
    conflicting["omit"][1]["variants"] = json!(["normal", "fixture"]);
    p.cli(&["save", "-"], Some(conflicting), 0);
    let report = p.fail(&["check"], 1);
    let duplicates: Vec<_> = rows(&report["diagnostics"])
        .iter()
        .filter(|d| d["code"] == "duplicate-position")
        .collect();
    assert_eq!(duplicates.len(), 1);
    assert_eq!(duplicates[0]["pin"], "parts@3");
    assert_eq!(duplicates[0]["variant"], "normal");
    p.ok(&["check", "--config", "socket"]);
}
