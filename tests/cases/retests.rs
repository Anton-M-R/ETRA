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
    let issue = r["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "conflicting-evidence")
        .unwrap();
    assert_eq!(issue["pin"], "bench@1");
    assert_eq!(issue["subjects"], subjects);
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
}
