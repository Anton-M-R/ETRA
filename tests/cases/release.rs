//! Publish only a complete trace at an identifiable commit. Rebuild it in a new clone.

use super::migration::python_json;
use crate::support::*;
use sha2::{Digest, Sha256};

fn rows(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn column<'a>(table: &'a Value, key: &str) -> Vec<&'a Value> {
    rows(table).iter().map(|row| &row[key]).collect()
}

fn commit(p: &Project) -> String {
    p.commit("Save design inputs")
}

/// The software project in a Git repository with one selected configuration.
fn unit(title: &str) -> (Project, Value) {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let config = software(&p);
    p.save("unit", "configuration", title, config.clone());
    (p, config)
}

/// The reader board in a Git repository.
fn board() -> (Project, Value, Value) {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let (config, lines) = reader(&p);
    (p, config, lines)
}

/// Select other fields in the next revision of the reader configuration.
fn reselect(p: &Project, config: Value, changes: Value) {
    let fields = merge(merge(config, json!({"base": "reader@1"})), changes);
    p.save("reader", "configuration", "Reader", fields);
}

/// Compute the digest that the original writer stores in a release manifest.
pub(super) fn seal(manifest: &Value) -> String {
    format!("{:x}", Sha256::digest(python_json(manifest)))
}

#[test]
fn require_committed_inputs_and_recover_exact_history() {
    let (p, config) = unit("Dial reader");
    commit(&p);
    p.write("design/log.txt", "8/8 correct. Trial 2");
    p.review(p.edit("run"));
    p.save(
        "unit",
        "configuration",
        "Dial reader",
        merge(config, json!({"base": "unit@1", "evidence": ["run@2"]})),
    );
    let report = p.fail(&["release", "alpha", "unit@2"], 1);
    assert!(codes(&report).contains("uncommitted"));
    assert!(!p.root.join(".engtrace/releases/alpha.json").exists());
    let source = commit(&p);
    p.write("scratch/notes", "unrelated");
    let released = p.ok(&["release", "alpha", "unit@2"]);
    assert_eq!(released["commit"], source);
    assert_eq!(released["configuration"], "unit@2");
    assert!(released["records"].get("decoder@1").is_none());
    assert_eq!(released["physical_verification"], false);
    p.fail(&["release", "alpha", "unit@2"], 2);
    commit(&p);
    p.write("design/main.c", "changed after the release");
    commit(&p);
    let copy = Project::new();
    copy.git(&["clone", "-q", p.root.to_str().unwrap(), "."]);
    assert_eq!(copy.ok(&["verify", "alpha"]), released);
    assert_eq!(copy.ok(&["releases"])[0]["name"], "alpha");
    assert!(codes(&copy.fail(&["check", "--config", "unit"], 1)).contains("changed"));
    assert_eq!(copy.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_moved_project_reads_the_frozen_directory_and_rejects_an_unrelated_base() {
    let mut p = Project::new();
    p.git(&["init", "-q"]);
    let repo = p.root.clone();
    let old = "parts [A]:front/reader";
    p.root = repo.join(old);
    fs::create_dir_all(&p.root).unwrap();
    reader(&p);
    commit(&p);
    let frozen = p.ok(&["release", "first", "reader@1"]);
    let before = p.commit("Save first release");
    p.root = repo;
    p.git(&["mv", old, "display"]);
    let after = p.commit("Move project");
    p.root = p.root.join("display");
    assert_eq!(p.ok(&["verify", "first"]), frozen);
    assert_eq!(p.ok(&["bom", "--release", "first"]), frozen["bom"]);
    assert_eq!(frozen["project_path"], old);
    p.ok(&["check", "--config", "reader", "--base", &after]);
    fs::remove_file(p.root.join(".engtrace/releases/first.json")).unwrap();
    let wrong = p.fail(&["check", "--config", "reader", "--base", &before], 1);
    assert!(codes(&wrong).contains("base-project"));
    let right = p.fail(&["check", "--config", "reader", "--base", &after], 1);
    assert!(codes(&right).contains("history"));
    let release = p.fail(&["release", "second", "reader@1", "--base", &before], 1);
    assert!(codes(&release).contains("base-project"));
    assert!(p.ok(&["releases"]).as_array().unwrap().is_empty());
}

#[test]
fn never_release_when_drafts_are_in_the_selected_design() {
    let (p, config) = unit("Dial reader");
    p.draft(
        "unit",
        "configuration",
        "Dial reader",
        merge(config, json!({"base": "unit@1"})),
    );
    commit(&p);
    let report = p.fail(&["release", "bad", "unit@2"], 1);
    assert!(codes(&report).contains("draft"));
    assert_eq!(p.ok(&["releases"]), json!([]));
}

#[test]
fn a_reviewed_project_need_must_be_accounted_for() {
    let (p, config) = unit("Dial reader");
    p.draft("splash", "need", "Tolerate water spray", json!({}));
    p.ok(&["check", "--config", "unit"]);
    p.save(
        "splash",
        "need",
        "Tolerate water spray",
        json!({"base": "splash@1"}),
    );
    commit(&p);
    let findings = p.fail(&["check", "--config", "unit"], 1);
    assert!(codes(&findings).contains("unallocated"));
    p.fail(&["release", "incomplete", "unit@1"], 1);
    let exclusion = json!({
        "base": "unit@1",
        "exclude": {"splash@2": "Dry bench fixture only."},
    });
    p.save(
        "unit",
        "configuration",
        "Dial reader",
        merge(config, exclusion),
    );
    commit(&p);
    p.ok(&["release", "dry", "unit@2"]);
    assert_eq!(p.ok(&["review", "unit"])["unallocated"], json!([]));
}

#[test]
fn changed_release_manifest_and_unregistered_file_block_verification() {
    let (p, _) = unit("Dial reader");
    commit(&p);
    let stray = p.write("design/board.kicad_pcb", "not registered");
    let report = p.fail(&["release", "alpha", "unit@1"], 1);
    assert!(codes(&report).contains("uncovered"));
    fs::remove_file(stray).unwrap();
    p.ok(&["release", "alpha", "unit@1"]);
    let path = p.root.join(".engtrace/releases/alpha.json");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(&path, manifest.replace("unit@1", "unit@7")).unwrap();
    assert!(codes(&p.fail(&["verify", "alpha"], 2)).contains("modified"));
}

#[test]
fn compatibility_and_reproducible_released_bom() {
    let (p, _, _) = board();
    p.ok(&["check"]);
    p.ok(&["check", "--config", "reader"]);
    commit(&p);
    let release = p.ok(&["release", "first", "reader@1"]);
    assert!(release["records"].get("circuit@1").is_none());
    assert!(release["records"].get("board@1").is_some());
    assert_eq!(release["bom"]["installed_cost"], json!({"EUR": "0.14"}));
    assert_eq!(release["bom"]["omissions"][0]["design"], "board@1");
    assert_eq!(
        column(&release["bom"]["lines"], "role"),
        ["Bias high", "Bias low"]
    );
    p.write("design/positions.json", "{}");
    assert_eq!(p.ok(&["bom", "--release", "first"]), release["bom"]);
}

#[test]
fn schematic_and_firmware_must_check_the_shared_pin_map_together() {
    let (p, config, _) = board();
    p.write("design/read.c", "const int channel = 3;");
    p.save(
        "fw",
        "software",
        "Select the input",
        json!({"uses": ["channels@1"], "sources": ["design/read.c"]}),
    );
    p.save(
        "pins",
        "test",
        "Trace the input",
        json!({
            "uses": ["channels@1"],
            "mode": "inspection",
            "method": "Compare nets with ADC selection",
            "conditions": "Bench",
        }),
    );
    p.write(
        "design/inspection.txt",
        "Selected channel matches the ADC pin",
    );
    let check = json!({
        "test": "pins@1",
        "observed": "Channel 3",
        "conditions": "Bench",
        "outcome": "pass",
        "sources": ["design/inspection.txt"],
    });
    p.save(
        "pin-map",
        "evidence",
        "Firmware only",
        merge(check.clone(), json!({"subjects": ["fw@1"]})),
    );
    let select = |base: &str, result: &str| {
        let selection = json!({
            "base": base,
            "roots": ["parts@1", "fw@1"],
            "evidence": ["result@1", result],
        });
        p.save(
            "reader",
            "configuration",
            "ADC",
            merge(config.clone(), selection),
        );
    };
    select("reader@1", "pin-map@1");
    let report = p.fail(&["check", "--config", "reader"], 1);
    let subjects = json!(["circuit@2", "fw@1"]);
    let joint: Vec<&Value> = rows(&report["diagnostics"])
        .iter()
        .filter(|finding| finding["code"] == "fit")
        .map(|finding| &finding["subjects"])
        .collect();
    assert_eq!(joint, [&subjects]);
    p.save(
        "pin-map",
        "evidence",
        "Check both sides",
        merge(check, json!({"subjects": subjects, "base": "pin-map@1"})),
    );
    select("reader@2", "pin-map@2");
    let checked = p.ok(&["check", "--config", "reader"]);
    let passes: Vec<&Value> = rows(&checked["matrix"])
        .iter()
        .filter(|row| row["requirement"] == "channels@1")
        .map(|row| &row["passes"])
        .collect();
    assert_eq!(passes, [&json!(["pin-map@2"])]);

    // Pin selection alone needs the joint map check. If the firmware also
    // implements the eight-level requirement, its own behavior needs coverage.
    p.revise("fw", json!({"uses":["channels@1","read@1"]}));
    p.revise("pin-map", json!({"subjects":["circuit@2","fw@2"]}));
    p.revise(
        "reader",
        json!({"roots":["parts@1","fw@2"],"evidence":["result@1","pin-map@3"]}),
    );
    let report = p.fail(&["check", "--config", "reader"], 1);
    assert_eq!(codes(&report), BTreeSet::from(["partial-coverage"]));
    assert_eq!(report["diagnostics"][0]["subjects"], json!(["fw@2"]));
}

#[test]
fn an_assembly_constraint_does_not_duplicate_a_board_requirement() {
    let (p, config, _) = board();
    p.save(
        "connect",
        "constraint",
        "Preserve the sensor connections",
        json!({
            "uses":["read@1"],"criterion":"Match the released wiring","verification":"inspection",
            "conditions":"Assembled","origin":"Harness drawing"
        }),
    );
    p.save(
        "device",
        "assembly",
        "Cabled reader",
        json!({"uses":["board@1","connect@1"]}),
    );
    p.save("wiring","test","Inspect connections",json!({
        "uses":["connect@1"],"mode":"inspection","method":"Compare each pin","conditions":"Assembled"
    }));
    p.write("design/wiring.txt", "Both ends match");
    p.save(
        "match",
        "evidence",
        "Wiring report",
        json!({
            "subjects":["device@1"],"test":"wiring@1","conditions":"Assembled",
            "observed":"Both ends match","sources":["design/wiring.txt"],"outcome":"pass"
        }),
    );
    reselect(
        &p,
        config,
        json!({"roots":["parts@1","device@1"],"evidence":["result@1","match@1"]}),
    );
    p.ok(&["check", "--config", "reader"]);
    commit(&p);
    let frozen = p.ok(&["release", "cabled", "reader@2"]);

    // A separate direct allocation of the eight-level behavior still counts.
    p.revise("device", json!({"uses":["board@1","connect@1","read@1"]}));
    p.revise("match", json!({"subjects":["device@2"]}));
    p.revise(
        "reader",
        json!({"roots":["parts@1","device@2"],"evidence":["result@1","match@2"]}),
    );
    let finding = p.fail(&["check", "--config", "reader"], 1);
    assert_eq!(codes(&finding), BTreeSet::from(["partial-coverage"]));
    assert_eq!(finding["diagnostics"][0]["subjects"], json!(["device@2"]));
    assert_eq!(p.ok(&["verify", "cabled"]), frozen);
}

#[test]
fn missing_and_duplicate_placements_are_both_blocking() {
    let (p, config, lines) = board();
    let copy = merge(lines[0].clone(), json!({"slot": "copy"}));
    p.save(
        "parts",
        "bom",
        "Reader parts",
        json!({"base": "parts@1", "uses": ["board@1"], "lines": [lines[0], copy]}),
    );
    reselect(&p, config, json!({"roots": ["parts@2"]}));
    let report = p.fail(&["check", "--config", "reader"], 1);
    let found = codes(&report);
    assert!(found.contains("missing-line"));
    assert!(found.contains("duplicate-position"));
    let working = p.fail(&["check"], 1);
    assert!(codes(&working).contains("duplicate-position"));
    assert!(!codes(&working).contains("missing-line"));
}

#[test]
fn a_position_query_lists_usable_revisions_during_a_schematic_change() {
    let (p, config, _) = board();
    reselect(&p, config, json!({"compatibility":[]}));
    for query in ["circuit:R1", "R1"] {
        let response = p.fail(&["why", query, "--config", "reader"], 2);
        assert!(codes(&response).contains("unknown"));
        let suggested = &response["diagnostics"][0]["candidates"];
        assert_eq!(suggested, &json!(["circuit@1:R1", "circuit@2:R1"]));
        for key in ["circuit@1:R1", "circuit@2:R1"] {
            assert_eq!(
                p.ok(&["why", key, "--config", "reader"])["position"]["ref"],
                "R1"
            );
        }
    }
}

#[test]
fn a_compatibility_claim_cannot_silently_refresh_old_evidence() {
    let (p, config, _) = board();
    p.revise("result", json!({"subjects": ["board@1"]}));
    reselect(&p, config, json!({"evidence": ["result@2"]}));
    let report = p.fail(&["check", "--config", "reader"], 1);
    assert!(codes(&report).contains("compatibility-evidence"));
}

#[test]
fn working_check_does_not_apply_reuse_to_a_second_unreviewed_pair() {
    let (p, _, _) = board();
    p.save(
        "mount",
        "assembly",
        "Mount the board",
        json!({"uses": ["board@1"]}),
    );
    p.save(
        "field",
        "configuration",
        "Separate field unit",
        json!({"variant": "field", "roots": ["mount@1"]}),
    );
    assert!(codes(&p.fail(&["check", "--config", "field"], 1)).contains("outdated"));
    p.ok(&["check", "--config", "reader"]);
    let report = p.fail(&["check"], 1);
    let pending = strings(&report["data"]["needs_review"]);
    assert!(pending.contains("field@1"));
    assert!(!pending.contains("reader@1"));
    assert!(codes(&report).contains("outdated"));
    p.revise("field", json!({"compatibility": ["reuse@1"]}));
    p.ok(&["check"]);
}

#[test]
fn duplicate_position_across_parent_and_child_bom() {
    let (p, config, lines) = board();
    p.save(
        "top",
        "bom",
        "Parent",
        json!({
            "uses": ["board@1"],
            "lines": [{"slot": "sub", "item": "parts@1"}, lines[0]],
        }),
    );
    reselect(&p, config, json!({"roots": ["top@1"]}));
    let report = p.fail(&["check", "--config", "reader"], 1);
    assert!(codes(&report).contains("duplicate-position"));
}

#[test]
fn grouped_positions_keep_individual_roles_and_unselected_parts_out_of_the_baseline() {
    let (p, config, _) = board();
    p.draft(
        "other",
        "part",
        "Unscreened part",
        json!({"sku": "UNSCREENED"}),
    );
    p.save(
        "parts",
        "bom",
        "Reader parts",
        json!({
            "base": "parts@1",
            "uses": ["board@1"],
            "omit": [{"design": "board@1", "reason": "The fixture supplies the bare board."}],
            "lines": [{
                "item": "res@1",
                "positions": ["circuit@2:R1", "circuit@2:R2"],
                "slot": "network",
                "alternatives": ["other@1"],
            }],
        }),
    );
    reselect(&p, config, json!({"roots": ["parts@2"]}));
    let estimate = p.ok(&["bom", "reader"]);
    assert_eq!(estimate["totals"][0]["installed"], 2);
    assert_eq!(estimate["lines"][0]["alternatives"], json!(["other@1"]));
    commit(&p);
    let released = p.ok(&["release", "group", "reader@2"]);
    assert!(!released.to_string().contains("other@1"));
    assert_eq!(
        column(&released["bom"]["lines"], "role"),
        ["Bias high", "Bias low"]
    );
}

#[test]
fn a_bom_inside_an_assembly_cannot_bypass_the_root_check() {
    let (p, config, _) = board();
    p.save("inside", "assembly", "Box", json!({"uses": ["parts@1"]}));
    reselect(&p, config, json!({"roots": ["inside@1"]}));
    let report = p.fail(&["check", "--config", "reader"], 1);
    assert!(codes(&report).contains("bom-root"));
}

#[test]
fn unrelated_uncommitted_draft_is_outside_the_release() {
    let (p, _) = unit("Reader");
    commit(&p);
    p.draft(
        "new",
        "proposal",
        "Another idea",
        json!({"uses": ["read@1"]}),
    );
    let release = p.ok(&["release", "starter", "unit@1"]);
    assert!(release["records"].get("new@1").is_none());
    assert_eq!(p.ok(&["verify", "starter"]), release);
}

#[test]
fn eol_normalization_explains_why_clean_git_is_insufficient() {
    let (p, config) = unit("Reader");
    p.write(".gitattributes", "design/main.c text eol=lf\n");
    p.write("design/main.c", "int channel(void) {return 1;}\r\n");
    p.review(p.edit("firmware"));
    p.revise("run", json!({"subjects": ["firmware@2"]}));
    let selection = json!({"base": "unit@1", "roots": ["firmware@2"], "evidence": ["run@2"]});
    p.save("unit", "configuration", "Reader", merge(config, selection));
    commit(&p);
    assert_eq!(p.git(&["status", "--porcelain"]), "");
    let result = p.fail(&["release", "normalized", "unit@2"], 1);
    assert!(codes(&result).contains("git-bytes"));
}

#[test]
fn repeat_verification_rejects_resealed_manifest() {
    let (p, _) = unit("Reader");
    commit(&p);
    let mut record = p.ok(&["release", "starter", "unit@1"]);
    let digest = record.as_object_mut().unwrap().remove("digest").unwrap();
    // The seal must reproduce a real digest. Otherwise a bad seal alone explains the rejection.
    assert_eq!(seal(&record), digest);
    record["matrix"] = json!([]);
    record["digest"] = seal(&record).into();
    p.write(".engtrace/releases/starter.json", record.to_string());
    assert!(codes(&p.fail(&["verify", "starter"], 2)).contains("modified"));
}

#[test]
fn compatibility_review_shows_the_native_changes_beside_the_claim() {
    let (p, config, _) = board();
    let review = |p: &Project| {
        let report = p.ok(&["review", "reader"]);
        rows(&report["decisions"])
            .iter()
            .find(|r| r["kind"] == "compatibility")
            .unwrap()
            .clone()
    };
    assert_eq!(
        review(&p)["component_changes"],
        json!({"added":[],"removed":[],"changed":{}})
    );
    let mut native = p.ok(&["show", "circuit@2"])["snapshot"].take();
    let components = native["components"].as_object_mut().unwrap();
    components.remove("R2");
    components.insert(
        "C2".to_owned(),
        json!({"value":"1nF","pins":{"1":"out","2":"low"}}),
    );
    components["R1"]["pins"]["2"] = json!("control");
    components["R1"]["footprint"] = json!("Synthetic Pad");
    components["R1"]["dnp"] = json!(true);
    p.write("design/positions.json", native.to_string());
    p.review(p.edit("circuit"));
    p.revise("reuse", json!({"replacement":"circuit@3"}));
    reselect(&p, config, json!({"compatibility":["reuse@2"]}));
    // Compare the pinned snapshots, even if the working file is now gone.
    fs::remove_file(p.root.join("design/positions.json")).unwrap();
    let claim = review(&p);
    assert_eq!(claim["reason"], "No net or footprint changed");
    assert_eq!(
        claim["component_changes"],
        json!({
            "added":["C2"],"removed":["R2"],"changed":{"R1":["dnp","footprint","pins"]}
        })
    );
}

#[test]
fn amending_away_the_source_commit_requires_a_retained_reference() {
    let (p, _, _) = board();
    let source = commit(&p);
    let frozen = p.ok(&["release", "board", "reader@1"]);
    p.git(&["add", ".engtrace/releases"]);
    p.git(&[
        "commit",
        "--amend",
        "-qm",
        "Combine the design and manifest",
    ]);
    let check = p.fail(&["verify", "board"], 1);
    assert_eq!(codes(&check), BTreeSet::from(["unretained-commit"]));
    assert_eq!(check["diagnostics"][0]["commit"], source);
    assert_eq!(check["data"], frozen);
    let bill = p.fail(&["bom", "--release", "board"], 1);
    assert_eq!(bill["data"], frozen["bom"]);
    assert_eq!(codes(&bill), codes(&check));
    p.git(&["tag", "board-inputs", &source]);
    assert_eq!(p.ok(&["verify", "board"]), frozen);
    let copy = Project::new();
    copy.git(&["clone", "-q", "--no-local", p.root.to_str().unwrap(), "."]);
    assert_eq!(copy.ok(&["verify", "board"]), frozen);
    // A worktree starting an orphan branch can still read the tagged inputs.
    copy.git(&["symbolic-ref", "HEAD", "refs/heads/fresh"]);
    assert_eq!(copy.ok(&["verify", "board"]), frozen);
}

#[test]
fn identify_the_missing_release_commit_and_recover_a_shallow_clone() {
    let (p, _) = unit("Short history");
    let source = commit(&p);
    let release = p.ok(&["release", "reference", "unit@1"]);
    p.commit("Freeze the configuration");
    let copy = Project::new();
    let remote = format!("file://{}", p.root.display());
    copy.git(&["clone", "-q", "--depth", "1", &remote, "."]);
    let failure = copy.fail(&["verify", "reference"], 2);
    let message = failure["diagnostics"][0]["message"].as_str().unwrap();
    assert!(
        message.contains(&source) && message.contains("shallow"),
        "{message}"
    );
    copy.git(&["fetch", "-q", "--deepen=1", "origin"]);
    assert_eq!(copy.ok(&["verify", "reference"]), release);
    assert_eq!(copy.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_variant_needs_materials_with_roles_and_consistent_omissions() {
    let (p, config, mut lines) = board();
    let check = ["check", "--config", "reader"];
    lines.as_array_mut().unwrap().extend([
        json!({"slot":"extra","item":"res@1"}),
        json!({"slot":"substrate","item":"res@1","design":"board@1"}),
    ]);
    p.revise("parts", json!({"lines":lines}));
    reselect(&p, config, json!({"roots":["parts@2"]}));
    let report = p.fail(&check, 1);
    assert_eq!(
        codes(&report),
        BTreeSet::from(["conflicting-material", "no-role"])
    );
    p.revise(
        "parts",
        json!({"variants":["normal","extra"],"lines":[
            {"slot":"extra","item":"res@1","role":"Test link","variants":["extra"]}
        ]}),
    );
    p.revise("reader", json!({"roots":["parts@3"]}));
    let report = p.fail(&check, 1);
    assert!(codes(&report).contains("empty-bom"));
    assert!(codes(&p.fail(&["bom", "reader"], 2)).contains("empty-bom"));
}
