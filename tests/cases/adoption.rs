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
    let (p, _) = legacy();
    p.save(
        "drawing",
        "need",
        "Read the drawing",
        json!({"sources":["old.kicad_sch"]}),
    );
    let base = p.commit("Bind drawing");
    p.save(
        "drawing",
        "need",
        "Read the drawing",
        json!({"base":"drawing@1"}),
    );
    let r = p.fail(&["check", "--incremental", "--base", &base], 1);
    assert!(
        r["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["path"] == "old.kicad_sch")
    );
    assert_eq!(
        r["data"]["deferred"],
        json!(["hardware/to-review.kicad_sch"])
    );
}
