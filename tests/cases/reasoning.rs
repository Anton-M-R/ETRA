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

#[test]
fn a_common_limit_requires_one_current_result_with_both_subjects() {
    let p = two_modules(json!({"joint":true}));
    let args = ["check", "--config", "kit"];
    let broken = p.fail(&args, 1);
    assert!(codes(&broken).contains("fit"));
    let row = &broken["data"]["matrix"][0];
    assert_eq!(row["fit_subjects"], json!(["arm@1", "base@1"]));
    assert_eq!(row["passes"], json!([]));
    assert_eq!(row["rejected"][1]["reason"], "missing-side");
    assert_eq!(p.ok(&["review", "kit"])["requirements"][0]["joint"], true);
    p.write("design/arm.txt", "Mass 42 g");
    p.revise("arm", json!({}));
    p.write("design/combined.txt", "Installed mass 97 g");
    p.save(
        "weigh-unit",
        "evidence",
        "Weigh the assembled unit",
        json!({
            "test":"weigh@1","subjects":["arm@2","base@1"],"outcome":"pass",
            "observed":"97 g","conditions":"Ready for use","sources":["design/combined.txt"]
        }),
    );
    p.revise(
        "kit",
        json!({"roots":["arm@2","base@1"],"evidence":["weigh-unit@1"]}),
    );
    assert_eq!(p.ok(&args)["matrix"][0]["passes"], json!(["weigh-unit@1"]));
    p.write("design/base.txt", "Mass 61 g");
    let later = p.fail(&args, 1);
    assert!(codes(&later).is_superset(&BTreeSet::from(["changed", "stale", "fit"])));
}

#[test]
fn a_critical_limit_needs_an_assessment_a_quantity_and_a_bound_basis_at_selection() {
    let p = two_modules(json!({"critical":true}));
    p.ok(&["check"]);
    let bad = p.fail(&["check", "--config", "kit"], 1);
    assert!(codes(&bad).is_superset(&BTreeSet::from([
        "judgment",
        "critical-limit",
        "critical-basis",
        "reopen"
    ])));
    let fields = p.ok(&["schema", "quality"]);
    assert_eq!(fields["types"]["critical"], "boolean");
    assert_eq!(fields["types"]["joint"], "boolean");
    assert_eq!(fields["types"]["parameters"], "object");
    let spec = json!({"id":"motion","kind":"quality","title":"Hold still","joint":"yes"});
    assert!(codes(&p.cli(&["save", "-"], Some(spec), 2)).contains("invalid"));

    let p = bridge();
    p.write(
        "design/focus.json",
        r#"{"parameters":{"load":{"value":15,"unit":"N"},"drift":{"value":30,"unit":"um"}}}"#,
    );
    p.save(
        "focus",
        "interface",
        "Focus allocation",
        json!({
            "uses":["read@1"],"read":{"path":"design/focus.json"}
        }),
    );
    p.save("drift","quality","Limit focus change",json!({
        "critical":true,"uses":["focus@1"],"verification":"measurement",
        "conditions":"During exposure at the specified clamp load","origin":"Focus allocation",
        "criterion":"Displacement must stay within the drift allocation",
        "reopen":"Recheck if the clamp or optics change",
        "assessment":{"without":"Loss of contrast","existing":"Stamp inspection cannot establish focus",
                      "simpler":"A passive guide would need the same check"}
    }));
    p.revise("bridge", json!({"uses":["face@1","drift@1"]}));
    p.revise("list",json!({"uses":["bridge@2"],"lines":[{"item":"rail@1","slot":"cross","role":"Hold the camera","design":"bridge@2"}]}));
    p.revise("stamp", json!({"subjects":["bridge@2"]}));
    p.save(
        "measure",
        "test",
        "Measure drift",
        json!({
            "mode":"measurement","conditions":"During exposure at the specified clamp load",
            "uses":["drift@1"],"method":"Measure maximum displacement"
        }),
    );
    p.write("design/reading.txt", "Maximum 26 um at 15 N");
    p.save("motion","evidence","Measure drift under load",json!({
        "test":"measure@1","subjects":["bridge@2"],"observed":"26 um",
        "conditions":"During exposure at the specified clamp load","outcome":"pass","sources":["design/reading.txt"]
    }));
    p.revise(
        "job",
        json!({"roots":["list@2"],"evidence":["stamp@2","motion@1"]}),
    );
    let context = p.ok(&["context", "drift", "--config", "job"]);
    assert_eq!(context["target"]["critical"], true);
    assert_eq!(context["interfaces"][0]["parameters"]["load"]["value"], 15);
    p.write(
        "design/focus.json",
        r#"{"parameters":{"load":{"value":25,"unit":"N"},"drift":{"value":30,"unit":"um"}}}"#,
    );
    let stale = p.fail(&["check", "--config", "job"], 1);
    assert!(
        strings(&stale["data"]["needs_review"]).is_superset(&BTreeSet::from([
            "focus@1", "drift@1", "bridge@2", "motion@1"
        ]))
    );
}

fn question(target: &str) -> Value {
    json!({"id":"load-case","kind":"challenge","title":"Could this bridge lose focus under load?",
        "target":target,"reason":"The stamp alone does not measure bending"})
}

fn objection<'a>(data: &'a Value, pin: &str) -> &'a Value {
    data["challenges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["pin"] == pin)
        .unwrap_or_else(|| panic!("Missing {pin} in {}", data["challenges"]))
}

#[test]
fn a_draft_objection_is_visible_and_a_reviewed_one_cannot_be_buried_by_a_draft_answer() {
    let p = bridge();
    let original = p.ok(&["release", "initial", "job@1"]);
    p.cli(&["save", "-"], Some(question("frame@1")), 0);
    for key in ["rail", "choose", "frame", "bridge"] {
        let d = p.ok(&["context", key, "--config", "job"]);
        let row = objection(&d, "load-case@1");
        assert_eq!(row["status"], "proposed");
        assert_eq!(row["blocking"], false);
        assert_eq!(row["selected"], "frame@1");
        assert_eq!(row["next"], json!(["history", "load-case@1"]));
    }
    let working = p.ok(&["check"]);
    assert_eq!(objection(&working, "load-case@1")["status"], "proposed");
    let found = p.ok(&["find", "bending", "--config", "job"]);
    assert_eq!(found["matches"][0]["key"], "load-case@1");
    assert_eq!(found["matches"][0]["challenge_in"], json!(["job@1"]));
    let before = p.ok(&["check", "--config", "job"]);
    assert!(!strings(&before["pins"]).contains("load-case@1"));
    assert_eq!(before["needs_review"], json!([]));
    p.ok(&["approve", "load-case@1", "--reviewed-by", "optics"]);
    let gate = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(codes(&gate), BTreeSet::from(["challenge"]));
    let data = &gate["data"];
    assert_eq!(objection(data, "load-case@1")["status"], "open");
    assert_eq!(data["matrix"], before["matrix"]);
    assert!(!strings(&data["needs_review"]).contains("stamp@1"));
    assert!(strings(&data["needs_review"]).is_superset(&BTreeSet::from(["choose@1", "frame@1"])));
    assert_eq!(p.ok(&["review", "job"])["challenges"], data["challenges"]);
    let draft = merge(
        p.edit("load-case"),
        json!({"answer":"Only the material identity is imposed","support":["stamp@1"]}),
    );
    p.cli(&["save", "-"], Some(draft), 0);
    let read = p.fail(&["context", "rail", "--config", "job"], 1);
    assert_eq!(codes(&read), BTreeSet::from(["challenge"]));
    assert_eq!(objection(&read["data"], "load-case@1")["blocking"], true);
    assert_eq!(objection(&read["data"], "load-case@2")["blocking"], false);
    assert!(
        codes(&p.fail(
            &["retire", "load-case@1", "--reason", "No longer needed"],
            2
        ))
        .contains("invalid")
    );
    assert!(codes(&p.fail(&["release", "unresolved", "job@1"], 1)).contains("challenge"));
    assert_eq!(p.ok(&["verify", "initial"]), original);
    assert_eq!(p.ok(&["show", "frame"])["pin"], "frame@1");
}

#[test]
fn an_answer_follows_the_exact_target_and_evidence_without_rewriting_a_release() {
    let p = bridge();
    p.review(question("choose@1"));
    let answer = merge(
        p.edit("load-case"),
        json!({"answer":"Only adopt the existing bridge for the unloaded setup","support":["stamp@1"]}),
    );
    p.cli(&["save", "-"], Some(answer), 0);
    p.ok(&["approve", "load-case@2", "--reviewed-by", "optics"]);
    let checked = p.ok(&["check", "--config", "job"]);
    let row = objection(&checked, "load-case@2");
    assert_eq!(row["status"], "resolved");
    assert_eq!(row["support"], json!(["stamp@1"]));
    assert!(codes(&p.fail(&["release", "early", "job@1"], 1)).contains("uncommitted"));
    p.commit("Answer for this selection only");
    let released = p.ok(&["release", "trial", "job@1"]);
    assert_eq!(
        released["challenges"]["load-case@2"]["digest"],
        p.ok(&["show", "load-case@2"])["digest"]
    );
    p.commit("Keep the recorded answer");
    p.write(
        "design/received.txt",
        "Observation corrected. Stamp unreadable",
    );
    let stale = p.fail(&["check", "--config", "job"], 1);
    assert!(codes(&stale).is_superset(&BTreeSet::from(["stale", "challenge"])));
    let reopened = objection(&stale["data"], "load-case@2");
    assert_eq!(reopened["status"], "reopened");
    assert_eq!(reopened["causes"][0]["code"], "support-uncredited");
    assert_eq!(reopened["causes"][0]["pin"], "stamp@1");
    assert_eq!(
        reopened["causes"][0]["next"],
        json!(["context", "stamp@1", "--config", "job@1"])
    );
    p.git(&["restore", "design/received.txt"]);
    p.revise("choose", json!({"reason":"Use the bridge with a clamp"}));
    p.revise("job", json!({"decisions":["choose@2"]}));
    let later = p.fail(&["context", "choose", "--config", "job"], 1);
    assert_eq!(codes(&later), BTreeSet::from(["challenge"]));
    let row = objection(&later["data"], "load-case@2");
    assert_eq!(row["causes"][0]["code"], "target-changed");
    assert_eq!(
        row["causes"][0]["next"],
        json!(["diff", "choose@1", "choose@2"])
    );
    assert_eq!(row["selected"], "choose@2");
    assert_eq!(p.ok(&["verify", "trial"]), released);
    let mut reopen = p.edit("load-case");
    let map = reopen.as_object_mut().unwrap();
    map.remove("answer");
    map.remove("support");
    map.remove("reason");
    assert!(codes(&p.cli(&["save", "-"], Some(reopen.clone()), 2)).contains("invalid"));
    p.review(merge(
        reopen,
        json!({"target":"choose@2","reason":"The new clamp load exceeds the studied case"}),
    ));
    let history = p.ok(&["history", "load-case"]);
    assert_eq!(history.as_array().unwrap().len(), 3);
    assert_eq!(history[2]["spec"]["target"], "choose@2");
    assert!(history[1]["spec"]["answer"].is_string());
}

#[test]
fn a_review_cannot_substitute_an_unrelated_pass_or_change_the_question() {
    let p = bridge();
    let mut q = question("frame@1");
    let e = p.review(q.clone());
    assert_eq!(e["inputs"]["frame@1"], p.ok(&["show", "frame"])["digest"]);
    q["base"] = json!("load-case@1");
    for change in [
        json!({"target":"read@1"}),
        json!({"title":"A different issue"}),
        json!({"answer":"Done"}),
        json!({"support":["stamp@1"]}),
        json!({"answer":"Done","support":["frame@1"]}),
        json!({"answer":"Done","support":[]}),
        json!({"uses":["read@1"]}),
        json!({"target":"load-case@1"}),
    ] {
        p.cli(&["save", "-"], Some(merge(q.clone(), change)), 2);
    }
    p.save("id","test","Only the machine claim",json!({
        "uses":["read@1"],"mode":"inspection","method":"Look at the marks","conditions":"Unloaded"
    }));
    p.save(
        "unrelated",
        "evidence",
        "We saw marks",
        json!({
            "test":"id@1","subjects":["bridge@1"],"outcome":"pass","observed":"Legible",
            "conditions":"Unloaded","sources":["design/received.txt"]
        }),
    );
    p.revise(
        "load-case",
        json!({"answer":"The check passed","support":["unrelated@1"]}),
    );
    let gate = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(
        objection(&gate["data"], "load-case@2")["causes"][0]["code"],
        "support-unselected"
    );
    assert_eq!(
        objection(&gate["data"], "load-case@2")["causes"][0]["next"],
        json!(["show", "job@1"])
    );
    p.revise("job", json!({"evidence":["stamp@1","unrelated@1"]}));
    let gate = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(codes(&gate), BTreeSet::from(["challenge"]));
    assert_eq!(
        objection(&gate["data"], "load-case@2")["causes"][0]["code"],
        "support-unrelated"
    );
    p.revise("load-case", json!({"support":["stamp@1"]}));
    p.ok(&["check", "--config", "job"]);
    p.draft(
        "new-issue",
        "challenge",
        "Is the alternative adequate?",
        json!({"target":"rib@1"}),
    );
    p.ok(&["retire", "new-issue@1", "--reason", "Duplicate draft"]);
    assert_eq!(
        p.ok(&["review", "job"])["challenges"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn find_a_challenge_by_its_question_and_follow_it_to_the_actual_subject() {
    let p = bridge();
    p.review(question("choose@1"));
    let brief = p.fail(&["context", "load-case@1", "--config", "job"], 1);
    let focus = &brief["data"];
    assert_eq!(focus["from_challenge"]["pin"], "load-case@1");
    assert_eq!(focus["target"]["pin"], "choose@1");
    assert_eq!(focus["checks"][0]["pin"], "stamp@1");
    assert_eq!(codes(&brief), BTreeSet::from(["challenge"]));
    p.revise(
        "choose",
        json!({"reason":"Require the same part in a new load case"}),
    );
    p.revise("job", json!({"decisions":["choose@2"]}));
    let later = p.fail(&["context", "load-case", "--config", "job"], 1);
    assert_eq!(later["data"]["target"]["pin"], "choose@2");
    assert_eq!(later["data"]["from_challenge"]["target"], "choose@1");
    p.draft(
        "new-issue",
        "challenge",
        "Does the other option fit?",
        json!({"target":"rib@1"}),
    );
    let found = p.ok(&["find", "new-issue", "--config", "job"]);
    assert_eq!(found["matches"][0]["other_option_in"], json!(["job@2"]));
    assert_eq!(found["matches"][0]["challenge_in"], json!([]));
}

#[test]
fn a_part_objection_requires_a_pass_that_depends_on_the_exact_purchase() {
    let p = bridge();
    p.review(merge(
        question("rail@1"),
        json!({"answer":"Use only the stamped extrusion","support":["stamp@1"]}),
    ));
    let gate = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(
        objection(&gate["data"], "load-case@1")["causes"][0]["code"],
        "support-unrelated"
    );
    p.revise("receive", json!({"uses":["read@1","frame@1","list@1"]}));
    p.revise("stamp", json!({"test":"receive@2"}));
    p.revise("job", json!({"evidence":["stamp@2"]}));
    p.revise("load-case", json!({"support":["stamp@2"]}));
    assert_eq!(
        objection(&p.ok(&["review", "job"]), "load-case@2")["status"],
        "resolved"
    );
    p.ok(&["check", "--config", "job"]);
}

#[test]
fn revising_a_proposal_to_rely_on_its_own_derived_constraint_needs_scrutiny() {
    let p = bridge();
    p.save(
        "plate",
        "constraint",
        "Mill one plate",
        json!({"uses":["face@1"]}),
    );
    p.revise("face", json!({"uses":["plate@1"]}));
    let work = p.fail(&["check"], 1);
    assert!(has_prompt(&work["data"], "circular-basis", "face@2"));
    assert!(!has_prompt(&work["data"], "circular-basis", "face@1"));
}

#[test]
fn a_removed_draft_question_stays_visible_when_no_resolution_was_recorded() {
    let p = bridge();
    let mut trial = p.edit("rib");
    trial["open"] = json!(["Does it clear the camera?", "Is the stock long enough?"]);
    p.cli(&["save", "-"], Some(trial), 0);
    let mut next = p.edit("rib");
    next["open"] = json!(["Does it clear the camera?"]);
    p.cli(&["save", "-"], Some(next), 0);
    let d = p.ok(&["check"]);
    assert!(has_prompt(&d, "question-removed", "rib@3"));
    let row = d["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["pin"] == "rib@3")
        .unwrap();
    assert_eq!(row["removed"], json!(["Is the stock long enough?"]));
    assert_eq!(row["next"], json!(["diff", "rib@2", "rib@3"]));
}

#[test]
fn an_equivalent_quote_keeps_the_review_in_scope_but_a_different_part_does_not() {
    let p = bridge();
    p.revise("rail", json!({"unit_cost":"29"}));
    p.review(question("rail@2"));
    let held = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(codes(&held), BTreeSet::from(["challenge"]));
    let row = objection(&held["data"], "load-case@1");
    assert_eq!(row["selected"], "rail@1");
    assert_eq!(row["causes"], json!([]));
    let other = bridge();
    other.cli(
        &["save", "-"],
        Some(merge(other.edit("rail"), json!({"sku":"Other"}))),
        0,
    );
    other.review(question("rail@2"));
    assert_eq!(
        other.ok(&["check", "--config", "job"])["challenges"],
        json!([])
    );
}

#[test]
fn independent_checks_can_answer_the_same_question_for_distinct_selections() {
    let p = bridge();
    p.write("design/second.txt", "Alloy Q");
    p.save(
        "second",
        "evidence",
        "Stamp on second fixture",
        json!({
            "test":"receive@1","subjects":["bridge@1"],"outcome":"pass","observed":"Also marked Q",
            "conditions":"Unloaded","sources":["design/second.txt"]
        }),
    );
    p.save(
        "lab",
        "configuration",
        "Lab copy",
        json!({
            "roots":["list@1"],"evidence":["second@1"],"decisions":["choose@1"]
        }),
    );
    p.review(merge(
        question("frame@1"),
        json!({"answer":"Identify the alloy on each fixture","support":["stamp@1","second@1"]}),
    ));
    for cfg in ["job", "lab"] {
        // A conjunctive answer cannot lose half its evidence silently.
        assert_eq!(
            codes(&p.fail(&["check", "--config", cfg], 1)),
            BTreeSet::from(["challenge"])
        );
    }
    for change in [
        json!({"support_mode":"one"}),
        json!({"support_mode":true}),
        json!({"support_mode":"any","support":[]}),
    ] {
        p.cli(&["save", "-"], Some(merge(p.edit("load-case"), change)), 2);
    }
    p.revise("load-case", json!({"support_mode":"any"}));
    p.commit("Each fixture has its own complete inspection");
    for (cfg, used) in [("job@1", "stamp@1"), ("lab@1", "second@1")] {
        let checked = p.ok(&["check", "--config", cfg]);
        let row = objection(&checked, "load-case@2");
        assert_eq!(row["status"], "resolved");
        assert_eq!(row["applied_support"], json!([used]));
        assert_eq!(row["support"], json!(["stamp@1", "second@1"]));
        let name = cfg.split('@').next().unwrap();
        let released = p.ok(&["release", name, cfg]);
        assert_eq!(
            released["challenges"]["load-case@2"]["support"],
            json!([used])
        );
        assert_eq!(p.ok(&["verify", name]), released);
    }
    p.write("design/second.txt", "Stamp unclear");
    let reopened = p.fail(&["check", "--config", "lab"], 1);
    assert_eq!(
        objection(&reopened["data"], "load-case@2")["status"],
        "reopened"
    );
    p.ok(&["check", "--config", "job"]);
    p.git(&["restore", "design/second.txt"]);
    p.revise("second", json!({"observed":"Repeated"}));
    p.revise("lab", json!({"evidence":["second@2"]}));
    let later = p.fail(&["check", "--config", "lab"], 1);
    assert_eq!(codes(&later), BTreeSet::from(["challenge"]));
    assert!(
        objection(&later["data"], "load-case@2")["causes"]
            .to_string()
            .contains("support-unselected")
    );
    p.ok(&["verify", "lab"]);
}

#[test]
fn an_interface_without_a_matrix_row_can_be_challenged_as_a_design_input() {
    let p = bridge();
    p.save(
        "load",
        "interface",
        "Alignment allowance",
        json!({
            "uses":["read@1"],"parameters":{"offset":{"value":15,"unit":"um"}}
        }),
    );
    p.revise("bridge", json!({"uses":["face@1","load@1"]}));
    p.revise("receive", json!({"uses":["read@1","frame@1","load@1"]}));
    p.revise("stamp", json!({"test":"receive@2","subjects":["bridge@2"]}));
    p.revise("list",json!({"uses":["bridge@2"],"lines":[{"item":"rail@1","slot":"cross","role":"Hold the camera","design":"bridge@2"}]}));
    p.revise("job", json!({"roots":["list@2"],"evidence":["stamp@2"]}));
    p.review(merge(
        question("load@1"),
        json!({"answer":"Offset is specified by the incoming gauge","support":["stamp@2"]}),
    ));
    let row = p.ok(&["check", "--config", "job"]);
    assert_eq!(objection(&row, "load-case@1")["status"], "resolved");
}

#[test]
fn rejected_options_retain_their_objections_without_qualifying_or_blocking_the_chosen_one() {
    let p = bridge();
    p.review(question("rib@1"));
    let gate = p.ok(&["check", "--config", "job"]);
    let row = objection(&gate, "load-case@1");
    assert_eq!(row["status"], "outside-selection");
    assert_eq!(row["option"], "rib@1");
    assert_eq!(row["via"], json!(["choose@1"]));
    assert_eq!(row["blocking"], false);
    assert!(row.get("selected").is_none());
    assert_eq!(
        objection(
            &p.ok(&["context", "choose", "--config", "job"]),
            "load-case@1"
        ),
        row
    );
    let alternative = p.fail(&["context", "load-case", "--config", "job"], 1);
    assert_eq!(codes(&alternative), BTreeSet::from(["outside-selection"]));
    assert_eq!(alternative["data"]["target"]["pin"], "rib@1");
    assert_eq!(objection(&alternative["data"], "load-case@1"), row);
    p.commit("Leave the alternative open");
    assert!(
        p.ok(&["release", "selected", "job@1"])
            .get("challenges")
            .is_none()
    );
    p.revise("choose", json!({"choice":"rib@1"}));
    p.revise("job", json!({"decisions":["choose@2"]}));
    let later = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(objection(&later["data"], "load-case@1")["blocking"], true);
}

#[test]
fn joint_limits_with_one_contributor_and_removed_checks_need_a_review() {
    let p = two_modules(json!({"joint":true}));
    p.revise("kit", json!({"roots":["arm@1"],"evidence":["weigh-arm@1"]}));
    let gate = p.ok(&["check", "--config", "kit"]);
    assert!(has_prompt(&gate, "joint-scope", "carry@1"));
    assert!(!has_prompt(
        &p.ok(&["review", "kit@1"]),
        "joint-scope",
        "carry@1"
    ));
    p.revise("carry", json!({"joint":false,"critical":true}));
    let work = p.fail(&["check"], 1)["data"].take();
    assert!(has_prompt(&work, "weaker-check", "carry@2"));
    p.revise("carry", json!({"critical":false}));
    let work = p.fail(&["check"], 1)["data"].take();
    assert!(has_prompt(&work, "weaker-check", "carry@3"));
}

#[test]
fn a_current_inspection_of_the_exact_purchase_can_answer_without_a_matrix_row() {
    let p = bridge();
    p.write("design/section.txt", "Section mark Q1");
    p.save("section","test","Inspect the section",json!({
        "uses":["rail@1","list@1"],"mode":"inspection","method":"Check the catalog number against the bill","conditions":"On receipt"
    }));
    p.save("checked","evidence","Section matches the bill",json!({
        "test":"section@1","subjects":["bridge@1"],"outcome":"pass","observed":"Section mark Q1","conditions":"On receipt","sources":["design/section.txt"]
    }));
    p.revise("job", json!({"evidence":["stamp@1","checked@1"]}));
    for (id, target) in [("purchase", "rail@1"), ("bill", "list@1")] {
        p.save(
            id,
            "challenge",
            "Does the section match the order?",
            json!({
                "target":target,"answer":"The section mark matches the bill","support":["checked@1"]
            }),
        );
    }
    let good = p.ok(&["check", "--config", "job"]);
    assert!(!good["matrix"].to_string().contains("checked@1"));
    for id in ["purchase@1", "bill@1"] {
        assert_eq!(objection(&good, id)["status"], "resolved");
    }
    p.commit("Check the purchase independently");
    let saved = p.ok(&["release", "checked", "job@2"]);
    p.write("design/section.txt", "Wrong mark");
    let stale = p.fail(&["check", "--config", "job"], 1);
    assert!(codes(&stale).is_superset(&BTreeSet::from(["stale", "challenge"])));
    assert_eq!(
        objection(&stale["data"], "purchase@1")["causes"][0]["code"],
        "support-uncredited"
    );
    p.revise("checked", json!({"outcome":"fail","observed":"Wrong mark"}));
    p.revise("job", json!({"evidence":["stamp@1","checked@2"]}));
    p.revise("purchase", json!({"support":["checked@2"]}));
    let failed = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(
        objection(&failed["data"], "purchase@2")["status"],
        "reopened"
    );
    assert_eq!(
        objection(&failed["data"], "bill@1")["causes"][0]["code"],
        "support-unselected"
    );
    assert_eq!(p.ok(&["verify", "checked"]), saved);
}

#[test]
fn a_schematic_calculation_needs_an_explicit_board_check_to_answer_for_the_layout() {
    let p = examples::bench();
    p.draft("routing","challenge","Does routing preserve the gain?",json!({
        "target":"board@1","answer":"The divider limits include track resistance","support":["ratio-run@1"]
    }));
    let args = ["approve", "routing@1", "--reviewed-by", "Lab"];
    let preview = p.ok(&[&args[..], &["--dry-run"]].concat());
    assert!(has_prompt(&preview, "answer-scope", "routing@1"));
    let next = &preview["prompts"][0]["next"];
    assert_eq!(next, &json!(["find", "routing@1"]));
    assert_eq!(
        p.ok(&["find", "routing@1"])["matches"][0]["challenge_in"],
        json!(["kit@1"])
    );
    let check = p.ok(&["check", "--config", "kit"]);
    let draft = objection(&check, "routing@1");
    assert_eq!(draft["status"], "proposed");
    let cause = &draft["causes"][0];
    assert_eq!(cause["code"], "support-unrelated");
    assert_eq!(cause["next"], json!(["show", "ratio@1"]));
    assert!(cause["message"].as_str().unwrap().contains("board@1"));
    assert!(cause["message"].as_str().unwrap().contains("layout"));
    assert_eq!(p.ok(&args), preview);
    let gate = p.fail(&["check", "--config", "kit"], 1);
    assert_eq!(gate["diagnostics"][0]["causes"][0], *cause);
    p.revise(
        "ratio",
        json!({"uses":["sample@1","board@1"],"method":"Include trace resistance from the layout"}),
    );
    p.revise(
        "ratio-run",
        json!({"test":"ratio@2","observed":"Within limits including trace resistance"}),
    );
    p.revise("kit", json!({"evidence":["fit-run@1","ratio-run@2"]}));
    p.revise("routing", json!({"support":["ratio-run@2"]}));
    let gate = p.ok(&["check", "--config", "kit"]);
    assert_eq!(objection(&gate, "routing@2")["status"], "resolved");
}

#[test]
fn an_explicitly_checked_assembly_can_answer_a_question_on_its_own_integration() {
    let p = examples::bench();
    p.write("checks/display.txt", "0.5 with the lid installed");
    p.save("installed","test","Inspect the assembled reader",json!({
        "uses":["sample@1","device@1"],"mode":"calculation","method":"Compute the reading at the installed gain","conditions":"Assembled"
    }));
    p.save("assembled","evidence","Installed gain",json!({
        "test":"installed@1","subjects":["device@1"],"outcome":"pass","observed":"0.5","conditions":"Assembled","sources":["checks/display.txt"]
    }));
    p.revise(
        "kit",
        json!({"evidence":["fit-run@1","ratio-run@1","assembled@1"]}),
    );
    p.save("integration","challenge","Does the assembled reader keep its gain?",json!({
        "target":"device@1","answer":"Nominal gain is unchanged in the assembly calculation","support":["assembled@1"]
    }));
    let check = p.ok(&["check", "--config", "kit"]);
    assert_eq!(objection(&check, "integration@1")["status"], "resolved");
}

#[test]
fn an_intermediate_draft_or_clarification_cannot_hide_a_dropped_check() {
    let p = two_modules(json!({"joint":true,"critical":true}));
    let mut trial = p.edit("carry");
    trial["joint"] = json!(false);
    trial["critical"] = json!(false);
    trial["open"] = json!(["Which attachments count?"]);
    p.cli(&["save", "-"], Some(trial), 0);
    let mut later = p.edit("carry");
    later.as_object_mut().unwrap().remove("open");
    p.cli(&["save", "-"], Some(later), 0);
    p.ok(&[
        "retire",
        "carry@2",
        "--reason",
        "Superseded by the new draft",
    ]);
    let last = merge(
        p.edit("carry"),
        json!({"conditions":"On the rail","reason":"Name the location"}),
    );
    p.cli(&["save", "-"], Some(last), 0);
    let preview = p.ok(&[
        "approve",
        "carry@4",
        "--reviewed-by",
        "Fixtures",
        "--dry-run",
    ]);
    assert!(has_prompt(&preview, "weaker-check", "carry@4"));
    assert!(has_prompt(&preview, "question-removed", "carry@4"));
    assert_eq!(preview["next"], json!(["check"]));
    assert_eq!(
        p.ok(&["approve", "carry@4", "--reviewed-by", "Fixtures"]),
        preview
    );
    let replacement = merge(p.edit("carry"), json!({"title":"Carry the tool"}));
    p.cli(
        &[
            "save",
            "-",
            "--reviewed-by",
            "Fixtures",
            "--clarification",
            "Use the product name",
        ],
        Some(replacement),
        0,
    );
    let review = p.fail(&["check"], 1);
    let prompts = review["data"]["prompts"].as_array().unwrap();
    let for_pin = |code: &str| {
        let matches = prompts
            .iter()
            .filter(|r| r["pin"] == "carry@5" && r["code"] == code)
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1, "{prompts:?}");
        matches[0]
    };
    assert_eq!(
        for_pin("weaker-check")["removed"],
        json!(["critical", "joint"])
    );
    assert_eq!(
        for_pin("weaker-check")["next"],
        json!(["diff", "carry@1", "carry@5"])
    );
    assert_eq!(
        for_pin("question-removed")["next"],
        json!(["diff", "carry@2", "carry@5"])
    );
    let reasoned = merge(
        p.edit("carry"),
        json!({"reason":"Use the documented handling setup"}),
    );
    p.cli(&["save", "-"], Some(reasoned), 0);
    let reviewed = p.fail(&["check"], 1);
    assert!(!has_prompt(&reviewed["data"], "weaker-check", "carry@6"));
    assert!(!has_prompt(
        &reviewed["data"],
        "question-removed",
        "carry@6"
    ));
}

#[test]
fn replacing_a_disputed_purchase_exposes_the_question_at_the_transition() {
    let p = bridge();
    p.review(question("rail@1"));
    let held = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(objection(&held["data"], "load-case@1")["status"], "open");
    p.save(
        "spare",
        "part",
        "Alternate stock",
        json!({"sku":"Q1","origin":"Tool store","unit_cost":"18","currency":"EUR"}),
    );
    p.revise("list",json!({"lines":[{"item":"spare@1","slot":"cross","role":"Hold the camera","design":"bridge@1"}]}));
    let trial = merge(p.edit("job"), json!({"roots":["list@2"]}));
    p.cli(&["save", "-"], Some(trial), 0);
    let preview = p.ok(&["approve", "job@2", "--reviewed-by", "Lab", "--dry-run"]);
    assert!(has_prompt(&preview, "prior-questions", "job@2"));
    assert_eq!(preview["next"], json!(["check", "--config", "job@2"]));
    let prompt = &preview["prompts"][0];
    assert_eq!(prompt["challenges"], json!(["load-case@1"]));
    assert_eq!(prompt["next"], json!(["check", "--config", "job@2"]));
    p.revise("job", json!({"title":"Cabinet camera"}));
    let gate = p.ok(&["check", "--config", "job"]);
    let row = objection(&gate, "load-case@1");
    assert_eq!(row["status"], "previous-selection");
    assert_eq!(row["previous_selection"], "job@1");
    assert_eq!(row["previous_target"], "rail@1");
    assert_eq!(row["possible_replacements"], json!(["spare@1"]));
    let spare = p.ok(&["context", "spare", "--config", "job"]);
    assert_eq!(objection(&spare, "load-case@1"), row);
    assert_eq!(row["blocking"], false);
    assert!(row.get("selected").is_none());
    assert_eq!(
        row["next"],
        json!(["context", "load-case@1", "--config", "job@1"])
    );
    assert_eq!(objection(&p.ok(&["review", "job"]), "load-case@1"), row);
    let work = p.ok(&["work", "--config", "job"]);
    assert!(
        work["questions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["pin"] == "load-case@1" && r["status"] == "previous-selection")
    );
    let find = p.ok(&["find", "load-case", "--config", "job"]);
    let found = &find["matches"][0];
    assert_eq!(found["challenge_in"], json!([]));
    assert_eq!(found["previous_selection"], json!(["job@1"]));
    assert_eq!(
        objection(&p.ok(&["context", "job", "--config", "job"]), "load-case@1"),
        row
    );
    let outside = p.fail(&["context", "load-case", "--config", "job"], 1);
    assert_eq!(codes(&outside), BTreeSet::from(["outside-selection"]));
    assert_eq!(outside["data"]["target"]["pin"], "rail@1");
    assert_eq!(objection(&outside["data"], "load-case@1"), row);
    p.ok(&[
        "retire",
        "job@1",
        "--reason",
        "The alternate replaces the first purchase",
    ]);
    assert_eq!(objection(&p.ok(&["review", "job"]), "load-case@1"), row);
    p.commit("Use the alternate purchase");
    let manifest = p.ok(&["release", "spare", "job@3"]);
    assert!(manifest.get("challenges").is_none());
    // The slot and possible replacement remain the same after a title edit.
    p.revise("job", json!({"title":"Cabinet camera with spare"}));
    assert_eq!(objection(&p.ok(&["review", "job"]), "load-case@1"), row);
    p.revise("list",json!({"lines":[{"item":"spare@1","slot":"frame","role":"Hold the camera","design":"bridge@1"}]}));
    p.revise("job", json!({"roots":["list@3"]}));
    assert_eq!(p.ok(&["review", "job"])["challenges"], json!([]));
    assert_eq!(p.ok(&["verify", "spare"]), manifest);
}

#[test]
fn a_new_design_id_on_the_same_source_carries_a_review_lead_without_inheriting_credit() {
    let p = bridge();
    p.review(merge(
        question("bridge@1"),
        json!({"answer":"Only cover the unloaded fixture","support":["stamp@1"]}),
    ));
    p.save(
        "beam",
        "mechanical",
        "Replacement beam",
        json!({
            "uses":["face@1"],"sources":["design/bridge.txt"]
        }),
    );
    p.revise("stamp", json!({"subjects":["beam@1"]}));
    p.revise("list",json!({"uses":["beam@1"],"lines":[{"item":"rail@1","slot":"cross","role":"Hold the camera","design":"beam@1"}]}));
    p.revise("job", json!({"roots":["list@2"],"evidence":["stamp@2"]}));
    let brief = p.ok(&["context", "beam", "--config", "job"]);
    let prior = objection(&brief, "load-case@1");
    assert_eq!(prior["status"], "previous-selection");
    assert_eq!(prior["possible_replacements"], json!(["beam@1"]));
    assert_eq!(prior["previous_target"], "bridge@1");
    assert!(prior.get("applied_support").is_none());
    // A later review of another input must not bury the drawing match.
    p.revise(
        "stamp",
        json!({"observed":"Identified the stamping on the beam"}),
    );
    p.revise("job", json!({"evidence":["stamp@3"]}));
    let later = p.ok(&["context", "beam", "--config", "job"]);
    assert_eq!(objection(&later, "load-case@1"), prior);
    assert_eq!(
        p.ok(&["find", "load-case", "--config", "job"])["matches"][0]["previous_selection"],
        json!(["job@1"])
    );
    let work = p.ok(&["work", "--config", "job"]);
    assert!(
        work["questions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["pin"] == "load-case@1" && r["possible_replacements"] == json!(["beam@1"]))
    );

    // Keep the link visible, but do not prompt again for an unchanged candidate.
    let title = merge(p.edit("job"), json!({"title":"Cabinet camera"}));
    p.cli(&["save", "-"], Some(title), 0);
    let preview = |pin: &str| p.ok(&["approve", pin, "--reviewed-by", "Lab", "--dry-run"]);
    assert!(!has_prompt(&preview("job@4"), "prior-questions", "job@4"));
    p.write("design/bridge.txt", "Span of 170 mm. Alloy Q.");
    p.revise("beam", json!({}));
    p.revise("stamp", json!({"subjects":["beam@2"]}));
    p.revise("list",json!({"uses":["beam@2"],"lines":[{"item":"rail@1","slot":"cross","role":"Hold the camera","design":"beam@2"}]}));
    let edit = merge(
        p.edit("job"),
        json!({"roots":["list@3"],"evidence":["stamp@4"]}),
    );
    p.cli(&["save", "-"], Some(edit), 0);
    assert!(has_prompt(&preview("job@5"), "prior-questions", "job@5"));
}

#[test]
fn testing_the_frame_does_not_inspect_the_member_or_its_nested_bill() {
    let p = bridge();
    p.save("seat","function","Fit the cabinet",json!({
        "uses":["read@1"],"origin":"Cabinet drawing","criterion":"The frame seats","conditions":"Unloaded",
        "verification":"inspection"
    }));
    p.save(
        "rig",
        "assembly",
        "Complete frame",
        json!({"uses":["bridge@1","seat@1"]}),
    );
    p.save(
        "outer",
        "bom",
        "Frame kit",
        json!({"uses":["rig@1"],"lines":[{"item":"list@1","slot":"head"}]}),
    );
    p.write("design/cabinet.txt", "The frame seats.");
    p.save("insert","test","Inspect the installed frame",json!({
        "uses":["seat@1","outer@1"],"mode":"inspection","method":"Insert the frame","conditions":"Unloaded"
    }));
    p.save(
        "inserted",
        "evidence",
        "Seats",
        json!({
            "test":"insert@1","subjects":["rig@1"],"outcome":"pass","observed":"Frame seats",
            "conditions":"Unloaded","sources":["design/cabinet.txt"]
        }),
    );
    p.revise(
        "job",
        json!({"roots":["outer@1"],"evidence":["stamp@1","inserted@1"]}),
    );
    p.ok(&["check", "--config", "job"]);
    for (id, target) in [
        ("choice", "choose@1"),
        ("proposal", "face@1"),
        ("purchase", "rail@1"),
        ("bill", "list@1"),
        ("unit", "rig@1"),
    ] {
        p.save(
            id,
            "challenge",
            "Does the inspection cover this claim?",
            json!({
                "target":target,"answer":"The frame seats","support":["inserted@1"]
            }),
        );
    }
    let gate = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(codes(&gate), BTreeSet::from(["challenge"]));
    for pin in ["choice@1", "proposal@1", "purchase@1", "bill@1"] {
        let causes = &objection(&gate["data"], pin)["causes"];
        assert_eq!(causes.as_array().unwrap().len(), 1);
        assert_eq!(causes[0]["code"], "support-unrelated");
        assert_eq!(causes[0]["pin"], "inserted@1");
        assert_eq!(causes[0]["next"], json!(["show", "insert@1"]));
    }
    assert_eq!(objection(&gate["data"], "unit@1")["status"], "resolved");
}

#[test]
fn a_directly_tested_design_can_implement_a_requirement_through_a_derived_limit() {
    let p = bridge();
    p.save("focus","test","Inspect the camera",json!({
        "uses":["read@1"],"mode":"inspection","method":"Look at the marks","conditions":"During exposure"
    }));
    p.write("design/focus.txt", "Marks legible.");
    p.save(
        "marks",
        "evidence",
        "Inspected the bridge",
        json!({
            "test":"focus@1","subjects":["bridge@1"],"outcome":"pass","observed":"Marks legible",
            "conditions":"During exposure","sources":["design/focus.txt"]
        }),
    );
    p.revise("job", json!({"evidence":["stamp@1","marks@1"]}));
    p.review(merge(
        question("bridge@1"),
        json!({"answer":"Marks were legible on this setup","support":["marks@1"]}),
    ));
    let checked = p.ok(&["check", "--config", "job"]);
    assert_eq!(
        objection(&checked, "load-case@1")["applied_support"],
        json!(["marks@1"])
    );
    // The same top-level need can have several derived branches. Naming
    // only the assembly does not establish which member the test checked.
    p.save(
        "rig",
        "assembly",
        "Complete camera",
        json!({"uses":["bridge@1"]}),
    );
    p.revise("marks", json!({"subjects":["rig@1"]}));
    p.revise(
        "job",
        json!({"roots":["list@1","rig@1"],"evidence":["stamp@1","marks@2"]}),
    );
    p.revise("load-case", json!({"support":["marks@2"]}));
    let gate = p.fail(&["check", "--config", "job"], 1);
    assert_eq!(codes(&gate), BTreeSet::from(["challenge"]));
    assert_eq!(
        objection(&gate["data"], "load-case@2")["causes"][0]["code"],
        "support-unrelated"
    );
}

#[test]
fn a_new_contributor_to_a_joint_limit_points_to_the_existing_combined_check() {
    let p = two_modules(json!({"joint":true}));
    p.git(&["init", "-q"]);
    p.write("design/combined.txt", "107 g");
    p.save(
        "weighed",
        "evidence",
        "Check the assembled unit",
        json!({
            "test":"weigh@1","subjects":["arm@1","base@1"],"outcome":"fail",
            "observed":"107 g","conditions":"Ready for use","sources":["design/combined.txt"]
        }),
    );
    p.revise("kit", json!({"evidence":["weighed@1"]}));
    let common = p.commit("Keep the first combined result");
    p.git(&["switch", "-c", "clip"]);
    p.draft(
        "clip",
        "mechanical",
        "New clip",
        json!({"uses":["carry@1"]}),
    );
    p.commit("Propose the clip");
    p.git(&["switch", "-c", "lighter", &common]);
    p.cli(
        &["save", "-"],
        Some(merge(p.edit("arm"), json!({"title":"Shorter arm"}))),
        0,
    );
    let work = p.ok(&["work", "--config", "kit", "--with", "clip"]);
    let link = &work["comparisons"][0];
    assert_eq!(link["relation"], "combined-check");
    assert_eq!(
        link["repeat_together"],
        json!([{"pin":"weighed@1","subjects":["arm@1","base@1"],"test":"weigh@1"}])
    );
    assert_eq!(work["sides"][1]["unmapped"], json!(["clip"]));
}
