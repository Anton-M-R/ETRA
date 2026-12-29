use crate::support::*;
use std::os::unix::fs::symlink;

#[test]
fn relative_save_reads_the_callers_file_and_targets_the_requested_project() {
    let p = Project::new();
    p.init();
    let caller = p.root.parent().unwrap();
    let spec = json!({"id":"view","kind":"need","title":"Read the dial","base":null});
    fs::write(caller.join("need.json"), spec.to_string()).unwrap();
    assert_eq!(p.ok(&["save", "need.json"])["pin"], "view@1");
    assert!(p.root.join(".engtrace").is_dir());
    assert!(!caller.join(".engtrace").exists());
    assert_eq!(p.ok(&["show", "view"])["spec"]["title"], "Read the dial");
}

#[test]
fn existing_tree_starts_uncovered_and_stays_intact() {
    let p = Project::new();
    let native = p.write("design/frame.step", "existing geometry");
    p.write("notes/ideas.txt", "try a spring");
    p.init();
    p.fail(&["init", "--name", "Other", "--control", "notes/**"], 2);
    let r = p.fail(&["check"], 1);
    assert_eq!(codes(&r), BTreeSet::from(["empty", "uncovered"]));
    assert_eq!(r["data"]["uncovered"], json!(["design/frame.step"]));
    assert_eq!(fs::read_to_string(native).unwrap(), "existing geometry");
    assert_eq!(p.ok(&["list"]), json!([]));
}

#[test]
fn two_writers_cannot_reuse_a_revision() {
    let p = Project::new();
    p.init();
    let need = json!({"id":"view","kind":"need","title":"Read the dial"});
    let first = p.cli(&["save", "-"], Some(need.clone()), 0);
    assert_eq!(first["data"]["pin"], "view@1");
    assert_eq!(first["data"]["state"], "draft");
    let mut edit = p.edit("view");
    assert_eq!(edit, merge(need.clone(), json!({"base":"view@1"})));
    edit["title"] = json!("Read the dial from the aisle");
    p.cli(&["save", "-"], Some(edit.clone()), 0);
    let failed = p.cli(&["save", "-"], Some(edit), 2);
    assert_eq!(codes(&failed), BTreeSet::from(["conflict"]));
    assert_eq!(p.ok(&["show", "view@1"])["spec"], need);
    assert_eq!(p.ok(&["show", "view"])["pin"], "view@2");
}

#[test]
fn invalid_input_is_a_structured_error_without_writes() {
    let p = Project::new();
    p.init();
    for spec in [
        json!({"id":"../away"}),
        json!({"id":"x","kind":"other","title":"x"}),
        json!({"id":"x","kind":"need","title":"x","sorces":[]}),
    ] {
        p.cli(&["save", "-"], Some(spec), 2);
    }
    assert_eq!(p.ok(&["list"]), json!([]));
}

fn frame() -> (Project, PathBuf) {
    let p = Project::new();
    p.init();
    let drawing = p.write("design/frame.step", "revision one");
    p.draft(
        "space",
        "need",
        "Fit inside the tray",
        json!({"sources":["design/frame.step"]}),
    );
    (p, drawing)
}

#[test]
fn outside_edits_deletes_and_new_files() {
    let (p, drawing) = frame();
    p.write("scratch/notes", "unrelated");
    assert_eq!(p.ok(&["check"])["uncovered"], json!([]));
    fs::write(&drawing, "revision two").unwrap();
    p.write("design/new.kicad_sch", "new work");
    assert_eq!(
        codes(&p.fail(&["check"], 1)),
        BTreeSet::from(["changed", "uncovered"])
    );
    fs::remove_file(drawing).unwrap();
    assert!(codes(&p.fail(&["check"], 1)).contains("missing"));
}

#[test]
fn a_missing_root_identifies_the_project_the_agent_tried_to_open() {
    let mut p = Project::new();
    p.root.push("absent-reader");
    let response = p.fail(&["check"], 2);
    assert!(codes(&response).contains("io"));
    let message = response["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("absent-reader") && message.contains("--root"));
}

#[test]
fn duplicate_keys_and_symlinks_are_rejected() {
    let (p, drawing) = frame();
    let bad = p.write(
        "bad.json",
        r#"{"id":"item","id":"other","kind":"need","title":"A"}"#,
    );
    p.fail(&["save", bad.to_str().unwrap()], 2);
    symlink(drawing, p.root.join("link")).unwrap();
    let r = p.cli(
        &["save", "-"],
        Some(json!({"id":"b","kind":"need","title":"Fit inside the tray","sources":["link"]})),
        2,
    );
    assert!(codes(&r).contains("symlink"));
}

#[test]
fn direct_modification_and_disappearing_history() {
    let (p, _) = frame();
    let spec = merge(p.edit("space"), json!({"title":"Fit flush"}));
    p.cli(&["save", "-"], Some(spec), 0);
    let old = p.root.join(".engtrace/records/space/000000001.json");
    fs::write(
        &old,
        fs::read_to_string(&old).unwrap().replace("tray", "tray2"),
    )
    .unwrap();
    assert!(codes(&p.fail(&["check"], 2)).contains("modified"));
    fs::remove_file(old).unwrap();
    assert!(codes(&p.fail(&["check"], 2)).contains("modified"));
}

fn baseline() -> (Project, String) {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.draft("view", "need", "Read the dial", json!({}));
    let base = p.commit("Save design inputs");
    (p, base)
}

#[test]
fn base_catches_removed_history_even_after_commit() {
    let (p, base) = baseline();
    fs::remove_file(p.root.join(".engtrace/records/view/000000001.json")).unwrap();
    p.draft("space", "need", "Fit the tray", json!({}));
    p.commit("Remove view");
    assert!(codes(&p.fail(&["check", "--base", &base], 1)).contains("history"));
    p.fail(&["check", "--base", "missing-ref"], 2);
}

#[test]
fn base_catches_weaker_coverage_but_allows_appending_a_revision() {
    let (p, base) = baseline();
    let edit = merge(p.edit("view"), json!({"title":"Read it"}));
    p.cli(&["save", "-"], Some(edit), 0);
    p.ok(&["check", "--base", &base]);
    let project = p.root.join(".engtrace/project.json");
    fs::write(
        &project,
        fs::read_to_string(&project)
            .unwrap()
            .replace("design/**", "narrow/**"),
    )
    .unwrap();
    assert!(codes(&p.fail(&["check", "--base", &base], 1)).contains("policy"));
}

fn hinge() -> Project {
    let p = Project::new();
    p.init();
    p.save(
        "view",
        "need",
        "Read the dial",
        json!({
        "criterion":"Visible at one metre","origin":"Operator brief","conditions":"Indoor light"}),
    );
    p.save(
        "adjust",
        "function",
        "Set tilt",
        json!({"uses":["view@1"],"criterion":"Can lock by hand",
        "origin":"Operator brief","conditions":"Gloved use"}),
    );
    p.write("design/joint.json", r#"{"pitch": 30}"#);
    p.save(
        "hinge",
        "interface",
        "Pivot spacing",
        json!({"uses":["adjust@1"],
        "sources":["design/joint.json"],"reason":"Both sides must align"}),
    );
    for id in ["plate", "fork"] {
        let path = format!("design/{id}.py");
        p.write(&path, "# Solid generator");
        p.save(
            id,
            "mechanical",
            &format!("Machine the {id}"),
            json!({"uses":["hinge@1"],
            "sources":[path],"goal":"Minimize overhang","constraints":["Leave travel"]}),
        );
    }
    p.save(
        "paint",
        "preference",
        "Use matte finish",
        json!({"uses":["view@1"]}),
    );
    p
}

#[test]
fn follow_a_reason_and_shared_consumers() {
    let p = hinge();
    let why = p.ok(&["why", "fork"]);
    assert_eq!(
        nodes(&why),
        BTreeSet::from(["fork@1", "hinge@1", "adjust@1", "view@1"])
    );
    assert!(
        why["edges"]
            .as_array()
            .unwrap()
            .contains(&json!({"from":"fork@1","relation":"uses","to":"hinge@1"}))
    );
    let impact = p.ok(&["impact", "design/joint.json"]);
    assert_eq!(
        nodes(&impact),
        BTreeSet::from(["hinge@1", "fork@1", "plate@1"])
    );
    p.write("design/joint.json", r#"{"pitch": 32}"#);
    assert_eq!(
        p.fail(&["check"], 1)["data"]["needs_review"],
        json!(["fork@1", "hinge@1", "plate@1"])
    );
}

#[test]
fn reviewed_revision_invalidates_both_consumers_and_explains_changes() {
    let p = hinge();
    let edit = merge(p.edit("hinge"), json!({"reason":"Allow clearance"}));
    p.cli(&["save", "-"], Some(edit), 0);
    p.ok(&["check"]);
    p.revise("hinge", json!({}));
    let report = p.fail(&["check"], 1);
    assert!(codes(&report).contains("outdated"));
    assert_eq!(report["data"]["needs_review"], json!(["fork@1", "plate@1"]));
    let history = p.ok(&["history", "hinge"]);
    let states: Vec<_> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["state"])
        .collect();
    assert_eq!(states, ["reviewed", "draft", "reviewed"]);
    assert_eq!(
        p.ok(&["diff", "hinge@1", "hinge@3"])["reason"]["after"],
        "Allow clearance"
    );
    assert!(nodes(&p.ok(&["impact", "hinge"])).contains("fork@1"));
}

#[test]
fn orphan_draft_can_be_saved_but_never_passes_check() {
    let p = hinge();
    p.draft("r8", "position", "Sense motion", json!({}));
    assert!(codes(&p.fail(&["check"], 1)).contains("orphan"));
    for input in ["view", "no@1"] {
        p.cli(
            &["save", "-"],
            Some(json!({"id":"any","kind":"part","title":"x","uses":[input]})),
            2,
        );
    }
}
