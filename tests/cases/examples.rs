use crate::support::{
    examples::{bench, generated, host},
    *,
};

#[test]
fn firmware() {
    check_firmware(host());
}

fn check_firmware(p: Project) {
    let result = p.ok(&["show", "host-run"]);
    assert_eq!(result["execution"]["exit"], 0);
    assert!(
        result["spec"]["observed"]
            .as_str()
            .unwrap()
            .contains("4096 codes assigned")
    );
    p.write("firmware/levels.c", "/* changed */");
    assert!(codes(&p.fail(&["check", "--config", "kit"], 1)).contains("stale"));
}

#[test]
fn reader() {
    check_reader(bench());
}

fn check_reader(p: Project) {
    let report = p.ok(&["show", "fit-run"]);
    assert!(
        report["spec"]["observed"]
            .as_str()
            .unwrap()
            .contains("0.1700 mm")
    );
    p.write("mechanical/__pycache__/model.pyc", "temporary data");
    p.write("electrical/sense_divider.kicad_prl", "editor state");
    p.ok(&["check", "--config", "kit"]);
    let high = p.ok(&["why", "circuit:R1", "--config", "kit"]);
    assert_eq!(high["position"]["title"], "Divider high side");
    assert!(nodes(&high).contains("architecture@1"));
    assert_eq!(p.ok(&["bom", "--release", "baseline"])["variant"], "bench");
    p.write("mechanical/interface.json", "{}");
    let changed = p.fail(&["check", "--config", "kit"], 1);
    let review = strings(&changed["data"]["needs_review"]);
    assert!(BTreeSet::from(["carrier@1", "cover@1", "fit-run@1"]).is_subset(&review));
    assert!(!review.contains("circuit@1"));
}

#[test]
fn failed_assembly_measurement_overrules_a_board_calculation() {
    contradiction(bench());
}

fn contradiction(p: Project) {
    p.write("checks/bench.txt", "Unloaded ratio 0.52");
    p.save(
        "bench",
        "test",
        "Measure the sample",
        json!({"uses":["sample@1"],"mode":"measurement",
        "method":"Read both voltages","conditions":"Unloaded"}),
    );
    p.save(
        "bench-result",
        "evidence",
        "Assembled reader",
        json!({"test":"bench@1","subjects":["device@1"],
        "outcome":"fail","observed":"0.52","conditions":"Unloaded","sources":["checks/bench.txt"]}),
    );
    p.commit("Add contradictory observation");
    let check = ["check", "--config", "kit"];
    let report = p.fail(&check, 1);
    assert!(codes(&report).contains("conflicting-evidence"));
    let passes: BTreeMap<_, _> = report["data"]["matrix"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["requirement"].as_str().unwrap(), &r["passes"]))
        .collect();
    assert_eq!(passes["sample@1"], &json!([]));
    assert_eq!(passes["mount@1"], &json!(["fit-run@1"]));
    p.fail(&["release", "invalid", "kit@1"], 1);
    p.ok(&["verify", "baseline"]);
    p.revise("device", json!({}));
    p.revise("materials", json!({"uses":["device@2"]}));
    p.revise("kit", json!({"roots":["materials@2"]}));
    p.commit("Reissue the assembly without a retest");
    let blocked = p.fail(&["release", "repinned", "kit@2"], 1);
    assert!(codes(&blocked).contains("conflicting-evidence"));
    let report = p.fail(&check, 1);
    assert!(strings(&report["data"]["needs_review"]).contains("bench-result@1"));
    assert!(strings(&report["data"]["needs_review"]).contains("ratio-run@1"));
    p.ok(&["retire", "bench-result@1", "--reason", "End the trial"]);
    assert!(codes(&p.fail(&check, 1)).contains("conflicting-evidence"));

    p.write(
        "checks/bench.txt",
        "Repeat after recalibration. Unloaded ratio 0.50",
    );
    p.revise(
        "bench-result",
        json!({"subjects":["device@2"],"observed":"0.50","outcome":"pass"}),
    );
    p.commit("Review the repeated measurement");
    p.ok(&check);
    let release = p.ok(&["release", "retested", "kit@2"]);
    assert_eq!(
        release["records"]["bench-result@2"],
        p.ok(&["show", "bench-result@2"])["digest"]
    );
    p.write("checks/bench.txt", "Changed after the review");
    let stale = p.fail(&check, 1);
    assert!(strings(&stale["data"]["needs_review"]).contains("bench-result@2"));
    assert!(codes(&stale).contains("conflicting-evidence"));
    p.commit("Change the report after review");
    p.fail(&["release", "unsubstantiated", "kit@2"], 1);
    assert_eq!(p.ok(&["verify", "retested"]), release);
    p.ok(&["verify", "baseline"]);
}

#[test]
fn dropping_an_entire_branch_cannot_erase_a_reviewed_need() {
    drop_branch(bench());
}

fn drop_branch(p: Project) {
    p.revise("device", json!({"uses":["board@1"]}));
    let mut materials = p.edit("materials");
    materials["lines"]
        .as_array_mut()
        .unwrap()
        .retain(|r| r["slot"] == "reader");
    p.review(merge(materials, json!({"uses":["device@2"]})));
    p.revise(
        "kit",
        json!({"roots":["materials@2"],"evidence":["ratio-run@1"]}),
    );
    p.commit("Drop the mechanical branch");
    let report = p.fail(&["release", "incomplete", "kit@2"], 1);
    assert!(codes(&report).contains("unallocated"));
    let review = p.ok(&["review", "kit"]);
    let unallocated: Vec<_> = review["unallocated"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["pin"])
        .collect();
    assert_eq!(unallocated, ["seat@1"]);
    p.ok(&["verify", "baseline"]);
}

#[test]
fn bill_accounts_for_the_board_and_mechanical_designs() {
    missing_materials(bench());
}

fn missing_materials(p: Project) {
    for (id, slots) in [
        ("populated", &["pcb"][..]),
        ("materials", &["carrier", "cover"]),
    ] {
        let mut edit = p.edit(id);
        edit["lines"]
            .as_array_mut()
            .unwrap()
            .retain(|r| !slots.contains(&r["slot"].as_str().unwrap()));
        if id == "materials" {
            edit["lines"][0]["item"] = json!("populated@2");
        }
        p.review(edit);
    }
    p.revise("kit", json!({"roots":["materials@2"]}));
    p.commit("Remove three design lines");
    let report = p.fail(&["release", "short", "kit@2"], 1);
    let mut missing: Vec<_> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "missing-material")
        .map(|d| d["pin"].as_str().unwrap())
        .collect();
    missing.sort_unstable();
    assert_eq!(missing, ["board@1", "carrier@1", "cover@1"]);
    let released = p.ok(&["bom", "--release", "baseline"]);
    let designs: BTreeMap<_, _> = released["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| {
            row.get("design")
                .map(|d| (row["path"].as_str().unwrap(), d.as_str().unwrap()))
        })
        .collect();
    assert_eq!(
        designs,
        BTreeMap::from([
            ("reader/pcb", "board@1"),
            ("carrier", "carrier@1"),
            ("cover", "cover@1")
        ])
    );
    let why = p.ok(&["why", "lid", "--config", "kit@1"]);
    assert_eq!(why["placements"][0]["design"], "cover@1");
}

mod generated_projects {
    use super::*;

    #[test]
    #[ignore = "uses the Python example generator and host compiler"]
    fn firmware() {
        check_firmware(generated("firmware", false));
    }

    #[test]
    #[ignore = "uses the Python example generator"]
    fn reader() {
        check_reader(generated("reader", false));
    }

    #[test]
    #[ignore = "uses the Python example generator"]
    fn failed_assembly_measurement_overrules_a_board_calculation() {
        contradiction(generated("reader", false));
    }

    #[test]
    #[ignore = "uses the Python example generator"]
    fn dropping_an_entire_branch_cannot_erase_a_reviewed_need() {
        drop_branch(generated("reader", false));
    }

    #[test]
    #[ignore = "uses the Python example generator"]
    fn bill_accounts_for_the_board_and_mechanical_designs() {
        missing_materials(generated("reader", false));
    }
}

#[test]
#[ignore = "requires the Python examples, KiCad and build123d"]
fn native_scope() {
    let p = generated("reader", true);
    let impact = p.ok(&["impact", "mechanical/interface.json", "--config", "kit"]);
    assert!(nodes(&impact).contains("fit-run@1"));
    assert!(!nodes(&impact).contains("rules-run@1"));
    let result = p.ok(&["show", "rules-run"]);
    assert_eq!(result["execution"]["exit"], 0);
    assert!(
        result["spec"]["observed"]
            .as_str()
            .unwrap()
            .contains("allowed footprint library warnings")
    );
    let path = p.root.join("electrical/sense_divider.kicad_sch");
    let schematic = fs::read_to_string(&path).unwrap();
    let (front, r1) = schematic
        .split_once(r#"(property "Reference" "R1""#)
        .unwrap();
    fs::write(
        &path,
        format!(
            r#"{front}(property "Reference" "R1"{}"#,
            r1.replacen("10k", "22k", 1)
        ),
    )
    .unwrap();
    let changed = p.revise("circuit", json!({}));
    let mismatch = p.fail(
        &[
            "run",
            "--test",
            "rules@1",
            "--subject",
            "circuit@2",
            "--id",
            "compare",
            "--local-output",
            "--tool",
            "KiCad 10",
            "--",
            "python3",
            "-B",
            "checks/divider.py",
            "--kicad",
        ],
        1,
    );
    assert_eq!(mismatch["data"]["spec"]["outcome"], "fail");
    let row = p.ok(&["activity", "--operation", "run", "--pin", "compare"]);
    let id = row["events"][0]["id"].as_str().unwrap();
    let detail = p.ok(&["activity", "--event", id, "--output"]);
    assert!(
        detail["output"]["stderr"]["tail"]
            .as_str()
            .unwrap()
            .contains("The components differ")
    );
    assert_eq!(changed["export_review"]["code"], "unchanged-export");
}

#[test]
#[ignore = "requires the Python firmware example and Clang with ARM support"]
fn arm_firmware() {
    check_firmware(generated("firmware", true));
}
