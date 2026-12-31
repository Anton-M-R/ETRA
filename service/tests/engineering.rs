use etrad::engineering::evaluate;
use serde_json::{Value, json};

fn input(document: Value) -> Value {
    json!({"document": document, "files": {}})
}

fn power() -> Value {
    serde_json::from_str(include_str!("../examples/engineering/power/etra.json")).unwrap()
}

fn run(document: &Value) -> Value {
    evaluate(&input(document.clone())).unwrap()
}

#[test]
fn loaded_branch_distinguishes_allocations_estimates_unknown_losses_and_missing_modes() {
    let mut d = power();
    d["checks"]["budget"]["modes"] = json!(["normal", "startup"]);
    let report = run(&d);
    let plan = &report["checks"]["plan"]["modes"]["normal"];
    assert_eq!(plan["min"], "6");
    assert!(plan["reason"].as_str().unwrap().contains("5 W"));
    assert_eq!(plan["criterion"], "violated");
    let budget = &report["checks"]["budget"];
    assert_eq!(budget["modes"]["normal"]["max"], "4.99");
    assert_eq!(budget["modes"]["normal"]["criterion"], "met");
    assert_eq!(budget["modes"]["startup"]["criterion"], "unresolved");
    assert_eq!(budget["criterion"], "unresolved");
    assert_eq!(budget["basis"], "estimate");
    assert_eq!(report["physical_credit"], false);
    d["quantities"]["loss"]["value"] = json!("0.06");
    assert_eq!(
        run(&d)["checks"]["budget"]["modes"]["normal"]["criterion"],
        "violated"
    );
    d["quantities"]["loss"]
        .as_object_mut()
        .unwrap()
        .remove("value");
    d["quantities"]["loss"]["min"] = json!("0");
    let unknown = run(&d);
    let loss = &unknown["checks"]["budget"]["modes"]["normal"];
    assert_eq!(loss["min"], "4.95");
    assert_eq!(loss["max"], Value::Null);
    assert_eq!(loss["criterion"], "unresolved");
    d["checks"]["budget"]["upper"] = json!("4");
    assert_eq!(
        run(&d)["checks"]["budget"]["modes"]["normal"]["criterion"],
        "violated"
    );
}

#[test]
fn repeated_uses_and_omissions_are_distinct_even_at_depth() {
    let mut d = power();
    let mut parent = "hub".to_owned();
    for i in 0..150 {
        let id = format!("level{i}");
        d["occurrences"][&id] = json!({"definition":"controller","parent":parent});
        parent = id;
    }
    d["occurrences"]["A"]["parent"] = json!(parent);
    let report = run(&d);
    assert_eq!(
        report["occurrences"]["A"]["path"].as_array().unwrap().len(),
        152
    );
    assert_eq!(
        report["checks"]["plan"]["modes"]["normal"]["members"],
        json!(["A", "B", "C"])
    );
    d["occurrences"]["hub"]["parent"] = json!("A");
    assert!(
        evaluate(&input(d.clone()))
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
    d["occurrences"].as_object_mut().unwrap().remove("hub");
    assert_eq!(run(&d)["checks"]["plan"]["criterion"], "unresolved");
    d["occurrences"]["hub"] = json!({"definition":"controller"});
    d["occurrences"]["A"]["definition"] = json!("controller");
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
}

#[test]
fn selectors_rematch_and_walk_old_and_new_dependencies_including_removed_premises() {
    let mut d = power();
    d["records"] = json!({"rejected":{"kind":"proposal","uses":["budget"]},"next":{"kind":"test","uses":["rejected"]},"unrelated":{"kind":"test"}});
    let previous = input(d.clone());
    d["occurrences"]["D"] = json!({"definition":"sensor","parent":"hub"});
    let mut request = input(d.clone());
    request["previous"] = previous;
    let report = evaluate(&request).unwrap();
    assert_eq!(report["checks"]["budget"]["modes"]["normal"]["max"], "6.64");
    assert!(
        report["impact"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == json!(["D", "budget", "rejected", "next"]))
    );
    request["previous"] = input(d);
    request["document"]["quantities"]
        .as_object_mut()
        .unwrap()
        .remove("loss");
    request["document"]["checks"]["budget"]["inputs"] = json!([]);
    let report = evaluate(&request).unwrap();
    assert!(
        report["impact"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |entry| entry["path"] == json!(["loss", "budget", "rejected", "next"])
                    && entry["change"] == "removed"
            )
    );
    assert!(!report["impact"].to_string().contains("unrelated"));
}

#[test]
fn incompatible_scope_duplicate_terms_and_circular_justification_cannot_support_a_sum() {
    for (field, bad) in [
        ("statistic", "average"),
        ("reference", "port"),
        ("unit", "A"),
        ("basis", "assumption"),
    ] {
        let mut d = power();
        d["quantities"]["loss"][field] = json!(bad);
        let report = run(&d);
        assert_eq!(
            report["checks"]["budget"]["criterion"], "unresolved",
            "{report}"
        );
        assert!(report["findings"].to_string().contains(field));
    }
    let mut d = power();
    d["checks"]["budget"]["inputs"] = json!(["loss", "loss"]);
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
    d["checks"]["budget"]["inputs"] = json!(["loss"]);
    d["quantities"]["loss"]["uses"] = json!(["budget"]);
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
}

#[test]
fn exact_correlated_difference_and_admissible_feedback_solutions() {
    let mut d = json!({
        "schema":"etra.engineering/1",
        "quantities":{
            "one":{"kind":"height","basis":"bound","mode":"cold","unit":"mm","value":"10","errors":{"zero":"1"}},
            "two":{"kind":"height","basis":"bound","mode":"cold","unit":"mm","value":"8","errors":{"zero":"1"}}
        },
        "checks":{
            "step":{"kind":"height","basis":"bound","modes":["cold"],"unit":"mm","op":"difference","inputs":["one","two"],"upper":"2"},
            "gain":{"kind":"gain","basis":"estimate","modes":["cold"],"unit":"1","op":"reciprocal","offset":"22","product":"120","domain":["1","30"],"lower":"12"}
        }
    });
    let r = run(&d);
    let step = &r["checks"]["step"]["modes"]["cold"];
    assert_eq!(
        (step["min"].as_str(), step["max"].as_str()),
        (Some("2"), Some("2"))
    );
    let gain = &r["checks"]["gain"]["modes"]["cold"];
    assert_eq!(gain["solutions"], json!(["10", "12"]));
    assert_eq!(gain["criterion"], "unresolved");
    d["quantities"]["two"]["errors"] = json!({"other":"1"});
    d["checks"]["gain"]["domain"][0] = json!("12");
    let next = run(&d);
    assert_eq!(next["checks"]["step"]["criterion"], "unresolved");
    assert_eq!(
        next["checks"]["gain"]["modes"]["cold"]["solutions"],
        json!(["12"])
    );
    assert_eq!(next["checks"]["gain"]["criterion"], "met");
    d["checks"]["gain"]["domain"][0] = json!("1");
    d["checks"]["gain"]["lower"] = json!("9");
    assert_eq!(run(&d)["checks"]["gain"]["criterion"], "met");
}

#[test]
fn input_version_and_ambiguous_identity_are_rejected() {
    assert!(evaluate(&input(json!({"schema":"etra.engineering/2"}))).is_err());
    let mut d = power();
    d["occurrences"]["sensor"] = json!({"definition":"sensor"});
    assert!(evaluate(&input(d)).is_err());
}

#[test]
fn joint_bill_pools_stock_once_then_rounds_packs_and_preserves_partial_costs() {
    let mut d: Value =
        serde_json::from_str(include_str!("../examples/engineering/workshop/etra.json")).unwrap();
    let r = run(&d);
    let b = &r["bill"];
    let stud = &b["lines"]["stud"];
    assert_eq!(stud["fitted"], 12);
    assert_eq!(stud["paths"].as_array().unwrap().len(), 2);
    assert_eq!(stud["held_for_jobs"], 4);
    assert_eq!(stud["missing"], 6);
    assert_eq!(stud["packs"], 2);
    assert_eq!(stud["buy"], 8);
    assert_eq!(b["subtotal"]["EUR"], "2.9");
    assert_eq!(b["unpriced"], json!(["pad"]));
    assert_eq!(b["excluded"].as_array().unwrap().len(), 3);
    d["reservations"]["hold-b"] =
        json!({"lot":"box","job":"job-B","quantity":4,"state":"allocated"});
    let r = run(&d);
    assert_eq!(r["bill"]["lots"]["box"]["shortage"], 2);
    assert_eq!(r["bill"]["lines"]["stud"]["missing"], 12);
    assert!(r["findings"].to_string().contains("overcommitted"));
    d["reservations"]["hold-b"]["quantity"] = json!(2);
    d["reservations"]["hold-b"]["job"] = json!("elsewhere");
    d["items"]["pad"]["offer"] =
        json!({"pack":1,"price":"2.00","currency":"USD","date":"2026-12-02","tax":"excluded"});
    let r = run(&d);
    assert_eq!(r["bill"]["lines"]["stud"]["missing"], 8);
    assert_eq!(r["bill"]["subtotal"], json!({"EUR":"2.9","USD":"4"}));
    d["lots"]["box"]["location"] = json!("other");
    assert_eq!(run(&d)["bill"]["lines"]["stud"]["missing"], 12);
}

fn timing() -> Value {
    use sha2::{Digest, Sha256};
    let d: Value =
        serde_json::from_str(include_str!("../examples/engineering/timing/etra.json")).unwrap();
    let hash = format!(
        "{:x}",
        Sha256::digest(include_bytes!("../examples/engineering/timing/trace.csv"))
    );
    json!({"document":d,"files":{"trace.csv":hash}})
}

#[test]
fn all_compares_a_single_occurrence_prediction_only_when_the_input_is_unique() {
    let mut t = timing();
    t["document"]["checks"]["delay"]["op"] = json!("all");
    let r = evaluate(&t).unwrap();
    let trial = &r["assessments"]["trial"];
    assert_eq!(trial["agreement"], "contradicted");
    assert_eq!(trial["criterion"], "met");
    let mode = &r["checks"]["delay"]["modes"]["reconnect"];
    assert_eq!(mode["min"], "80");
    assert_eq!(mode["max"], "90");
    assert_eq!(mode["comparisons"], json!(["met"]));

    let d = &mut t["document"];
    d["checks"]["delay"]
        .as_object_mut()
        .unwrap()
        .remove("select");
    d["checks"]["delay"]["inputs"] = json!(["forecast", "second"]);
    d["quantities"]["second"] = d["quantities"]["forecast"].clone();
    d["quantities"]["second"]["min"] = json!("100");
    d["quantities"]["second"]["max"] = json!("115");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["assessments"]["trial"]["agreement"], "unchecked");
    let mode = &r["checks"]["delay"]["modes"]["reconnect"];
    assert!(mode["min"].is_null() && mode["max"].is_null());
    assert_eq!(mode["comparisons"], json!(["met", "met"]));
}

#[test]
fn applicability_prediction_and_criterion_are_independent_and_conflicts_survive() {
    let mut t = timing();
    let r = evaluate(&t).unwrap();
    let trial = &r["assessments"]["trial"];
    assert_eq!(trial["applicability"], "applicable", "{r}");
    assert_eq!(trial["agreement"], "contradicted");
    assert_eq!(
        trial["observed"],
        json!({"min":"105","max":"111","unit":"ms"})
    );
    assert_eq!(trial["upper"], "120");
    assert_eq!(trial["criterion"], "met");
    assert_eq!(trial["physical_credit"], false);
    t["document"]["quantities"]["reading"]["max"] = json!("121");
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["criterion"],
        "unresolved"
    );
    t["document"]["quantities"]["reading"]["min"] = json!("121");
    t["document"]["observations"]["repeat"] = t["document"]["observations"]["trial"].clone();
    t["document"]["observations"]["repeat"]["quantity"] = json!("other");
    t["document"]["quantities"]["other"] = t["document"]["quantities"]["reading"].clone();
    t["document"]["quantities"]["other"]["min"] = json!("85");
    t["document"]["quantities"]["other"]["max"] = json!("85");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["assessments"]["trial"]["criterion"], "violated");
    assert_eq!(r["assessments"]["repeat"]["agreement"], "consistent");
    assert!(r["findings"].to_string().contains("conflicting"));
}

#[test]
fn the_same_trace_with_missing_controls_can_only_support_a_separate_method_comparison() {
    let mut t = timing();
    t["document"]["observations"]["trial"]["controls"] = json!(["input-seen"]);
    let r = evaluate(&t).unwrap();
    let trial = &r["assessments"]["trial"];
    assert_eq!(trial["criterion"], "unresolved");
    assert!(trial["reason"].as_str().unwrap().contains("clock-aligned"));
    assert_eq!(trial["comparison"]["criterion"], "met");
    assert!(!r["uncovered"].as_array().unwrap().is_empty());
    let mut t = timing();
    t["files"]["trace.csv"] = json!("0".repeat(64));
    let r = evaluate(&t).unwrap();
    assert_eq!(r["assessments"]["trial"]["applicability"], "stale");
    t = timing();
    t["document"]["installations"]["installed-1"]["ended"] = json!("2026-12-02");
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["applicability"],
        "outside"
    );
    t = timing();
    t["document"]["observations"]["trial"]["challenges"] = json!(["wrong side of filter"]);
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["criterion"],
        "unresolved"
    );
    t = timing();
    t["document"]["observations"]["trial"]["status"] = json!("pending");
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["applicability"],
        "unchecked"
    );
}

fn with_timing_model(mut t: Value) -> Value {
    let d = &mut t["document"];
    d["methods"]["predict@1"] = json!({"model":{
        "executable":"trace.csv","environment":"solver-1","settings":{"tolerance":"0.001"},
        "inputs":{"latency":"ms"},"outputs":{"response":"ms"},
        "files":{"trace.csv":d["observations"]["trial"]["files"]["trace.csv"]},
        "scope":"reconnect","neglected":["fixture delay"]
    }});
    d["quantities"]["input"] = d["quantities"]["forecast"].clone();
    d["quantities"]["input"]["kind"] = json!("delay");
    d["quantities"]["input"]["uses"] = json!(["file:defaults"]);
    t["files"]["defaults"] = json!("a".repeat(64));
    let d = &mut t["document"];
    d["runs"] = json!({"solve":{"method":"predict@1","inputs":{"latency":"input"},"outputs":{"response":"forecast"},
        "files":d["observations"]["trial"]["files"],"status":"converged","diagnostics":"iteration 3"}});
    t
}

#[test]
fn pinned_external_models_report_stale_inputs_and_failed_or_ambiguous_runs() {
    let mut t = with_timing_model(timing());
    let r = evaluate(&t).unwrap();
    let digest = r["runs"]["solve"]["basis_sha256"].as_str().unwrap();
    assert_eq!(r["checks"]["delay"]["criterion"], "unresolved");
    t["document"]["runs"]["solve"]["basis_sha256"] = json!(digest);
    let r = evaluate(&t).unwrap();
    assert_eq!(r["runs"]["solve"]["status"], "candidate");
    assert_eq!(r["checks"]["delay"]["criterion"], "met");
    let mut stale = t.clone();
    stale["files"]["defaults"] = json!("b".repeat(64));
    assert_eq!(
        evaluate(&stale).unwrap()["runs"]["solve"]["status"],
        "stale"
    );
    for status in ["failed", "ambiguous", "timeout", "nonconverged"] {
        t["document"]["runs"]["solve"]["status"] = json!(status);
        let r = evaluate(&t).unwrap();
        assert_eq!(r["runs"]["solve"]["status"], status);
        assert_eq!(r["checks"]["delay"]["criterion"], "unresolved");
        assert_eq!(r["assessments"]["trial"]["agreement"], "unchecked");
        assert_eq!(r["assessments"]["trial"]["criterion"], "met");
    }
    t["document"]["runs"]["solve"]["status"] = json!("converged");
    t["document"]["methods"]["predict@1"]["model"]["environment"] = json!("solver-2");
    assert_eq!(evaluate(&t).unwrap()["runs"]["solve"]["status"], "stale");
}

#[test]
fn shared_interfaces_observed_files_and_scoped_dismissals_drive_discovery() {
    let mut t = input(power());
    t["files"]["board.step"] = json!("a".repeat(64));
    let d = &mut t["document"];
    d["records"] = json!({
        "opening":{"kind":"geometry","interfaces":["sampling"],"native_facts":["J2"],"uses":["file:board.step"]},
        "startup":{"kind":"test","interfaces":["sampling"],"reads":["board.step"]},
        "connector":{"kind":"footprint","native_facts":["J2"]},
        "unrelated":{"kind":"label","gaps":["missing reader"]}
    });
    let r = evaluate(&t).unwrap();
    let candidates = r["candidates"].as_array().unwrap();
    assert!(
        candidates
            .iter()
            .any(|c| c["origin"] == "interface" && c["from"] == "opening" && c["to"] == "startup")
    );
    assert!(
        candidates
            .iter()
            .any(|c| c["origin"] == "observed" && c["from"] == "file:board.step")
    );
    assert!(candidates.iter().any(|c| c["origin"] == "native_fact"));
    assert!(!r["investigation"].as_str().unwrap().contains('\n'));
    assert!(r["findings"].to_string().contains("missing reader"));
    t["document"]["links"] = json!({"disp":{"from":"opening","to":"startup","reason":"separate path","status":"dismissed","premises":["file:board.step"]}});
    let current = evaluate(&t).unwrap();
    let digest = current["links"]["disp"]["scope_sha256"].as_str().unwrap();
    t["document"]["links"]["disp"]["scope_sha256"] = json!(digest);
    let r = evaluate(&t).unwrap();
    assert_eq!(r["links"]["disp"]["status"], "dismissed");
    assert!(
        !r["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["from"] == "opening" && c["to"] == "startup")
    );
    t["files"]["board.step"] = json!("b".repeat(64));
    assert_eq!(evaluate(&t).unwrap()["links"]["disp"]["status"], "reopened");
    t["document"]["links"]["disp"]["status"] = json!("established");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["dependencies"]["opening"], json!(["startup"]));
    assert_eq!(r["checks"], current["checks"]);
}

#[test]
fn local_fork_rematches_roles_revisions_and_operating_envelope_before_imposing_work() {
    let mut d = power();
    d["definitions"]["sensor"]["revision"] = json!("v2");
    d["quantities"]["heat"] = json!({"subject":"A","kind":"temperature","mode":"normal","unit":"degC","basis":"bound","value":"22"});
    d["lessons"] = json!({"heater":{"source":"experiments@4","revision":"local@2","fork_of":"input@1","status":"proposed",
        "roles":["load"],"versions":["v2"],"question":"Can fixture heat bias the input?",
        "counterexample":"independent reading at the input","requires":"thermal","modes":["normal"],
        "when":{"kind":"temperature","unit":"degC","above":"40"}}});
    let r = run(&d);
    assert_eq!(
        r["lessons"]["heater"]["matches"]["A"]["normal"]["applicability"],
        "outside"
    );
    assert_eq!(
        r["lessons"]["heater"]["matches"]["B"]["normal"]["applicability"],
        "unknown"
    );
    assert!(r["uncovered"].as_array().unwrap().is_empty());
    d["lessons"]["heater"]["status"] = json!("adopted");
    d["quantities"]["heat"]["value"] = json!("60");
    let r = run(&d);
    assert_eq!(
        r["lessons"]["heater"]["matches"]["A"]["normal"]["applicability"],
        "inside"
    );
    assert_eq!(r["lessons"]["heater"]["fork_of"], "input@1");
    assert!(r["uncovered"].to_string().contains("thermal"));
    d["definitions"]["sensor"]["revision"] = json!("v3");
    let r = run(&d);
    assert_eq!(
        r["lessons"]["heater"]["matches"]["A"]["normal"]["applicability"],
        "outside"
    );
    assert!(r["uncovered"].as_array().unwrap().is_empty());
}

#[test]
fn exclusive_windows_require_exact_coverage_and_never_implicitly_cover_startup() {
    let mut d = power();
    d["checks"]["plan"]["modes"] = json!(["normal", "startup"]);
    d["quantities"]["surge"] = d["quantities"]["allocated"].clone();
    d["quantities"]["surge"]["mode"] = json!("startup");
    d["checks"]["plan"]["schedule"] = json!({"normal":{
        "unit":"ms","period":"30","windows":{"A":["0","10"],"B":["10","15"],"C":["15","30"]}
    }});
    let r = run(&d);
    let modes = &r["checks"]["plan"]["modes"];
    assert_eq!(modes["normal"]["max"], "2");
    assert_eq!(modes["startup"]["max"], "6");
    assert_eq!(r["checks"]["plan"]["criterion"], "violated");
    d["checks"]["plan"]["schedule"]["normal"]["windows"]["A"][1] = json!("11");
    assert_eq!(
        run(&d)["checks"]["plan"]["modes"]["normal"]["criterion"],
        "unresolved"
    );
    d["checks"]["plan"]["schedule"]["normal"]["windows"]["A"][1] = json!("10");
    d["occurrences"]["D"] = json!({"definition":"sensor","parent":"hub"});
    assert_eq!(
        run(&d)["checks"]["plan"]["modes"]["normal"]["criterion"],
        "unresolved"
    );
}

#[test]
fn requirements_keep_their_own_calculation_and_propagate_missing_or_failed_children_by_mode() {
    let mut d = power();
    d["checks"]["budget"]["requires"] = json!(["plan"]);
    let r = run(&d);
    assert_eq!(r["checks"]["budget"]["criterion"], "met");
    assert_eq!(r["checks"]["budget"]["support"], "violated");
    d["checks"]["plan"]["upper"] = json!("6");
    assert_eq!(run(&d)["checks"]["budget"]["support"], "met");
    d["checks"].as_object_mut().unwrap().remove("plan");
    assert_eq!(run(&d)["checks"]["budget"]["support"], "unresolved");
    assert!(!run(&d)["uncovered"].as_array().unwrap().is_empty());
}

#[test]
fn explicit_inputs_cannot_recharge_selected_values_or_cross_quantity_kinds() {
    let mut d = power();
    d["checks"]["budget"]["inputs"] = json!(["load"]);
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
    d["checks"]["budget"]["inputs"] = json!(["loss"]);
    d["quantities"]["loss"]["kind"] = json!("unrelated");
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
    d["quantities"]["loss"]["kind"] = json!("power");
    let r = run(&d);
    assert!(r["findings"].to_string().contains("subtree"));
}

#[test]
fn stale_unit_identity_and_wrong_file_evidence_do_not_pass() {
    let mut t = timing();
    t["document"]["installations"]["installed-1"]["unit"] = json!("other-unit");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["assessments"]["trial"]["applicability"], "outside");
    assert_eq!(r["assessments"]["trial"]["criterion"], "unresolved");
}

#[test]
fn unresolvable_link_endpoint_cannot_satisfy_another_premise() {
    let mut d = power();
    d["quantities"]["loss"]["uses"] = json!(["missing"]);
    d["links"] = json!({"ref":{"from":"sensor","to":"missing","status":"established","reason":"historical link"}});
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
}

#[test]
fn a_missing_startup_premise_leaves_independent_normal_results_intact() {
    let mut d = power();
    d["checks"]["plan"]["modes"] = json!(["normal", "startup"]);
    d["quantities"]["surge"] = d["quantities"]["allocated"].clone();
    d["quantities"]["surge"]["mode"] = json!("startup");
    d["quantities"]["surge"]["uses"] = json!(["file:missing"]);
    let r = run(&d);
    assert_eq!(
        r["checks"]["plan"]["modes"]["normal"]["criterion"],
        "violated"
    );
    assert_eq!(
        r["checks"]["plan"]["modes"]["startup"]["criterion"],
        "unresolved"
    );
}

#[test]
fn evidence_propagates_to_current_reliance_without_rewriting_the_numeric_comparison() {
    let mut t = timing();
    t["document"]["records"] = json!({"timeout":{"kind":"proposal","uses":["delay"]}});
    let mut changed = t.clone();
    changed["previous"] = t;
    changed["files"]["trace.csv"] = json!("c".repeat(64));
    let r = evaluate(&changed).unwrap();
    assert_eq!(r["checks"]["delay"]["criterion"], "met");
    assert_eq!(r["checks"]["delay"]["support"], "unresolved");
    assert!(
        r["impact"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == json!(["file:trace.csv", "trial", "delay", "timeout"]))
    );
    let mut t = timing();
    t["document"]["checks"]["delay"]["select"]["expected"] = json!(["port", "peer"]);
    assert_ne!(
        evaluate(&t).unwrap()["assessments"]["trial"]["applicability"],
        "applicable"
    );
}

#[test]
fn a_bare_measurement_has_no_support_and_cannot_validate_itself() {
    let mut t = timing();
    t["document"]["checks"]["delay"]["basis"] = json!("measurement");
    t["document"]["checks"]["delay"]
        .as_object_mut()
        .unwrap()
        .remove("method");
    t["document"]["checks"]["delay"]
        .as_object_mut()
        .unwrap()
        .remove("policy");
    t["document"]["observations"] = json!({});
    let r = evaluate(&t).unwrap();
    assert_eq!(r["checks"]["delay"]["support"], "unresolved");
    let mut t = timing();
    t["document"]["quantities"]["reading"]["uses"] = json!(["trial"]);
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["criterion"],
        "unresolved"
    );
}

#[test]
fn check_premises_include_transitive_uses_and_cycles_through_children_or_evidence() {
    let mut d = power();
    d["records"] = json!({"note":{"kind":"claim","uses":["plan"]}});
    d["quantities"]["loss"]["uses"] = json!(["note"]);
    let r = run(&d);
    assert_eq!(r["checks"]["budget"]["criterion"], "met");
    assert_eq!(r["checks"]["budget"]["support"], "unresolved");
    d["checks"]["plan"]["upper"] = json!("6");
    assert_eq!(run(&d)["checks"]["budget"]["support"], "met");
    d["quantities"]["loss"]["uses"] = json!([]);
    d["checks"]["budget"]["requires"] = json!(["plan"]);
    d["quantities"]["allocated"]["uses"] = json!(["budget"]);
    let r = run(&d);
    assert_eq!(r["checks"]["plan"]["support"], "unresolved");
    assert_eq!(r["checks"]["budget"]["support"], "unresolved");
    let mut t = timing();
    t["document"]["quantities"]["reading"]["uses"] = json!(["delay"]);
    let r = evaluate(&t).unwrap();
    assert_eq!(r["checks"]["delay"]["support"], "unresolved");
    assert_eq!(r["assessments"]["trial"]["criterion"], "unresolved");
}

#[test]
fn sums_need_all_declared_kinds_and_a_selected_path_in_the_right_mode() {
    let mut d = power();
    d["checks"]["budget"]["inputs"] = json!([]);
    d["quantities"].as_object_mut().unwrap().remove("loss");
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
    let mut d = power();
    d["occurrences"]["hub"]["modes"] = json!(["startup"]);
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
    let mut d = power();
    d["checks"]["budget"]
        .as_object_mut()
        .unwrap()
        .remove("select");
    d["checks"]["budget"]["inputs"] = json!(["load", "loss"]);
    assert_eq!(run(&d)["checks"]["budget"]["criterion"], "unresolved");
    d["checks"]["budget"]["op"] = json!("difference");
    d["checks"]["budget"]["include_kinds"] = json!([]);
    d["quantities"]["load"]["subject"] = json!("hub");
    d["quantities"]["loss"]["kind"] = json!("power");
    assert_eq!(
        run(&d)["checks"]["budget"]["modes"]["normal"]["min"],
        "1.61"
    );
}

#[test]
fn mixed_tax_scopes_have_separate_subtotals_even_with_one_currency() {
    let mut d: Value =
        serde_json::from_str(include_str!("../examples/engineering/workshop/etra.json")).unwrap();
    d["items"]["pad"]["offer"] =
        json!({"pack":1,"price":"2.00","currency":"EUR","date":"2026-12-02","tax":"excluded"});
    let r = run(&d);
    assert!(r["bill"]["subtotal"]["EUR"].is_null());
    assert_eq!(
        r["bill"]["subtotal_by_tax"]["EUR"],
        json!({"included":"2.9","excluded":"4"})
    );
    assert_eq!(r["bill"]["incomplete"], true);
}

#[test]
fn evidence_must_match_the_definition_and_installation_time() {
    let mut t = timing();
    t["document"]["definitions"]["other"] = json!({"revision":"v2"});
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["applicability"],
        "applicable"
    );
    t["document"]["definitions"]["receiver"]["revision"] = json!("v2");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["assessments"]["trial"]["applicability"], "stale");
    assert_eq!(r["checks"]["delay"]["support"], "unresolved");
    let mut t = timing();
    t["document"]["observations"]["trial"]["captured_at"] = json!("2020-12-01T10:00Z");
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["applicability"],
        "outside"
    );
}

#[test]
fn per_member_readings_do_not_measure_a_sum_or_cover_another_member() {
    let mut t = timing();
    let d = &mut t["document"];
    d["definitions"]["assembly"] = json!({});
    d["occurrences"]["root"] = json!({"definition":"assembly"});
    d["occurrences"]["port"]["parent"] = json!("root");
    d["occurrences"]["p2"] = json!({"definition":"receiver","parent":"root"});
    d["installations"]["i2"] = json!({"unit":"serial-02","occurrence":"p2","configuration":"build-1","at":"2026-12-01T10:00Z"});
    d["checks"]["delay"]["select"]["root"] = json!("root");
    d["checks"]["delay"]["upper"] = json!("200");
    d["quantities"]["f2"] = d["quantities"]["forecast"].clone();
    d["quantities"]["f2"]["subject"] = json!("p2");
    d["observations"]["trial"]["subjects"]["p2"] =
        json!({"installation":"i2","unit":"serial-02","configuration":"build-1"});
    pin_trial(&mut t);
    let r = evaluate(&t).unwrap();
    assert_eq!(r["checks"]["delay"]["support"], "unresolved");
    assert_eq!(r["assessments"]["trial"]["agreement"], "unchecked");
    t["document"]["quantities"]["reading"]["subject"] = json!("root");
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["criterion"],
        "met"
    );
    t["document"]["quantities"]["reading"]["subject"] = json!("port");
    t["document"]["checks"]["delay"]["op"] = json!("all");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["checks"]["delay"]["support"], "unresolved");
    assert!(r["uncovered"].to_string().contains("p2"));
    let d = &mut t["document"];
    d["observations"]["trial2"] = d["observations"]["trial"].clone();
    d["observations"]["trial2"]["quantity"] = json!("r2");
    d["quantities"]["r2"] = d["quantities"]["reading"].clone();
    d["quantities"]["r2"]["subject"] = json!("p2");
    assert_eq!(evaluate(&t).unwrap()["checks"]["delay"]["support"], "met");
    t["document"]["quantities"]["r2"]["min"] = json!("201");
    t["document"]["quantities"]["r2"]["max"] = json!("202");
    assert_eq!(
        evaluate(&t).unwrap()["checks"]["delay"]["support"],
        "violated"
    );
}

#[test]
fn large_change_lists_keep_direct_causes_and_disclose_a_bounded_path_sample() {
    let mut before = json!({"schema":"etra.engineering/1","definitions":{"module":{}}});
    for n in 0..110 {
        let id = format!("x{n}");
        before["occurrences"][&id] = json!({"definition":"module"});
        if n > 0 {
            before["occurrences"][&id]["parent"] = json!(format!("x{}", n - 1));
        }
    }
    let mut next = input(before.clone());
    next["previous"] = input(before);
    for o in next["document"]["occurrences"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        o["roles"] = json!(["load"]);
    }
    let r = evaluate(&next).unwrap();
    assert_eq!(r["impact_truncated"], true);
    let paths = r["impact"].as_array().unwrap();
    assert_eq!(
        paths.iter().filter(|v| v["cause"] == v["subject"]).count(),
        110
    );
    assert!(
        paths
            .iter()
            .map(|p| p["path"].as_array().unwrap().len())
            .sum::<usize>()
            < 150000
    );
    assert!(r["findings"].to_string().contains("truncated"));
}

fn pin_trial(t: &mut Value) {
    let report = evaluate(t).unwrap();
    for (id, specimen) in t["document"]["observations"]["trial"]["subjects"]
        .as_object_mut()
        .unwrap()
    {
        specimen["design_sha256"] = report["occurrences"][id]["design_sha256"].clone();
    }
}

fn quoted_timing() -> Value {
    let mut t = timing();
    t["document"]["definitions"]["receiver"]["parts"] = json!({"amp":1});
    t["document"]["items"]["amp"] = json!({
        "unit":"each","location":"lab","variant":"A",
        "offer":{"pack":1,"price":"1.00","currency":"EUR","date":"2026-12-02","tax":"excluded"}
    });
    t
}

#[test]
fn offer_changes_affect_the_bill_and_leave_timing_evidence_intact() {
    let mut t = quoted_timing();
    pin_trial(&mut t);
    let before = evaluate(&t).unwrap();
    assert_eq!(before["bill"]["subtotal"]["EUR"], "1");
    assert_eq!(
        before["assessments"]["trial"]["applicability"],
        "applicable"
    );

    t["previous"] = t.clone();
    t["document"]["items"]["amp"]["offer"]["price"] = json!("1.01");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["bill"]["lines"]["amp"]["cost"], "1.01");
    assert_eq!(r["bill"]["subtotal"]["EUR"], "1.01");
    assert_eq!(r["assessments"]["trial"]["applicability"], "applicable");
    assert_eq!(r["checks"]["delay"]["support"], "met");
    assert_eq!(r["occurrences"]["port"], before["occurrences"]["port"]);
    let paths: Vec<_> = r["impact"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["path"].clone())
        .collect();
    assert_eq!(paths, [json!(["amp"]), json!(["amp", "$bill"])]);

    t["document"]["items"]["amp"]
        .as_object_mut()
        .unwrap()
        .remove("offer");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["bill"]["unpriced"], json!(["amp"]));
    assert_eq!(r["assessments"]["trial"]["applicability"], "applicable");

    t["document"]["items"]["amp"]["variant"] = json!("B");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["assessments"]["trial"]["applicability"], "stale");
    assert!(
        r["impact"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["subject"] == "trial")
    );
}

#[test]
fn a_legacy_design_pin_including_an_offer_requires_an_exact_match() {
    let mut t = quoted_timing();
    // Recorded by the released evaluator on this selection, including the EUR 1.00 offer.
    let old = "43001c43cf648183f45580c7643bdd0efd54a6c28769d7101ccd73c42af2a384";
    t["document"]["observations"]["trial"]["subjects"]["port"]["design_sha256"] = json!(old);
    let r = evaluate(&t).unwrap();
    assert_eq!(r["assessments"]["trial"]["applicability"], "applicable");
    assert_ne!(r["occurrences"]["port"]["design_sha256"], old);
    assert_eq!(r["assessments"]["trial"]["legacy_design_pins"]["port"], old);
    assert!(r["findings"].to_string().contains("legacy design pin"));

    let mut changed = t.clone();
    changed["document"]["items"]["amp"]["variant"] = json!("B");
    let wrong = evaluate(&changed).unwrap();
    assert_eq!(wrong["assessments"]["trial"]["applicability"], "stale");

    t["previous"] = t.clone();
    t["document"]["items"]["amp"]["offer"]["price"] = json!("1.01");
    let stale = evaluate(&t).unwrap();
    assert_eq!(stale["assessments"]["trial"]["applicability"], "stale");
    assert_eq!(stale["checks"]["delay"]["support"], "unresolved");
    let impact = stale["impact"].as_array().unwrap();
    assert!(impact.iter().any(|e| e["subject"] == "trial"));
    assert!(impact.iter().any(|e| e["subject"] == "delay"));
    t["document"]["observations"]["trial"]["subjects"]["port"]["design_sha256"] =
        r["occurrences"]["port"]["design_sha256"].clone();
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["applicability"],
        "applicable"
    );
    t["document"]["items"]["amp"]["variant"] = json!("B");
    assert_eq!(
        evaluate(&t).unwrap()["assessments"]["trial"]["applicability"],
        "stale"
    );
}

// Recorded with the v0.2.0 evaluator on the quoted timing model.
const LEGACY_SOLVER_BASIS: &str =
    "cce6f94ebbb6eb0b0f12ebe3adf602b2a4ce6633a0b0d4b3dce2e19eaa4132a2";

#[test]
fn a_model_of_the_receiver_tracks_the_part_but_ignores_its_offer() {
    let mut t = with_timing_model(quoted_timing());
    t["document"]["runs"]["solve"]["basis_sha256"] = json!(LEGACY_SOLVER_BASIS);
    let original = evaluate(&t).unwrap();
    assert_eq!(original["runs"]["solve"]["status"], "candidate");
    assert!(
        original["findings"]
            .to_string()
            .contains("legacy model basis")
    );
    let mut changed = t.clone();
    changed["document"]["items"]["amp"]["variant"] = json!("B");
    assert_eq!(
        evaluate(&changed).unwrap()["runs"]["solve"]["status"],
        "stale"
    );
    t["previous"] = t.clone();
    t["document"]["items"]["amp"]["offer"]["pack"] = json!(2);
    let stale = evaluate(&t).unwrap();
    assert_eq!(stale["runs"]["solve"]["status"], "stale");
    let impact = stale["impact"].as_array().unwrap();
    assert!(impact.iter().any(|e| e["subject"] == "solve"));
    assert!(impact.iter().any(|e| e["subject"] == "delay"));
    t["document"]["runs"]["solve"]["basis_sha256"] =
        original["runs"]["solve"]["basis_sha256"].clone();
    assert_eq!(
        evaluate(&t).unwrap()["runs"]["solve"]["status"],
        "candidate"
    );
    t["document"]["items"]["amp"]["variant"] = json!("B");
    assert_eq!(evaluate(&t).unwrap()["runs"]["solve"]["status"], "stale");
}

#[test]
fn legacy_model_bases_convert_one_verified_run_at_a_time_before_repricing() {
    let mut t = with_timing_model(quoted_timing());
    let d = &mut t["document"];
    d["quantities"]["filtered"] = d["quantities"]["forecast"].clone();
    d["quantities"]["filtered"]["kind"] = json!("filtered");
    d["runs"]["filter"] = d["runs"]["solve"].clone();
    d["runs"]["filter"]["inputs"]["latency"] = json!("forecast");
    d["runs"]["filter"]["outputs"]["response"] = json!("filtered");
    d["runs"]["solve"]["basis_sha256"] = json!(LEGACY_SOLVER_BASIS);
    d["runs"]["filter"]["basis_sha256"] =
        json!("a0136e072a731670dbb7e63c6641be2549319cf55c043be489c85ea1f8c68fa0");
    let original = evaluate(&t).unwrap();
    let runs = &original["runs"];
    assert_eq!(runs["solve"]["status"], "candidate");
    assert_eq!(runs["filter"]["status"], "candidate");

    t["document"]["runs"]["solve"]["basis_sha256"] = runs["solve"]["basis_sha256"].clone();
    let stage = evaluate(&t).unwrap();
    assert_eq!(stage["runs"]["solve"]["status"], "candidate");
    let filter = &stage["runs"]["filter"];
    assert_eq!(filter["status"], "stale");
    assert_ne!(filter["basis_sha256"], runs["filter"]["basis_sha256"]);
    t["document"]["runs"]["filter"]["basis_sha256"] = filter["basis_sha256"].clone();
    assert_eq!(
        evaluate(&t).unwrap()["runs"]["filter"]["status"],
        "candidate"
    );
    t["document"]["items"]["amp"]["offer"]["price"] = json!("1.01");
    let converted = evaluate(&t).unwrap();
    assert_eq!(converted["runs"]["solve"]["status"], "candidate");
    assert_eq!(converted["runs"]["filter"]["status"], "candidate");
}

#[test]
fn design_pin_tracks_resolved_inputs_and_parts_but_excludes_unrelated_evidence() {
    let mut t = timing();
    t["document"]["definitions"]["receiver"]["uses"] = json!(["file:board.txt"]);
    t["document"]["definitions"]["receiver"]["parts"] = json!({"amp":1});
    t["document"]["items"]["amp"] = json!({"unit":"each","location":"lab","variant":"A"});
    t["document"]["occurrences"]["port"]["uses"] = json!(["drawing"]);
    t["document"]["records"]["drawing"] = json!({"kind":"design","uses":["file:datum.txt"]});
    t["files"]["board.txt"] = json!("1".repeat(64));
    t["files"]["datum.txt"] = json!("2".repeat(64));
    pin_trial(&mut t);
    t["files"]["unrelated.txt"] = json!("3".repeat(64));
    t["document"]["observations"]["trial"]["setup"] = json!("same position, additional note");
    assert_eq!(evaluate(&t).unwrap()["checks"]["delay"]["support"], "met");
    for path in [
        "/files/board.txt",
        "/files/datum.txt",
        "/document/items/amp/variant",
    ] {
        let mut next = t.clone();
        *next.pointer_mut(path).unwrap() = json!("4".repeat(64));
        next["previous"] = t.clone();
        let r = evaluate(&next).unwrap();
        assert_eq!(
            r["assessments"]["trial"]["applicability"], "stale",
            "{path}"
        );
        assert_eq!(r["checks"]["delay"]["support"], "unresolved");
        assert!(!r["uncovered"].as_array().unwrap().is_empty());
        assert!(
            r["impact"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["subject"] == "trial")
        );
    }
    t["document"]["items"] = json!({});
    pin_trial(&mut t);
    assert_eq!(
        evaluate(&t).unwrap()["checks"]["delay"]["support"],
        "unresolved"
    );
}

#[test]
fn evidence_needs_an_occurrence_for_each_explicit_contributor() {
    let mut t = timing();
    let d = &mut t["document"];
    d["checks"]["delay"]["select"]["root"] = json!("port");
    d["checks"]["delay"]["inputs"] = json!(["other"]);
    d["checks"]["delay"]["upper"] = json!("200");
    d["quantities"]["other"] = d["quantities"]["forecast"].clone();
    d["quantities"]["other"]
        .as_object_mut()
        .unwrap()
        .remove("subject");
    for op in ["all", "sum"] {
        for subject in [None, Some("receiver")] {
            let mut next = t.clone();
            next["document"]["checks"]["delay"]["op"] = json!(op);
            if let Some(subject) = subject {
                next["document"]["quantities"]["other"]["subject"] = json!(subject);
            }
            let r = evaluate(&next).unwrap();
            let check = &r["checks"]["delay"];
            assert_eq!(
                check["modes"]["reconnect"]["evidence"], "unresolved",
                "{op} {subject:?}"
            );
            assert_eq!(check["support"], "unresolved");
            assert!(r["uncovered"].to_string().contains("other"));
        }
    }
}

#[test]
fn aggregate_reading_must_enclose_explicit_inputs_as_well_as_selected_members() {
    let mut t = timing();
    let d = &mut t["document"];
    d["definitions"]["assembly"] = json!({});
    d["occurrences"]["root"] = json!({"definition":"assembly"});
    d["occurrences"]["port"]["parent"] = json!("root");
    d["occurrences"]["second"] = json!({"definition":"assembly","parent":"root"});
    d["installations"]["i2"] = json!({"unit":"serial-02","occurrence":"second","configuration":"build-1","at":"2026-12-01T10:00Z"});
    d["observations"]["trial"]["subjects"]["second"] =
        json!({"installation":"i2","unit":"serial-02","configuration":"build-1"});
    d["quantities"]["extra"] = d["quantities"]["forecast"].clone();
    d["quantities"]["extra"]["subject"] = json!("second");
    d["checks"]["delay"]["inputs"] = json!(["extra"]);
    d["checks"]["delay"]["upper"] = json!("200");
    d["checks"]["delay"]["select"]["root"] = json!("port");
    pin_trial(&mut t);
    let r = evaluate(&t).unwrap();
    assert_eq!(r["checks"]["delay"]["criterion"], "met");
    assert_eq!(r["checks"]["delay"]["support"], "unresolved");
    assert_eq!(r["assessments"]["trial"]["applicability"], "unchecked");
    assert_eq!(r["assessments"]["trial"]["agreement"], "unchecked");
    assert!(r["uncovered"].to_string().contains("second"));
    t["document"]["checks"]["delay"]["select"]["root"] = json!("root");
    t["document"]["quantities"]["reading"]["subject"] = json!("root");
    let r = evaluate(&t).unwrap();
    assert_eq!(r["checks"]["delay"]["support"], "met");
    assert_eq!(r["uncovered"], json!([]));
}
