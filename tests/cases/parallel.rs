use crate::support::*;
use std::io::Write;
use std::process::Stdio;

fn project() -> Project {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.save("view", "need", "Read a dial", json!({}));
    p.commit("Add requirement");
    p
}

#[test]
fn merge_cannot_attach_a_review_to_different_input_content() {
    let p = project();
    let original = p.git(&["branch", "--show-current"]);
    p.git(&["switch", "-c", "option"]);
    p.save("view", "need", "Read at the desk", json!({"base":"view@1"}));
    p.save(
        "face",
        "proposal",
        "Use a small display",
        json!({"uses":["view@2"]}),
    );
    p.commit("Propose display");
    p.git(&["switch", &original]);
    p.save(
        "view",
        "need",
        "Read across the room",
        json!({"base":"view@1"}),
    );
    let base = p.commit("Change reading distance");
    let merged = p
        .git_command()
        .args(["merge", "--no-edit", "option"])
        .output()
        .unwrap();
    assert_eq!(merged.status.code(), Some(1));
    let unresolved = p.fail(&["check"], 2);
    assert!(codes(&unresolved).contains("conflict"));
    let message = unresolved["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("view/000000002.json"));
    p.git(&["checkout", "--ours", "--", ".engtrace/records/view"]);
    p.commit("Resolve a conflict on the requirement");
    let r = p.fail(&["check", "--base", &base], 2);
    assert!(codes(&r).contains("pin-content"));
    let message = r["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("face@1") && message.contains("view@2"));
}

#[test]
fn concurrent_appends_publish_one_complete_revision() {
    let p = project();
    let mut writers = ["one", "two"].map(|title| {
        let child = p
            .command()
            .args(["save", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        (
            child,
            json!({"id":"view","kind":"need","title":title,"base":"view@1"}),
        )
    });
    for (child, spec) in &mut writers {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(spec.to_string().as_bytes())
            .unwrap();
    }
    let writes: BTreeMap<_, Value> = writers
        .into_iter()
        .map(|(child, _)| {
            let output = child.wait_with_output().unwrap();
            assert!(output.stderr.is_empty());
            (
                output.status.code().unwrap(),
                serde_json::from_slice(&output.stdout).unwrap(),
            )
        })
        .collect();
    assert_eq!(writes.keys().copied().collect::<Vec<_>>(), [0, 2]);
    assert_eq!(codes(&writes[&2]), BTreeSet::from(["conflict"]));
    assert_eq!(p.ok(&["history", "view"]).as_array().unwrap().len(), 2);
}

fn announce(p: &Project, id: &str, actor: &str, title: &str, target: &str) {
    let purpose = if target.starts_with("board") {
        "sample@1"
    } else {
        "seat@1"
    };
    p.draft(
        id,
        "proposal",
        title,
        json!({
            "uses":[purpose],"investigator":actor,"changes":[target]
        }),
    );
}

fn pair<'a>(data: &'a Value, a: &str, b: &str) -> &'a Value {
    data["comparisons"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| (r["left"] == a && r["right"] == b) || (r["left"] == b && r["right"] == a))
        .unwrap_or_else(|| panic!("Missing {a} versus {b} in {data}"))
}

#[test]
fn shared_intent_is_visible_before_edits_and_never_selects_an_option() {
    let p = examples::bench();
    let original = p.ok(&["graph", "--config", "kit"]);
    let pending = merge(p.edit("mount"), json!({"open":["Which jig is available?"]}));
    p.cli(&["save", "-"], Some(pending), 0);
    p.draft(
        "travel",
        "need",
        "Carry the equipment",
        json!({"open":["Mass limit?"]}),
    );
    p.draft(
        "objection",
        "challenge",
        "Does it fit?",
        json!({"target":"seat@1"}),
    );
    announce(&p, "small", "design", "Reduce the hole", "cover@1");
    announce(&p, "pins", "machine", "Use smaller posts", "carrier@1");
    announce(&p, "large", "supplier", "Enlarge the hole", "cover@1");
    announce(&p, "shield", "layout", "Add shielding", "board@1");
    let status = p.git(&["status", "--porcelain"]);
    let work = p.ok(&["work", "--config", "kit@1"]);
    assert_eq!(work["configuration"], "kit@1");
    assert_eq!(work["investigations"].as_array().unwrap().len(), 4);
    assert!(
        work["questions"]
            .to_string()
            .contains("Which jig is available?")
    );
    assert!(work["questions"].to_string().contains("Mass limit?"));
    assert!(work["questions"].to_string().contains("Does it fit?"));
    let separate = pair(&work, "small@1", "shield@1");
    assert_eq!(separate["relation"], "no-known-overlap");
    assert_eq!(separate["repeat_together"], json!([]));
    assert!(strings(&separate["integration"]).contains("kit@1"));
    let common = pair(&work, "small@1", "pins@1");
    assert_eq!(common["relation"], "combined-check");
    assert!(strings(&common["common_inputs"]).contains("mount@1"));
    assert_eq!(common["repeat_together"][0]["test"], "fit@1");
    assert_eq!(
        common["repeat_together"][0]["subjects"],
        json!(["carrier@1", "cover@1"])
    );
    let collision = pair(&work, "small@1", "large@1");
    assert_eq!(collision["relation"], "overlap");
    assert_eq!(collision["same_ids"], json!(["cover"]));
    assert_eq!(collision["same_files"], json!(["mechanical/cover.txt"]));
    let brief = p.ok(&["context", "cover", "--config", "kit"]);
    let plans = &brief["outside"]["investigations"];
    assert!(plans.to_string().contains("supplier"));
    assert!(!plans.to_string().contains("shield"));
    assert_eq!(p.ok(&["graph", "--config", "kit"]), original);
    assert_eq!(p.git(&["status", "--porcelain"]), status);
    p.ok(&["retire", "large@1", "--reason", "Use the original fit"]);
    assert_eq!(
        p.ok(&["work"])["investigations"].as_array().unwrap().len(),
        3
    );
    p.ok(&["verify", "baseline"]);
}

#[test]
fn an_investigation_names_exact_inputs_and_does_not_own_the_files() {
    let p = Project::new();
    p.init();
    p.save("read", "need", "Observe", json!({}));
    let proposal = json!({"id":"trial","kind":"proposal","title":"Test","uses":["read@1"]});
    for fields in [
        json!({"changes":["read@1"]}),
        json!({"investigator":"label"}),
        json!({"changes":["read"],"investigator":"label"}),
        json!({"changes":["absent@4"],"investigator":"label"}),
        json!({"changes":[],"investigator":"label"}),
    ] {
        p.cli(&["save", "-"], Some(merge(proposal.clone(), fields)), 2);
    }
    let record = p.cli(
        &["save", "-"],
        Some(merge(
            proposal,
            json!({"changes":["read@1"],"investigator":"tools"}),
        )),
        0,
    );
    assert_eq!(
        record["data"]["inputs"]["read@1"],
        p.ok(&["show", "read"])["digest"]
    );
    p.write("design/new.c", "int y;");
    assert!(codes(&p.fail(&["check"], 1)).contains("uncovered"));
    assert_eq!(
        p.ok(&["work"])["investigations"][0]["investigator"],
        "tools"
    );
}

fn side<'a>(data: &'a Value, name: &str) -> &'a Value {
    data["sides"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("Missing side {name} in {}", data["sides"]))
}

#[test]
fn a_branch_question_finds_an_edit_and_a_named_replacement_of_its_target() {
    let p = examples::bench();
    let base = p.commit("Share the original cover");
    p.git(&["switch", "-c", "objection"]);
    p.save(
        "clearance",
        "challenge",
        "Does it fit?",
        json!({"target":"cover@1"}),
    );
    p.commit("Challenge the hole clearance");
    p.git(&["switch", "-c", "new-number", &base]);
    p.save(
        "panel",
        "mechanical",
        "Upper panel",
        json!({
            "replaces":"cover@1","uses":["mount@1"],"sources":["mechanical/cover.txt"]
        }),
    );
    p.commit("Give the cover its final number");
    p.git(&["switch", "-c", "revision", &base]);
    p.revise("cover", json!({"title":"Drilled cover"}));
    let snapshot = p.ok(&[
        "work",
        "--config",
        "kit",
        "--with",
        "objection",
        "--with",
        "new-number",
    ]);
    for who in ["working", "new-number"] {
        let overlap = pair(&snapshot, who, "objection");
        assert_eq!(overlap["relation"], "overlap");
        assert_eq!(overlap["questioned_ids"], json!(["cover"]));
        assert_eq!(overlap["same_ids"], json!([]));
    }
    assert_eq!(
        pair(&snapshot, "working", "new-number")["questioned_ids"],
        json!([])
    );
}

#[test]
fn compare_published_intent_to_uncommitted_work_without_switching_branches() {
    let p = examples::bench();
    let base = p.commit("Keep the released selection");
    p.git(&["switch", "-c", "cover-trial"]);
    announce(&p, "smaller", "workshop", "Reduce the hole", "cover@1");
    let left = p.commit("Announce the trial");
    p.git(&["switch", "-c", "carrier-trial", &base]);
    announce(&p, "pins", "machining", "Use thinner posts", "carrier@1");
    p.commit("Share proposed posts");
    p.git(&["switch", "-c", "wiring", &base]);
    p.write("electrical/layout.txt", "Move the probe");
    p.commit("Move a trace");
    p.git(&["switch", "-c", "discussion", &base]);
    p.write("mechanical/cover.txt", "New cover");
    p.write("notes.md", "Do not claim these notes");
    let status = p.git(&["status", "--porcelain"]);
    // A read-only comparison must not need space for a copy of each register.
    let mut command = p.command();
    command.env("TMPDIR", p.root.join("notes.md")).args([
        "work",
        "--config",
        "kit",
        "--with",
        "cover-trial",
        "--with",
        "carrier-trial",
        "--with",
        "wiring",
    ]);
    let info = reply(&mut command, None, 0)["data"].take();
    assert_eq!(info["configuration"], "kit@1");
    assert_eq!(info["base"], base);
    assert_eq!(info["sides"].as_array().unwrap().len(), 4);
    let announced = side(&info, "cover-trial");
    assert_eq!(announced["commit"], left);
    assert_eq!(announced["investigations"][0]["investigator"], "workshop");
    assert_eq!(
        announced["investigations"][0]["changes"],
        json!(["cover@1"])
    );
    assert_eq!(announced["files"], json!([]));
    let local = side(&info, "working");
    assert_eq!(
        local["files"],
        json!([{"path":"mechanical/cover.txt","change":"modified","owners":["cover@1"]}])
    );
    assert_eq!(local["records"], json!([]));
    assert_eq!(pair(&info, "cover-trial", "working")["relation"], "overlap");
    assert_eq!(
        pair(&info, "cover-trial", "carrier-trial")["relation"],
        "combined-check"
    );
    assert_eq!(
        pair(&info, "working", "carrier-trial")["repeat_together"][0]["test"],
        "fit@1"
    );
    assert_eq!(
        pair(&info, "wiring", "carrier-trial")["relation"],
        "no-known-overlap"
    );
    assert_eq!(p.git(&["status", "--porcelain"]), status);
    assert_eq!(p.git(&["branch", "--show-current"]), "discussion");
    assert_eq!(p.git(&["rev-parse", "HEAD"]), base);
    assert!(p.git(&["diff", "--cached", "--name-only"]).is_empty());
    assert_eq!(p.ok(&["work", "--base", "HEAD"])["sides"][0], *local);
    p.ok(&["verify", "baseline"]);
}

#[test]
fn competing_interface_revisions_expose_different_values_and_the_shared_checks() {
    let p = examples::bench();
    let base = p.commit("Freeze the starting revisions");
    for (branch, value) in [("long", 30), ("short", 24)] {
        p.git(&["switch", "-c", branch, &base]);
        let path = "mechanical/interface.json";
        let mut data: Value =
            serde_json::from_slice(&fs::read(p.root.join(path)).unwrap()).unwrap();
        data["parameters"]["pitch"]["value"] = json!(value);
        p.write(path, data.to_string());
        p.cli(
            &["save", "-"],
            Some(merge(
                p.edit("mount"),
                json!({"open":["Can the fixture reach this spacing?"]}),
            )),
            0,
        );
        p.commit("Change mounting pitch");
    }
    let data = p.ok(&[
        "work", "--config", "kit@1", "--with", "long", "--base", &base,
    ]);
    let row = pair(&data, "working", "long");
    assert_eq!(row["relation"], "overlap");
    assert_eq!(row["divergent_pins"], json!(["mount@2"]));
    assert_eq!(row["same_files"], json!(["mechanical/interface.json"]));
    assert_eq!(row["same_ids"], json!(["mount"]));
    assert!(
        strings(&row["common_consumers"]).is_superset(&BTreeSet::from(["carrier@1", "cover@1"]))
    );
    assert_eq!(row["repeat_together"][0]["pin"], "fit-run@1");
    for (name, pitch) in [("working", 24), ("long", 30)] {
        let record = &side(&data, name)["records"][0];
        assert_eq!(record["pin"], "mount@2");
        assert_eq!(record["before"], "mount@1");
        assert_eq!(record["state"], "draft");
        assert_eq!(
            record["parameters"]["pitch"],
            json!({"value":pitch,"unit":"mm","tolerance":0.08})
        );
        assert_eq!(record["open"][0], "Can the fixture reach this spacing?");
    }
    for args in [
        &["work", "--base", "long", "--with", "long"][..],
        &["work", "--with", "long", "--with", "long"],
        &["work", "--with", "working"],
    ] {
        p.fail(args, 2);
    }
}

#[test]
fn unknown_and_ignored_controlled_files_cannot_suggest_independence() {
    let p = project();
    let base = p.git(&["rev-parse", "HEAD"]);
    p.git(&["switch", "-c", "import"]);
    p.write("design/extra.c", "int left;");
    p.write("unrelated.c", "external notes");
    p.commit("Unowned file");
    p.git(&["switch", "-c", "current", &base]);
    p.write("notes.txt", "Scratch work");
    let initial = p.ok(&["work", "--with", "import"]);
    assert_eq!(side(&initial, "working")["files"], json!([]));
    assert_eq!(initial["comparisons"], json!([]));
    assert_eq!(
        side(&initial, "import")["unowned"],
        json!(["design/extra.c"])
    );
    p.write(".git/info/exclude", "design/*.c\n");
    p.write("design/other.c", "int other;");
    let unknown = p.ok(&["work", "--with", "import"]);
    assert_eq!(pair(&unknown, "working", "import")["relation"], "unknown");
    p.write("design/extra.c", "int right;");
    let collision = p.ok(&["work", "--with", "import"]);
    assert_eq!(
        pair(&collision, "working", "import")["same_files"],
        json!(["design/extra.c"])
    );
    assert_eq!(pair(&collision, "working", "import")["relation"], "overlap");
    assert!(!collision.to_string().contains("unrelated.c"));
    assert_eq!(p.git(&["status", "--porcelain"]), "?? notes.txt");
}

#[test]
fn a_comparison_needs_a_common_register_and_honest_local_history() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.write("design/existing.txt", "Earlier work");
    let early = p.commit("Legacy project");
    p.init();
    p.draft("read", "need", "Read a bar code", json!({}));
    p.commit("Start planning");
    assert!(codes(&p.fail(&["work", "--base", &early], 2)).contains("base-project"));
    p.ok(&["approve", "read@1", "--reviewed-by", "bench"]);
    fs::remove_file(p.root.join("design/existing.txt")).unwrap();
    let view = p.ok(&["work", "--base", "HEAD"]);
    let local = side(&view, "working");
    assert_eq!(local["files"][0]["change"], "removed");
    assert_eq!(local["records"][0]["pin"], "read@1");
    assert_eq!(local["records"][0]["state"], "reviewed");
    assert_eq!(local["policy_changed"], false);
    p.write(
        ".engtrace/project.json",
        json!({"control":["other/**"],"format":1,"name":"Bar code"}).to_string(),
    );
    p.write("design/new.txt", "Uncontrolled here, controlled at base");
    let changed = p.ok(&["work", "--base", "HEAD"]);
    assert_eq!(side(&changed, "working")["policy_changed"], true);
    assert_eq!(
        side(&changed, "working")["unowned"],
        json!(["design/existing.txt", "design/new.txt"])
    );
}

#[test]
fn new_contributors_can_share_a_budget_before_the_common_graph_knows_their_ids() {
    let p = project();
    let base = p.git(&["rev-parse", "HEAD"]);
    for name in ["bezel", "shade"] {
        p.git(&["switch", "-c", name, &base]);
        let path = format!("design/{name}.txt");
        p.write(&path, "Projects over the dial");
        p.draft(
            name,
            "mechanical",
            name,
            json!({"sources":[path],"uses":["view@1"]}),
        );
        p.commit("Try a new optical part");
    }
    let work = p.ok(&["work", "--with", "bezel"]);
    let link = pair(&work, "working", "bezel");
    assert_eq!(link["common_inputs"], json!(["view@1"]));
    assert_eq!(link["relation"], "shared-work");
    assert_eq!(link["repeat_together"], json!([]));
    assert_eq!(side(&work, "working")["unmapped"], json!(["shade"]));
    assert_eq!(side(&work, "bezel")["unowned"], json!([]));
}

#[test]
fn separate_trial_result_ids_keep_the_scope_of_the_original_check() {
    let p = examples::bench();
    let base = p.commit("Keep the released selection");
    p.git(&["switch", "-c", "layout"]);
    p.write("electrical/layout.txt", "Move the probe");
    p.commit("Move a trace");
    p.git(&["switch", "-c", "cover-trial", &base]);
    p.write("mechanical/cover.txt", "Use a wider hole");
    p.cli(&["save", "-"], Some(p.edit("cover")), 0);
    let result = json!({"test":"fit@1","subjects":["cover@2","carrier@1"],
        "conditions":"Worst limits","outcome":"pass","observed":"Trial fit"});
    p.draft(
        "new-fit",
        "evidence",
        "New cover with the original carrier",
        result.clone(),
    );
    let compare = || p.ok(&["work", "--config", "kit", "--with", "layout"]);
    let work = compare();
    assert_eq!(
        pair(&work, "working", "layout")["relation"],
        "no-known-overlap"
    );
    let working = side(&work, "working");
    assert_eq!(working["unmapped"], json!([]));
    let entry = working["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["pin"] == "new-fit@1")
        .unwrap();
    assert_eq!(entry["same_check_as"], json!(["fit-run@1"]));
    assert_eq!(entry["subjects"], result["subjects"]);
    assert_eq!(entry["test"], "fit@1");
    assert!(entry.get("observed").is_none());
    p.draft(
        "partial",
        "evidence",
        "Only the cover",
        merge(result, json!({"subjects":["cover@2"]})),
    );
    let work = compare();
    assert_eq!(side(&work, "working")["unmapped"], json!(["partial"]));
    assert_eq!(pair(&work, "working", "layout")["relation"], "unknown");
}

#[test]
fn announced_targets_expose_pending_edits_without_assuming_authorship() {
    let p = examples::bench();
    announce(&p, "small", "design", "Reduce the hole", "cover@1");
    p.write("mechanical/cover.txt", "Move the screw");
    p.cli(&["save", "-"], Some(p.edit("cover")), 0);
    let plans = || p.ok(&["work", "--config", "kit@1"])["investigations"].take();
    assert_eq!(plans()[0]["target_drafts"], json!(["cover@2"]));
    let refs = p.ok(&["work", "--base", "HEAD"]);
    assert_eq!(
        side(&refs, "working")["investigations"][0]["target_drafts"],
        json!(["cover@2"])
    );
    p.ok(&["retire", "cover@2", "--reason", "Use the original drawing"]);
    assert_eq!(plans()[0]["target_drafts"], json!([]));
}

#[test]
fn a_register_error_identifies_the_branch_or_the_common_base() {
    let p = project();
    let base = p.git(&["rev-parse", "HEAD"]);
    for args in [
        &["work", "--with", "HEAD", "--with", "missing-branch"][..],
        &["work", "--base", "missing-branch", "--with", "HEAD"],
    ] {
        let missing = p.fail(args, 2);
        assert!(codes(&missing).contains("git"));
        let message = missing["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains("missing-branch"), "{message}");
    }
    p.git(&["switch", "-c", "incoming"]);
    p.write(".engtrace/records/README.md", "Unexpected note");
    let tip = p.commit("Unrelated file under the register");
    p.git(&["switch", "-c", "integration", &base]);
    let invalid = p.fail(&["work", "--with", "incoming"], 2);
    let problem = invalid["diagnostics"][0]["message"].as_str().unwrap();
    assert!(
        problem.contains("incoming") && problem.contains(&tip) && problem.contains("README.md"),
        "{problem}"
    );
    let missing = p.fail(&["work", "--config", "next@1", "--with", "incoming"], 2);
    let problem = missing["diagnostics"][0]["message"].as_str().unwrap();
    assert!(
        problem.contains("next@1") && problem.contains(&base) && problem.contains("base"),
        "{problem}"
    );
}
