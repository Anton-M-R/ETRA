use crate::support::*;

const CHECK: &[&str] = &["check", "--config", "unit"];
const CLARIFY: &[&str] = &[
    "save",
    "-",
    "--reviewed-by",
    "reviewer",
    "--clarification",
    "Correct a spelling error. The acceptance check is unchanged.",
];

fn configured(changes: Value) -> Project {
    let p = Project::new();
    let config = merge(software(&p), changes);
    p.save("unit", "configuration", "Dial reader", config);
    p
}

#[test]
fn selected_proposal_excludes_other_option_and_tracks_evidence() {
    let p = configured(json!({}));
    let args = ["check", "--config", "unit@1"];
    let report = p.ok(&args);
    assert!(!strings(&report["pins"]).contains("decoder@1"));
    assert_eq!(report["mode"], "configuration");
    let row = &p.ok(&["matrix", "unit"])[0];
    assert_eq!(row["requirement"], "read@1");
    assert_eq!(row["passes"], json!(["run@1"]));
    p.write("design/main.c", "int channel(void) {return -1;}\n");
    let report = p.fail(&args, 1);
    assert!(BTreeSet::from(["changed", "stale"]).is_subset(&codes(&report)));
    assert_eq!(p.ok(&["matrix", "unit"])[0]["passes"], json!([]));
    assert!(strings(&report["data"]["needs_review"]).contains("run@1"));
}

#[test]
fn firmware_without_variants_does_not_need_a_placeholder_label() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let mut config = software(&p);
    config.as_object_mut().unwrap().remove("variant");
    p.save("unit", "configuration", "Dial reader", config);
    let schema = p.ok(&["schema", "configuration"]);
    assert!(strings(&schema["optional"]).contains("variant"));
    p.commit("The only firmware selection");
    let release = p.ok(&["release", "standalone", "unit@1"]);
    assert_eq!(p.ok(&["verify", "standalone"]), release);
}

#[test]
fn saving_an_unchanged_reviewed_input_does_not_invalidate_its_consumers() {
    let p = configured(json!({}));
    let before = p.ok(CHECK);
    for id in ["read", "firmware"] {
        let unchanged = p.cli(
            &["save", "-", "--reviewed-by", "second reviewer"],
            Some(p.edit(id)),
            2,
        );
        assert!(codes(&unchanged).contains("unchanged"));
        let draft = p.cli(&["save", "-"], Some(p.edit(id)), 2);
        assert!(codes(&draft).contains("unchanged"));
        assert_eq!(p.ok(&["history", id]).as_array().unwrap().len(), 1);
    }
    assert_eq!(p.ok(CHECK), before);
    p.write("design/main.c", "int channel(void) {return 2;}\n");
    let changed = p.review(p.edit("firmware"));
    assert_eq!(changed["pin"], "firmware@2");
    assert!(codes(&p.fail(CHECK, 1)).contains("outdated"));
}

#[test]
fn a_failed_result_only_goes_stale_when_its_inputs_change() {
    let p = Project::new();
    software(&p);
    p.revise("run", json!({"outcome":"fail","observed":"Wrong digit"}));
    let current = p.fail(&["check"], 1);
    assert_eq!(codes(&current), BTreeSet::from(["failed"]));
    assert!(strings(&current["data"]["needs_review"]).contains("run@2"));

    p.write("design/main.c", "int channel(void) {return 2;}\n");
    let changed = p.fail(&["check"], 1);
    assert!(codes(&changed).contains("failed"));
    let stale = changed["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "stale")
        .unwrap();
    assert_eq!(stale["pin"], "run@2");
    assert_eq!(
        stale["causes"],
        json!([{"pin":"firmware@1","code":"changed"}])
    );
}

#[test]
fn trace_a_stale_pass_to_an_open_input_without_bisecting_the_graph() {
    let p = configured(json!({}));
    p.revise("lookup", json!({"open":["Confirm available memory"]}));
    p.revise(
        "select",
        json!({"choice":"lookup@2","options":["lookup@2","decoder@1"]}),
    );
    p.revise("firmware", json!({"uses":["lookup@2"]}));
    p.revise("run", json!({"subjects":["firmware@2"]}));
    p.revise(
        "unit",
        json!({"roots":["firmware@2"],"decisions":["select@2"],"evidence":["run@2"]}),
    );
    p.ok(&["check"]);
    let report = p.fail(CHECK, 1);
    let stale = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "stale")
        .unwrap();
    assert_eq!(stale["pin"], "run@2");
    assert_eq!(stale["causes"], json!([{"pin":"lookup@2","code":"open"}]));
    let row = &p.ok(&["matrix", "unit"])[0];
    assert_eq!(row["passes"], json!([]));
    assert_eq!(
        row["rejected"],
        json!([{"pin":"run@2","test":"digits@1","reason":"needs-review"}])
    );
}

#[test]
fn no_decision_and_no_evidence_are_distinct_gaps() {
    let p = configured(json!({"decisions":[],"evidence":[]}));
    assert!(BTreeSet::from(["unselected", "unverified"]).is_subset(&codes(&p.fail(CHECK, 1))));
}

#[test]
fn draft_in_selected_closure_blocks_and_unrelated_work_does_not() {
    let p = Project::new();
    let config = software(&p);
    p.draft("idea", "preference", "Explore a knob", json!({}));
    p.save("unit", "configuration", "Dial reader", config.clone());
    p.ok(CHECK);
    p.draft(
        "unit",
        "configuration",
        "Dial reader",
        merge(config, json!({"base":"unit@1"})),
    );
    assert!(codes(&p.fail(&["check", "--config", "unit@2"], 1)).contains("draft"));
}

#[test]
fn evidence_mode_and_subject_must_match_the_actual_design() {
    let p = Project::new();
    let config = software(&p);
    p.write("design/second.c", "void program(void) {}");
    p.save(
        "other",
        "software",
        "Second target",
        json!({"uses":["lookup@1"],"sources":["design/second.c"]}),
    );
    p.save(
        "unit",
        "configuration",
        "Reader",
        merge(config.clone(), json!({"roots":["other@1"]})),
    );
    let report = p.fail(CHECK, 1);
    assert!(BTreeSet::from(["unverified", "wrong-subject"]).is_subset(&codes(&report)));
    assert_eq!(
        report["data"]["matrix"][0]["rejected"][0]["reason"],
        "outside-design"
    );
    p.save(
        "measure",
        "test",
        "Inspect digits",
        json!({"uses":["read@1"],"mode":"inspection",
        "method":"Look at output","conditions":"On bench"}),
    );
    p.revise("run", json!({"test":"measure@1"}));
    p.save(
        "unit",
        "configuration",
        "Reader",
        merge(config, json!({"base":"unit@1","evidence":["run@2"]})),
    );
    let report = p.fail(CHECK, 1);
    assert!(codes(&report).contains("unverified"));
    assert_eq!(
        report["data"]["matrix"][0]["rejected"][0]["reason"],
        "wrong-mode"
    );
}

#[test]
fn neither_a_requirement_nor_an_empty_config_is_a_design() {
    let p = Project::new();
    software(&p);
    for (id, roots) in [("empty", json!([])), ("only", json!(["read@1"]))] {
        let spec = json!({"kind":"configuration","id":id,"roots":roots,"title":id,"variant":"one"});
        p.cli(&["save", "-"], Some(spec), 2);
    }
}

#[test]
fn one_passing_subject_does_not_cover_a_second_independent_implementation() {
    let p = Project::new();
    let config = software(&p);
    p.write("design/alt.c", "int channel(void) {return 2;}");
    p.save(
        "alternate",
        "software",
        "Second implementation",
        json!({"uses":["lookup@1"],"sources":["design/alt.c"]}),
    );
    p.save(
        "unit",
        "configuration",
        "Reader",
        merge(config, json!({"roots":["firmware@1","alternate@1"]})),
    );
    let report = p.fail(CHECK, 1);
    assert!(codes(&report).contains("untested-design"));
    assert!(strings(&report["data"]["needs_review"]).contains("alternate@1"));
}

#[test]
fn query_resolves_selected_pin_even_if_a_new_draft_exists() {
    let p = configured(json!({}));
    let change = merge(p.edit("firmware"), json!({"title":"Explore a sleep mode"}));
    p.cli(&["save", "-"], Some(change), 0);
    let why = p.ok(&["why", "firmware", "--config", "unit"]);
    assert!(nodes(&why).contains("firmware@1"));
    assert!(!nodes(&why).contains("firmware@2"));
}

#[test]
fn empty_report_is_not_usable_evidence() {
    let p = Project::new();
    let config = software(&p);
    for (index, content) in ["", " \t\n"].iter().enumerate() {
        p.write("design/log.txt", content);
        let run = p.revise("run", json!({}));
        let mut next = merge(config.clone(), json!({"evidence":[run["pin"]]}));
        if index > 0 {
            next["base"] = json!("unit@1");
        }
        p.save("unit", "configuration", "Reader", next);
        assert!(codes(&p.fail(CHECK, 1)).contains("empty-source"));
    }
}

#[test]
fn checking_an_interface_alone_does_not_verify_the_behavior_it_serves() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.save("read", "need", "Report a reading", json!({
        "criterion":"Within one count","conditions":"Bench","verification":"inspection","origin":"Brief"
    }));
    p.save(
        "map",
        "interface",
        "ADC channel",
        json!({"uses":["read@1"]}),
    );
    for id in ["sensor", "logger"] {
        let path = format!("design/{id}.c");
        p.write(&path, "const int channel = 3;");
        p.save(
            id,
            "software",
            id,
            json!({"uses":["map@1"],"sources":[path]}),
        );
    }
    p.write("design/log", "Both use channel 3. Reading matches.");
    for (id, target, subjects) in [
        ("channel", "map@1", json!(["sensor@1", "logger@1"])),
        ("reading", "read@1", json!(["map@1"])),
    ] {
        let test = format!("inspect-{id}");
        p.save(
            &test,
            "test",
            id,
            json!({"uses":[target],"method":"Compare with reference",
            "conditions":"Bench","mode":"inspection"}),
        );
        p.save(
            id,
            "evidence",
            id,
            json!({"test":format!("{test}@1"),"subjects":subjects,
            "observed":"Matches","conditions":"Bench","outcome":"pass","sources":["design/log"]}),
        );
    }
    p.save(
        "unit",
        "configuration",
        "Reader",
        json!({
            "roots":["sensor@1","logger@1"],"evidence":["channel@1","reading@1"]
        }),
    );
    p.commit("Check the channel map");
    let check = p.fail(CHECK, 1);
    assert_eq!(codes(&check), BTreeSet::from(["unverified"]));
    let row = &check["data"]["matrix"][1];
    assert_eq!(row["passes"], json!([]));
    assert_eq!(row["rejected"][0]["reason"], "no-implementation");
    assert!(codes(&p.fail(&["release", "early", "unit@1"], 1)).contains("unverified"));
    // The logger shares only the channel map. The joint check covers this link.
    p.revise("reading", json!({"subjects":["sensor@1"]}));
    p.revise("unit", json!({"evidence":["channel@1","reading@2"]}));
    p.commit("Check the reading on the sensor");
    p.ok(&["release", "tested", "unit@2"]);
}

#[test]
fn a_supporting_calculation_cannot_credit_a_second_implementation() {
    let p = Project::new();
    let config = software(&p);
    p.write("design/budget.txt", "Use one byte per channel");
    p.save(
        "budget",
        "calculation",
        "Memory budget",
        json!({
            "uses":["firmware@1"],"sources":["design/budget.txt"]
        }),
    );
    p.save(
        "reader",
        "assembly",
        "Reader",
        json!({"uses":["firmware@1","budget@1"]}),
    );
    p.write("design/remote.c", "int remote(void) {return 1;}");
    p.save(
        "remote",
        "software",
        "Remote display",
        json!({
            "uses":["lookup@1"],"sources":["design/remote.c"]
        }),
    );
    p.revise("run", json!({"subjects":["remote@1","budget@1"]}));
    p.save(
        "unit",
        "configuration",
        "Both displays",
        merge(
            config,
            json!({
                "roots":["reader@1","remote@1"],"evidence":["run@2"]
            }),
        ),
    );
    let check = p.fail(CHECK, 1);
    assert_eq!(codes(&check), BTreeSet::from(["untested-design"]));
    let row = &check["data"]["matrix"][0];
    assert_eq!(row["passes"], json!(["run@2"]));
    assert_eq!(row["missing_subjects"], json!(["firmware@1"]));

    p.save(
        "map",
        "interface",
        "Display map",
        json!({"uses":["firmware@1"]}),
    );
    for (n, dependency) in ["map@1", "firmware@1"].into_iter().enumerate() {
        p.revise("remote", json!({"uses":["lookup@1",dependency]}));
        let display = format!("remote@{}", n + 2);
        p.revise("run", json!({"subjects":[display]}));
        p.revise(
            "unit",
            json!({"roots":["reader@1",display],"evidence":[format!("run@{}",n+3)]}),
        );
        let row = &p.fail(CHECK, 1)["data"]["matrix"][0];
        assert_eq!(row["missing_subjects"], json!(["firmware@1"]));
        assert_eq!(
            p.ok(&["review", "unit"])["evidence"][0]["subject_designs"],
            json!([display])
        );
    }
    p.revise(
        "run",
        json!({"subjects":["remote@3","budget@1","reader@1"]}),
    );
    p.revise("unit", json!({"evidence":["run@5"]}));
    p.ok(CHECK);
    assert_eq!(
        p.ok(&["review", "unit"])["evidence"][0]["subject_designs"],
        json!(["firmware@1", "reader@1", "remote@3"])
    );
}

#[test]
fn an_empty_assembly_cannot_stand_in_for_the_device_under_test() {
    let p = Project::new();
    let config = software(&p);
    p.save(
        "record",
        "need",
        "Record the reading",
        json!({
            "criterion":"Keep one digit","conditions":"Host simulation",
            "origin":"Operator","verification":"native"
        }),
    );
    p.save(
        "recorder",
        "assembly",
        "Recorder",
        json!({"uses":["record@1"]}),
    );
    p.revise("digits", json!({"uses":["read@1","record@1"]}));
    p.revise(
        "run",
        json!({"test":"digits@2","subjects":["firmware@1","recorder@1"]}),
    );
    p.save(
        "unit",
        "configuration",
        "Reader with recorder",
        merge(
            config,
            json!({
                "roots":["firmware@1","recorder@1"],"evidence":["run@2"]
            }),
        ),
    );
    let check = p.fail(CHECK, 1);
    assert_eq!(codes(&check), BTreeSet::from(["unverified"]));
    assert_eq!(check["diagnostics"][0]["pin"], "record@1");
    assert_eq!(
        check["data"]["matrix"][1]["rejected"][0]["reason"],
        "no-implementation"
    );
    p.save(
        "case",
        "assembly",
        "Complete product",
        json!({"uses":["firmware@1","recorder@1"]}),
    );
    p.revise("run", json!({"subjects":["case@1"]}));
    p.revise("unit", json!({"roots":["case@1"],"evidence":["run@3"]}));
    let check = p.fail(CHECK, 1);
    assert_eq!(
        check["data"]["matrix"][1]["missing_subjects"],
        json!(["recorder@1"])
    );
}

#[test]
fn a_purchased_assembly_can_be_inspected_against_its_exact_bill() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.save("route","need","Reach both panels",json!({
        "criterion":"One metre between ends","conditions":"Straight","verification":"inspection","origin":"Plan"
    }));
    p.save(
        "lead",
        "assembly",
        "Patch lead",
        json!({"uses":["route@1"]}),
    );
    p.save(
        "cord",
        "part",
        "One metre cord",
        json!({"sku":"LEAD","currency":"EUR","unit_cost":"2.00","origin":"Estimate"}),
    );
    p.save(
        "clip",
        "part",
        "Mounting clip",
        json!({"sku":"CLIP","currency":"EUR","unit_cost":"0.20","origin":"Estimate"}),
    );
    p.save(
        "list",
        "bom",
        "Patch kit",
        json!({"uses":["lead@1"],"lines":[
            {"slot":"line","item":"cord@1","role":"Bridge the panels"},
            {"slot":"end","item":"clip@1","role":"Retain each end","qty":2}
        ]}),
    );
    p.save("measure","test","Inspect the lead",json!({
        "uses":["route@1"],"mode":"inspection","method":"Compare with scale","conditions":"Straight"
    }));
    p.write("design/log", "One metre");
    p.save(
        "result",
        "evidence",
        "Lead check",
        json!({
            "test":"measure@1","subjects":["lead@1"],"sources":["design/log"],
            "conditions":"Straight","outcome":"pass","observed":"One metre"
        }),
    );
    p.save(
        "unit",
        "configuration",
        "Lead",
        json!({"roots":["list@1"],"evidence":["result@1"]}),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("unverified"));
    p.revise("measure", json!({"uses":["route@1","list@1"]}));
    p.revise("result", json!({"test":"measure@2"}));
    p.revise("unit", json!({"evidence":["result@2"]}));
    p.commit("Inspect the lead against the selected bill");
    let release = p.ok(&["release", "original", "unit@2"]);
    assert_eq!(release["bom"]["installed_cost"]["EUR"], "2.40");

    let mut list = p.edit("list");
    list["lines"][1]["qty"] = json!(1);
    p.review(list);
    p.revise("unit", json!({"roots":["list@2"]}));
    let changed = p.fail(CHECK, 1);
    assert!(codes(&changed).contains("stale"));
    assert_eq!(changed["data"]["matrix"][0]["passes"], json!([]));
    assert_eq!(p.ok(&["verify", "original"]), release);
}

#[test]
fn shared_fit_needs_both_consumer_revisions_in_one_check() {
    shared_fit(false);
}

#[test]
fn shared_datum_reaches_both_designs_through_local_interfaces() {
    shared_fit(true);
}

fn shared_fit(derived: bool) {
    let p = Project::new();
    p.init();
    p.save(
        "attach",
        "need",
        "Align parts",
        json!({"verification":"calculation","conditions":"Worst limits",
        "criterion":"No interference","origin":"Drawing"}),
    );
    p.save(
        "joint",
        "interface",
        "Alignment datum",
        json!({"uses":["attach@1"],"verification":"calculation"}),
    );
    for id in ["plate", "knob"] {
        let datum = if derived {
            p.save(
                &format!("{id}-datum"),
                "interface",
                "Local reference",
                json!({"uses":["joint@1"]}),
            );
            format!("{id}-datum@1")
        } else {
            "joint@1".to_owned()
        };
        let path = format!("design/{id}.py");
        p.write(&path, "# geometry");
        let mut spec = json!({"uses":[datum],"sources":[path]});
        if id == "knob" {
            spec["constraints"] = json!(["Leave room for a gloved hand"]);
        }
        p.save(id, "mechanical", id, spec);
    }
    p.save(
        "fit",
        "test",
        "Fit",
        json!({"uses":["joint@1","attach@1"],"method":"Corner cases",
        "mode":"calculation","conditions":"Worst limits"}),
    );
    p.write("design/log", "No interference");
    p.save(
        "trial",
        "evidence",
        "Check",
        json!({"test":"fit@1","subjects":["plate@1"],"observed":"Fits",
        "conditions":"Worst limits","outcome":"pass","sources":["design/log"]}),
    );
    p.save(
        "unit",
        "configuration",
        "Hinge",
        json!({"roots":["plate@1","knob@1"],
        "variant":"one","evidence":["trial@1"]}),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("fit"));
    p.revise("trial", json!({"subjects":["plate@1","knob@1"]}));
    p.revise("unit", json!({"evidence":["trial@2"]}));
    p.ok(CHECK);
    let objectives = &p.ok(&["review", "unit"])["objectives"];
    assert_eq!(objectives.as_array().unwrap().len(), 1);
    assert_eq!(objectives[0]["pin"], "knob@1");
    assert_eq!(
        objectives[0]["constraints"],
        json!(["Leave room for a gloved hand"])
    );
}

#[test]
fn conflicting_result_with_other_id_removes_the_pass() {
    let p = configured(json!({}));
    p.write("design/rerun.log", "Only 3/8");
    p.save(
        "rerun",
        "evidence",
        "Contradiction",
        json!({"test":"digits@1","subjects":["firmware@1"],
        "conditions":"Host","observed":"3/8","outcome":"fail","sources":["design/rerun.log"]}),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("conflicting-evidence"));
    assert_eq!(p.ok(&["matrix", "unit"])[0]["passes"], json!([]));
    p.revise(
        "rerun",
        json!({"outcome":"pass","observed":"8/8","sources":[]}),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("conflicting-evidence"));
}

#[test]
fn a_failed_experiment_with_a_later_draft_does_not_disqualify_the_current_design() {
    let p = configured(json!({}));
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("firmware"),
            json!({"title":"Probe a new approach"}),
        )),
        0,
    );
    p.write("design/experiment.log", "Experimental code failed");
    p.draft(
        "trial",
        "evidence",
        "Exploratory trial",
        json!({"test":"digits@1","subjects":["firmware@2"],"conditions":"Host",
        "observed":"7/8","outcome":"fail","sources":["design/experiment.log"]}),
    );
    p.ok(CHECK);
}

#[test]
fn decision_review_asks_for_judgment_once_not_per_feature() {
    let p = configured(json!({}));
    let mut choice = p.edit("select");
    choice.as_object_mut().unwrap().remove("assessment");
    p.review(choice);
    p.revise("unit", json!({"decisions":["select@2"]}));
    assert!(codes(&p.fail(CHECK, 1)).contains("judgment"));
    assert!(strings(&p.ok(&["schema", "need"])["optional"]).contains("assessment"));
}

#[test]
fn derived_requirement_needs_allocation_or_a_scoped_explanation() {
    let p = configured(json!({}));
    p.save(
        "silent",
        "constraint",
        "Dim the panel in night mode",
        json!({"uses":["read@1"],"origin":"Night variant brief"}),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("unallocated"));
    let exclude = json!({"silent@1":"This configuration has no night mode."});
    p.revise("unit", json!({"exclude":exclude}));
    p.ok(CHECK);
    assert_eq!(p.ok(&["review", "unit"])["exclude"], exclude);
    p.revise("silent", json!({"title":"Dim by day too"}));
    assert!(codes(&p.fail(CHECK, 1)).contains("unallocated"));
}

#[test]
fn draft_dropping_an_input_does_not_make_it_unregistered() {
    let p = configured(json!({}));
    let draft = merge(p.edit("firmware"), json!({"sources":[]}));
    p.cli(&["save", "-"], Some(draft), 0);
    p.ok(CHECK);
}

#[test]
fn title_only_clarification_keeps_evidence_and_discloses_the_decision() {
    let p = configured(json!({}));
    p.git(&["init", "-q"]);
    let change = merge(
        p.edit("read"),
        json!({"title":"Show the selected channel number"}),
    );
    p.cli(CLARIFY, Some(change), 0);
    let report = p.ok(CHECK);
    assert!(strings(&report["pins"]).contains("read@1"));
    assert_eq!(report["matrix"][0]["passes"], json!(["run@1"]));
    let decisions = &report["clarifications"];
    assert_eq!(decisions[0]["pin"], "read@2");
    assert_eq!(decisions[0]["base"], "read@1");
    assert_eq!(decisions[0]["reviewer"], "reviewer");
    let delta = p.ok(&["diff", "read@1", "read@2"]);
    assert_eq!(
        delta["clarification"]["after"]["reason"],
        decisions[0]["reason"]
    );
    assert_eq!(&p.ok(&["review", "unit"])["clarifications"], decisions);
    assert_eq!(
        &p.ok(&["why", "firmware", "--config", "unit"])["clarifications"],
        decisions
    );
    p.commit("Clarify requirement");
    let released = p.ok(&["release", "clarified", "unit@1"]);
    assert_eq!(&released["clarifications"], decisions);
    assert_eq!(p.ok(&["verify", "clarified"]), released);
    p.revise("read", json!({"criterion":"Two digits"}));
    assert!(codes(&p.fail(CHECK, 1)).contains("outdated"));
}

#[test]
fn cannot_use_clarification_to_change_acceptance_or_refresh_a_source() {
    let p = configured(json!({}));
    let change = merge(p.edit("read"), json!({"title":"Show both digits"}));
    p.cli(
        CLARIFY,
        Some(merge(change, json!({"criterion":"Two digits"}))),
        2,
    );
    // Missing arguments are rejected before the CLI reads stdin.
    let missing = p.fail(&["save", "-", "--clarification", "Just a typo"], 2);
    assert!(codes(&missing).contains("usage"));
    assert!(
        missing["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("--reviewed-by")
    );
    let edit = p.edit("firmware");
    p.write("design/main.c", "changed");
    p.cli(
        CLARIFY,
        Some(merge(edit, json!({"title":"Updated firmware"}))),
        2,
    );
    assert_eq!(p.ok(&["show", "read"])["pin"], "read@1");
}

#[test]
fn a_second_procedure_cannot_hide_a_contradictory_result_on_this_subject() {
    let p = configured(json!({}));
    p.save(
        "repeat",
        "test",
        "Repeat at power-up",
        json!({"mode":"native","uses":["read@1"],
        "method":"Exercise every digit after reset","conditions":"Host simulation"}),
    );
    p.write("design/reset.log", "The last digit failed");
    p.save("reset","evidence","Power-up",json!({"test":"repeat@1","subjects":["firmware@1"],
        "observed":"7/8","conditions":"Host simulation","outcome":"fail","sources":["design/reset.log"]}));
    let report = p.fail(CHECK, 1);
    assert!(codes(&report).contains("conflicting-evidence"));
    assert_eq!(report["data"]["matrix"][0]["passes"], json!([]));
    assert!(
        conflict(&report)["message"]
            .as_str()
            .unwrap()
            .contains("current targets")
    );
    p.write("design/reset.log", "8/8 on repeat");
    p.revise("reset", json!({"outcome":"pass","observed":"8/8"}));
    p.ok(CHECK);
}

#[test]
fn an_assembly_test_must_not_qualify_an_unrelated_implementation() {
    let p = configured(json!({}));
    p.save(
        "clock",
        "need",
        "Count ticks",
        json!({"origin":"Timing brief","conditions":"Host",
        "criterion":"Monotone","verification":"calculation"}),
    );
    p.write("design/predict.py", "# Timing model");
    p.write("design/clock.c", "int tick;");
    p.save(
        "timing",
        "calculation",
        "Clock model",
        json!({"uses":["clock@1"],"sources":["design/predict.py"]}),
    );
    p.save(
        "timer",
        "software",
        "Count ticks",
        json!({"uses":["timing@1"],"sources":["design/clock.c"]}),
    );
    p.save(
        "set",
        "assembly",
        "Complete instrument",
        json!({"uses":["firmware@1","timer@1"]}),
    );
    p.save(
        "simulation",
        "test",
        "Model ticks",
        json!({"mode":"calculation","uses":["clock@1"],
        "method":"Compute range","conditions":"Host"}),
    );
    p.write("design/timing.log", "Monotone");
    p.save("model","evidence","Check model",json!({"test":"simulation@1","subjects":["timing@1"],
        "observed":"Monotone","conditions":"Host","outcome":"pass","sources":["design/timing.log"]}));
    p.revise("run", json!({"subjects":["set@1"]}));
    p.revise(
        "unit",
        json!({"roots":["set@1"],"evidence":["run@2","model@1"]}),
    );
    let report = p.fail(CHECK, 1);
    let untested: Vec<_> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "untested-design")
        .map(|d| &d["pin"])
        .collect();
    assert_eq!(untested, ["timer@1"]);
}

#[test]
fn a_draft_pass_cannot_clear_a_failed_repeat_until_review() {
    let p = configured(json!({}));
    p.git(&["init", "-q"]);
    p.write("design/recheck.log", "3/8 correct");
    p.draft(
        "repeat",
        "evidence",
        "Recheck",
        json!({"test":"digits@1","subjects":["firmware@1"],
        "observed":"3/8","conditions":"Host","outcome":"fail","sources":["design/recheck.log"]}),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("conflicting-evidence"));
    p.write("design/recheck.log", "8/8 correct on repeat");
    let draft = merge(p.edit("repeat"), json!({"outcome":"pass","observed":"8/8"}));
    p.cli(&["save", "-"], Some(draft), 0);
    p.commit("Add an unreviewed repeat");
    let rejected = p.fail(&["release", "early", "unit@1"], 1);
    assert!(codes(&rejected).contains("conflicting-evidence"));
    assert_eq!(
        rejected["diagnostics"][0]["rejected_retests"],
        json!([{"pin":"repeat@2","reason":"draft"}])
    );
    assert_eq!(p.ok(&["matrix", "unit"])[0]["passes"], json!([]));
    p.ok(&["approve", "repeat@2", "--reviewed-by", "tester"]);
    p.commit("Review the resolution");
    p.ok(CHECK);
    let release = p.ok(&["release", "settled", "unit@1"]);
    assert_eq!(p.ok(&["verify", "settled"]), release);
}

#[test]
fn reusing_a_result_id_does_not_replace_a_failed_measurement_with_a_different_test() {
    let p = configured(json!({}));
    p.git(&["init", "-q"]);
    let procedure = json!({"uses":["read@1"],"mode":"measurement",
        "conditions":"Cold start","method":"Observe all eight output levels on the bench"});
    p.save("bench", "test", "Check the outputs", procedure.clone());
    p.save(
        "steady",
        "test",
        "Steady state",
        merge(
            procedure,
            json!({"conditions":"After warm-up","method":"Read steady levels"}),
        ),
    );
    p.write("design/reset.log", "Incorrect at startup");
    p.save("reset","evidence","Bench result",json!({"test":"bench@1","subjects":["firmware@1"],
        "observed":"7/8","conditions":"Cold start","outcome":"fail","sources":["design/reset.log"]}));
    p.write("design/reset.log", "Stable after warm-up");
    p.revise(
        "reset",
        json!({"test":"steady@1","observed":"8/8","conditions":"After warm-up","outcome":"pass"}),
    );
    p.commit("Record a different measurement with the same result ID");
    let failed = p.fail(&["release", "warm", "unit@1"], 1);
    assert!(codes(&failed).contains("conflicting-evidence"));

    p.revise(
        "bench",
        json!({"mode":"calculation","method":"Calculate the output"}),
    );
    p.write("design/reset.log", "Ideal code gives all levels");
    p.revise("reset", json!({"test":"bench@2","conditions":"Cold start"}));
    let blocked = p.fail(CHECK, 1);
    let issue = conflict(&blocked);
    assert_eq!(issue["pin"], "reset@1");
    assert_eq!(
        issue["rejected_retests"],
        json!([{"pin":"reset@3","reason":"test-changed"}])
    );
    assert_eq!(issue["test"], "bench@1");
    assert!(issue["message"].as_str().unwrap().contains("reset"));
    assert_eq!(blocked["data"]["matrix"][0]["passes"], json!([]));

    p.revise(
        "bench",
        json!({"mode":"measurement","method":"Read levels after power-on"}),
    );
    p.write(
        "design/reset.log",
        "All levels measured correctly at startup",
    );
    p.revise("reset", json!({"test":"bench@3"}));
    p.commit("Review the repeated startup measurement");
    p.ok(CHECK);
    let release = p.ok(&["release", "cold", "unit@1"]);
    assert_eq!(p.ok(&["verify", "cold"]), release);
}

#[test]
fn an_explicit_repeat_can_separate_two_procedures_that_shared_one_result_id() {
    let p = configured(json!({}));
    p.git(&["init", "-q"]);
    for test in ["reset", "wake"] {
        p.save(
            test,
            "test",
            test,
            json!({"uses":["read@1"],"mode":"measurement",
            "method":"Read the display","conditions":test}),
        );
    }
    let report = |test: &str, outcome: &str| {
        let path = format!("reports/{test}.txt");
        p.write(&path, format!("{test} {outcome}"));
        json!({"test":format!("{test}@1"),"outcome":outcome,"subjects":["firmware@1"],
            "observed":outcome,"conditions":test,"sources":[path]})
    };
    let failed = p.save("bench", "evidence", "Display", report("reset", "fail"));
    p.revise("bench", report("wake", "fail"));
    p.revise("bench", report("wake", "pass"));
    assert!(codes(&p.fail(CHECK, 1)).contains("conflicting-evidence"));

    let mut repeat = merge(
        report("reset", "pass"),
        json!({"id":"startup","kind":"evidence","title":"Startup"}),
    );
    for pin in ["bench@2", "bench@3", "reset@1", "absent@1"] {
        repeat["retests"] = json!([pin]);
        p.cli(&["save", "-"], Some(repeat.clone()), 2);
    }
    repeat["retests"] = json!(["bench@1"]);
    let result = p.review(repeat);
    assert_eq!(result["inputs"]["bench@1"], failed["digest"]);
    assert_eq!(
        p.ok(&["schema", "evidence"])["references"]["retests"],
        json!(["evidence"])
    );
    // A cross-ID repeat must be selected by the configuration.
    assert!(codes(&p.fail(CHECK, 1)).contains("conflicting-evidence"));
    p.revise("unit", json!({"evidence":["run@1","startup@1"]}));
    p.ok(CHECK);
    p.commit("Separate the procedures");
    let release = p.ok(&["release", "separate", "unit@2"]);
    assert!(release["records"]["bench@3"].is_string());
    assert!(release["records"]["startup@1"].is_string());
    assert!(release["records"].get("bench@1").is_none());
    p.write("reports/reset.txt", "Changed after review");
    let stale = p.fail(CHECK, 1);
    let issue = conflict(&stale);
    assert_eq!(
        issue["rejected_retests"][0],
        json!({"pin":"startup@1","reason":"stale"})
    );
    assert_eq!(p.ok(&["verify", "separate"]), release);
}

#[test]
fn the_assembly_test_names_the_missing_purchase_and_can_pin_the_top_level_bill() {
    let p = examples::bench();
    p.save(
        "probe",
        "assembly",
        "Reference probe",
        json!({"uses":["sample@1"]}),
    );
    p.save("end", "part", "Sensor", json!({"sku":"END"}));
    p.save(
        "sensors",
        "bom",
        "Sensor kit",
        json!({"uses":["probe@1"],"lines":[
        {"slot":"sensor","item":"end@1","role":"Sense the input"}]}),
    );
    let mut device = p.edit("device");
    device["uses"]
        .as_array_mut()
        .unwrap()
        .push(json!("probe@1"));
    p.review(device);
    let mut bill = p.edit("materials");
    bill["uses"] = json!(["device@2"]);
    bill["lines"]
        .as_array_mut()
        .unwrap()
        .push(json!({"slot":"reference","item":"sensors@1"}));
    p.review(bill);
    p.revise("kit", json!({"roots":["materials@2"]}));
    let problem = p.fail(&["check", "--config", "kit"], 1);
    let gap = problem["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "partial-coverage")
        .unwrap();
    assert_eq!(gap["subjects"], json!(["probe@1"]));
    assert!(gap["message"].as_str().unwrap().contains("bill"));
    p.revise("ratio", json!({"uses":["sample@1","materials@2"]}));
    p.revise(
        "ratio-run",
        json!({"test":"ratio@2","subjects":["device@2"]}),
    );
    p.revise("kit", json!({"evidence":["ratio-run@2","fit-run@1"]}));
    p.ok(&["check", "--config", "kit"]);
    let review = p.ok(&["review", "kit"]);
    let pass = review["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["pin"] == "ratio-run@2")
        .unwrap();
    assert!(strings(&pass["subject_designs"]).contains("probe@1"));
    p.commit("Bind all purchased members");
    p.ok(&["release", "selected", "kit@3"]);
    p.revise(
        "sensors",
        json!({"lines":[{"slot":"sensor","item":"end@1","qty":2,"role":"Sense the input"}]}),
    );
    let after = p.fail(&["check", "--config", "kit"], 1);
    assert!(
        after["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "stale" && d["pin"] == "ratio-run@2")
    );
    p.ok(&["verify", "selected"]);
}
