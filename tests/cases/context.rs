//! Locate a task in an unfamiliar checkout and inspect only its recorded links.
use crate::support::{examples::bench, *};

fn row<'a>(rows: &'a Value, field: &str, key: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r[field] == key)
        .unwrap_or_else(|| panic!("Missing {field}={key} in {rows}"))
}

#[test]
fn lookup_distinguishes_current_drafts_baselines_and_unselected_options() {
    let p = bench();
    let mut trial = p.edit("kit");
    trial["title"] = json!("Bench trial");
    p.cli(&["save", "-"], Some(trial), 0);
    let status = p.git(&["status", "--short"]);
    let found = p.ok(&["find", "Buffered", "divider"]);
    let configs = &found["configurations"];
    assert_eq!(
        row(configs, "pin", "kit@1")["releases"],
        json!(["baseline"])
    );
    assert_eq!(row(configs, "pin", "kit@2")["state"], "draft");
    let other = &found["matches"][0];
    assert_eq!(other["key"], "buffer@1");
    assert_eq!(other["state"], "draft");
    assert_eq!(other["in_configurations"], json!([]));
    assert_eq!(
        strings(&other["other_option_in"]),
        BTreeSet::from(["kit@1", "kit@2"])
    );
    let choice = row(&found["matches"], "key", "divider@1");
    assert_eq!(
        strings(&choice["in_configurations"]),
        BTreeSet::from(["kit@1", "kit@2"])
    );
    let scoped = p.ok(&["find", "mechanical/interface.json", "--config", "kit@1"]);
    assert_eq!(scoped["matches"][0]["key"], "mount@1");
    assert_eq!(scoped["matches"][0]["in_configurations"], json!(["kit@1"]));
    assert_eq!(p.ok(&["find", "hole"])["matches"][0]["key"], "mount@1");
    let hit = p.ok(&["find", "/SENSE", "--limit", "1"]);
    assert!(
        hit["matches"][0]["key"]
            .as_str()
            .unwrap()
            .starts_with("circuit@1:")
    );
    assert!(hit["omitted"]["matches"].as_u64().unwrap() >= 1);
    assert_eq!(p.ok(&["find", "r2"])["matches"][0]["key"], "circuit@1:R2");
    assert_eq!(p.ok(&["find", "nohit"])["matches"], json!([]));
    p.fail(&["find", "R1", "--limit", "0"], 2);
    assert_eq!(p.git(&["status", "--short"]), status);
}

#[test]
fn lookup_respects_board_reuse_and_handles_unconfigured_work() {
    let p = Project::new();
    let _ = reader(&p);
    p.draft("pending", "mechanical", "Service hatch", json!({}));
    let current = p.ok(&["find", "service hatch"]);
    assert_eq!(current["matches"][0]["key"], "pending@1");
    assert_eq!(current["matches"][0]["in_configurations"], json!([]));
    assert_eq!(
        p.ok(&["find", "service hatch", "--config", "reader"])["matches"],
        json!([])
    );
    let prior = p.ok(&["find", "R1", "--config", "reader"]);
    assert_eq!(prior["matches"][0]["key"], "circuit@2:R1");
    // R10 also matches by SKU. The old schematic must stay out of this selection.
    assert!(
        !prior["matches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["key"] == "circuit@1:R1")
    );
    let empty = Project::new();
    empty.init();
    empty.draft("trial", "proposal", "Clamp jaw", json!({}));
    let draft = empty.ok(&["find", "clamp"]);
    assert_eq!(draft["configurations"], json!([]));
    assert_eq!(draft["matches"][0]["key"], "trial@1");
}

#[test]
fn the_cover_briefing_keeps_both_fit_sides_and_exact_sources_without_the_circuit() {
    let p = bench();
    let before = p.git(&["status", "--short"]);
    let cmd = ["context", "cover", "--config", "kit"];
    let data = p.ok(&cmd);
    assert_eq!(data, p.ok(&cmd));
    assert_eq!(data["target"]["key"], "cover@1");
    assert_eq!(
        data["target"]["digest"],
        p.ok(&["show", "cover@1"])["digest"]
    );
    assert_eq!(data["configuration"]["pin"], "kit@1");
    assert_eq!(data["configuration"]["releases"], json!(["baseline"]));
    assert_eq!(data["coverage"]["physical_verification"], false);
    assert_eq!(data["coverage"]["configuration_findings"], 0);
    assert_eq!(data["requirements"][0]["pin"], "seat@1");
    assert_eq!(data["requirements"][0]["criterion"], "Leave a radial gap");
    let joint = row(&data["interfaces"], "pin", "mount@1");
    assert_eq!(joint["parameters"]["hole"]["value"], 3.6);
    assert_eq!(joint["read"]["path"], "mechanical/interface.json");
    assert_eq!(
        strings(&joint["fit_subjects"]),
        BTreeSet::from(["carrier@1", "cover@1"])
    );
    assert!(data.to_string().contains("mechanical/carrier.txt"));
    assert!(data.to_string().contains("mechanical/cover.txt"));
    assert_eq!(row(&data["affected"], "pin", "device@1")["direct"], true);
    let pass = row(&data["checks"], "pin", "fit-run@1");
    assert_eq!(pass["test"], "fit@1");
    assert_eq!(pass["repeat_on_change"], true);
    assert_eq!(pass["recording"], "attestation");
    assert_eq!(
        strings(&pass["credited_for"]),
        BTreeSet::from(["mount@1", "seat@1"])
    );
    assert_eq!(pass["subjects"], joint["fit_subjects"]);
    assert_eq!(
        data["next"]["impact"],
        json!(["impact", "cover@1", "--config", "kit@1"])
    );
    assert!(!data.to_string().contains("circuit@") && !data.to_string().contains("ratio-run@"));
    assert_eq!(p.git(&["status", "--short"]), before);

    p.write("mechanical/interface.json", "{}");
    p.write("mechanical/unowned.step", "new part");
    let bad = p.fail(&cmd, 1);
    let link = row(&bad["data"]["interfaces"], "pin", "mount@1");
    assert!(strings(&link["findings"]).contains("changed"));
    assert_eq!(bad["data"]["coverage"]["uncovered"], 1);
    assert!(codes(&bad).contains("stale"));
    let pass = row(&bad["data"]["checks"], "pin", "fit-run@1");
    assert_eq!(pass["outcome"], "pass");
    assert_eq!(pass["needs_review"], true);
    assert_eq!(pass["credited_for"], json!([]));
    let stale = row(&bad["diagnostics"], "code", "stale");
    assert_eq!(stale["causes"][0]["pin"], "mount@1");
    p.ok(&["verify", "baseline"]);
}

#[test]
fn a_draft_trial_outside_the_selection_stays_visible_without_claiming_credit() {
    let p = bench();
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("mount"), json!({"reason":"Reduce clearance"}))),
        0,
    );
    let mut trial = p.edit("fit-run");
    trial["outcome"] = json!("fail");
    trial["observed"] = json!("Only 0.07 mm");
    // A later design trial must not disqualify the earlier selection.
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("cover"), json!({"uses":["mount@2"]}))),
        0,
    );
    trial["subjects"] = json!(["carrier@1", "cover@2"]);
    p.cli(&["save", "-"], Some(trial), 0);
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("kit"),
            json!({"title":"Unreviewed option","reason":"Order planning"}),
        )),
        0,
    );
    let data = p.ok(&["context", "cover", "--config", "kit@1"]);
    assert_eq!(data["configuration"]["latest"], "kit@2");
    assert_eq!(data["configuration"]["latest_reviewed"], "kit@1");
    let planning = &data["outside"]["current_drafts"][0];
    assert_eq!(planning["selected"], "kit@1");
    assert_eq!(planning["pin"], "kit@2");
    assert_eq!(planning["title"], "Unreviewed option");
    assert_eq!(planning["reason"], "Order planning");
    assert_eq!(
        row(&data["outside"]["current_drafts"], "pin", "cover@2")["selected"],
        "cover@1"
    );
    let next = p.ok(&["context", "cover", "--config", "kit@1", "--limit", "1"]);
    assert_eq!(
        next["next"]["compare_configuration"],
        json!(["diff", "kit@1", "kit@2"])
    );
    assert_eq!(next["outside"]["current_drafts"][0]["pin"], "kit@2");
    assert_eq!(data["target"]["key"], "cover@1");
    let failure = row(&data["outside"]["revisions"], "pin", "fit-run@2");
    assert_eq!(failure["state"], "draft");
    assert_eq!(failure["outcome"], "fail");
    assert_eq!(failure["test"], "fit@1");
    assert_eq!(data["checks"][0]["pin"], "fit-run@1");
    assert!(failure.get("observed").is_none());
    let details = &data["next"]["evidence_details"];
    assert_eq!(
        *details,
        json!([
            "context",
            "cover@1",
            "--config",
            "kit@1",
            "--evidence-details"
        ])
    );
    let args: Vec<_> = details
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let full = p.ok(&args);
    assert_eq!(
        row(&full["outside"]["revisions"], "pin", "fit-run@2")["observed"],
        "Only 0.07 mm"
    );
    assert!(full["next"].get("evidence_details").is_none());
    let planning = row(&data["outside"]["configurations"], "pin", "kit@2");
    assert_eq!(planning["selected"], "cover@1");
    assert_eq!(planning["state"], "draft");
    assert_eq!(
        next["outside"]["configurations"][0]["impact"],
        json!(["impact", "cover@1", "--config", "kit@2"])
    );
    let trial = p.fail(&["context", "cover", "--config", "kit"], 1);
    assert_eq!(trial["data"]["configuration"]["state"], "draft");
    assert!(
        !trial["data"]["outside"]["current_drafts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["pin"] == "kit@2")
    );
    p.ok(&["verify", "baseline"]);
}

#[test]
fn a_shared_input_shows_each_selected_revision_including_an_older_release() {
    let p = bench();
    p.revise("kit", json!({"title":"Reviewed for transport"}));
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("cover"), json!({"title":"Travel cover"}))),
        0,
    );
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("kit"),
            json!({"roots":["cover@2"],"evidence":[]}),
        )),
        0,
    );
    let reply = p.fail(&["context", "cover", "--config", "kit@3"], 1);
    let others = &reply["data"]["outside"]["configurations"];
    let previous = row(others, "pin", "kit@1");
    assert_eq!(previous["selected"], "cover@1");
    assert_eq!(previous["releases"], json!(["baseline"]));
    assert_eq!(
        previous["impact"],
        json!(["impact", "cover@1", "--config", "kit@1"])
    );
    assert_eq!(row(others, "pin", "kit@2")["selected"], "cover@1");
    assert_eq!(
        reply["data"]["next"]["working_impact"],
        json!(["impact", "cover@2"])
    );
    let found = p.ok(&["find", "cover"]);
    assert!(
        strings(&row(&found["matches"], "key", "cover@1")["in_configurations"]).contains("kit@1")
    );
    let outside = p.fail(&["context", "cover@2", "--config", "kit@1"], 1);
    assert_eq!(
        outside["data"]["target"]["in_selection"],
        json!(["cover@1"])
    );
    assert_eq!(
        outside["diagnostics"][0]["in_selection"],
        json!(["cover@1"])
    );
}

#[test]
fn a_short_brief_does_not_hide_a_failed_check_behind_draft_notices() {
    let p = bench();
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("fit-run"),
            json!({"outcome":"fail","observed":"Interference"}),
        )),
        0,
    );
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("kit"),
            json!({"evidence":["fit-run@2","ratio-run@1"]}),
        )),
        0,
    );
    let r = p.fail(&["context", "cover", "--config", "kit", "--limit", "1"], 1);
    assert_eq!(r["diagnostics"][0]["code"], "failed");
    assert!(r["data"]["omitted"]["diagnostics"].as_u64().unwrap() >= 2);
}

#[test]
fn choosing_an_option_or_a_position_is_never_an_implicit_approval() {
    let p = bench();
    let r = p.fail(&["context", "buffer", "--config", "kit"], 1);
    assert!(codes(&r).contains("outside-selection"));
    assert_eq!(r["data"]["target"]["state"], "draft");
    assert_eq!(r["data"]["target"]["selection"], "other-option");
    assert!(r["data"]["next"].get("why").is_none());
    assert_eq!(r["data"]["next"]["show"], json!(["show", "buffer@1"]));
    assert_eq!(r["data"]["decisions"][0]["reason"], "Use two components");
    assert_eq!(r["data"]["decisions"][0]["choice"], "divider@1");
    let data = p.ok(&["context", "circuit:R1", "--config", "kit"]);
    assert_eq!(data["target"]["key"], "circuit@1:R1");
    assert_eq!(data["position"]["ref"], "R1");
    assert_eq!(
        data["position"]["pins"],
        p.ok(&["why", "circuit:R1", "--config", "kit"])["position"]["pins"]
    );
    assert_eq!(data["checks"][0]["test"], "ratio@1");
    assert_eq!(data["decisions"][0]["other_options"][0]["pin"], "buffer@1");
    assert_eq!(data["decisions"][0]["other_options"][0]["state"], "draft");
    assert_eq!(
        data["decisions"][0]["assessment"]["simpler"],
        "A wire does not divide"
    );
    let lookup = p.fail(&["context", "circuit:R1"], 1);
    assert!(codes(&lookup).contains("choose-configuration"));
    assert_eq!(lookup["data"]["configurations"][0]["pin"], "kit@1");
    let wrong = p.fail(&["context", "typo", "--config", "kit"], 2);
    assert!(codes(&wrong).contains("unknown"));
    assert!(
        wrong["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("find")
    );
}

#[test]
fn shared_datum_includes_the_other_sides_constraints_without_assigning_its_checks() {
    let p = bench();
    p.save(
        "alignment",
        "constraint",
        "Optical stop",
        json!({
            "uses":["mount@1"],"criterion":"Keep 2 mm at stop","origin":"Camera",
            "conditions":"At full stroke","verification":"calculation"
        }),
    );
    p.save(
        "warm",
        "assumption",
        "Camera expands away from cover",
        json!({"uses":["alignment@1"]}),
    );
    p.revise("carrier", json!({"uses":["alignment@1","warm@1"]}));
    p.revise("device", json!({"uses":["board@1","carrier@2","cover@1"]}));
    let mut bill = p.edit("materials");
    bill["lines"][1]["design"] = json!("carrier@2");
    bill["uses"] = json!(["device@2"]);
    p.review(bill);
    p.revise("kit", json!({"roots":["materials@2"]}));
    let r = p.fail(&["context", "cover", "--config", "kit"], 1);
    let req = &r["data"]["requirements"];
    assert_eq!(
        row(req, "pin", "alignment@1")["criterion"],
        "Keep 2 mm at stop"
    );
    assert_eq!(row(req, "pin", "warm@1")["kind"], "assumption");
    assert_eq!(row(req, "pin", "alignment@1")["passes"], json!([]));
    assert!(
        r["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "unverified" && d["pin"] == "alignment@1")
    );
    assert!(!r["data"].to_string().contains("board@1"));
}

#[test]
fn common_requirements_do_not_claim_one_devices_pass_for_another() {
    let p = Project::new();
    let mut spec = software(&p);
    p.write("design/second.c", "int second(void){return 1;}");
    p.save(
        "second",
        "software",
        "Remote display",
        json!({"uses":["read@1"],"sources":["design/second.c"]}),
    );
    spec["roots"] = json!(["firmware@1", "second@1"]);
    p.save("kit", "configuration", "Both", spec);
    let d = p.fail(&["context", "second", "--config", "kit"], 1);
    assert!(codes(&d).contains("untested-design"));
    let req = &d["data"]["requirements"][0];
    assert_eq!(req["passes"], json!(["run@1"]));
    assert_eq!(req["missing_subjects"], json!(["second@1"]));
    assert_eq!(d["data"]["checks"], json!([]));
    let first = p.fail(&["context", "firmware", "--config", "kit"], 1);
    assert_eq!(first["data"]["checks"][0]["pin"], "run@1");
    assert_eq!(first["data"]["checks"][0]["repeat_on_change"], true);
    assert!(
        first["data"]["coverage"]["configuration_findings"]
            .as_u64()
            .unwrap()
            > 0
    );
}

#[test]
fn context_reports_abbreviations_and_is_read_only_without_git_or_a_test_runner() {
    let p = bench();
    let mut cmd = p.command();
    cmd.env("PATH", "").args([
        "--compact",
        "context",
        "device",
        "--limit",
        "1",
        "--config",
        "kit",
    ]);
    let response = reply(&mut cmd, None, 0);
    let d = &response["data"];
    assert_eq!(d["requirements"].as_array().unwrap().len(), 1);
    assert_eq!(d["omitted"]["requirements"], 1);
    assert_eq!(d["checks"].as_array().unwrap().len(), 1);
    assert_eq!(d["omitted"]["checks"], 1);
    let full = p.ok(&["context", "device", "--config", "kit@1", "--limit", "100"]);
    assert_eq!(full["omitted"], json!({}));
    assert_eq!(full["checks"].as_array().unwrap().len(), 2);
    assert!(
        full["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["repeat_on_change"] == false)
    );
    assert_eq!(full["next"]["check"], json!(["check", "--config", "kit@1"]));
}

#[test]
fn cost_keeps_local_placements_separate_from_whole_order_rounding_and_stock() {
    let p = Project::new();
    let (config, mut lines) = reader(&p);
    p.save(
        "spare",
        "part",
        "Unselected substitute",
        json!({"sku":"ALT","origin":"Estimate","unit_cost":"0.05","currency":"EUR"}),
    );
    p.revise("res", json!({"pack":4}));
    for l in lines.as_array_mut().unwrap() {
        l["item"] = json!("res@2");
        l["alternatives"] = json!(["spare@1"]);
    }
    p.revise("parts", json!({"lines":lines}));
    p.save(
        "bench",
        "bom",
        "Three readers",
        json!({"uses":["board@1"],
        "lines":[{"slot":"unit","item":"parts@2","qty":3}]}),
    );
    p.revise("reader", merge(config, json!({"roots":["bench@1"]})));
    p.draft(
        "reel",
        "stock",
        "Shelf",
        json!({"origin":"Parts cabinet","items":[{"item":"res@2","qty":3}]}),
    );
    let args = ["context", "circuit:R1", "--config", "reader"];
    let plain = p.ok(&args);
    assert!(plain["cost"].is_null());
    assert_eq!(plain["placements"][0]["position"], "circuit@2:R1");
    let reuse = row(&plain["decisions"], "pin", "reuse@1");
    assert_eq!(reuse["replacement"], "circuit@2");
    let current = p.fail(&["context", "circuit@1", "--config", "reader"], 1);
    assert_eq!(current["data"]["decisions"][0]["pin"], "reuse@1");
    let priced = p.ok(&[&args[..], &["--cost"]].concat());
    let cost = &priced["cost"];
    assert_eq!(cost["lines"].as_array().unwrap().len(), 1);
    assert_eq!(cost["lines"][0]["path"], "unit/R1");
    assert_eq!(cost["lines"][0]["quantity"], 3);
    assert_eq!(cost["installed_cost"]["EUR"], "0.21");
    assert_eq!(cost["configuration_totals"][0]["installed"], 6);
    assert_eq!(cost["configuration_totals"][0]["to_buy"], 8);
    assert!(cost["configuration_totals"][0]["on_hand"].is_null());
    assert_eq!(cost["counts"][0]["pin"], "reel@1");
    assert_eq!(cost["counts"][0]["state"], "draft");
    assert_eq!(cost["counts"][0]["items"][0]["qty"], 3);
    assert_eq!(cost["alternatives"][0]["pin"], "spare@1");
    assert_eq!(cost["alternatives"][0]["unit_cost"], "0.05");
    assert_eq!(cost["configuration_totals"].as_array().unwrap().len(), 1);

    let data = p.ok(&["context", "res", "--stock", "reel", "--config", "reader"]);
    let bill = p.ok(&["bom", "reader", "--stock", "reel"]);
    let cost = &data["cost"];
    assert_eq!(cost["configuration_totals"], bill["totals"]);
    assert_eq!(cost["installed_cost"], bill["installed_cost"]);
    assert_eq!(cost["stock"], "reel@1");
    assert_eq!(cost["configuration_totals"][0]["to_buy"], 4);
    let branch = p.ok(&["context", "parts", "--config", "reader", "--cost"]);
    assert_eq!(branch["cost"]["installed_cost"], cost["installed_cost"]);
    assert_eq!(branch["cost"]["lines"].as_array().unwrap().len(), 2);
    p.fail(&[&args[..], &["--stock", "reader"]].concat(), 2);
}

#[test]
fn a_cost_question_exposes_unknown_prices_and_omissions_without_inventing_zeroes() {
    let p = bench();
    let args = ["context", "circuit:H1", "--config", "kit"];
    let brief = p.ok(&args);
    assert_eq!(brief["omissions"][0]["reason"], "Hole");
    let omitted = p.ok(&[&args[..], &["--cost"]].concat());
    assert_eq!(omitted["cost"]["status"], "omitted");
    assert_eq!(omitted["cost"]["omissions"][0]["reason"], "Hole");
    assert_eq!(omitted["cost"]["lines"], json!([]));
    let mut lid = p.edit("lid");
    for k in ["currency", "unit_cost"] {
        lid.as_object_mut().unwrap().remove(k);
    }
    p.review(lid);
    let mut entries = p.edit("materials");
    entries["lines"][2]["item"] = json!("lid@2");
    p.review(entries);
    p.revise("kit", json!({"roots":["materials@2"]}));
    let b = p.ok(&["context", "cover", "--config", "kit", "--cost"]);
    assert_eq!(b["cost"]["estimated"], true);
    assert_eq!(b["cost"]["unpriced"], json!(["lid@2"]));
    assert_ne!(b["cost"]["installed_cost"]["EUR"], "0");
    assert_eq!(b["cost"]["lines"].as_array().unwrap().len(), 1);
    let f = Project::new();
    f.save("unit", "configuration", "Host", software(&f));
    let no_bill = f.ok(&["context", "firmware", "--config", "unit", "--cost"]);
    assert_eq!(no_bill["cost"]["status"], "no-bill");
    assert!(no_bill["cost"]["installed_cost"].is_null());
}

#[test]
fn a_position_query_follows_only_its_own_basis_and_limits() {
    let p = bench();
    let mut circuit = p.edit("circuit");
    for (name, reference) in [("high", "R1"), ("low", "R2")] {
        p.write(&format!("checks/{name}.txt"), "Voltage check");
        p.save(
            name,
            "calculation",
            name,
            json!({"sources":[format!("checks/{name}.txt")],"uses":["sample@1"]}),
        );
        circuit["roles"].as_array_mut().unwrap().push(json!({
            "refs":[reference],"basis":format!("{name}@1"),"title":name,
            "unit":"ohm","critical":true,"conditions":"At rest","limits":{"min":9900,"max":10100}
        }));
    }
    p.review(circuit);
    p.draft(
        "trial",
        "configuration",
        "Investigate",
        json!({"roots":["circuit@2"],"decisions":["architecture@1"]}),
    );
    let d = p.fail(&["context", "circuit:R1", "--config", "trial"], 1);
    let list = d["data"]["calculations"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["pin"], "high@1");
    assert_eq!(d["data"]["position"]["limits"]["max"], 10100);
}

#[test]
fn a_small_row_limit_never_splits_a_price_or_quantity_interval() {
    let p = bench();
    p.revise("film", json!({"unit_cost":["0.01","0.05"]}));
    let mut parts = p.edit("populated");
    for i in [0, 1] {
        parts["lines"][i]["item"] = json!("film@2");
    }
    p.review(parts);
    let mut parent = p.edit("materials");
    parent["lines"][0]["item"] = json!("populated@2");
    p.review(parent);
    p.revise("kit", json!({"roots":["materials@2"]}));
    let d = p.ok(&[
        "context", "film", "--config", "kit", "--cost", "--limit", "1",
    ]);
    assert_eq!(
        d["cost"]["configuration_totals"][0]["unit_cost"],
        json!(["0.01", "0.05"])
    );
    assert_eq!(d["cost"]["installed_cost"]["EUR"], json!(["0.02", "0.10"]));
    assert_eq!(d["omitted"]["cost.lines"], 1);
}

#[test]
fn exact_file_lookup_reports_coverage_and_never_chooses_between_owners() {
    let p = Project::new();
    p.init();
    p.write("design/shared.json", "{}");
    p.write("design/unknown.c", "void f(void){}");
    for name in ["west", "east"] {
        p.draft(
            name,
            "interface",
            name,
            json!({"sources":["design/shared.json"]}),
        );
    }
    let bound = p.ok(&["find", "design/shared.json"]);
    assert_eq!(
        strings(&bound["path"]["owners"]),
        BTreeSet::from(["west@1", "east@1"])
    );
    assert_eq!(bound["path"]["status"], "bound");
    let gap = p.ok(&["find", "design/unknown.c"]);
    assert_eq!(gap["path"]["status"], "uncovered");
    assert_eq!(gap["matches"], json!([]));
    let out = p.ok(&["find", "notes/anything.md"]);
    assert_eq!(out["path"]["status"], "outside-control");
    p.draft("jig", "mechanical", "Keep U3.4 clear", json!({}));
    assert!(p.ok(&["find", "U3.4"])["path"].is_null());
}

#[test]
fn the_requested_member_has_priority_in_a_long_list_of_tested_designs() {
    let p = bench();
    p.revise(
        "fit-run",
        json!({"subjects":["carrier@1","cover@1","device@1"]}),
    );
    p.revise("kit", json!({"evidence":["ratio-run@1","fit-run@2"]}));
    let d = p.ok(&["context", "cover", "--config", "kit", "--limit", "1"]);
    assert_eq!(d["checks"][0]["test"], "fit@1");
    assert_eq!(d["checks"][0]["subject_designs"], json!(["cover@1"]));
    assert_eq!(d["checks"][0]["subjects"], json!(["cover@1"]));
    assert_eq!(d["interfaces"][0]["fit_subjects"], json!(["cover@1"]));
    assert!(d["omitted"]["checks.0.subject_designs"].as_u64().unwrap() >= 2);
}

#[test]
fn preserve_an_explicit_exclusion_a_clarification_and_a_failed_experiment_under_a_new_id() {
    let p = bench();
    p.save("seal","constraint","Submersion",json!({"uses":["mount@1"],"criterion":"Keep water out","conditions":"Outdoor use","origin":"Field option","verification":"inspection"}));
    p.revise("kit", json!({"exclude":{"seal@1":"Indoor task only"}}));
    let title = merge(p.edit("seat"), json!({"title":"Radial running gap"}));
    p.cli(
        &[
            "save",
            "-",
            "--reviewed-by",
            "reviewer",
            "--clarification",
            "Terminology only",
        ],
        Some(title),
        0,
    );
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("mount"), json!({"reason":"Changed layout"}))),
        0,
    );
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("cover"), json!({"uses":["mount@2"]}))),
        0,
    );
    p.draft("trial-gap","evidence","Tighter fixture",json!({
        "test":"fit@1","outcome":"fail","subjects":["cover@2"],"observed":"No gap","conditions":"Worst limits"
    }));
    let brief = p.ok(&["context", "mount", "--config", "kit@2"]);
    assert_eq!(brief["clarifications"][0]["pin"], "seat@2");
    assert_eq!(brief["clarifications"][0]["reason"], "Terminology only");
    assert_eq!(brief["excluded"][0]["pin"], "seal@1");
    assert_eq!(brief["excluded"][0]["exclusion"], "Indoor task only");
    let other = row(&brief["outside"]["revisions"], "pin", "trial-gap@1");
    assert_eq!(other["outcome"], "fail");
    assert_eq!(other["test"], "fit@1");
    assert_eq!(
        row(&brief["outside"]["revisions"], "pin", "mount@2")["parameters"]["hole"]["value"],
        3.6
    );
}

#[test]
fn during_board_reuse_ambiguity_lists_each_schematic_revision_without_a_guess() {
    let p = Project::new();
    reader(&p);
    p.revise("reader", json!({"compatibility":[]}));
    for key in ["R1", "circuit:R1"] {
        let d = p.fail(&["context", key, "--config", "reader"], 2);
        assert!(d["data"].is_null());
        assert_eq!(
            d["diagnostics"][0]["candidates"],
            json!(["circuit@1:R1", "circuit@2:R1"])
        );
    }
}

#[test]
fn a_position_record_keeps_its_sheet_and_the_other_legs_own_calculation() {
    let p = bench();
    for (id, name, reference) in [("input-leg", "high", "R1"), ("return-leg", "low", "R2")] {
        p.write(&format!("checks/{name}.txt"), "Calculate limits");
        p.save(
            name,
            "calculation",
            name,
            json!({
                "uses":["sample@1"],"sources":[format!("checks/{name}.txt")]
            }),
        );
        let mut role = json!({
            "uses":["sample@1"],"ref":reference,"unit":"ohm","critical":true,"conditions":"At rest",
            "limits":{"min":9900,"max":10100},"basis":format!("{name}@1")
        });
        if name == "high" {
            role["coupled"] = json!(["R2"]);
        }
        p.save(id, "position", id, role);
    }
    p.write("electrical/input.kicad_sch", "New schematic");
    p.revise(
        "circuit",
        json!({"uses":["divider@1","input-leg@1","return-leg@1"]}),
    );
    p.draft(
        "trial",
        "configuration",
        "New sheet",
        json!({
            "roots":["circuit@2"],"decisions":["architecture@1"]
        }),
    );
    let args = ["--config", "trial"];
    let result = p.fail(&[&["context", "return-leg"][..], &args].concat(), 1);
    let data = &result["data"];
    assert_eq!(data["target"]["key"], "circuit@2:R2");
    assert_eq!(data["target"]["pin"], "return-leg@1");
    assert_eq!(data["position"]["ref"], "R2");
    assert_eq!(data["position"]["pins"]["1"], "/SENSE");
    let peer = &data["coupled_positions"][0];
    assert_eq!(peer["ref"], "R1");
    assert_eq!(peer["basis"], "high@1");
    assert_eq!(peer["pin"], "input-leg@1");
    assert_eq!(peer["limits"]["min"], 9900);
    assert_eq!(data["calculations"].as_array().unwrap().len(), 2);
    assert_eq!(
        data["coverage"]["export_reviews"][0]["code"],
        "unchanged-export"
    );
    assert_eq!(
        &p.fail(&["context", "circuit@2:R2", "--config", "trial"], 1)["data"],
        data
    );
    let mut second = p.edit("circuit");
    second["id"] = json!("sibling");
    second.as_object_mut().unwrap().remove("base");
    p.review(second);
    p.draft(
        "multiple",
        "configuration",
        "Two sheets",
        json!({
            "roots":["circuit@2","sibling@1"],"decisions":["architecture@1"]
        }),
    );
    let error = p.fail(&["context", "return-leg", "--config", "multiple"], 2);
    assert_eq!(
        error["diagnostics"][0]["candidates"],
        json!(["circuit@2:R2", "sibling@1:R2"])
    );
}

#[test]
fn other_edits_are_visible_without_invalidating_the_pinned_values() {
    let p = bench();
    let path = "mechanical/interface.json";
    let mut content = fs::read_to_string(p.root.join(path)).unwrap();
    content.push('\n');
    p.write(path, content);
    let d = p.ok(&["context", "cover", "--config", "kit"]);
    assert_eq!(
        d["coverage"]["other_edits"],
        json!([{"pin":"mount@1","path":path}])
    );
    assert_eq!(d["checks"][0]["needs_review"], false);
    assert_eq!(
        p.ok(&["context", "circuit:R1", "--config", "kit"])["coverage"]["other_edits"],
        json!([])
    );
}

#[test]
fn the_part_brief_shows_limits_at_each_use_before_a_substitution() {
    let p = bench();
    p.write("checks/range.txt", "Bound divider error");
    p.save(
        "bounds",
        "calculation",
        "Ratio",
        json!({"uses":["sample@1"],"sources":["checks/range.txt"]}),
    );
    let mut sheet = p.edit("circuit");
    sheet["roles"].as_array_mut().unwrap().push(json!({
        "refs":["R1","R2"],"critical":true,"coupled":true,"conditions":"Unloaded",
        "unit":"ohm","limits":{"min":9900,"max":10100},"basis":"bounds@1"
    }));
    p.review(sheet);
    p.revise("board", json!({"uses":["circuit@2"]}));
    p.ok(&[
        "repin",
        "--replace",
        "board@1=board@2",
        "--replace",
        "circuit@1=circuit@2",
        "populated@1",
    ]);
    p.draft(
        "trial",
        "configuration",
        "New sheet",
        json!({"roots":["populated@2"],"decisions":["architecture@1"]}),
    );
    let answer = p.fail(&["context", "film", "--config", "trial", "--cost"], 1);
    let places = &answer["data"]["placements"];
    let top = row(places, "position", "circuit@2:R1");
    assert_eq!(top["tolerance"], "1%");
    assert_eq!(top["value"], "10k");
    assert_eq!(top["limits"]["min"], 9900);
    assert_eq!(top["critical"], true);
    assert_eq!(top["basis"], "bounds@1");
    assert_eq!(top["coupled"], json!(["R2"]));
    assert_eq!(
        row(places, "position", "circuit@2:R2")["coupled"],
        json!(["R1"])
    );
    assert_eq!(
        answer["data"]["cost"]["configuration_totals"][0]["installed"],
        2
    );
}

#[test]
fn an_alternative_links_back_to_its_own_slots_and_counts_without_being_installed() {
    let p = bench();
    p.save(
        "spare",
        "part",
        "Economy reel",
        json!({
            "sku":"E5","unit_cost":"0.02","pack":10,"currency":"EUR","origin":"Quote"
        }),
    );
    p.save(
        "stock",
        "stock",
        "Lot allocation",
        json!({
            "origin":"Stockroom","items":[{"item":"film@1","qty":1},{"item":"spare@1","qty":4}]
        }),
    );
    let mut card = p.edit("populated");
    card["variants"] = json!(["bench", "lab"]);
    card["lines"][1]["variants"] = json!(["bench"]);
    card["lines"][1]["alternatives"] = json!(["spare@1"]);
    card["lines"].as_array_mut().unwrap().push(json!({
        "item":"film@1","slot":"lab-R2","position":"circuit@1:R2","variants":["lab"]
    }));
    p.review(card);
    let mut top = p.edit("materials");
    top["lines"][0]["item"] = json!("populated@2");
    p.review(top);
    p.revise("kit", json!({"roots":["materials@2"]}));
    let mut lab = p.edit("kit");
    lab["id"] = json!("lab");
    lab["variant"] = json!("lab");
    lab.as_object_mut().unwrap().remove("base");
    p.review(lab);
    let search = p.ok(&["find", "E5", "--config", "kit"]);
    let hit = &search["matches"][0];
    assert_eq!(hit["key"], "spare@1");
    assert_eq!(hit["in_configurations"], json!([]));
    assert_eq!(hit["other_option_in"], json!(["kit@2"]));
    assert_eq!(
        p.ok(&["find", "E5", "--config", "lab"])["matches"],
        json!([])
    );
    let out = p.fail(
        &["context", "spare", "--config", "kit", "--stock", "stock"],
        1,
    );
    let d = &out["data"];
    assert_eq!(d["target"]["selection"], "other-option");
    assert_eq!(d["alternative_for"][0]["source"], "populated@2");
    assert_eq!(d["alternative_for"][0]["position"], "circuit@1:R2");
    assert_eq!(d["alternative_for"][0]["item"], "film@1");
    assert_eq!(
        d["next"]["installed"],
        json!([
            "context",
            "circuit@1:R2",
            "--config",
            "kit@2",
            "--cost",
            "--stock",
            "stock@1"
        ])
    );
    assert_eq!(d["cost"]["status"], "alternative");
    assert_eq!(d["cost"]["lines"], json!([]));
    assert_eq!(d["cost"]["configuration_totals"], json!([]));
    assert_eq!(d["cost"]["counts"], json!([]));
    assert_eq!(d["cost"]["alternatives"][0]["unit_cost"], "0.02");
    assert_eq!(d["cost"]["alternative_counts"][0]["applied"], false);
    assert_eq!(d["cost"]["alternative_counts"][0]["items"][0]["qty"], 4);
    let main = p.ok(&["context", "film", "--config", "kit", "--stock", "stock@1"]);
    let cost = &main["cost"];
    assert_eq!(cost["configuration_totals"][0]["to_buy"], 1);
    assert_eq!(cost["configuration_totals"].as_array().unwrap().len(), 1);
    assert_eq!(cost["counts"][0]["items"].as_array().unwrap().len(), 1);
    assert_eq!(cost["alternative_counts"], d["cost"]["alternative_counts"]);
    p.save(
        "another",
        "stock",
        "Depot only",
        json!({
            "origin":"Depot","items":[{"item":"spare@1","qty":200}]
        }),
    );
    p.revise("stock", json!({"items":[{"item":"spare@1","qty":1}]}));
    let old = p.ok(&[
        "context", "film", "--config", "kit", "--stock", "stock@1", "--limit", "1",
    ]);
    let alternative = &old["cost"]["alternative_counts"][0];
    assert_eq!(alternative["pin"], "stock@1");
    assert_eq!(alternative["items"][0]["qty"], 4);
    assert_eq!(alternative["applied"], false);
    assert_eq!(old["omitted"]["cost.alternative_counts"], 2);
    let outside = p.fail(&["context", "spare", "--config", "lab", "--cost"], 1);
    assert_eq!(outside["data"]["target"]["selection"], "outside");
    assert_eq!(outside["data"]["alternative_for"], json!([]));
    assert_eq!(outside["data"]["cost"]["status"], "no-match");

    // Both entry points keep the listed price and flag a newer compatible offer.
    p.revise("spare", json!({"unit_cost":"0.07","pack":50}));
    let r = p.fail(&["context", "spare", "--config", "kit", "--cost"], 1);
    let offer = &r["data"]["cost"]["alternatives"][0];
    assert_eq!(offer["unit_cost"], "0.02");
    assert_eq!(offer["newer_offer"]["pin"], "spare@2");
    assert_eq!(offer["newer_offer"]["unit_cost"], "0.07");
    assert_eq!(offer["newer_offer"]["pack"], 50);
    let installed = p.ok(&["context", "circuit:R2", "--config", "kit", "--cost"]);
    assert_eq!(installed["cost"]["alternatives"][0], *offer);
    assert!(installed["next"].get("reprice_bom").is_none());
    assert_eq!(
        installed["cost"]["configuration_totals"][0]["item"],
        "film@1"
    );
    p.revise("spare", json!({"sku":"DISJOINT"}));
    let newer = p.ok(&["context", "circuit:R2", "--config", "kit", "--cost"]);
    assert!(
        newer["cost"]["alternatives"][0]
            .get("newer_offer")
            .is_none()
    );
    p.revise("film", json!({"unit_cost":"0.05","origin":"Revised price"}));
    let update = p.ok(&[
        "context",
        "circuit:R2",
        "--config",
        "kit",
        "--stock",
        "stock@1",
    ]);
    assert_eq!(
        update["next"]["reprice_bom"],
        json!(["bom", "kit@2", "--stock", "stock@1", "--reprice"])
    );
}

#[test]
fn an_unreviewed_recount_leaves_the_confirmed_stock_visible() {
    let p = bench();
    p.save(
        "bin",
        "stock",
        "Lot",
        json!({"origin":"Shelf","items":[{"item":"film@1","qty":1}]}),
    );
    let recount = merge(
        p.edit("bin"),
        json!({"items":[{"item":"film@1","qty":100}]}),
    );
    p.cli(&["save", "-"], Some(recount), 0);
    let draft = p.ok(&["context", "film", "--config", "kit", "--stock", "bin"]);
    let cost = &draft["cost"];
    assert_eq!(cost["stock"], "bin@2");
    assert_eq!(cost["stock_state"], "draft");
    assert_eq!(cost["configuration_totals"][0]["to_buy"], 0);
    let confirmed = row(&cost["counts"], "pin", "bin@1");
    assert_eq!(confirmed["state"], "reviewed");
    assert_eq!(confirmed["applied"], false);
    let old = p.ok(&["context", "film", "--config", "kit", "--stock", "bin@1"]);
    assert_eq!(old["cost"]["stock_state"], "reviewed");
    assert_eq!(old["cost"]["configuration_totals"][0]["to_buy"], 1);
}

#[test]
fn starting_from_a_choice_reaches_its_implementation_and_test_without_claiming_retest_for_wording()
{
    let p = bench();
    let d = p.ok(&["context", "architecture", "--config", "kit"]);
    let selected = row(&d["proposals"], "pin", "divider@1");
    assert_eq!(selected["inputs"], json!(["sample@1"]));
    let design = row(&d["designs"], "pin", "circuit@1");
    assert_eq!(design["inputs"], json!(["divider@1"]));
    assert_eq!(design["read"]["path"], "electrical/input.xml");
    let test = row(&d["checks"], "pin", "ratio-run@1");
    assert_eq!(test["targets"], json!(["sample@1"]));
    assert_eq!(test["repeat_on_change"], false);
    assert_eq!(
        d["next"]["choice"],
        json!(["context", "divider@1", "--config", "kit@1"])
    );
    let change = p.ok(&["context", "divider", "--config", "kit"]);
    assert_eq!(change["checks"][0]["repeat_on_change"], true);
    assert!(!d.to_string().contains("fit-run@1"));
    assert!(!d.to_string().contains("cover@1"));
    assert_eq!(d["questions"], p.ok(&["review", "kit"])["questions"]);
}
