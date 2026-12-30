use crate::support::{examples::bench, *};

#[test]
fn one_dimension_can_feed_a_previewed_set_of_drafts_without_copying_a_pass() {
    let p = bench();
    let mut source: Value =
        serde_json::from_slice(&fs::read(p.root.join("mechanical/interface.json")).unwrap())
            .unwrap();
    source["parameters"]["pitch"]["value"] = json!(44);
    p.write("mechanical/interface.json", source.to_string());
    p.cli(&["save", "-"], Some(p.edit("mount")), 0);
    // The order of the request does not prescribe the order of the new inputs.
    let change = [
        "repin",
        "--replace",
        "mount@1=mount@2",
        "materials@1",
        "device@1",
        "cover@1",
        "fit@1",
        "carrier@1",
    ];
    let preview = p.ok(&[&change[..], &["--dry-run"]].concat());
    assert_eq!(preview["drafts"].as_array().unwrap().len(), 5);
    assert_eq!(preview["drafts"][4]["pin"], "materials@2");
    assert_eq!(
        preview["drafts"][4]["inputs"],
        json!({
            "carrier@1":"carrier@2","cover@1":"cover@2","device@1":"device@2"
        })
    );
    assert_eq!(p.ok(&["show", "carrier"])["pin"], "carrier@1");
    assert_eq!(p.ok(&["activity", "--operation", "repin"])["matched"], 0);

    // Omitting the assembly leaves it pinned to both old sides. Report this
    // without updating it or demanding a change to an earlier selection.
    let partial = p.ok(&[
        "repin",
        "--replace",
        "mount@1=mount@2",
        "carrier@1",
        "cover@1",
        "fit@1",
        "--dry-run",
    ]);
    assert_eq!(
        partial["unchanged_consumers"]["carrier@1"],
        json!(["device@1", "fit-run@1", "materials@1"])
    );
    assert_eq!(
        partial["unchanged_consumers"]["cover@1"],
        partial["unchanged_consumers"]["carrier@1"]
    );
    assert_eq!(
        preview["unchanged_consumers"]["carrier@1"],
        json!(["fit-run@1"])
    );
    assert_eq!(
        preview["unchanged_consumers"]["materials@1"],
        json!(["kit@1"])
    );
    assert!(preview["unchanged_consumers"].get("mount@1").is_none());

    let invalid = p.fail(&[&change[..], &["fit-run@1"]].concat(), 2);
    assert!(codes(&invalid).contains("invalid"));
    assert_eq!(p.ok(&["show", "fit"])["pin"], "fit@1");
    assert_eq!(p.ok(&change), preview);
    let log = p.ok(&["activity", "--operation", "repin", "--pin", "carrier@2"]);
    assert_eq!(log["matched"], 1);
    let materials = p.ok(&["show", "materials"]);
    assert_eq!(materials["state"], "draft");
    assert_eq!(materials["spec"]["lines"][1]["design"], "carrier@2");
    assert_eq!(materials["spec"]["lines"][2]["design"], "cover@2");
    assert_eq!(materials["spec"]["lines"][0]["item"], "populated@1");
    assert_eq!(
        p.edit("device")["uses"],
        json!(["board@1", "carrier@2", "cover@2"])
    );
    assert_eq!(p.edit("fit")["uses"], json!(["seat@1", "mount@2"]));
    assert_eq!(p.edit("fit-run")["base"], "fit-run@1");
    assert!(codes(&p.fail(&change, 2)).contains("conflict"));
    p.ok(&["repin", "--replace", "materials@1=materials@2", "kit@1"]);
    assert_eq!(
        p.edit("kit")["evidence"],
        json!(["ratio-run@1", "fit-run@1"])
    );
    assert!(codes(&p.fail(&["check", "--config", "kit"], 1)).contains("wrong-subject"));
    let delta = p.ok(&["diff", "kit@1", "kit@2"]);
    assert_eq!(delta["roots"]["after"], json!(["materials@2"]));
    // The draft has both generations of the subjects until the test is repeated.
    assert_eq!(
        delta["selection"]["before"],
        json!(["device@1", "materials@1"])
    );
    assert_eq!(
        delta["selection"]["after"],
        json!(["carrier@2", "cover@2", "device@2", "materials@2", "mount@2"])
    );
    p.ok(&["verify", "baseline"]);
}

#[test]
fn plan_the_chain_in_one_selection_without_taking_over_a_parallel_draft() {
    let p = bench();
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("mount"),
            json!({"reason":"Reduce guide clearance"}),
        )),
        0,
    );
    p.cli(
        &["save", "-"],
        Some(merge(
            p.edit("kit"),
            json!({"reason":"Unrelated production plan"}),
        )),
        0,
    );
    let request = ["repin", "--replace", "mount@1=mount@2", "--config", "kit@1"];
    p.fail(&request, 2);
    let plan = p.ok(&[&request[..], &["--dry-run"]].concat());
    assert_eq!(plan["configuration"], "kit@1");
    assert_eq!(plan["drafts"].as_array().unwrap().len(), 5);
    assert_eq!(plan["manual"]["fit-run@1"], "evidence");
    assert_eq!(plan["manual"]["kit@1"], "newer-revision");
    assert_eq!(p.edit("cover")["base"], "cover@1");
    let apply: Vec<_> = plan["apply"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(apply[0], "repin");
    assert!(apply.contains(&"materials@1"));
    let result = p.ok(&apply);
    assert_eq!(result["drafts"], plan["drafts"]);
    assert_eq!(p.edit("materials")["base"], "materials@2");
    assert_eq!(p.edit("kit")["reason"], "Unrelated production plan");
    assert_eq!(p.edit("fit-run")["base"], "fit-run@1");
    p.ok(&["verify", "baseline"]);
}

#[test]
fn changed_drawings_need_manual_review_without_hiding_independent_work() {
    let p = bench();
    p.revise("mount", json!({"title":"Revise the locating pins"}));
    p.write("mechanical/cover.txt", "An independent change");
    let change = ["repin", "--replace", "mount@1=mount@2"];
    let plan = p.ok(&[&change[..], &["--config", "kit@1", "--dry-run"]].concat());
    assert_eq!(plan["manual"]["cover@1"], "changed-source");
    assert_eq!(plan["manual"]["device@1"], "manual-input");
    assert_eq!(
        plan["apply"],
        json!([
            "repin",
            "--replace",
            "mount@1=mount@2",
            "fit@1",
            "carrier@1"
        ])
    );
    assert!(codes(&p.fail(&[&change[..], &["cover@1"]].concat(), 2)).contains("changed"));
    assert_eq!(p.edit("cover")["base"], "cover@1");
    assert_eq!(p.edit("carrier")["base"], "carrier@1");
}

#[test]
fn a_preview_distinguishes_carried_reasoning_from_a_new_change_note() {
    let p = Project::new();
    p.init();
    p.save("align", "need", "Align camera", json!({}));
    p.save("side", "assembly", "Side", json!({"uses":["align@1"]}));
    p.save(
        "frame",
        "assembly",
        "Frame",
        json!({"uses":["align@1"],"reason":"Use two datums","replaces":"side@1"}),
    );
    p.revise("align", json!({"title":"Align both cameras"}));
    let preview = p.ok(&[
        "repin",
        "--replace",
        "align@1=align@2",
        "frame@1",
        "--dry-run",
    ]);
    let carried = &preview["drafts"][0]["copied"];
    assert_eq!(
        *carried,
        json!({"reason":"Use two datums","replaces":"side@1"})
    );
}

#[test]
fn only_authored_links_move_and_a_native_edit_stops_the_whole_request() {
    let p = bench();
    p.revise("circuit", json!({"title":"Clarify input label"}));
    p.revise("filter", json!({"origin":"Updated price"}));
    p.revise("populated",json!({"title":"circuit@1","lines":[
        {"item":"film@1","positions":["circuit@1:R1","circuit@1:R2"],"slot":"pair","alternatives":["filter@1"]},
        {"item":"filter@1","position":"circuit@1:C1","slot":"circuit@1"}
    ]}));
    let args = [
        "repin",
        "--replace",
        "circuit@1=circuit@2",
        "--replace",
        "filter@1=filter@2",
        "board@1",
        "populated@2",
    ];
    p.write("electrical/layout.txt", "a separate layout edit");
    assert!(codes(&p.fail(&args, 2)).contains("changed"));
    assert_eq!(p.edit("populated")["base"], "populated@2");
    p.write("electrical/layout.txt", "Annotated layout A");
    p.ok(&args);
    let bill = p.edit("populated");
    assert_eq!(bill["title"], "circuit@1");
    assert_eq!(bill["uses"], json!(["board@2"]));
    assert_eq!(
        bill["lines"][0]["positions"],
        json!(["circuit@2:R1", "circuit@2:R2"])
    );
    assert_eq!(bill["lines"][0]["alternatives"], json!(["filter@1"]));
    assert_eq!(bill["lines"][1]["item"], "filter@2");
    assert_eq!(bill["lines"][1]["slot"], "circuit@1");
    assert_eq!(bill["lines"][1]["position"], "circuit@2:C1");
    assert_eq!(bill["omit"][0]["position"], "circuit@2:H1");
}

#[test]
fn a_repin_requires_an_exact_forward_move_and_cannot_restate_judgment() {
    let p = Project::new();
    let config = software(&p);
    p.save("unit", "configuration", "Test", config);
    p.revise("lookup", json!({"title":"Compact table"}));
    for (pair, target) in [
        ("lookup=lookup@2", "firmware@1"),
        ("lookup@1=decoder@1", "firmware@1"),
        ("lookup@2=lookup@1", "firmware@1"),
        ("lookup@1=lookup@2", "select@1"),
        ("lookup@1=lookup@2", "digits@1"),
        ("lookup@1=lookup@2", "firmware"),
        ("lookup@1=lookup@9", "firmware@1"),
    ] {
        let reply = p.fail(&["repin", "--replace", pair, target], 2);
        assert!(codes(&reply).is_subset(&BTreeSet::from(["invalid", "unknown"])));
    }
    assert_eq!(p.edit("select")["base"], "select@1");
    assert_eq!(p.edit("firmware")["base"], "firmware@1");
}

#[test]
fn a_link_owned_by_a_generator_requires_a_source_change() {
    let p = Project::new();
    p.init();
    p.save("align", "need", "Align camera", json!({}));
    p.write("design/refs.json", r#"{"uses":["align@1"]}"#);
    p.save(
        "datum",
        "interface",
        "Alignment rail",
        json!({"read":{"path":"design/refs.json"}}),
    );
    p.save("unit", "assembly", "Camera", json!({"uses":["datum@1"]}));
    p.save(
        "job",
        "configuration",
        "Camera",
        json!({"roots":["unit@1"]}),
    );
    p.revise("align", json!({"title":"Align both cameras"}));
    let plan = p.ok(&[
        "repin",
        "--config",
        "job@1",
        "--replace",
        "align@1=align@2",
        "--dry-run",
    ]);
    assert_eq!(plan["manual"]["datum@1"], "source-owned");
    assert_eq!(plan["manual"]["unit@1"], "manual-input");
    assert_eq!(plan["drafts"], json!([]));
    assert!(plan.get("apply").is_none());
    let report = p.fail(&["repin", "--replace", "align@1=align@2", "datum@1"], 2);
    assert!(
        report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("controlling source")
    );
    assert_eq!(p.edit("datum")["base"], "datum@1");
}
