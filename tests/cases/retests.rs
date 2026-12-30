//! Negative observations follow the affected components across configurations.
use crate::support::*;

fn fixture() -> Project {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.save(
        "close",
        "need",
        "Close under load",
        json!({
            "origin":"Bench requirement","conditions":"Full load","criterion":"Gap below 1 mm",
            "verification":"measurement"
        }),
    );
    p.save(
        "probe",
        "test",
        "Measure the gap",
        json!({"uses":["close@1"],"mode":"measurement",
        "method":"Measure the largest gap","conditions":"Full load"}),
    );
    for part in ["carrier", "cover", "lid"] {
        let path = format!("design/{part}.scad");
        p.write(&path, format!("// {part}\ncube(10);\n"));
        p.draft(
            part,
            "mechanical",
            part,
            json!({"sources":[path],"uses":["close@1"],
            "goal":"Limit the gap","constraints":["Fit the gauge"]}),
        );
    }
    p
}

fn result(p: &Project, id: &str, subjects: Value, outcome: &str) {
    let path = format!("reports/{id}.txt");
    let gap = if outcome == "pass" {
        "0.3 mm"
    } else {
        "1.2 mm"
    };
    p.write(&path, gap);
    p.save(
        id,
        "evidence",
        "Closure",
        json!({
            "subjects":subjects,"test":"probe@1","outcome":outcome,"observed":gap,
            "conditions":"Full load","sources":[path]
        }),
    );
}

fn select(p: &Project, id: &str, roots: Value) {
    let reading = format!("{id}-gap");
    result(p, &reading, roots.clone(), "pass");
    p.save(
        id,
        "configuration",
        id,
        json!({
            "variant":id,"roots":roots,"evidence":[format!("{reading}@1")]
        }),
    );
}

fn blocked(p: &Project, config: &str, subjects: Value) {
    let r = p.fail(&["release", "unchecked", config], 1);
    let issue = conflict(&r);
    assert_eq!(issue["pin"], "bench@1");
    assert_eq!(issue["subjects"], subjects);
}

fn report_links(p: &Project, config: &str, code: i32, pins: &[&str]) {
    let path = p.root.join("report.html");
    p.cli(
        &["report", config, "--output", path.to_str().unwrap()],
        None,
        code,
    );
    let view = super::report::payload(&path);
    let related = view["related"].as_array().unwrap();
    for &pin in pins {
        assert!(related.iter().any(|r| r["pin"] == pin), "{pin}");
    }
}

#[test]
fn an_unresolved_failure_does_not_make_another_repeat_stale() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    for id in ["first", "second"] {
        result(&p, id, json!(["carrier@1"]), "fail");
    }
    select(&p, "a", json!(["carrier@1"]));
    p.revise("a-gap", json!({"retests":["second@1"]}));
    p.revise("a", json!({"evidence":["a-gap@2"]}));
    let held = p.fail(&["check", "--config", "a"], 1);
    let conflicts: Vec<_> = held["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["code"] == "conflicting-evidence")
        .map(|row| &row["pin"])
        .collect();
    assert_eq!(conflicts, ["first@1"]);
    assert_eq!(conflict(&held)["conflicts"], json!(["a-gap@2"]));
    assert!(
        held["data"]["matrix"][0]["passes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    p.revise("a-gap", json!({"retests":["first@1","second@1"]}));
    p.revise("a", json!({"evidence":["a-gap@3"]}));
    assert_eq!(
        p.ok(&["check", "--config", "a"])["retests"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn separate_repeats_keep_both_variants_qualified() {
    let p = fixture();
    p.ok(&[
        "approve",
        "carrier@1",
        "cover@1",
        "lid@1",
        "--reviewed-by",
        "tester",
    ]);
    let a = json!(["carrier@1", "cover@1"]);
    let b = json!(["carrier@1", "lid@1"]);
    result(&p, "bench", a.clone(), "fail");
    select(&p, "a", a);
    select(&p, "b", b);
    p.commit("Share the carrier");
    blocked(&p, "a@1", json!(["carrier@1", "cover@1"]));
    blocked(&p, "b@1", json!(["carrier@1"]));
    for id in ["b", "a"] {
        p.revise(&format!("{id}-gap"), json!({"retests":["bench@1"]}));
        p.revise(id, json!({"evidence":[format!("{id}-gap@2")]}));
    }
    p.ok(&[
        "retire",
        "bench@1",
        "--reason",
        "Repeat each variant separately",
    ]);
    p.commit("Accept both repeats");
    let a = p.ok(&["release", "first", "a@2"]);
    let b = p.ok(&["release", "second", "b@2"]);
    assert_eq!(p.ok(&["verify", "first"]), a);
    assert_eq!(p.ok(&["verify", "second"]), b);
    assert!(a["records"].get("b-gap@2").is_none());
    assert!(b["records"].get("a-gap@2").is_none());
}

#[test]
fn replacing_a_draft_does_not_clear_a_failure_on_the_retained_subject() {
    let p = fixture();
    result(&p, "bench", json!(["carrier@1", "cover@1"]), "fail");
    p.ok(&[
        "retire",
        "cover@1",
        "bench@1",
        "--reason",
        "Replace the failed cover",
    ]);
    fs::remove_file(p.root.join("design/cover.scad")).unwrap();
    p.ok(&["approve", "carrier@1", "lid@1", "--reviewed-by", "tester"]);
    select(&p, "b", json!(["carrier@1", "lid@1"]));
    p.commit("Replace the failed draft");
    p.ok(&["check"]);
    blocked(&p, "b@1", json!(["carrier@1"]));
}

#[test]
fn separating_an_assembly_keeps_the_failure_on_its_selected_members() {
    flatten(false);
}

#[test]
fn separating_nested_assemblies_follows_the_affected_members() {
    flatten(true);
}

fn flatten(nested: bool) {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    let parts = json!(["carrier@1", "cover@1"]);
    p.save("pair", "assembly", "Closure", json!({"uses":parts}));
    let subject = if nested {
        p.save(
            "module",
            "assembly",
            "Mounted closure",
            json!({"uses":["pair@1"]}),
        );
        "module@1"
    } else {
        "pair@1"
    };
    result(&p, "bench", json!([subject]), "fail");
    p.ok(&[
        "retire",
        "bench@1",
        subject,
        "--reason",
        "Select parts directly",
    ]);
    select(&p, "a", parts.clone());
    p.commit("Flatten the assembly");
    blocked(&p, "a@1", parts);
    p.revise("a-gap", json!({"retests":["bench@1"]}));
    p.revise("a", json!({"evidence":["a-gap@2"]}));
    p.commit("Confirm both parts together");
    let release = p.ok(&["release", "direct", "a@2"]);
    assert_eq!(p.ok(&["verify", "direct"]), release);
}

#[test]
fn a_part_moved_out_of_a_failed_assembly_still_needs_the_repeat() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    p.save(
        "pair",
        "assembly",
        "Closure",
        json!({"uses":["carrier@1","cover@1"]}),
    );
    p.save("case", "assembly", "Case", json!({"uses":["pair@1"]}));
    result(&p, "bench", json!(["case@1"]), "fail");
    p.revise("pair", json!({"uses":["carrier@1"]}));
    p.revise("case", json!({"uses":["pair@2"]}));
    result(&p, "back", json!(["case@2"]), "pass");
    p.revise("back", json!({"retests":["bench@1"]}));
    result(&p, "front", json!(["cover@1"]), "pass");
    p.save(
        "job",
        "configuration",
        "Separate cover",
        json!({"roots":["case@2","cover@1"],"evidence":["front@1","back@2"]}),
    );
    let held = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(conflict(&held)["subjects"], json!(["case@2", "cover@1"]));
    assert_eq!(
        conflict(&held)["rejected_retests"][0]["reason"],
        "missing-subject"
    );
    p.save(
        "unit",
        "assembly",
        "New case number",
        json!({"uses":["pair@2"],"replaces":"case@1"}),
    );
    p.revise("job", json!({"roots":["unit@1","cover@1"]}));
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "job"], 1))["subjects"],
        json!(["cover@1", "unit@1"])
    );
    p.revise("back", json!({"subjects":["unit@1","cover@1"]}));
    p.revise("job", json!({"evidence":["back@3"]}));
    p.ok(&["check", "--config", "job"]);
}

#[test]
fn removing_a_shared_member_keeps_the_unchanged_unit_separate() {
    let p = fixture();
    p.ok(&[
        "approve",
        "carrier@1",
        "cover@1",
        "lid@1",
        "--reviewed-by",
        "tester",
    ]);
    p.save(
        "case",
        "assembly",
        "Case",
        json!({"uses":["cover@1","carrier@1"]}),
    );
    p.save(
        "frame",
        "assembly",
        "Frame",
        json!({"uses":["lid@1","carrier@1"]}),
    );
    p.save(
        "box",
        "assembly",
        "Complete unit",
        json!({"uses":["case@1","frame@1"]}),
    );
    p.save(
        "job",
        "configuration",
        "Load test",
        json!({"roots":["box@1"]}),
    );
    result(&p, "bench", json!(["case@1"]), "fail");
    result(&p, "back", json!(["frame@1"]), "pass");
    p.revise("case", json!({"uses":["cover@1"]}));
    p.revise("box", json!({"uses":["case@2","frame@1"]}));
    p.write("reports/repeat.txt", "0.3 mm");
    p.revise(
        "bench",
        json!({"subjects":["case@2"],"outcome":"pass","observed":"0.3 mm",
        "sources":["reports/repeat.txt"]}),
    );
    let selection = json!({"roots":["box@2"],"evidence":["bench@2","back@1"]});
    p.revise("job", selection.clone());
    // A project with no earlier use cannot assume that the member stayed put.
    p.save("other", "configuration", "Second build", selection);
    let held = p.fail(&["check", "--config", "other"], 1);
    assert_eq!(conflict(&held)["subjects"], json!(["case@2", "frame@1"]));
    p.commit("Remove the carrier from the case only");
    let release = p.ok(&["release", "repaired", "job@2"]);
    let notice = &release["separate_roles"][0];
    assert_eq!(notice["subject"], "frame@1");
    assert_eq!(notice["other_subject"], "case@1");
    assert_eq!(notice["failure"], "bench@1");
    assert_eq!(notice["together_in"], "job@1");
    assert_eq!(p.ok(&["verify", "repaired"]), release);
}

#[test]
fn renumbering_the_original_does_not_import_a_later_rejected_draft() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "lid@1", "--reviewed-by", "tester"]);
    select(&p, "job", json!(["carrier@1", "lid@1"]));
    let path = "design/carrier.scad";
    let original = fs::read(p.root.join(path)).unwrap();
    p.write(path, "cube(6);");
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("carrier"), json!({"title":"Thin trial"}))),
        0,
    );
    result(&p, "bench", json!(["carrier@2"]), "fail");
    result(&p, "joint", json!(["carrier@2", "lid@1"]), "fail");
    p.write(path, original);
    p.save(
        "frame",
        "mechanical",
        "Frame",
        json!({
            "uses":["close@1"],"sources":[path],"replaces":"carrier@1"
        }),
    );
    result(&p, "current", json!(["frame@1", "lid@1"]), "pass");
    p.revise(
        "job",
        json!({"roots":["frame@1","lid@1"],"evidence":["current@1"]}),
    );
    p.ok(&["check", "--config", "job"]);
    // Another replacement in the same kit changes the scope of the joint test.
    p.save(
        "cap",
        "mechanical",
        "New lid",
        json!({
            "uses":["close@1"],"sources":["design/lid.scad"],"replaces":"lid@1"
        }),
    );
    select(&p, "reissued", json!(["frame@1", "cap@1"]));
    p.ok(&["check", "--config", "reissued"]);
    select(&p, "extended", json!(["frame@1", "lid@1", "cap@1"]));
    let extra = p.fail(&["check", "--config", "extended"], 1);
    assert_eq!(conflict(&extra)["subjects"], json!(["cap@1", "lid@1"]));
    // Selecting the failed bytes still carries the observation.
    p.write(path, "cube(6);");
    p.revise("frame", json!({}));
    select(&p, "copy", json!(["frame@2"]));
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "copy"], 1))["subjects"],
        json!(["frame@2"])
    );
}

#[test]
fn an_assembly_reissued_with_its_original_members_skips_a_later_prototype() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "lid@1", "--reviewed-by", "tester"]);
    p.save(
        "unit",
        "assembly",
        "Gauge",
        json!({"uses":["carrier@1","lid@1"]}),
    );
    select(&p, "job", json!(["unit@1"]));
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("unit"), json!({"uses":["cover@1","lid@1"]}))),
        0,
    );
    result(&p, "bench", json!(["unit@2"]), "fail");
    p.save(
        "pair",
        "assembly",
        "Original assembly",
        json!({
            "uses":["carrier@1","lid@1"],"replaces":"unit@1"
        }),
    );
    result(&p, "current", json!(["pair@1"]), "pass");
    p.revise("job", json!({"roots":["pair@1"],"evidence":["current@1"]}));
    p.ok(&["check", "--config", "job"]);
    // Installing both the original and the failed member still requires review.
    p.ok(&["approve", "cover@1", "--reviewed-by", "tester"]);
    for (job, unit) in [("extra", "pair@1"), ("field", "unit@1")] {
        select(&p, job, json!([unit, "cover@1"]));
        let held = p.fail(&["check", "--config", job], 1);
        assert_eq!(conflict(&held)["subjects"], json!(["cover@1"]));
    }
}

#[test]
fn rejected_assembly_and_member_drafts_do_not_invalidate_the_unchanged_fixture() {
    let p = fixture();
    p.ok(&[
        "approve",
        "carrier@1",
        "cover@1",
        "lid@1",
        "--reviewed-by",
        "tester",
    ]);
    p.save(
        "unit",
        "assembly",
        "Current case",
        json!({"uses":["carrier@1","cover@1"]}),
    );
    select(&p, "job", json!(["unit@1", "lid@1"]));
    for id in ["carrier", "cover"] {
        p.write(&format!("design/{id}-trial.scad"), "cube(6);");
        p.cli(
            &["save", "-"],
            Some(merge(
                p.edit(id),
                json!({
                    "sources":[format!("design/{id}-trial.scad")]
                }),
            )),
            0,
        );
    }
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("unit"),
            json!({"uses":["carrier@2","cover@2"]}),
        )),
        0,
    );
    result(
        &p,
        "parts",
        json!(["carrier@2", "cover@2", "lid@1"]),
        "fail",
    );
    result(&p, "bench", json!(["unit@2", "lid@1"]), "fail");
    p.ok(&["check", "--config", "job"]);
}

#[test]
fn an_unchanged_model_cannot_clear_a_trial_on_another_model_in_the_kit() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "lid@1", "--reviewed-by", "tester"]);
    p.save(
        "unit",
        "assembly",
        "Gauge",
        json!({"uses":["carrier@1","lid@1"]}),
    );
    p.write("design/trial.scad", "cube(6);");
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("carrier"),
            json!({"sources":["design/trial.scad"]}),
        )),
        0,
    );
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("unit"), json!({"uses":["carrier@2","lid@1"]}))),
        0,
    );
    result(&p, "bench", json!(["unit@2"]), "fail");
    result(&p, "joint", json!(["carrier@2", "lid@1"]), "fail");
    p.save(
        "standard",
        "mechanical",
        "Reissued carrier",
        json!({
            "uses":["close@1"],"sources":["design/carrier.scad"],"replaces":"carrier@1"
        }),
    );
    p.save(
        "spare",
        "assembly",
        "Reissued gauge",
        json!({
            "uses":["carrier@1","lid@1"],"replaces":"unit@1"
        }),
    );
    p.write("design/small.scad", "cube(7);");
    p.save(
        "small",
        "mechanical",
        "Small carrier",
        json!({
            "uses":["close@1"],"sources":["design/small.scad"],"replaces":"carrier@1"
        }),
    );
    p.save(
        "light",
        "assembly",
        "Light gauge",
        json!({
            "uses":["small@1","lid@1"],"replaces":"unit@1"
        }),
    );
    for (job, roots, expected) in [
        (
            "loose",
            json!(["standard@1", "small@1", "lid@1"]),
            json!(["lid@1", "small@1"]),
        ),
        (
            "original",
            json!(["carrier@1", "small@1", "lid@1"]),
            json!(["lid@1", "small@1"]),
        ),
        ("kit", json!(["spare@1", "light@1"]), json!(["light@1"])),
        ("both", json!(["unit@1", "light@1"]), json!(["light@1"])),
    ] {
        select(&p, job, roots);
        let held = p.fail(&["check", "--config", job], 1);
        let failure = if job == "loose" || job == "original" {
            "joint@1"
        } else {
            "bench@1"
        };
        assert!(
            held["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "conflicting-evidence"
                    && d["pin"] == failure
                    && d["subjects"] == expected),
            "{job}: {}",
            held["diagnostics"]
        );
    }
}

#[test]
fn a_joint_repeat_keeps_every_possible_separate_role_in_the_review() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    for id in ["face", "panel"] {
        p.save(
            id,
            "mechanical",
            id,
            json!({"uses":["close@1"],"sources":["design/carrier.scad"]}),
        );
    }
    result(&p, "bench", json!(["face@1", "cover@1"]), "fail");
    result(&p, "stock", json!(["carrier@1", "panel@1"]), "pass");
    p.save(
        "job",
        "configuration",
        "Use both numbers",
        json!({"roots":["face@1","carrier@1","panel@1","cover@1"],"evidence":["stock@1"]}),
    );
    result(&p, "repeat", json!(["cover@1"]), "pass");
    p.revise("repeat", json!({"retests":["bench@1"]}));
    p.revise(
        "job",
        json!({"roots":["carrier@1","panel@1","cover@1"],"evidence":["stock@1","repeat@2"]}),
    );
    p.commit("Remove the old face");
    let work = p.ok(&["work", "--config", "job"]);
    let shared: Vec<_> = work["questions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|q| q["failure"] == "bench@1")
        .collect();
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0]["subjects"], json!(["carrier@1", "panel@1"]));
    assert_eq!(shared[0]["together_in"], "job@1");
    let view = p.ok(&["context", "panel", "--config", "job"]);
    assert!(
        view["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["pin"] == "panel@1"
                && q["failure"] == "bench@1"
                && q["together_in"] == "job@1")
    );
    let release = p.ok(&["release", "stock", "job@2"]);
    let roles = release["separate_roles"].as_array().unwrap();
    assert_eq!(
        roles.iter().map(|q| &q["subject"]).collect::<Vec<_>>(),
        ["carrier@1", "panel@1"]
    );
    assert_eq!(p.ok(&["verify", "stock"]), release);
}

#[test]
fn a_split_assembly_keeps_the_other_output_and_questions_on_the_member() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    let drawing = json!({"uses":["close@1"],"sources":["design/carrier.scad"]});
    p.save("face", "mechanical", "Outer face", drawing.clone());
    p.save(
        "case",
        "assembly",
        "Complete case",
        json!({"uses":["face@1","cover@1"]}),
    );
    result(&p, "bench", json!(["case@1"]), "fail");
    p.save(
        "panel",
        "mechanical",
        "Numbered face",
        merge(drawing, json!({"replaces":"face@1"})),
    );
    p.write("design/cover.scad", "cube(11);");
    p.revise("cover", json!({"reason":"Increase thickness"}));
    p.save(
        "trim",
        "mechanical",
        "Cut trim",
        json!({"uses":["close@1"],"sources":["design/cover.scad"]}),
    );
    p.save(
        "load",
        "challenge",
        "Does it close under side load?",
        json!({"target":"cover@1"}),
    );
    p.save(
        "mass",
        "challenge",
        "How much does the thicker cover weigh?",
        json!({"target":"cover@2"}),
    );
    result(&p, "repeat", json!(["panel@1", "trim@1"]), "pass");
    p.revise("repeat", json!({"retests":["bench@1"]}));
    result(&p, "back", json!(["carrier@1"]), "pass");
    p.save(
        "job",
        "configuration",
        "Separate the parts",
        json!({"roots":["panel@1","carrier@1","trim@1"],"evidence":["repeat@2","back@1"]}),
    );
    p.commit("Inspect the new numbers");
    let release = p.ok(&["release", "split", "job@1"]);
    let notice = &release["separate_roles"][0];
    assert_eq!(notice["subject"], "carrier@1");
    assert_eq!(notice["other_subject"], "face@1");
    assert_eq!(notice["named_replacements"], json!(["panel@1"]));
    for question in ["load@1", "mass@1"] {
        assert_eq!(
            release["previous_questions"][question]["possible_replacements"],
            json!(["trim@1"])
        );
    }
    assert_eq!(p.ok(&["verify", "split"]), release);
}

#[test]
fn a_named_replacement_needs_its_own_answer_even_when_the_kit_keeps_the_original() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    result(&p, "first", json!(["carrier@1"]), "pass");
    p.save("flex","challenge","Does it close under load?",json!({
        "target":"carrier@1","answer":"The measured gap is 0.3 mm at full load.","support":["first@1"]
    }));
    p.save(
        "job",
        "configuration",
        "Original unit",
        json!({
            "roots":["carrier@1"],"evidence":["first@1"]
        }),
    );
    p.save(
        "sample",
        "mechanical",
        "Trial number",
        json!({
            "uses":["close@1"],"sources":["design/carrier.scad"],"replaces":"carrier@1"
        }),
    );
    p.save(
        "frame",
        "mechanical",
        "Final number",
        json!({
            "uses":["close@1"],"sources":["design/carrier.scad"],"replaces":"sample@1"
        }),
    );
    p.revise("job", json!({"roots":["carrier@1","frame@1"]}));
    result(&p, "last", json!(["frame@1"]), "pass");
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("job"),
            json!({"evidence":["first@1","last@1"]}),
        )),
        0,
    );
    let preview = p.ok(&["approve", "job@3", "--reviewed-by", "tester"]);
    assert!(
        preview["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["code"] == "prior-questions" && r["challenges"] == json!(["flex@1"]))
    );
    let held = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(codes(&held), BTreeSet::from(["challenge"]));
    let rows = &held["data"]["challenges"];
    assert_eq!(rows[0]["selected"], "frame@1");
    assert_eq!(rows[0]["status"], "reopened");
    assert_eq!(rows[1]["selected"], "carrier@1");
    assert_eq!(rows[1]["status"], "resolved");
    p.revise(
        "flex",
        json!({"support":["first@1","last@1"],
        "answer":"Each unit closed to a 0.3 mm gap at full load."}),
    );
    p.commit("Check both units in the kit");
    let current = p.ok(&["release", "pair", "job@3"]);
    let credit = &current["challenges"]["flex@2"];
    assert_eq!(credit["support"], json!(["first@1", "last@1"]));
    assert_eq!(
        credit["support_by_subject"],
        json!({"carrier@1":["first@1"],"frame@1":["last@1"]})
    );
    assert_eq!(p.ok(&["verify", "pair"]), current);
    // Both models still have a pass, but the answer also needs this observation.
    result(&p, "creep", json!(["frame@1"]), "pass");
    p.revise("flex", json!({"support":["first@1","last@1","creep@1"]}));
    assert_eq!(
        codes(&p.fail(&["check", "--config", "job"], 1)),
        BTreeSet::from(["challenge"])
    );
    p.revise("job", json!({"evidence":["first@1","last@1","creep@1"]}));
    p.ok(&["check", "--config", "job"]);
}

#[test]
fn keeping_the_original_does_not_hide_a_failure_on_a_later_replacement() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    select(&p, "original", json!(["carrier@1"]));
    let trial = merge(p.edit("carrier"), json!({"sources":["design/cover.scad"]}));
    p.cli(&["save", "-"], Some(trial), 0);
    result(&p, "bench", json!(["carrier@2"]), "fail");
    for (id, prior) in [
        ("kit", json!({"replaces":"carrier@2"})),
        ("copy", json!({})),
    ] {
        p.save(
            id,
            "mechanical",
            "Upgrade kit",
            merge(
                json!({
                    "sources":["design/cover.scad"],"uses":["close@1"]
                }),
                prior,
            ),
        );
        let config = if id == "kit" { "field" } else { "mixed" };
        let pin = format!("{id}@1");
        select(&p, config, json!(["carrier@1", pin]));
        p.ok(&["check", "--config", "original"]);
        let mixed = p.fail(&["check", "--config", config], 1);
        assert_eq!(conflict(&mixed)["subjects"], json!([pin]));
    }
    p.revise("field-gap", json!({"retests":["bench@1"]}));
    p.revise("field", json!({"evidence":["field-gap@2"]}));
    p.ok(&["check", "--config", "field"]);
}

#[test]
fn a_repeat_on_an_intermediate_model_cannot_clear_its_successor_in_the_same_kit() {
    let p = fixture();
    result(&p, "bench", json!(["cover@1"]), "fail");
    p.revise("carrier", json!({"replaces":"cover@1"}));
    p.revise("lid", json!({"replaces":"carrier@2"}));
    select(&p, "single", json!(["carrier@2"]));
    p.revise("single-gap", json!({"retests":["bench@1"]}));
    p.revise("single", json!({"evidence":["single-gap@2"]}));
    p.ok(&["check", "--config", "single"]);
    select(&p, "pair", json!(["carrier@2", "lid@2"]));
    p.revise("pair", json!({"evidence":["single-gap@2","pair-gap@1"]}));
    p.commit("Include the compact model without retesting it");
    blocked(&p, "pair@2", json!(["carrier@2", "lid@2"]));
    p.revise("pair-gap", json!({"retests":["bench@1"]}));
    p.revise("pair", json!({"evidence":["pair-gap@2"]}));
    p.commit("Repeat the check on both models");
    let release = p.ok(&["release", "both", "pair@3"]);
    assert_eq!(release["retests"][0]["repeat"], "pair-gap@2");
    assert_eq!(p.ok(&["verify", "both"]), release);
}

#[test]
fn effective_json_selections_keep_a_failure_and_distinguish_another_object() {
    let p = fixture();
    let write = |v| {
        p.write(
            "design/a.json",
            json!({
                "door":{"conditions":"Dry"},"support":{"conditions":"Dry"},"batch":v
            })
            .to_string(),
        )
    };
    write(1);
    let design = |pointer: &str| json!({"uses":["close@1"],"read":{"path":"design/a.json","pointer":pointer}});
    p.save("outer", "mechanical", "Outside panel", design("/door"));
    result(&p, "bench", json!(["outer@1"]), "fail");
    p.save(
        "question",
        "challenge",
        "Does it bend?",
        json!({"target":"outer@1"}),
    );
    select(&p, "job", json!(["outer@1"]));
    let mut same = design("/door");
    same["read"]["format"] = json!("json");
    p.save("trim", "mechanical", "New drawing number", same);
    result(&p, "inspect", json!(["trim@1"]), "pass");
    p.revise("job", json!({"roots":["trim@1"],"evidence":["inspect@1"]}));
    let held = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(conflict(&held)["subjects"], json!(["trim@1"]));
    assert_eq!(
        held["data"]["challenges"][0]["possible_replacements"],
        json!(["trim@1"])
    );
    write(2);
    p.save("skin", "mechanical", "Another number", design("/door"));
    select(&p, "later", json!(["skin@1"]));
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "later"], 1))["subjects"],
        json!(["skin@1"])
    );
    p.save("back", "mechanical", "Backing", design("/support"));
    select(&p, "other", json!(["back@1"]));
    p.ok(&["check", "--config", "other"]);
}

#[test]
fn renumbering_the_same_drawing_keeps_the_failure_but_a_separate_source_does_not() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    result(&p, "bench", json!(["carrier@1"]), "fail");
    let mut same = p.edit("carrier");
    same.as_object_mut().unwrap().remove("base");
    same["id"] = json!("tray");
    p.review(same.clone());
    p.ok(&[
        "retire",
        "bench@1",
        "carrier@1",
        "--reason",
        "Use the new part number",
    ]);
    select(&p, "a", json!(["tray@1"]));
    p.write(
        "design/slide.scad",
        fs::read(p.root.join("design/carrier.scad")).unwrap(),
    );
    same["id"] = json!("slide");
    same["sources"] = json!(["design/slide.scad"]);
    p.review(same);
    select(&p, "b", json!(["slide@1"]));
    p.commit("Assign a new part number to the same drawing");
    p.ok(&["check"]);
    p.ok(&["check", "--config", "b"]);
    blocked(&p, "a@1", json!(["tray@1"]));

    p.write("design/carrier.scad", "cube(8);");
    p.revise("tray", json!({}));
    select(&p, "c", json!(["tray@2"]));
    p.commit("Reduce the thickness after renumbering");
    p.ok(&["check", "--config", "b"]);
    blocked(&p, "c@1", json!(["tray@2"]));

    // Neither an unreviewed experiment nor a later trial of the separate
    // design can transfer the failure to its earlier selection.
    for (id, path) in [
        ("tray", "design/slide.scad"),
        ("slide", "design/carrier.scad"),
    ] {
        p.cli(
            &["save", "-"],
            Some(merge(p.edit(id), json!({"sources":[path]}))),
            0,
        );
    }
    p.ok(&["check", "--config", "b@1"]);
}

fn clarified() -> Project {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    select(&p, "a", json!(["carrier@1"]));
    for title in ["Close when loaded", "Close under full load"] {
        let edit = merge(p.edit("close"), json!({"title":title}));
        p.cli(
            &[
                "save",
                "-",
                "--reviewed-by",
                "tester",
                "--clarification",
                "Use the term from the criterion",
            ],
            Some(edit),
            0,
        );
    }
    p
}

#[test]
fn a_title_correction_keeps_both_failures_and_repeats_applicable() {
    let p = clarified();
    p.ok(&["check", "--config", "a"]);
    p.save("gauge","test","Use the gauge",json!({
        "uses":["close@3"],"conditions":"Full load","mode":"measurement","method":"Check maximum gap"
    }));
    p.write("reports/gauge.txt", "1.2 mm");
    p.save(
        "bench",
        "evidence",
        "Probe",
        json!({
            "test":"gauge@1","subjects":["carrier@1"],"outcome":"fail","conditions":"Full load",
            "observed":"1.2 mm","sources":["reports/gauge.txt"]
        }),
    );
    p.ok(&["retire", "bench@1", "--reason", "Remove the fixture"]);
    p.commit("Measure after correcting the title");
    blocked(&p, "a@1", json!(["carrier@1"]));
    assert_eq!(p.ok(&["matrix", "a"])[0]["passes"], json!([]));
    p.write("reports/gauge.txt", "0.3 mm");
    p.revise("bench", json!({"observed":"0.3 mm","outcome":"pass"}));
    p.ok(&["check", "--config", "a"]);
    p.revise("a", json!({"evidence":["bench@2"]}));
    p.commit("Select the repeat against the clarified requirement");
    let release = p.ok(&["release", "fixed", "a@2"]);
    assert_eq!(release["matrix"][0]["passes"], json!(["bench@2"]));
    for pin in ["close@1", "close@3"] {
        assert!(release["records"][pin].is_string());
    }
    assert_eq!(p.ok(&["verify", "fixed"]), release);
    p.revise("close", json!({"criterion":"Gap below 0.1 mm"}));
    assert!(codes(&p.fail(&["check", "--config", "a"], 1)).contains("outdated"));
}

#[test]
fn two_members_of_one_assembly_are_distinct_even_with_one_generator() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    p.save(
        "face",
        "mechanical",
        "Front face",
        json!({
            "uses":["close@1"],"sources":["design/carrier.scad"]
        }),
    );
    p.save(
        "skin",
        "assembly",
        "Outer panel",
        json!({"uses":["face@1"]}),
    );
    p.save("base", "assembly", "Backing", json!({"uses":["carrier@1"]}));
    p.save(
        "door",
        "assembly",
        "Complete door",
        json!({"uses":["skin@1","base@1"]}),
    );
    select(&p, "pair", json!(["door@1"]));
    result(&p, "bench", json!(["face@1"]), "fail");
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "pair"], 1))["subjects"],
        json!(["face@1"])
    );
    result(&p, "back", json!(["carrier@1"]), "pass");
    p.revise("pair", json!({"roots":["carrier@1"],"evidence":["back@1"]}));
    let open = p.ok(&["context", "carrier", "--config", "pair"]);
    let notice = open["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "separate-roles")
        .unwrap();
    assert_eq!(notice["pin"], "carrier@1");
    assert_eq!(notice["other_subject"], "face@1");
    assert_eq!(notice["together_in"], "pair@1");
    assert!(notice["question"].as_str().unwrap().contains("replaces"));
    assert_eq!(notice["next"], json!(["show", "bench@1"]));
    report_links(&p, "pair", 0, &["bench@1", "face@1", "pair@1"]);
    p.write("design/carrier.scad", "cube(11);");
    p.revise("carrier", json!({}));
    result(&p, "large", json!(["carrier@2"]), "pass");
    p.revise(
        "pair",
        json!({"roots":["carrier@2"],"evidence":["large@1"]}),
    );
    p.commit("Use the carrier without the front face");
    let manifest = p.ok(&["release", "carrier", "pair@3"]);
    assert_eq!(manifest["retests"], json!([]));
    let separate = &manifest["separate_roles"][0];
    assert_eq!(separate["failure"], "bench@1");
    assert_eq!(
        separate["failure_digest"],
        p.ok(&["show", "bench@1"])["digest"]
    );
    assert_eq!(separate["together_in"], "pair@1");
    assert_eq!(separate["subject"], "carrier@2");
    assert_eq!(p.ok(&["verify", "carrier"]), manifest);

    p.revise("face", json!({}));
    result(&p, "trial", json!(["face@2"]), "fail");
    let updated = p.ok(&["check", "--config", "pair"]);
    assert!(
        updated["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["code"] == "separate-roles"
                && q["failure"] == "trial@1"
                && q["other_subject"] == "face@2"
                && q["together_in"] == "pair@1")
    );
    assert_eq!(p.ok(&["verify", "carrier"]), manifest);
}

#[test]
fn two_fabricated_lines_establish_distinct_roles_only_when_selected_together() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    p.save(
        "face",
        "mechanical",
        "Front face",
        json!({
            "uses":["close@1"],"sources":["design/carrier.scad"]
        }),
    );
    p.save(
        "sheet",
        "part",
        "Door stock",
        json!({"origin":"Store","sku":"AL"}),
    );
    p.save("panels","bom","Cut list",json!({"uses":["close@1"],"variants":["open","closed"],"lines":[
        {"slot":"front","item":"sheet@1","design":"face@1","role":"Close the door","variants":["closed"]},
        {"slot":"back","item":"sheet@1","design":"carrier@1","role":"Hold the panel"}
    ]}));
    p.save(
        "order",
        "configuration",
        "Back only",
        json!({"roots":["panels@1"],"variant":"open"}),
    );
    result(&p, "bench", json!(["face@1"]), "fail");
    select(&p, "trial", json!(["carrier@1"]));
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "trial"], 1))["subjects"],
        json!(["carrier@1"])
    );
    let mut list = p.edit("panels");
    list.as_object_mut().unwrap().remove("variants");
    list["lines"][0].as_object_mut().unwrap().remove("variants");
    p.cli(&["save", "-"], Some(list), 0);
    p.save(
        "both",
        "configuration",
        "Both pieces",
        json!({"roots":["panels@2"]}),
    );
    p.revise(
        "both",
        json!({"roots":["carrier@1"],"evidence":["trial-gap@1"]}),
    );
    // Reviewing the configuration cannot promote its draft bill.
    let held = |config| {
        assert_eq!(
            conflict(&p.fail(&["check", "--config", config], 1))["pin"],
            "bench@1"
        )
    };
    held("both");
    p.ok(&["approve", "panels@2", "--reviewed-by", "tester"]);
    p.ok(&["check", "--config", "both"]);
    // That review cannot settle a different product's failure.
    held("trial");
}

#[test]
fn trying_another_design_in_a_draft_does_not_make_it_an_ancestor() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    result(&p, "bench", json!(["carrier@1"]), "fail");
    let trial = merge(p.edit("cover"), json!({"sources":["design/carrier.scad"]}));
    p.cli(&["save", "-"], Some(trial), 0);
    p.write("design/cover.scad", "cube(9);");
    p.revise("cover", json!({"sources":["design/cover.scad"]}));
    select(&p, "own", json!(["cover@3"]));
    p.ok(&["check", "--config", "own"]);
}

#[test]
fn a_check_on_the_drawing_itself_follows_successive_numbers_and_edits() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    p.save("size","test","Gauge the drawing",json!({
        "uses":["carrier@1"],"mode":"inspection","method":"Check the width against the gauge","conditions":"Unloaded"
    }));
    p.write("reports/gauge.txt", "Too wide");
    p.save(
        "bench",
        "evidence",
        "Check the width",
        json!({
            "test":"size@1","subjects":["carrier@1"],"outcome":"fail","observed":"Too wide",
            "conditions":"Unloaded","sources":["reports/gauge.txt"]
        }),
    );
    let drawing = "design/carrier.scad";
    for (id, width) in [("tray", 9), ("sled", 8)] {
        p.draft(
            id,
            "mechanical",
            id,
            json!({"uses":["close@1"],"sources":[drawing]}),
        );
        p.write(drawing, format!("cube({width});"));
        p.revise(id, json!({}));
    }
    select(&p, "a", json!(["sled@2"]));
    let held = p.fail(&["check", "--config", "a"], 1);
    assert_eq!(conflict(&held)["targets"], json!(["sled@2"]));
    assert_eq!(conflict(&held)["subjects"], json!(["sled@2"]));
    p.revise("size", json!({"uses":["sled@2"]}));
    p.write("reports/gauge.txt", "Fits");
    p.revise(
        "bench",
        json!({"test":"size@2","subjects":["sled@2"],"outcome":"pass","observed":"Fits"}),
    );
    let checked = p.ok(&["check", "--config", "a"]);
    assert_eq!(checked["retests"][0]["repeat"], "bench@2");
    report_links(&p, "a", 0, &["carrier@1"]);
}

#[test]
fn removing_a_tested_limit_keeps_its_trial_visible_on_the_surviving_design() {
    let p = fixture();
    p.save(
        "gap",
        "quality",
        "Combined gap",
        json!({
            "uses":["close@1"],"joint":true,"origin":"Fit brief","criterion":"Below 1 mm",
            "conditions":"Full load","verification":"measurement"
        }),
    );
    p.revise("carrier", json!({"uses":["gap@1"]}));
    p.save(
        "gauge",
        "test",
        "Gauge the installed carrier",
        json!({
            "uses":["gap@1"],"mode":"measurement","method":"Gauge","conditions":"Full load"
        }),
    );
    p.write("reports/gauge.txt", "1.2 mm");
    p.save(
        "trial",
        "evidence",
        "Gap too large",
        json!({
            "test":"gauge@1","subjects":["carrier@2","lid@1"],"outcome":"fail","observed":"1.2 mm",
            "conditions":"Full load","sources":["reports/gauge.txt"]
        }),
    );
    select(&p, "job", json!(["carrier@2"]));
    p.revise("carrier", json!({"uses":["close@1"]}));
    result(&p, "last", json!(["carrier@3"]), "pass");
    let next = merge(
        p.edit("job"),
        json!({
            "roots":["carrier@3"],"evidence":["last@1"],"exclude":{"gap@1":"Replaced by a door check"}
        }),
    );
    p.cli(&["save", "-"], Some(next), 0);
    let approve = ["approve", "job@2", "--reviewed-by", "tester"];
    let preview = p.ok(&[&approve[..], &["--dry-run"]].concat());
    p.ok(&approve);
    for data in [
        preview,
        p.ok(&["check", "--config", "job"]),
        p.ok(&["context", "carrier", "--config", "job"]),
    ] {
        let row = data["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["code"] == "removed-target")
            .unwrap();
        assert_eq!(row["failure"], "trial@1");
        assert_eq!(row["previous_targets"], json!(["gap@1"]));
        assert_eq!(row["subjects"], json!(["carrier@3"]));
        assert_eq!(row["next"], json!(["show", "trial@1"]));
    }
    report_links(&p, "job", 0, &["trial@1", "gauge@1", "gap@1"]);
    let work = p.ok(&["work", "--config", "job"]);
    assert!(
        work["questions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["failure"] == "trial@1")
    );
    p.commit("Review the earlier load case");
    let saved = p.ok(&["release", "changed", "job@2"]);
    assert_eq!(
        saved["previous_trials"]["trial@1"]["subjects"],
        json!(["carrier@3"])
    );
    assert_eq!(p.ok(&["verify", "changed"]), saved);
    // A late observation affects the release even though it is outside the selection.
    p.write("reports/late.txt", "1.5 mm");
    p.draft(
        "late",
        "evidence",
        "Second reading",
        json!({
            "test":"gauge@1","subjects":["carrier@2"],"outcome":"fail","observed":"1.5 mm",
            "conditions":"Full load","sources":["reports/late.txt"]
        }),
    );
    let dirty = p.fail(&["release", "late", "job@2"], 1);
    assert!(
        dirty["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "uncommitted" && d["path"].as_str().unwrap().contains("/late/"))
    );
    p.write("reports/repaired.txt", "0.9 mm");
    p.revise(
        "trial",
        json!({"outcome":"pass","observed":"0.9 mm","sources":["reports/repaired.txt"]}),
    );
    let view = p.ok(&["context", "carrier", "--config", "job"]);
    assert!(
        view["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["failure"] == "trial@1" && q["later_pass"] == "trial@2")
    );
    // The lid was part of the fixture. The removed limit only applied to the carrier.
    select(&p, "other", json!(["lid@1"]));
    p.ok(&["approve", "lid@1", "--reviewed-by", "tester"]);
    p.revise("other", json!({"exclude":{"gap@1":"No carrier here"}}));
    assert!(
        p.ok(&["check", "--config", "other"])["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["code"] != "removed-target")
    );
}

#[test]
fn a_removed_joint_limit_stays_visible_after_disassembly_and_a_partial_repeat() {
    let p = fixture();
    p.save(
        "gap",
        "quality",
        "Gap across the pair",
        json!({
            "uses":["close@1"],"joint":true,"origin":"Fit brief","criterion":"Below 1 mm",
            "conditions":"Full load","verification":"measurement"
        }),
    );
    for id in ["carrier", "cover"] {
        p.revise(id, json!({"uses":["close@1","gap@1"]}));
    }
    p.save(
        "frame",
        "assembly",
        "Complete frame",
        json!({"uses":["carrier@2","cover@2"]}),
    );
    p.save(
        "joint",
        "test",
        "Gauge the installed pair",
        json!({
            "uses":["gap@1"],"mode":"measurement","method":"Gauge","conditions":"Full load"
        }),
    );
    for (id, test) in [("whole", "joint@1"), ("partial", "probe@2")] {
        if id == "partial" {
            p.revise("probe", json!({"uses":["close@1","gap@1"]}));
        }
        p.write(&format!("reports/{id}.txt"), "1.2 mm");
        p.save(
            id,
            "evidence",
            "Combined gap too large",
            json!({
                "test":test,"subjects":["frame@1"],"outcome":"fail","observed":"1.2 mm",
                "conditions":"Full load","sources":[format!("reports/{id}.txt")]
            }),
        );
    }
    for id in ["carrier", "cover"] {
        p.revise(id, json!({"uses":["close@1"]}));
    }
    p.revise("probe", json!({"uses":["close@1"]}));
    p.write("reports/each.txt", "Both close");
    p.revise(
        "partial",
        json!({
            "test":"probe@3","subjects":["carrier@3","cover@3"],"outcome":"pass",
            "observed":"Both close separately","sources":["reports/each.txt"]
        }),
    );
    p.save(
        "job",
        "configuration",
        "Parts",
        json!({
            "roots":["carrier@3","cover@3"],"evidence":["partial@2"],
            "exclude":{"gap@1":"Individual parts only"}
        }),
    );
    p.commit("Check closure without the joint limit");
    let saved = p.ok(&["release", "parts", "job@1"]);
    assert_eq!(saved["retests"][0]["repeat"], "partial@2");
    for id in ["whole@1", "partial@1"] {
        let prior = &saved["previous_trials"][id];
        assert_eq!(prior["previous_targets"], json!(["gap@1"]));
        assert_eq!(prior["subjects"], json!(["carrier@3", "cover@3"]));
    }
    assert_eq!(p.ok(&["verify", "parts"]), saved);
    report_links(&p, "job", 0, &["gap@1", "whole@1", "partial@1"]);
}

#[test]
fn a_requirement_derived_after_a_title_correction_still_needs_allocation() {
    let p = clarified();
    p.save(
        "force",
        "quality",
        "Limit the closing force",
        json!({"uses":["close@2"]}),
    );
    assert_eq!(p.ok(&["review", "a"])["unallocated"][0]["pin"], "force@1");
    assert!(codes(&p.fail(&["check", "--config", "a"], 1)).contains("unallocated"));
    p.revise(
        "a",
        json!({"exclude":{"force@1":"Fixture holds the door closed"}}),
    );
    p.ok(&["check", "--config", "a"]);
}

#[test]
fn the_assembly_can_own_a_requirement_its_members_do_not() {
    let p = fixture();
    p.save("stiff","need","Resist bending",json!({
        "origin":"Bench requirement","conditions":"Full load","criterion":"Deflection below 0.2 mm",
        "verification":"measurement"
    }));
    p.save(
        "flex",
        "test",
        "Measure deflection",
        json!({
            "uses":["stiff@1"],"mode":"measurement","method":"Gauge","conditions":"Full load"
        }),
    );
    for part in ["carrier", "cover"] {
        p.revise(part, json!({"uses":["stiff@1"]}));
    }
    let members = json!(["carrier@2", "cover@2"]);
    let group = json!({"uses":["carrier@2","cover@2","close@1"]});
    p.save("pair", "assembly", "Closure", group.clone());
    result(&p, "bench", json!(["pair@1"]), "fail");
    p.save("unit", "assembly", "Final assembly", group);
    p.save(
        "support",
        "assembly",
        "Open support",
        json!({"uses":members}),
    );
    p.ok(&[
        "retire",
        "pair@1",
        "bench@1",
        "--reason",
        "Use final part numbers",
    ]);
    result(&p, "gap", json!(["unit@1"]), "pass");
    p.write("reports/bend.txt", "0.1 mm");
    p.save(
        "bend",
        "evidence",
        "Deflection",
        json!({
            "test":"flex@1","subjects":members,"outcome":"pass","conditions":"Full load",
            "observed":"0.1 mm","sources":["reports/bend.txt"]
        }),
    );
    p.save(
        "a",
        "configuration",
        "Fixture",
        json!({
            "variant":"bench","roots":["unit@1","support@1"],"evidence":["gap@1","bend@1"]
        }),
    );
    p.commit("Assign the final assembly number");
    p.ok(&["check"]);
    blocked(&p, "a@1", json!(["unit@1"]));
    p.revise("gap", json!({"retests":["bench@1"]}));
    p.revise("a", json!({"evidence":["gap@2","bend@1"]}));
    p.commit("Repeat the assembly check");
    let release = p.ok(&["release", "fixed", "a@2"]);
    assert_eq!(p.ok(&["verify", "fixed"]), release);

    // Reusing the carrier in a separate support with no closure requirement
    // must not force a closure test there.
    p.save(
        "b",
        "configuration",
        "Open assembly",
        json!({
            "variant":"open","roots":["support@1"],"evidence":["bend@1"],
            "exclude":{"close@1":"No closure on this variant"}
        }),
    );
    p.ok(&["check", "--config", "b"]);
}

#[test]
fn an_extra_source_in_a_draft_keeps_the_failed_trial_through_a_renumber() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    result(&p, "bench", json!(["carrier@1"]), "fail");
    p.write("design/notes.md", "Part number for the new batch");
    p.write("design/carrier.scad", "cube(9);");
    let edit = merge(
        p.edit("carrier"),
        json!({"sources":["design/carrier.scad","design/notes.md"]}),
    );
    p.cli(&["save", "-"], Some(edit), 0);
    let mut renamed = p.edit("carrier");
    renamed.as_object_mut().unwrap().remove("base");
    renamed["id"] = json!("tray");
    p.review(renamed);
    select(&p, "trial", json!(["tray@1"]));
    p.commit("Add shop notes and reduce the span before assigning a number");
    blocked(&p, "trial@1", json!(["tray@1"]));
    // The service display holds two different revisions, not two outputs
    // of the same generator. It cannot settle the failure on trial.
    p.save(
        "display",
        "assembly",
        "Compare revisions",
        json!({"uses":["carrier@1","tray@1"]}),
    );
    p.save(
        "service",
        "configuration",
        "Service display",
        json!({"roots":["display@1"]}),
    );
    let held = p.fail(&["context", "tray", "--config", "trial"], 1);
    assert_eq!(conflict(&held)["subjects"], json!(["tray@1"]));
    assert_eq!(conflict(&held)["observed_subjects"], json!(["carrier@1"]));
    report_links(&p, "trial", 1, &["carrier@1"]);
    let proposed = p.edit("trial");
    p.cli(&["save", "-"], Some(proposed), 0);
    let preview = p.ok(&["approve", "trial@2", "--reviewed-by", "tester", "--dry-run"]);
    assert!(
        preview["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["code"] == "prior-failures"
                && q["failures"] == json!(["bench@1"])
                && q["next"] == json!(["check", "--config", "trial@2"]))
    );
}

#[test]
fn bill_slots_keep_the_right_roles_when_two_parts_from_one_file_get_new_numbers() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    for id in ["face", "f-20", "c-10"] {
        p.save(
            id,
            "mechanical",
            id,
            json!({"sources":["design/carrier.scad"],"uses":["close@1"]}),
        );
    }
    p.save(
        "sheet",
        "part",
        "Door stock",
        json!({"origin":"Store","sku":"AL"}),
    );
    let cut = |front: &str, back: &str| {
        json!({"uses":[front,back],"lines":[
            {"slot":"front","item":"sheet@1","design":front,"role":"Close the door"},
            {"slot":"back","item":"sheet@1","design":back,"role":"Hold the panel"}
        ]})
    };
    p.save("list", "bom", "Cut list", cut("face@1", "carrier@1"));
    p.save("job", "configuration", "Door", json!({"roots":["list@1"]}));
    result(&p, "bench", json!(["face@1"]), "fail");
    p.revise("list", cut("f-20@1", "c-10@1"));
    p.revise("job", json!({"roots":["list@2"]}));
    let check = || p.fail(&["check", "--config", "job@2"], 1);
    assert_eq!(conflict(&check())["subjects"], json!(["f-20@1"]));
    p.save(
        "spare",
        "assembly",
        "Carry both versions",
        json!({"uses":["face@1","f-20@1"]}),
    );
    assert_eq!(conflict(&check())["subjects"], json!(["f-20@1"]));
    p.write("reports/bench.txt", "0.4 mm");
    p.revise(
        "bench",
        json!({"outcome":"pass","observed":"0.4 mm","subjects":["f-20@1"]}),
    );
    let current = check();
    assert_eq!(current["data"]["retests"][0]["repeat"], "bench@2");
    assert!(!codes(&current).contains("conflicting-evidence"));
    assert!(
        current["data"]["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|q| q["code"] != "separate-roles")
    );
    let mut renamed = cut("f-20@1", "c-10@1");
    renamed["lines"][0]["slot"] = json!("f-20");
    renamed["lines"][1]["slot"] = json!("c-10");
    p.revise("list", renamed);
    p.revise("job", json!({"roots":["list@3"]}));
    let renamed = p.fail(&["check", "--config", "job@3"], 1);
    assert_eq!(renamed["data"]["retests"][0]["repeat"], "bench@2");
    assert!(!codes(&renamed).contains("conflicting-evidence"));
}

#[test]
fn a_moved_drawing_with_the_same_bill_slot_keeps_the_failure() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    p.save(
        "sheet",
        "part",
        "Door stock",
        json!({"origin":"Store","sku":"AL"}),
    );
    let cut = |part: &str| {
        json!({"uses":[part],"lines":[
            {"slot":"back","item":"sheet@1","design":part,"role":"Hold the panel"}
        ]})
    };
    p.save("list", "bom", "Cut list", cut("carrier@1"));
    p.save("job", "configuration", "Door", json!({"roots":["list@1"]}));
    result(&p, "bench", json!(["carrier@1"]), "fail");
    fs::rename(
        p.root.join("design/carrier.scad"),
        p.root.join("design/c-10.scad"),
    )
    .unwrap();
    p.save(
        "c-10",
        "mechanical",
        "Backing",
        json!({"sources":["design/c-10.scad"],"uses":["close@1"]}),
    );
    p.revise("list", cut("c-10@1"));
    p.revise("job", json!({"roots":["list@2"]}));
    let current = p.fail(&["check", "--config", "job@2"], 1);
    assert_eq!(conflict(&current)["subjects"], json!(["c-10@1"]));
    p.save("other", "bom", "Other product", cut("c-10@1"));
    p.save(
        "independent",
        "configuration",
        "Spare",
        json!({"roots":["other@1"]}),
    );
    let separate = p.fail(&["check", "--config", "independent"], 1);
    assert!(!codes(&separate).contains("conflicting-evidence"));
}

#[test]
fn two_empty_source_lists_do_not_establish_a_shared_generator() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    for (unit, part) in [("front", "cover@1"), ("back", "carrier@1")] {
        p.save(unit, "assembly", unit, json!({"uses":[part]}));
    }
    select(&p, "selection", json!(["front@1", "back@1"]));
    p.write("design/frame.json", "[5, 6]");
    for unit in ["front", "back"] {
        p.revise(
            unit,
            json!({"uses":["close@1"],"sources":["design/frame.json"]}),
        );
    }
    result(&p, "bench", json!(["front@2"]), "fail");
    result(&p, "probe-back", json!(["back@2"]), "pass");
    p.revise(
        "selection",
        json!({"roots":["back@2"],"evidence":["probe-back@1"]}),
    );
    let held = p.fail(&["check", "--config", "selection"], 1);
    assert_eq!(conflict(&held)["subjects"], json!(["back@2"]));
}

#[test]
fn temporary_use_of_old_stock_does_not_settle_a_failed_trial() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    result(&p, "bench", json!(["carrier@1"]), "fail");
    select(&p, "job", json!(["carrier@1"]));
    p.save(
        "tray",
        "mechanical",
        "New drawing number",
        json!({
            "uses":["close@1"],"sources":["design/carrier.scad"]
        }),
    );
    p.revise("job", json!({"roots":["tray@1","carrier@1"]}));
    result(&p, "seat", json!(["tray@1"]), "pass");
    p.revise("job", json!({"roots":["tray@1"],"evidence":["seat@1"]}));
    p.commit("Use up stock under the old number");
    blocked(&p, "job@3", json!(["tray@1"]));
    // A product can also start with spare stock already in hand. A bare
    // list of the two numbers carries no evidence of separate roles.
    p.save(
        "spare",
        "configuration",
        "Use remaining stock",
        json!({"roots":["carrier@1","tray@1"]}),
    );
    p.revise("spare", json!({"roots":["tray@1"],"evidence":["seat@1"]}));
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "spare"], 1))["subjects"],
        json!(["tray@1"])
    );
    p.save(
        "question",
        "challenge",
        "Does the carrier meet the load case?",
        json!({"target":"carrier@1"}),
    );
    let prior = p.fail(&["context", "tray", "--config", "job"], 1);
    let lead = &prior["data"]["challenges"][0];
    assert_eq!(lead["previous_selection"], "job@2");
    assert_eq!(lead["possible_replacements"], json!(["tray@1"]));
    p.revise("seat", json!({"retests":["bench@1"]}));
    p.revise("job", json!({"evidence":["seat@2"]}));
    p.commit("Confirm the repeat");
    let new = p.ok(&["release", "tray", "job@4"]);
    assert_eq!(new["retests"][0]["failure"], "bench@1");
    assert!(new.get("separate_roles").is_none());
}

#[test]
fn removing_a_later_cover_preserves_the_independent_carrier_inspection() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    // One product adds a new cover. Another brings two existing drawings
    // under the control of a single generator.
    select(&p, "add", json!(["carrier@1"]));
    select(&p, "combine", json!(["carrier@1", "cover@1"]));
    p.revise("cover", json!({"sources":["design/carrier.scad"]}));
    fs::remove_file(p.root.join("design/cover.scad")).unwrap();
    result(&p, "seat", json!(["carrier@1"]), "pass");
    result(&p, "bench", json!(["cover@2"]), "fail");
    for product in ["add", "combine"] {
        p.revise(
            product,
            json!({"roots":["carrier@1","cover@2"],"evidence":["seat@1"]}),
        );
        assert_eq!(
            conflict(&p.fail(&["check", "--config", product], 1))["subjects"],
            json!(["cover@2"])
        );
        p.revise(product, json!({"roots":["carrier@1"]}));
        let open = p.ok(&["check", "--config", product]);
        assert_eq!(open["matrix"][0]["passes"], json!(["seat@1"]));
        let earlier = format!("{product}@2");
        assert!(
            open["prompts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|q| q["code"] == "separate-roles"
                    && q["failure"] == "bench@1"
                    && q["together_in"] == earlier)
        );
    }
}

#[test]
fn renumbering_the_face_does_not_require_a_new_number_or_a_joint_repeat_for_the_carrier() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    let shared = json!({"uses":["close@1"],"sources":["design/carrier.scad"]});
    p.save("face", "mechanical", "Front face", shared.clone());
    result(&p, "bench", json!(["face@1"]), "fail");
    let named = merge(shared, json!({"replaces":"face@1"}));
    p.save("panel", "mechanical", "Numbered face", named.clone());
    result(&p, "back", json!(["carrier@1"]), "pass");
    p.save(
        "pair",
        "configuration",
        "Keep the carrier",
        json!({
            "roots":["carrier@1","panel@1"],"evidence":["back@1"]
        }),
    );
    let held = p.fail(&["check", "--config", "pair"], 1);
    assert_eq!(conflict(&held)["subjects"], json!(["panel@1"]));
    p.write("reports/bench.txt", "0.3 mm");
    p.revise(
        "bench",
        json!({"outcome":"pass","observed":"0.3 mm","subjects":["panel@1"]}),
    );
    p.revise("pair", json!({"evidence":["back@1","bench@2"]}));
    let view = p.ok(&["context", "carrier", "--config", "pair"]);
    let lead = view["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "separate-roles")
        .unwrap();
    assert_eq!(lead["other_subject"], "face@1");
    assert_eq!(lead["named_replacements"], json!(["panel@1"]));
    assert_eq!(lead["together_in"], "pair@2");
    p.commit("Repeat the face check and keep the original carrier");
    let release = p.ok(&["release", "faces", "pair@2"]);
    assert_eq!(release["retests"][0]["repeat"], "bench@2");
    let roles = &release["separate_roles"][0];
    assert_eq!(roles["subject"], "carrier@1");
    assert_eq!(roles["named_replacements"], json!(["panel@1"]));
    assert_eq!(p.ok(&["verify", "faces"]), release);
    // Both successors now claim the old face. A repeat on one is insufficient.
    p.save("trim", "mechanical", "Split face", named);
    p.revise("pair", json!({"roots":["carrier@1","panel@1","trim@1"]}));
    let split = p.fail(&["check", "--config", "pair"], 1);
    assert_eq!(conflict(&split)["subjects"], json!(["panel@1", "trim@1"]));
    // The carrier took part in this trial. Its involvement is already known.
    result(&p, "joint", json!(["carrier@1", "face@1"]), "fail");
    let joint = p.fail(&["check", "--config", "pair"], 1);
    assert!(
        joint["data"]["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|q| q["failure"] != "joint@1")
    );
    assert!(joint["diagnostics"].as_array().unwrap().iter().any(
        |d| d["pin"] == "joint@1" && d["subjects"] == json!(["carrier@1", "panel@1", "trim@1"])
    ));
}

#[test]
fn two_drawings_from_one_generator_can_name_their_predecessors_without_a_bill() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "--reviewed-by", "tester"]);
    let shared = json!({"uses":["close@1"],"sources":["design/carrier.scad"]});
    p.save("face", "mechanical", "Outer face", shared.clone());
    result(&p, "bench", json!(["face@1"]), "fail");
    select(&p, "job", json!(["face@1", "carrier@1"]));
    for (number, old) in [("c-10", "carrier@1"), ("f-20", "face@1")] {
        p.save(number, "mechanical", number, shared.clone());
        let invalid = |v| merge(p.edit(number), json!({"replaces":v}));
        for bad in ["close@1", number, &format!("{number}@1")] {
            p.cli(&["save", "-"], Some(invalid(bad)), 2);
        }
        let successor = p.revise(
            number,
            json!({"replaces":old,"reason":"Assign drawing numbers"}),
        );
        assert_eq!(successor["inputs"][old], p.ok(&["show", old])["digest"]);
    }
    let pair = json!(["c-10@2", "f-20@2"]);
    result(&p, "both", pair.clone(), "pass");
    p.revise("job", json!({"roots":pair,"evidence":["both@1"]}));
    let check = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(conflict(&check)["subjects"], json!(["f-20@2"]));
    // A second line never approved the old kit. The two exact predecessor
    // references still distinguish the generator's outputs.
    p.draft(
        "new",
        "configuration",
        "Plan",
        json!({"roots":["carrier@1","face@1"]}),
    );
    p.revise("new", json!({"roots":pair,"evidence":["both@1"]}));
    let updated = p.fail(&["check", "--config", "new"], 1);
    assert_eq!(conflict(&updated)["subjects"], json!(["f-20@2"]));
    let graph = p.ok(&["graph", "--config", "job"]);
    assert!(
        graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["pin"] == "f-20@2" && n["replaces"] == "face@1")
    );
    p.write("reports/bench.txt", "0.3 mm");
    p.revise(
        "bench",
        json!({"outcome":"pass","observed":"0.3 mm","subjects":["f-20@2"]}),
    );
    p.commit("Repeat only the face inspection");
    let release = p.ok(&["release", "faces", "job@2"]);
    assert_eq!(release["retests"][0]["repeat"], "bench@2");
    assert!(release.get("separate_roles").is_none());
    assert!(release["records"].get("face@1").is_none());
    assert_eq!(p.ok(&["verify", "faces"]), release);
    let new = p.ok(&["release", "other", "new@2"]);
    assert_eq!(new["retests"], release["retests"]);
    assert!(new["records"].get("new@1").is_none());
    // Both the filename and drawing number change. Never infer a pass.
    p.write("design/side.scad", "cube(8);");
    p.save(
        "side",
        "mechanical",
        "Replacement side",
        json!({"uses":["close@1"],"sources":["design/side.scad"],"replaces":"f-20@2"}),
    );
    select(&p, "single", json!(["side@1"]));
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "single"], 1))["subjects"],
        json!(["side@1"])
    );
    // Keeping only a different claimed replacement cannot waive the trial.
    select(&p, "single-role", json!(["c-10@2"]));
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "single-role"], 1))["subjects"],
        json!(["c-10@2"])
    );
}

#[test]
fn a_new_number_and_new_bytes_in_the_same_fabrication_slot_keep_the_hold() {
    let p = fixture();
    p.ok(&["approve", "carrier@1", "cover@1", "--reviewed-by", "tester"]);
    p.save(
        "sheet",
        "part",
        "Door stock",
        json!({"origin":"Store","sku":"AL"}),
    );
    let cut = |part: &str| {
        json!({"uses":[part],"lines":[
            {"slot":"frame","item":"sheet@1","design":part,"role":"Hold the panel"}
        ]})
    };
    p.save("list", "bom", "Cut list", cut("carrier@1"));
    p.save("job", "configuration", "Door", json!({"roots":["list@1"]}));
    result(&p, "bench", json!(["carrier@1"]), "fail");
    p.write("design/carrier.scad", "cube(11);");
    p.save(
        "tray",
        "mechanical",
        "Longer frame",
        json!({"uses":["close@1"],"sources":["design/carrier.scad"]}),
    );
    p.revise("list", cut("tray@1"));
    p.revise("job", json!({"roots":["list@2"]}));
    let result = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(conflict(&result)["subjects"], json!(["tray@1"]));
    p.revise("list", cut("cover@1"));
    p.revise("job", json!({"roots":["list@3"]}));
    // A slot alone gives no basis to transfer an observation.
    assert!(!codes(&p.fail(&["check", "--config", "job"], 1)).contains("conflicting-evidence"));
}
