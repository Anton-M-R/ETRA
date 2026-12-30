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
    select(&p, "open", json!(["carrier@1"]));
    let open = p.ok(&["context", "carrier", "--config", "open"]);
    let notice = open["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "separate-roles")
        .unwrap();
    assert_eq!(notice["pin"], "carrier@1");
    assert_eq!(notice["other_subject"], "face@1");
    assert_eq!(notice["together_in"], "pair@1");
    assert_eq!(notice["next"], json!(["show", "bench@1"]));
    p.write("design/carrier.scad", "cube(11);");
    p.revise("carrier", json!({}));
    select(&p, "large", json!(["carrier@2"]));
    p.commit("Use the carrier without the front face");
    let manifest = p.ok(&["release", "carrier", "large@1"]);
    assert_eq!(manifest["retests"], json!([]));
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
    // Reviewing the configuration cannot promote its draft bill.
    assert_eq!(
        conflict(&p.fail(&["check", "--config", "trial"], 1))["pin"],
        "bench@1"
    );
    p.ok(&["approve", "panels@2", "--reviewed-by", "tester"]);
    p.ok(&["check", "--config", "trial"]);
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
