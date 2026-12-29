use super::kicad::EXPORT;
use crate::support::*;

fn divider() -> Project {
    let p = Project::new();
    p.init();
    p.save("sense", "need", "Read the input", json!({}));
    p.save(
        "scale",
        "function",
        "Attenuate the signal",
        json!({"uses":["sense@1"]}),
    );
    p.save(
        "divider",
        "proposal",
        "Use a ratio",
        json!({"uses":["scale@1"]}),
    );
    p.write("design/budget.py", "# Synthetic calculation");
    p.save(
        "bounds",
        "calculation",
        "Limit ratio error",
        json!({"uses":["scale@1"],"sources":["design/budget.py"]}),
    );
    p.write("design/input.kicad_sch", "synthetic input");
    p
}

fn schematic(p: &Project) -> Value {
    p.write("design/input.xml", EXPORT);
    json!({"uses":["divider@1"],"sources":["design/input.kicad_sch"],
           "read":{"path":"design/input.xml","format":"kicad"}})
}

#[test]
fn unchanged_export_after_a_schematic_edit_calls_for_a_native_comparison() {
    let p = divider();
    p.save("input", "schematic", "Reader", schematic(&p));
    p.revise("input", json!({"title":"Sense input"}));
    assert!(p.ok(&["show", "input"]).get("export_review").is_none());
    p.write("design/input.kicad_sch", "new component value");
    let edit = p.edit("input");
    let preview = p.cli(&["save", "-", "--dry-run"], Some(edit.clone()), 0);
    let next = p.review(edit);
    let note = &next["export_review"];
    assert_eq!(note["code"], "unchanged-export");
    assert_eq!(note["pin"], "input@3");
    assert_eq!(note["path"], "design/input.xml");
    assert_eq!(note["sources"], json!(["design/input.kicad_sch"]));
    assert_eq!(preview["data"]["export_review"], *note);
    assert_eq!(p.ok(&["show", "input"])["export_review"], *note);
    assert_eq!(
        p.fail(&["check"], 1)["data"]["export_reviews"],
        json!([note])
    );
    let file = fs::read_to_string(p.root.join(".engtrace/records/input/000000003.json")).unwrap();
    assert!(!file.contains("export_review"));
    let relabel = p.revise("input", json!({"title":"Probe"}));
    assert_eq!(relabel["export_review"]["code"], "unchanged-export");
    // A computed advisory must not be written to a draft during repin.
    p.revise("divider", json!({"title":"Compact divider"}));
    p.ok(&["repin", "--replace", "divider@1=divider@2", "input@4"]);
    let updated = p.ok(&["show", "input@5"]);
    assert_eq!(updated["export_review"]["base"], "input@2");
    assert_eq!(updated["spec"]["uses"], json!(["divider@2"]));
    let draft = fs::read_to_string(p.root.join(".engtrace/records/input/000000005.json")).unwrap();
    assert!(!draft.contains("export_review"));
    p.write(
        "design/input.xml",
        EXPORT.replacen("<value>10k</value>", "<value>22k</value>", 1),
    );
    let new = p.revise("input", json!({}));
    assert!(new.get("export_review").is_none());
    assert_eq!(p.fail(&["check"], 1)["data"]["export_reviews"], json!([]));
    p.save(
        "prior",
        "configuration",
        "Prior circuit",
        json!({"variant":"standard","roots":["input@3"]}),
    );
    assert_eq!(p.ok(&["review", "prior"])["export_reviews"], json!([note]));
}

#[test]
fn a_changed_kicad_value_with_an_unchanged_sheet_also_needs_comparison() {
    let p = divider();
    p.save("input", "schematic", "Reader", schematic(&p));
    p.write("design/input.xml", format!("{EXPORT}\n"));
    assert!(p.revise("input", json!({})).get("export_review").is_none());
    p.write(
        "design/input.xml",
        EXPORT.replacen("<value>10k</value>", "<value>22k</value>", 1),
    );
    let note = &p.revise("input", json!({}))["export_review"];
    assert_eq!(note["code"], "unchanged-schematic");
    assert_eq!(note["sources"], json!(["design/input.kicad_sch"]));
    assert_eq!(note["base"], "input@2");
    assert_eq!(
        p.fail(&["check"], 1)["data"]["export_reviews"],
        json!([note])
    );
    let edit = p.revise("input", json!({"title":"Probe"}));
    assert_eq!(edit["export_review"]["base"], "input@2");
    p.write("design/input.kicad_sch", "matching 22k schematic");
    assert!(p.revise("input", json!({})).get("export_review").is_none());
}

fn single_position(p: &Project, fields: Value) {
    let positions =
        json!({"components":{"R9":{"value":"1k","pins":{"1":"high","2":"low"},"fields":{}}}});
    p.write("design/positions.json", positions.to_string());
    p.save(
        "r9",
        "position",
        "Input",
        merge(json!({"uses":["scale@1"],"ref":"R9"}), fields),
    );
    p.save(
        "input",
        "schematic",
        "Reader",
        json!({"uses":["divider@1","r9@1"],
        "sources":["design/input.kicad_sch"],"read":{"path":"design/positions.json"}}),
    );
}

#[test]
fn native_reference_coverage_and_two_equal_values_with_different_roles() {
    let p = divider();
    let mut sch = schematic(&p);
    for (reference, title, peer) in [("R1", "Input leg", "R2"), ("R2", "Return leg", "R1")] {
        p.save(
            &reference.to_lowercase(),
            "position",
            title,
            json!({
                "uses":["scale@1"],"ref":reference,"unit":"ohm","limits":{"min":9900,"max":10100},
                "coupled":[peer],"critical":true,"basis":"bounds@1","conditions":"At assembly"
            }),
        );
    }
    sch["uses"] = json!(["divider@1", "r1@1", "r2@1"]);
    p.save("input", "schematic", "Reader", sch);
    let r = p.fail(&["check"], 1);
    let absent: BTreeSet<_> = r["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "untraced-position")
        .map(|d| d["ref"].as_str().unwrap())
        .collect();
    assert_eq!(absent, BTreeSet::from(["J1", "TP1", "H1"]));
    let why = p.ok(&["why", "input@1:R1"]);
    assert_eq!(why["position"]["pins"]["1"], "/VBAT");
    assert_eq!(why["position"]["value"], "10k");
    assert_eq!(why["position"]["tolerance"], "1%");
    assert_eq!(
        nodes(&why),
        BTreeSet::from(["scale@1", "sense@1", "bounds@1", "r1@1"])
    );
    assert!(nodes(&p.ok(&["impact", "r1"])).contains("r2@1"));
    let fit = &[
        "fit",
        "input:R1",
        "--nominal",
        "10000",
        "--unit",
        "ohm",
        "--tolerance",
    ][..];
    p.ok(&[fit, &["1%"]].concat());
    assert!(codes(&p.fail(&[fit, &["2%"]].concat(), 1)).contains("range"));
}

#[test]
fn screening_distinguishes_an_undefined_range_from_an_open_bound() {
    for (fields, message) in [
        (json!({}), "No substitution limits"),
        (
            json!({"unit":"ohm","limits":{"min":950,"max":null}}),
            "unresolved",
        ),
    ] {
        let p = divider();
        single_position(&p, fields);
        let reply = p.fail(
            &[
                "fit",
                "input:R9",
                "--nominal",
                "1000",
                "--unit",
                "ohm",
                "--tolerance",
                "1%",
            ],
            2,
        );
        assert!(codes(&reply).contains("open-limit"));
        assert!(
            reply["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains(message)
        );
    }
}

#[test]
fn open_limit_and_missing_basis_are_not_proof() {
    let p = divider();
    single_position(
        &p,
        json!({"unit":"ohm","limits":{"min":950,"max":null},"tolerance":10,"critical":true}),
    );
    assert!(BTreeSet::from(["open-limit", "no-basis"]).is_subset(&codes(&p.fail(&["check"], 1))));
}

#[test]
fn unrecognized_dnp_is_not_an_installed_part() {
    let p = divider();
    p.write(
        "design/input.xml",
        EXPORT.replace(
            r#"<comp ref="R1">"#,
            r#"<comp ref="R1"><property name="dnp"/>"#,
        ),
    );
    assert_eq!(p.ok(&["kicad", "design/input.xml"])["R1"]["dnp"], true);
}

#[test]
fn explicit_compatibility_only_changes_one_edge_for_one_configuration() {
    let p = divider();
    single_position(&p, json!({}));
    p.write("design/rev-a.kicad_pcb", "layout A");
    p.save(
        "board",
        "pcb",
        "Reader board",
        json!({"uses":["input@1"],"goal":"Minimize area",
        "constraints":["Keep test access"],"sources":["design/rev-a.kicad_pcb"]}),
    );
    p.save("readout","test","Inspect the board revision",json!({
        "uses":["sense@1"], "mode":"native", "method":"Read the layout label", "conditions":"Source"
    }));
    p.ok(&[
        "run",
        "--test",
        "readout@1",
        "--subject",
        "board@1",
        "--id",
        "previous",
        "--reviewed-by",
        "tester",
        "--tool",
        "grep",
        "--",
        "grep",
        "layout A",
        "design/rev-a.kicad_pcb",
    ]);
    p.write("design/input.kicad_sch", "edited annotation");
    p.revise("input", json!({}));
    p.save(
        "unit",
        "configuration",
        "Reader",
        json!({"roots":["board@1"],"variant":"standard","evidence":["previous@1"]}),
    );
    let check = ["check", "--config", "unit"];
    assert!(codes(&p.fail(&check, 1)).contains("outdated"));
    p.save("reuse","compatibility","Keep board",json!({"board":"board@1","previous":"input@1",
        "replacement":"input@2","reason":"Only an annotation changed","conditions":"Existing stock"}));
    assert!(codes(&p.fail(&check, 1)).contains("outdated"));
    p.revise("unit", json!({"compatibility":["reuse@1"]}));
    let new = p.fail(&check, 1);
    assert!(!codes(&new).contains("outdated"));
    assert!(codes(&new).contains("execution-inputs"));
    assert!(!strings(&new["data"]["pins"]).contains("input@1"));
    assert!(strings(&new["data"]["pins"]).contains("input@2"));
    assert_eq!(p.ok(&["show", "board"])["spec"]["uses"], json!(["input@1"]));
    assert!(nodes(&p.ok(&["why", "unit@1"])).contains("input@1"));
}

#[test]
fn group_can_inherit_two_different_roles_and_one_limit() {
    let p = divider();
    let roles = json!({"roles":[{"refs":["R1","R2"],"unit":"ohm","basis":"bounds@1","critical":true,
        "limits":{"min":9900,"max":10100},"conditions":"Static","coupled":true}]});
    p.save("input", "schematic", "Reader", merge(schematic(&p), roles));
    for (reference, peer, title) in [
        ("R1", "R2", "Divider high side"),
        ("R2", "R1", "Divider low side"),
    ] {
        let why = p.ok(&["why", &format!("input:{reference}")]);
        assert_eq!(why["position"]["title"], title);
        assert_eq!(why["position"]["coupled"], json!([peer]));
    }
}

#[test]
fn a_native_role_can_have_a_separately_revisioned_peer_on_one_sheet() {
    let p = divider();
    p.save(
        "upper",
        "position",
        "Input leg",
        json!({
            "ref":"R1","uses":["scale@1"],"coupled":["R2"]
        }),
    );
    let sheet = schematic(&p);
    p.save(
        "input",
        "schematic",
        "Reader",
        merge(sheet.clone(), json!({"uses":["divider@1","upper@1"]})),
    );
    p.save("other", "schematic", "Independent copy", sheet);
    let impact = p.ok(&["impact", "input:R2"]);
    assert_eq!(nodes(&impact), BTreeSet::from(["input@1", "upper@1"]));
    let lower = &p.ok(&["why", "input:R2"])["position"];
    assert_eq!(lower["coupled"], json!(["R1"]));
    assert_eq!(lower["title"], "Divider low side");
    assert_eq!(
        nodes(&p.ok(&["impact", "other:R2"])),
        BTreeSet::from(["other@1"])
    );
    assert!(
        p.ok(&["why", "other:R2"])["position"]
            .get("coupled")
            .is_none()
    );
}

#[test]
fn conflicting_native_and_authored_tolerance_is_rejected_at_save() {
    let p = divider();
    let spec = merge(
        schematic(&p),
        json!({"id":"input","kind":"schematic","title":"Reader",
        "roles":[{"refs":["R1"],"tolerance":"2%"}]}),
    );
    p.cli(&["save", "-"], Some(spec), 2);
    assert_eq!(p.ok(&["list", "--kind", "schematic"]), json!([]));
}

#[test]
fn one_sided_limits_and_fractional_tolerance_are_exact() {
    let p = divider();
    p.write(
        "design/positions.json",
        json!({"components":{"R1":{"value":"0.3","pins":{"1":"A","2":"B"}}}}).to_string(),
    );
    p.save(
        "input",
        "schematic",
        "Reader",
        json!({"uses":["divider@1"],"read":{"path":"design/positions.json"},
        "roles":[{"refs":["R1"],"title":"Sense","limits":{"max":0.33},"unit":"ohm",
                  "tolerance":"10%","conditions":"Initial"}]}),
    );
    let args = &[
        "fit",
        "input:R1",
        "--nominal",
        "0.3",
        "--unit",
        "ohm",
        "--tolerance",
    ][..];
    assert_eq!(p.ok(&[args, &["10%"]].concat())["within_limits"], true);
    assert!(codes(&p.fail(&[args, &["10.1%"]].concat(), 1)).contains("range"));
    p.fail(&[args, &["-1%"]].concat(), 2);
}

#[test]
fn fit_cannot_read_the_other_variants_schematic() {
    let p = divider();
    let mut role = json!({"refs":["R1"],"unit":"ohm","limits":{"min":9800,"max":10200},"conditions":"Initial"});
    p.save(
        "input",
        "schematic",
        "Reader",
        merge(schematic(&p), json!({"roles":[role]})),
    );
    role["limits"] = json!({"max":10100});
    p.revise("input", json!({"title":"Revised","roles":[role]}));
    p.save(
        "unit",
        "configuration",
        "Selected reader",
        json!({"variant":"small","roots":["input@2"]}),
    );
    for (id, code) in [("input:R1", 1), ("input@1:R1", 2)] {
        p.fail(
            &[
                "fit",
                id,
                "--unit",
                "ohm",
                "--nominal",
                "10000",
                "--tolerance",
                "2%",
                "--config",
                "unit",
            ],
            code,
        );
    }
}

#[test]
fn native_value_notation_preserves_units_and_digit_positions() {
    let p = divider();
    let mut parts = json!({});
    let mut roles = Vec::new();
    for (reference, value, unit, nominal) in [
        ("R1", "10kΩ", "ohm", 10000.0),
        ("R2", "4k7", "ohm", 4700.0),
        ("R3", "0R1", "ohm", 0.1),
        ("R4", "10 k", "ohm", 10000.0),
        ("C1", "100nF", "F", 1e-7),
        ("C2", "4µ7", "F", 4.7e-6),
        ("C3", "10pF", "ohm", 1e-11),
        ("R5", "10k 1%", "ohm", 10000.0),
    ] {
        parts[reference] = json!({"value":value,"pins":{"1":"in","2":"out"},
             "fields":{"Role":"Input filter","Tolerance":"±0.1%"}});
        roles.push(json!({"refs":[reference],"unit":unit,
            "limits":{"min":nominal*0.998,"max":nominal*1.002},"conditions":"Initial"}));
    }
    p.write("design/net.json", json!({"components":parts}).to_string());
    p.save(
        "input",
        "schematic",
        "Reader",
        json!({"uses":["divider@1"],"read":{"path":"design/net.json"},
        "sources":["design/input.kicad_sch"],"roles":roles}),
    );
    let report = p.fail(&["check"], 1);
    let findings: Vec<_> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["ref"].as_str().unwrap(), d["code"].as_str().unwrap()))
        .collect();
    assert_eq!(findings, [("C3", "invalid"), ("R5", "invalid")]);
    assert_eq!(p.ok(&["why", "input:R2"])["position"]["value"], "4k7");
}

#[test]
fn the_working_check_distinguishes_unplaced_missing_and_unexplained_positions() {
    let p = divider();
    p.draft(
        "r9",
        "position",
        "Input",
        json!({"uses":["sense@1"],"ref":"R9"}),
    );
    p.draft(
        "input",
        "schematic",
        "Provisional circuit",
        json!({
            "uses":["scale@1"],"sources":["design/input.kicad_sch"]
        }),
    );
    p.draft("board", "pcb", "Layout", json!({"uses":["input@1"]}));
    let initial = p.fail(&["check"], 1);
    assert_eq!(
        codes(&initial),
        BTreeSet::from(["concept", "inventory", "objective", "unplaced"])
    );

    p.write(
        "design/input.json",
        r#"{"components":{"R1":{"value":"1k","pins":{"1":"high","2":"low"}}}}"#,
    );
    p.revise("input",json!({
        "uses":["divider@1","r9@1"],"read":{"path":"design/input.json"},"roles":[{"refs":["R1"]}]
    }));
    p.revise(
        "board",
        json!({"uses":["input@2"],"goal":"Short connections","constraints":["Access"]}),
    );
    let next = p.fail(&["check"], 1);
    let diagnostics: BTreeMap<_, _> = next["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["code"].as_str().unwrap(), r["ref"].as_str().unwrap()))
        .collect();
    assert_eq!(
        diagnostics,
        BTreeMap::from([
            ("missing-position", "R9"),
            ("no-role", "R1"),
            ("no-function", "R9")
        ])
    );
}

#[test]
fn why_one_position_distinguishes_its_basis_from_shared_schematic_inputs() {
    let p = divider();
    p.save(
        "connect",
        "function",
        "Bring power to the board",
        json!({"uses":["sense@1"]}),
    );
    p.save(
        "jack",
        "position",
        "Supply the input",
        json!({"uses":["connect@1"],"ref":"J1"}),
    );
    let mut sch = schematic(&p);
    sch["uses"] = json!(["divider@1", "jack@1"]);
    sch["roles"] = json!([{"refs":["R1","R2"],"basis":"bounds@1","unit":"ohm",
        "limits":{"min":9900,"max":10100},"coupled":true}]);
    p.save("input", "schematic", "Reader", sch);
    p.save(
        "choice",
        "decision",
        "Select the divider",
        json!({
            "choice":"divider@1","options":["divider@1"],"reason":"Use the existing board"
        }),
    );
    p.save(
        "kit",
        "configuration",
        "Reader",
        json!({
            "variant":"bench","roots":["input@1"],"decisions":["choice@1"]
        }),
    );
    let common = BTreeSet::from(["choice@1", "divider@1", "input@1", "scale@1", "sense@1"]);
    let mut resistor = common.clone();
    resistor.insert("bounds@1");
    assert_eq!(
        nodes(&p.ok(&["why", "input:R1", "--config", "kit"])),
        resistor
    );
    let mut jack = common.clone();
    jack.extend(["jack@1", "connect@1"]);
    assert_eq!(nodes(&p.ok(&["why", "input:J1", "--config", "kit"])), jack);
    assert_eq!(
        nodes(&p.ok(&["why", "input:C1", "--config", "kit"])),
        common
    );
    assert!(!nodes(&p.ok(&["why", "input:C1"])).contains("bounds@1"));
    let full = p.ok(&["why", "input", "--config", "kit"]);
    assert!(resistor.is_subset(&nodes(&full)) && jack.is_subset(&nodes(&full)));
}
