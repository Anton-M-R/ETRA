//! Exercise the exported document through the installed command.
use crate::support::{examples::bench, *};

pub(super) fn payload(path: &Path) -> Value {
    let html = fs::read_to_string(path).unwrap();
    let data = html
        .split_once(r#"<script id="snapshot" type="application/json">"#)
        .unwrap()
        .1;
    serde_json::from_str(data.split_once("</script>").unwrap().0).unwrap()
}

#[test]
fn the_export_uses_the_same_checks_review_and_nested_bill_including_failures() {
    let p = bench();
    let path = p.root.join("report.html");
    let args = [
        "report",
        "kit",
        "--base",
        "HEAD",
        "--output",
        path.to_str().unwrap(),
    ];
    let reply = p.ok(&args);
    assert_eq!(reply["configuration"], "kit@1");
    assert_eq!(reply["snapshot"].as_str().unwrap().len(), 64);
    let first = fs::read(&path).unwrap();
    assert_eq!(p.ok(&args), reply);
    assert_eq!(fs::read(&path).unwrap(), first);
    let model = payload(&path);
    assert_eq!(model["project"], "Bench");
    assert_eq!(
        model["check"],
        p.ok(&["check", "--config", "kit", "--base", "HEAD"])
    );
    assert_eq!(model["graph"], p.ok(&["graph", "--config", "kit"]));
    assert_eq!(model["review"], p.ok(&["review", "kit"]));
    assert_eq!(model["bill"], p.ok(&["bom", "kit"]));
    assert_eq!(model["branches"]["reader"]["pin"], "populated@1");
    assert_eq!(
        model["branches"]["reader"]["installed_cost"],
        json!({"EUR":"5"})
    );
    assert!(
        model["related"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["pin"] == "buffer@1" && n["state"] == "draft")
    );
    assert!(model["activity"].is_null());
    p.write("mechanical/interface.json", "{}");
    let check = p.fail(&["check", "--config", "kit", "--base", "HEAD"], 1);
    let failed = p.fail(&args, 1);
    assert_ne!(failed["data"]["snapshot"], reply["snapshot"]);
    assert_eq!(failed["diagnostics"], check["diagnostics"]);
    let changed = payload(&path);
    assert_eq!(changed["check"], check["data"]);
    assert_eq!(changed["diagnostics"], check["diagnostics"]);
    assert!(strings(&changed["check"]["needs_review"]).contains("cover@1"));
    assert!(!strings(&changed["check"]["needs_review"]).contains("board@1"));
    p.ok(&["verify", "baseline"]);
}

#[test]
fn a_new_register_and_partial_adoption_are_inspectable_without_a_selection() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.write("design/old.c", "void f(void){}");
    let base = p.commit("Before adoption");
    p.init();
    let adopted = p.commit("Set coverage");
    let dest = p.root.join("view.html");
    let args = ["report", "--output", dest.to_str().unwrap()];
    let report = p.fail(&args, 1);
    assert_eq!(codes(&report), BTreeSet::from(["uncovered", "empty"]));
    let model = payload(&dest);
    assert_eq!(model["graph"]["nodes"], json!([]));
    assert!(model["configuration"].is_null() && model["bill"].is_null());
    p.draft("optics", "need", "Read a fiducial", json!({}));
    let missing = p.fail(
        &[&args[..], &["--incremental", "--base", &base]].concat(),
        1,
    );
    assert!(codes(&missing).contains("base-project"));
    assert_eq!(payload(&dest)["diagnostics"], missing["diagnostics"]);
    p.ok(&[&args[..], &["--incremental", "--base", &adopted]].concat());
    let data = payload(&dest);
    assert_eq!(data["check"]["mode"], "incremental");
    assert_eq!(data["check"]["deferred"], json!(["design/old.c"]));
    assert_eq!(data["check"]["drafts"], json!(["optics@1"]));
}

#[test]
fn a_blocked_pass_links_to_the_other_result_and_its_test() {
    let p = Project::new();
    p.save("unit", "configuration", "Dial", software(&p));
    p.save("bench", "test", "Count actual digits", json!({
        "uses":["read@1"],"mode":"inspection","method":"Observe the display","conditions":"Powered"
    }));
    p.write("design/bench.txt", "Two digits");
    p.cli(
        &["save", "-", "--reviewed-by", "PRIVATE_OBSERVER"],
        Some(json!({
            "id":"inspection","kind":"evidence","title":"Counted digits",
            "test":"bench@1","subjects":["firmware@1"],"conditions":"Powered",
            "outcome":"fail","observed":"PRIVATE_READING","sources":["design/bench.txt"]
        })),
        0,
    );

    let draft = merge(
        p.edit("inspection"),
        json!({"outcome":"pass","observed":"PRIVATE_DRAFT"}),
    );
    p.cli(&["save", "-"], Some(draft), 0);
    let dest = p.root.join("report.html");
    let cmd = ["report", "unit", "--output", dest.to_str().unwrap()];
    let failure = p.fail(&cmd, 1);
    let conflict = failure["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "conflicting-evidence")
        .unwrap();
    assert_eq!(conflict["conflicts"], json!(["run@1"]));
    assert_eq!(
        conflict["rejected_retests"],
        json!([{"pin":"inspection@2","reason":"draft"}])
    );
    assert!(!fs::read_to_string(&dest).unwrap().contains("PRIVATE_"));
    let related = |pin: &str| {
        payload(&dest)["related"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["pin"] == pin)
            .unwrap()
            .clone()
    };
    assert_eq!(related("inspection@1")["evidence"]["test"], "bench@1");
    assert_eq!(related("inspection@2")["state"], "draft");
    assert_eq!(related("bench@1")["method"], "Observe the display");
    p.fail(&[&cmd[..], &["--evidence-details"]].concat(), 1);
    let full = related("inspection@1");
    assert_eq!(full["evidence"]["observed"], "PRIVATE_READING");
    assert_eq!(full["evidence"]["reviewer"], "PRIVATE_OBSERVER");
    assert_eq!(
        related("inspection@2")["evidence"]["observed"],
        "PRIVATE_DRAFT"
    );

    p.revise("bench", json!({"method":"Count the digits from the front"}));
    p.revise(
        "inspection",
        json!({"test":"bench@2","observed":"PRIVATE_REPEAT"}),
    );
    p.ok(&cmd);
    let review = p.ok(&["review", "unit"]);
    assert_eq!(review, payload(&dest)["review"]);
    let repeat = review["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["pin"] == "inspection@3")
        .unwrap();
    assert_eq!(repeat["retests"], json!(["inspection@1"]));
    assert_eq!(repeat["test"], "bench@2");
    assert_eq!(related("bench@1")["method"], "Observe the display");
    assert!(!fs::read_to_string(&dest).unwrap().contains("PRIVATE_"));
}

#[test]
fn a_clarification_names_its_reviewer_only_in_a_detailed_export() {
    let p = Project::new();
    p.save("unit", "configuration", "Dial", software(&p));
    let mut reading = p.edit("read");
    reading["title"] = json!("Show the selected channel number");
    p.cli(
        &[
            "save",
            "-",
            "--reviewed-by",
            "PRIVATE_CLARIFIER",
            "--clarification",
            "Same criterion",
        ],
        Some(reading),
        0,
    );
    let dest = p.root.join("view.html");
    let path = dest.to_str().unwrap();
    for args in [
        vec!["report", "--output", path],
        vec!["report", "unit", "--output", path],
    ] {
        p.ok(&args);
        assert!(
            !fs::read_to_string(&dest)
                .unwrap()
                .contains("PRIVATE_CLARIFIER")
        );
    }
    let data = payload(&dest);
    for section in ["graph", "check", "review"] {
        assert_eq!(
            data[section]["clarifications"][0]["reason"],
            "Same criterion"
        );
    }
    p.ok(&["report", "unit", "--output", path, "--evidence-details"]);
    assert_eq!(
        payload(&dest)["review"]["clarifications"][0]["reviewer"],
        "PRIVATE_CLARIFIER"
    );
}

#[test]
fn a_report_never_echoes_local_output_or_turns_project_text_into_markup() {
    let p = Project::new();
    let mut config = software(&p);
    p.write(
        "check.sh",
        "echo PRIVATE_OBSERVATION;echo PRIVATE_STDERR >&2",
    );
    p.ok(&[
        "--actor",
        "private-person",
        "run",
        "--test",
        "digits@1",
        "--subject",
        "firmware@1",
        "--id",
        "executed",
        "--tool",
        "PRIVATE_TOOL",
        "--capture-stdout",
        "--local-output",
        "--reviewed-by",
        "PRIVATE_REVIEWER",
        "--",
        "sh",
        "check.sh",
    ]);
    config["evidence"] = json!(["executed@1"]);
    let hostile = r#"</script><img src=x onerror=alert(1)>&"#;
    p.save("unit", "configuration", hostile, config);
    p.ok(&["check", "--config", "unit"]);
    p.fail(
        &[
            "run",
            "--id",
            "not-run",
            "--tool",
            "unavailable",
            "--test",
            "digits@1",
            "--subject",
            "firmware@1",
            "--",
            "no-such-test-tool",
        ],
        2,
    );
    let dest = p.root.join("view.html");
    let command = ["report", "unit", "--output", dest.to_str().unwrap()];
    p.ok(&command);
    assert!(payload(&dest)["activity"].is_null());
    p.ok(&[&command[..], &["--activity"]].concat());
    let html = fs::read_to_string(&dest).unwrap();
    for forbidden in [
        hostile,
        "<img src=x",
        "PRIVATE_",
        "private-person",
        "no-such-test-tool",
        p.root.to_str().unwrap(),
    ] {
        assert!(!html.contains(forbidden), "present: {forbidden}");
    }
    assert!(html.contains("default-src 'none'") && html.contains("script-src 'sha256-"));
    let data = payload(&dest);
    assert!(data["bill"].is_null());
    assert!(
        data["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["title"] == hostile)
    );
    let events = data["activity"]["events"].as_array().unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0]["operation"], "run");
    assert_eq!(events[1]["operation"], "check");
    assert_eq!(events[1]["outcome"], "pass");
    assert_eq!(events[2]["outcome"], "skipped");
    assert_eq!(events[2]["codes"], json!(["skipped"]));
    assert!(events.iter().all(|e| e.as_object().unwrap().len() == 5));
    assert_eq!(data["activity"]["issues"][0]["status"], "unknown");
    let summary = p.ok(&["review", "unit"]);
    assert_eq!(data["review"], summary);
    let result = &summary["evidence"][0];
    assert_eq!(result["pin"], "executed@1");
    assert_eq!(result["recording"], "run");
    assert_eq!(result["mode"], "native");
    assert_eq!(result["exit"], 0);
    assert_eq!(result["subjects"], json!(["firmware@1"]));

    p.ok(&[&command[..], &["--activity", "--evidence-details"]].concat());
    let full = payload(&dest);
    assert_eq!(
        full["review"],
        p.ok(&["review", "unit", "--evidence-details"])
    );
    let run = &full["review"]["evidence"][0];
    assert_eq!(run["observed"], "PRIVATE_OBSERVATION");
    assert_eq!(run["reviewer"], "PRIVATE_REVIEWER");
    assert_eq!(run["tool"], "PRIVATE_TOOL");
    assert_eq!(
        run["argv"],
        p.ok(&["show", "executed"])["execution"]["argv"]
    );
    assert_eq!(data["activity"], full["activity"]);
    assert!(!full.to_string().contains("private-person"));
    assert!(!full.to_string().contains("PRIVATE_STDERR"));
    assert!(!full.to_string().contains("no-such-test-tool"));
    assert!(!full.to_string().contains("stderr_sha256"));
    let html = fs::read_to_string(&dest).unwrap();
    assert!(!html.contains(hostile));

    // A linked result can carry observations without an executable command.
    p.revise("unit", json!({"evidence":["run@1"]}));
    p.ok(&[&command[..], &["--evidence-details"]].concat());
    let saved = payload(&dest);
    let evidence = saved["review"]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0]["recording"], "attestation");
    assert_eq!(evidence[0]["test"], "digits@1");
    assert_eq!(evidence[0]["observed"], "8/8 correct");
    assert!(evidence[0].get("argv").is_none());
    assert!(evidence[0].get("exit").is_none());
    p.fail(
        &[
            "report",
            "--output",
            dest.to_str().unwrap(),
            "--evidence-details",
        ],
        2,
    );
}

#[test]
fn guard_the_register_sources_and_unrelated_files_before_an_atomic_refresh() {
    let p = Project::new();
    let config = software(&p);
    p.save("unit", "configuration", "Test", config);
    let dest = p.write(
        "output.html",
        "<!doctype html>\n<!-- Engineering Trace report -->\n<html></html>",
    );
    let args = ["report", "unit", "--output", dest.to_str().unwrap()];
    p.ok(&args);
    let original = fs::read(&dest).unwrap();
    let html = std::str::from_utf8(&original).unwrap();
    assert!(html.contains("<title>ETRA</title>"));
    assert!(html.contains("etra report"));
    assert!(!html.contains("Engineering Trace"));
    p.fail(
        &["report", "missing", "--output", dest.to_str().unwrap()],
        2,
    );
    assert_eq!(fs::read(&dest).unwrap(), original);
    let other = p.write("user.html", "An unrelated page");
    p.fail(&["report", "unit", "--output", other.to_str().unwrap()], 2);
    assert_eq!(fs::read_to_string(&other).unwrap(), "An unrelated page");
    for relative in [
        ".engtrace/report.html",
        ".engtrace/records/notes.html",
        "design/check.html",
    ] {
        let path = p.root.join(relative);
        p.fail(&["report", "unit", "--output", path.to_str().unwrap()], 2);
        assert!(!path.exists());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&dest).unwrap().permissions().mode() & 0o077, 0);
        let link = p.root.join("again.html");
        std::os::unix::fs::symlink(&dest, &link).unwrap();
        p.fail(&["report", "unit", "--output", link.to_str().unwrap()], 2);
        assert!(link.is_symlink());
    }
    p.draft(
        "copy",
        "software",
        "Existing linked page",
        json!({"uses":["read@1"],"sources":["output.html"]}),
    );
    p.fail(&args, 2);
    assert_eq!(fs::read(&dest).unwrap(), original);
    let alias = p.root.join("OUTPUT.html");
    if alias.is_file() {
        p.fail(&["report", "unit", "--output", alias.to_str().unwrap()], 2);
        assert_eq!(fs::read(&dest).unwrap(), original);
    }
    p.ok(&["check", "--config", "unit"]);
}

#[test]
fn report_keeps_ranges_stock_pack_sizes_and_observed_quantities_separate() {
    let p = super::bom::fasteners();
    p.save("sheet", "part", "Unpriced sheet", json!({"sku":"SHOP"}));
    p.save(
        "shelf",
        "stock",
        "Bin A",
        json!({"origin":"Today","items":[{"item":"screw@1","qty":6}]}),
    );
    let mut bill = p.edit("pair");
    bill["lines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"slot":"skin","item":"sheet@1","role":"Cover the panel"}));
    p.review(bill);
    p.ok(&["repin", "--replace", "pair@1=pair@2", "full@1"]);
    p.revise("kit", json!({"variant":"blue","roots":["full@2"]}));
    p.save("built","build","Partial",json!({"configuration":"kit@2","origin":"Build log","serial":"L1","items":[{"path":"panels/edge","item":"screw@1","qty":4}]}));
    let out = p.root.join("estimate.html");
    let args = ["--stock", "shelf", "--built", "built"];
    p.fail(
        &[
            &["report", "kit", "--output", out.to_str().unwrap()][..],
            &args,
        ]
        .concat(),
        1,
    );
    let snap = payload(&out);
    assert_eq!(snap["bill"], p.ok(&[&["bom", "kit"][..], &args].concat()));
    assert_eq!(
        snap["bill"]["purchase_cost"],
        json!({"EUR":"0.55","USD":["1.00","5.00"]})
    );
    assert_eq!(snap["branches"]["panels"]["quantity"], 2);
    assert_eq!(
        snap["branches"]["panels"]["installed_cost"],
        json!({"EUR":"0.66"})
    );
    assert_eq!(snap["branches"]["panels"]["unpriced"], json!(["sheet@1"]));
    assert_eq!(snap["bill"]["built"]["deviations"][0]["planned_qty"], 6);
    let old = fs::read(&out).unwrap();
    p.fail(
        &[
            "report",
            "kit",
            "--output",
            out.to_str().unwrap(),
            "--stock",
            "unknown",
        ],
        2,
    );
    assert_eq!(fs::read(&out).unwrap(), old);
    p.revise("kit", json!({"variant":"obsolete"}));
    let missing = p.fail(&["report", "kit", "--output", out.to_str().unwrap()], 1);
    assert!(codes(&missing).contains("variant"));
    assert!(payload(&out)["bill"].is_null());
    assert!(payload(&out)["bill_error"]["message"].is_string());
}

#[test]
fn an_order_exposes_the_count_alternative_substitution_and_current_offer_without_repricing_the_plan()
 {
    let p = super::bom::fasteners();
    p.save("depot", "part", "Service fastener", json!({"sku":"SHOP-7"}));
    p.save(
        "unused",
        "part",
        "Unrelated stock",
        json!({"sku":"INTERNAL"}),
    );
    p.save("shelf","stock","Bin A",json!({
        "origin":"Reserved for service",
        "items":[{"item":"screw@1","qty":3},{"item":"spare@1","qty":4},{"item":"unused@1","qty":77}]
    }));
    p.save(
        "built",
        "build",
        "One field unit",
        json!({
            "configuration":"kit@1","origin":"Build log","serial":"L1",
            "items":[{"path":"panels/edge","item":"depot@1","qty":6}]
        }),
    );
    p.revise(
        "screw",
        json!({"unit_cost":"0.08","pack":8,"origin":"June quotation"}),
    );
    let out = p.root.join("order.html");
    let opts = ["--stock", "shelf", "--built", "built"];
    p.fail(
        &[
            &["report", "kit", "--output", out.to_str().unwrap()][..],
            &opts,
        ]
        .concat(),
        1,
    );
    let snap = payload(&out);
    let related: BTreeMap<_, _> = snap["related"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["pin"].as_str().unwrap(), r))
        .collect();
    assert_eq!(related["shelf@1"]["origin"], "Reserved for service");
    assert_eq!(
        related["shelf@1"]["equivalent_counts"]["screw@2"],
        json!(["screw@1"])
    );
    assert_eq!(
        related["shelf@1"]["items"],
        json!([{"item":"screw@1","qty":3},{"item":"spare@1","qty":4}])
    );
    assert!(!snap.to_string().contains("unused@1"));
    assert_eq!(related["built@1"]["origin"], "Build log");
    assert_eq!(related["depot@1"]["sku"], "SHOP-7");
    assert_eq!(related["spare@1"]["sku"], "S-02");
    assert_eq!(related["screw@2"]["pack"], 8);
    assert_eq!(related["screw@2"]["unit_cost"], "0.08");
    assert_eq!(snap["bill"], p.ok(&[&["bom", "kit"][..], &opts].concat()));
    assert_eq!(snap["bill"]["purchase_cost"], json!({"EUR":"1.10"}));
    let latest = p.ok(&[&["bom", "kit", "--reprice"][..], &opts].concat());
    assert_eq!(snap["repriced"]["totals"], latest["totals"]);
    assert_eq!(snap["repriced"]["purchase_cost"], json!({"EUR":"0.64"}));
}

#[test]
fn the_review_links_pending_questions_and_unselected_support_without_exposing_private_details() {
    let p = bench();
    let path = p.root.join("answer.html");
    let args = ["report", "kit", "--output", path.to_str().unwrap()];
    let review = p.ok(&["review", "kit"]);
    let evidence = &review["evidence"][0];
    let subject = evidence["subjects"][0].as_str().unwrap();
    let pin = evidence["pin"].as_str().unwrap();
    let mut result = p.edit(pin);
    result.as_object_mut().unwrap().remove("base");
    result["id"] = json!("separate-result");
    result["observed"] = json!("PRIVATE_READING");
    p.cli(
        &["save", "-", "--reviewed-by", "PRIVATE_REVIEWER"],
        Some(result),
        0,
    );
    p.save(
        "alignment",
        "challenge",
        "Does it fit?",
        json!({
            "target":subject,"answer":"The spare was within limits","support":["separate-result@1"]
        }),
    );
    let mut pending = p.edit(subject);
    pending["open"] = json!(["Check alignment"]);
    let draft = p.cli(&["save", "-"], Some(pending), 0)["data"]["pin"].clone();
    assert!(codes(&p.fail(&args, 1)).contains("challenge"));
    let model = payload(&path);
    let rows = model["related"].as_array().unwrap();
    assert_eq!(model["check"]["challenges"], model["review"]["challenges"]);
    assert_eq!(model["check"]["challenges"][0]["status"], "reopened");
    assert_eq!(model["check"]["pending_questions"][0]["pin"], draft);
    for pin in [json!("alignment@1"), draft, json!("separate-result@1")] {
        assert!(rows.iter().any(|r| r["pin"] == pin), "{pin}");
    }
    assert!(!model.to_string().contains("PRIVATE_"));
    p.fail(&[&args[..], &["--evidence-details"]].concat(), 1);
    let full = payload(&path);
    assert!(full["related"].to_string().contains("PRIVATE_READING"));
}
