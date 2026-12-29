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
