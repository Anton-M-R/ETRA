//! Use the same records to challenge the decision and to reproduce the engineering work.
use crate::support::*;

fn bridge() -> Project {
    let p = Project::new();
    p.init();
    p.git(&["init", "-q"]);
    p.save("read","need","Read the marks",json!({
        "origin":"Focus study","criterion":"Keep the sheet in focus","conditions":"During exposure",
        "verification":"inspection"
    }));
    p.save("frame","constraint","Specify Alloy Q",json!({
        "uses":["read@1"],"origin":"Internal work instruction","criterion":"The bridge uses Alloy Q",
        "conditions":"During exposure","verification":"inspection","reason":"The bridge needs stiffness"
    }));
    p.save(
        "face",
        "proposal",
        "Mill the bridge",
        json!({"uses":["frame@1"]}),
    );
    p.draft(
        "rib",
        "proposal",
        "Reuse the ribbed channel",
        json!({"uses":["read@1"]}),
    );
    p.save("choose","decision","Mill the bridge",json!({
        "choice":"face@1","options":["face@1","rib@1"],
        "reason":"The bridge needs stiffness",
        "assessment":{"without":"Focus could shift","existing":"We stock the alloy","simpler":"A rib could flex"}
    }));
    p.write("design/bridge.txt", "Span of 165 mm. Alloy Q.");
    p.save(
        "bridge",
        "mechanical",
        "Bridge",
        json!({"uses":["face@1"],"sources":["design/bridge.txt"]}),
    );
    p.write("design/received.txt", "Drawing and mark agree");
    p.save("receive","test","Inspect the incoming part",json!({
        "uses":["read@1","frame@1"],"mode":"inspection","method":"Check the material stamp","conditions":"Unloaded"
    }));
    p.save("stamp","evidence","Incoming bridge",json!({
        "test":"receive@1","subjects":["bridge@1"],"outcome":"pass","observed":"The stamp says Alloy Q",
        "conditions":"Unloaded","sources":["design/received.txt"]
    }));
    p.save(
        "rail",
        "part",
        "Extrusion",
        json!({"sku":"Q1","origin":"Estimate","unit_cost":"35","currency":"EUR"}),
    );
    p.save(
        "list",
        "bom",
        "Bridge kit",
        json!({"uses":["bridge@1"],
            "lines":[{"item":"rail@1","slot":"cross","role":"Hold the camera","design":"bridge@1"}]
        }),
    );
    p.save(
        "job",
        "configuration",
        "Camera",
        json!({"roots":["list@1"],"evidence":["stamp@1"],"decisions":["choose@1"]}),
    );
    p.commit("Record the proposed material and its inspection");
    p
}

fn has_prompt(data: &Value, code: &str, pin: &str) -> bool {
    data["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["code"] == code && r["pin"] == pin && r["question"].is_string())
}

#[test]
fn checking_a_stamp_leaves_the_reason_for_a_material_open_to_scrutiny() {
    let p = bridge();
    let review = p.ok(&["review", "job"]);
    assert_eq!(review["necessity_verified"], false);
    assert!(has_prompt(&review, "constraint-origin", "frame@1"));
    assert!(has_prompt(&review, "inspection-scope", "stamp@1"));
    assert!(has_prompt(&review, "conditions-differ", "stamp@1"));
    assert!(has_prompt(&review, "reopen", "choose@1"));
    for key in ["choose", "frame", "rail", "read"] {
        let d = p.ok(&["context", key, "--config", "job"]);
        assert!(has_prompt(&d, "constraint-origin", "frame@1"), "{key}");
        assert!(has_prompt(&d, "inspection-scope", "stamp@1"), "{key}");
        assert_eq!(d["checks"][0]["method"], "Check the material stamp");
        assert_eq!(d["checks"][0]["conditions"], "Unloaded");
        assert_eq!(d["coverage"]["necessity_verified"], false);
        assert!(
            d["designs"].to_string().contains("design/bridge.txt")
                || d["affected"].to_string().contains("design/bridge.txt")
        );
    }
    let check = p.ok(&["check", "--config", "job"]);
    assert_eq!(check["prompts"], review["prompts"]);
    assert_eq!(check["matrix"][0]["passes"], json!(["stamp@1"]));
    assert_eq!(
        p.ok(&["release", "initial", "job@1"])["necessity_verified"],
        false
    );
}

#[test]
fn a_requirement_cannot_silently_justify_itself_through_its_previous_implementation() {
    let p = bridge();
    // Exact pins are acyclic. The revised obligation now cites its own old solution.
    p.revise("frame", json!({"uses":["bridge@1"]}));
    p.revise("bridge", json!({"uses":["frame@2","face@1"]}));
    p.draft(
        "next",
        "configuration",
        "Prototype",
        json!({"roots":["bridge@2"],"decisions":["choose@1"]}),
    );
    let d = p.fail(&["context", "frame@2", "--config", "next"], 1);
    assert!(has_prompt(&d["data"], "circular-basis", "frame@2"));
    assert!(!has_prompt(
        &p.ok(&["review", "job"]),
        "circular-basis",
        "frame@1"
    ));
}

#[test]
fn an_agent_can_check_what_the_inspection_saw_and_find_a_later_draft_question() {
    let p = bridge();
    let mut revision = p.edit("frame");
    revision["open"] = json!(["What is the worst clamp load?"]);
    p.cli(&["save", "-"], Some(revision), 0);
    let args = ["context", "choose", "--config", "job"];
    let summary = p.ok(&args);
    assert!(!summary.to_string().contains("The stamp says Alloy Q"));
    let detailed = p.ok(&[&args[..], &["--evidence-details"]].concat());
    assert_eq!(detailed["checks"][0]["observed"], "The stamp says Alloy Q");
    assert_eq!(detailed["checks"][0]["test_conditions"], "Unloaded");
    assert_eq!(
        detailed["checks"][0]["credited_for"],
        json!(["frame@1", "read@1"])
    );
    let pending = &summary["outside"]["current_drafts"][0];
    assert_eq!(pending["pin"], "frame@2");
    assert_eq!(pending["open"][0], "What is the worst clamp load?");
    let review = p.ok(&["review", "job"]);
    assert_eq!(
        review["evidence"][0]["targets"],
        json!(["read@1", "frame@1"])
    );
    assert_eq!(
        review["evidence"][0]["credited_for"],
        detailed["checks"][0]["credited_for"]
    );
    let check = p.ok(&["check", "--config", "job"]);
    assert_eq!(check["pending_questions"][0]["open"], pending["open"]);
    assert_eq!(review["pending_questions"], check["pending_questions"]);
    assert_eq!(review["prompts"][0]["next"][0], "context");
    assert_eq!(check["needs_review"], json!([]));
}

fn two_modules(extra: Value) -> Project {
    let p = Project::new();
    p.init();
    let mut need = json!({"criterion":"The completed unit weighs at most 100 g","verification":"inspection",
        "conditions":"Ready for use","origin":"Handling study"});
    need.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    p.save("carry", "need", "Carry the unit", need);
    p.save("weigh","test","Check the mass",json!({
        "uses":["carry@1"],"mode":"inspection","method":"Read the scale","conditions":"Ready for use"
    }));
    for (part, grams) in [("arm", 52), ("base", 55)] {
        let path = format!("design/{part}.txt");
        p.write(&path, format!("Mass {grams} g"));
        p.save(
            part,
            "mechanical",
            part,
            json!({"uses":["carry@1"],"sources":[path]}),
        );
        p.save(
            &format!("weigh-{part}"),
            "evidence",
            "Weigh one part",
            json!({
                "test":"weigh@1","subjects":[format!("{part}@1")],"outcome":"pass",
                "observed":format!("{grams} g"),"conditions":"Ready for use","sources":[path]
            }),
        );
    }
    p.save(
        "kit",
        "configuration",
        "Hand tool",
        json!({
            "roots":["arm@1","base@1"],"evidence":["weigh-arm@1","weigh-base@1"]
        }),
    );
    p
}

#[test]
fn separate_checks_of_shared_work_need_a_scope_decision() {
    let p = two_modules(json!({}));
    let review = p.ok(&["review", "kit"]);
    assert!(has_prompt(&review, "separate-coverage", "carry@1"));
    assert_eq!(
        p.ok(&["check", "--config", "kit"])["prompts"],
        review["prompts"]
    );
    p.save("both","evidence","Combined measurement",json!({
        "test":"weigh@1","subjects":["arm@1","base@1"],"outcome":"pass",
        "observed":"Both modules were checked","conditions":"Ready for use","sources":["design/base.txt"]
    }));
    p.revise(
        "kit",
        json!({"evidence":["weigh-arm@1","weigh-base@1","both@1"]}),
    );
    assert!(!has_prompt(
        &p.ok(&["review", "kit"]),
        "separate-coverage",
        "carry@1"
    ));
}

#[test]
fn identify_qualities_without_a_control_or_calculation_and_single_option_choices() {
    let p = bridge();
    p.save(
        "flat",
        "quality",
        "Flat enough",
        json!({"uses":["read@1"],"criterion":"Flat enough"}),
    );
    p.revise("choose", json!({"options":["face@1"]}));
    p.revise("job", json!({"decisions":["choose@2"]}));
    let work = p.ok(&["check"]);
    assert!(has_prompt(&work, "quality-basis", "flat@1"));
    assert!(has_prompt(&work, "single-option", "choose@2"));
}
