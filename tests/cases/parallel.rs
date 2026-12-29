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
