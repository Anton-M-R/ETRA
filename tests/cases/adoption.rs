use crate::support::*;

fn legacy() -> (Project, String) {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.write("old.kicad_sch", "legacy");
    p.write("hardware/to-review.kicad_sch", "legacy too");
    p.write("hardware/.DS_Store", "not a design");
    p.write("hardware/backups/board.zip", "scratch");
    p.write("hardware/tmp/cache", "uncontrolled");
    p.ok(&[
        "init",
        "--name",
        "Partial",
        "--control",
        "**/*.kicad_sch",
        "--control",
        "hardware/**",
        "--ignore",
        "hardware/backups/**",
        "--ignore",
        "hardware/tmp/**",
        "--ignore",
        "**/.DS_Store",
    ]);
    p.save("observe", "need", "Read the pointer", json!({}));
    let base = p.commit("Control existing hardware");
    (p, base)
}

#[test]
fn existing_unowned_files_are_reported_while_new_and_edited_files_block() {
    let (p, base) = legacy();
    p.write(".engtrace/.DS_Store", "noise");
    let full = p.fail(&["check"], 1);
    assert_eq!(
        full["data"]["uncovered"],
        json!(["hardware/to-review.kicad_sch", "old.kicad_sch"])
    );
    let args = ["check", "--incremental", "--base", &base];
    let partial = p.ok(&args);
    assert_eq!(partial["deferred"], full["data"]["uncovered"]);
    assert_eq!(partial["mode"], "incremental");
    p.write("old.kicad_sch", "changed");
    p.write("hardware/fresh.kicad_pcb", "new footprint");
    let r = p.fail(&args, 1);
    let paths: BTreeSet<_> = r["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        BTreeSet::from(["old.kicad_sch", "hardware/fresh.kicad_pcb"])
    );
}

#[test]
fn a_pre_adoption_commit_cannot_protect_the_new_policy() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.write("design/input.txt", "legacy");
    let before = p.commit("Before adoption");
    p.init();
    p.draft("read", "need", "Investigate the input", json!({}));
    let first = p.fail(&["check", "--incremental", "--base", &before], 1);
    assert!(codes(&first).contains("base-project"));
    assert_eq!(first["data"]["deferred"], json!(["design/input.txt"]));
    let adopted = p.commit("Review policy");
    p.ok(&["check", "--incremental", "--base", &adopted]);
}

#[test]
fn incremental_cannot_be_used_as_a_release_gate() {
    let (p, base) = legacy();
    p.fail(&["check", "--incremental"], 2);
    p.fail(
        &["check", "--incremental", "--config", "kit", "--base", &base],
        2,
    );
}

#[test]
fn removed_legacy_file_is_visible_even_without_a_record() {
    let (p, base) = legacy();
    fs::remove_file(p.root.join("old.kicad_sch")).unwrap();
    let r = p.fail(&["check", "--incremental", "--base", &base], 1);
    assert!(codes(&r).contains("deleted-controlled"));
}

#[test]
fn existing_ownership_cannot_be_silently_removed() {
    let (p, initial) = legacy();
    p.save(
        "drawing",
        "need",
        "Read the drawing",
        json!({"sources":["old.kicad_sch"]}),
    );
    let bound = p.commit("Bind drawing");
    p.save(
        "drawing",
        "need",
        "Read the drawing",
        json!({"base":"drawing@1"}),
    );
    let dropped = p.commit("Leave the old drawing unowned");
    p.save("other", "need", "Read the counter", json!({}));
    for base in [bound, dropped, initial] {
        let r = p.fail(&["check", "--incremental", "--base", &base], 1);
        assert!(
            r["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "uncovered" && d["path"] == "old.kicad_sch")
        );
        assert_eq!(
            r["data"]["deferred"],
            json!(["hardware/to-review.kicad_sch"])
        );
    }
}

#[cfg(unix)]
#[test]
fn discovery_skips_unrelated_trees_but_checks_nested_controls() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new();
    p.ok(&[
        "init",
        "--name",
        "Scoped",
        "--control",
        "hardware/boards/**/*.kicad_sch",
        "--control",
        "cases/{left,right}/**",
        "--ignore",
        "hardware/boards/cache/**",
        "--ignore",
        "cases/left/*",
    ]);
    p.save("align", "need", "Locate tooling", json!({}));
    let private = ["build", "hardware/legacy", "hardware/boards/cache"];
    for path in private {
        p.write(&format!("{path}/hidden.kicad_sch"), "cache");
        fs::set_permissions(p.root.join(path), fs::Permissions::from_mode(0o000)).unwrap();
    }
    let report = p.command().arg("check").output().unwrap();
    for path in private {
        fs::set_permissions(p.root.join(path), fs::Permissions::from_mode(0o700)).unwrap();
    }
    assert!(
        report.status.success(),
        "{}",
        String::from_utf8_lossy(&report.stdout)
    );
    p.write("hardware/boards/v1/new.kicad_sch", "new");
    p.write("cases/left/detail/plane.step", "new");
    p.write("cases/left/ignored.step", "ignored");
    let report = p.fail(&["check"], 1);
    assert_eq!(
        report["data"]["uncovered"],
        json!([
            "cases/left/detail/plane.step",
            "hardware/boards/v1/new.kicad_sch"
        ])
    );
    let restricted = p.root.join("hardware/boards/v1");
    fs::set_permissions(&restricted, fs::Permissions::from_mode(0o000)).unwrap();
    // A privileged build user may retain access despite mode 000.
    let report = fs::read_dir(&restricted)
        .is_err()
        .then(|| p.fail(&["check"], 2));
    fs::set_permissions(restricted, fs::Permissions::from_mode(0o700)).unwrap();
    if let Some(report) = report {
        assert!(
            report["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains("hardware/boards/v1")
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_cannot_hide_the_root_of_a_controlled_subtree() {
    let p = Project::new();
    p.ok(&[
        "init",
        "--name",
        "Cells",
        "--control",
        "hardware/cell/**/*.kicad_sch",
    ]);
    p.save("sample", "need", "Sample the cell", json!({}));
    p.write("actual/source.kicad_sch", "new");
    fs::create_dir(p.root.join("hardware")).unwrap();
    std::os::unix::fs::symlink("../actual", p.root.join("hardware/cell")).unwrap();
    assert!(codes(&p.fail(&["check"], 2)).contains("symlink"));
}

#[test]
fn preview_and_save_a_slice_with_exact_links_in_one_call() {
    let (p, base) = legacy();
    p.write(
        "hardware/samples.json",
        r#"{"parameters":{"interval":{"value":3,"unit":"ms"}}}"#,
    );
    p.write("hardware/filter.c", "const int threshold = 2;");
    let plan = json!([
        {"id":"sampling","kind":"interface","title":"Sample period","uses":["observe@1"],
         "read":{"path":"hardware/samples.json"}},
        {"id":"filter","kind":"software","title":"Pointer filter","uses":["sampling@1"],
         "sources":["hardware/filter.c"],"open":["Confirm operating speed"]},
        {"id":"day","kind":"configuration","title":"Day shift","roots":["filter@1"]}
    ]);
    let save = ["save", "-"];
    let preview = p.cli(&["save", "-", "--dry-run"], Some(plan.clone()), 0)["data"].take();
    let drafts = &preview["drafts"];
    assert_eq!(drafts[1]["inputs"]["sampling@1"], drafts[0]["digest"]);
    assert_eq!(drafts[0]["snapshot"]["parameters"]["interval"]["value"], 3);
    assert_eq!(
        preview["coverage"]["newly_owned"],
        json!(["hardware/filter.c", "hardware/samples.json"])
    );
    assert_eq!(preview["coverage"]["newly_uncovered"], json!([]));
    assert_eq!(preview["coverage"]["uncovered_count"], 2);
    assert_eq!(p.ok(&["list"]).as_array().unwrap().len(), 1);
    assert_eq!(p.ok(&["activity", "--operation", "save"])["matched"], 1);
    assert_eq!(p.cli(&save, Some(plan), 0)["data"], preview);
    for row in drafts.as_array().unwrap() {
        assert_eq!(row["state"], "draft");
        assert_eq!(p.ok(&["show", row["pin"].as_str().unwrap()]), *row);
    }
    let log = p.ok(&["activity", "--operation", "save"]);
    assert_eq!(log["matched"], 2);
    assert!(
        log["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["pins"] == json!(["sampling@1", "filter@1", "day@1"]))
    );
    let partial = p.ok(&["check", "--incremental", "--base", &base]);
    assert_eq!(partial["deferred"].as_array().unwrap().len(), 2);
    let gate = p.fail(&["check", "--config", "day"], 1);
    assert!(codes(&gate).contains("draft"));
    let findings = gate["diagnostics"].as_array().unwrap();
    let (design, gaps) = findings.split_at(findings.len() - 2);
    assert!(design.iter().all(|d| d["code"] != "uncovered"));
    assert!(gaps.iter().all(|d| d["code"] == "uncovered"));
    let mut revision = p.edit("filter");
    revision.as_object_mut().unwrap().remove("sources");
    let update = json!([
        revision,
        merge(p.edit("day"), json!({"roots":["filter@2"]}))
    ]);
    let changed = p.cli(&save, Some(update), 0);
    assert_eq!(
        changed["data"]["coverage"]["newly_uncovered"],
        json!(["hardware/filter.c"])
    );
    assert!(strings(&p.fail(&["check"], 1)["data"]["uncovered"]).contains("hardware/filter.c"));
}

#[test]
fn a_bad_last_input_cannot_publish_earlier_drafts_or_approve_a_batch() {
    let p = Project::new();
    p.init();
    let need = json!({"id":"read","kind":"need","title":"Read the pointer"});
    let child = json!({"id":"watch","kind":"function","title":"Detect a rise","uses":["read@1"]});
    for (batch, code) in [
        (json!([]), "invalid"),
        (json!([child, need]), "unknown"),
        (
            json!([
                need,
                merge(need.clone(), json!({"base":"read@1","title":"More work"}))
            ]),
            "invalid",
        ),
        (
            json!([need, merge(child.clone(), json!({"base":"watch@1"}))]),
            "conflict",
        ),
        (
            json!([
                need,
                merge(child.clone(), json!({"sources":["design/missing"]}))
            ]),
            "missing",
        ),
    ] {
        let reply = p.cli(&["save", "-"], Some(batch), 2);
        assert!(codes(&reply).contains(code));
        if code != "invalid" {
            assert!(
                reply["diagnostics"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("watch")
            );
        }
        assert_eq!(p.ok(&["list"]), json!([]));
    }
    let reply = p.cli(
        &["save", "-", "--reviewed-by", "person"],
        Some(json!([need, child])),
        2,
    );
    assert!(codes(&reply).contains("invalid"));
    assert_eq!(p.ok(&["list"]), json!([]));
}
