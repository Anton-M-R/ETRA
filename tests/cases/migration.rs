//! Reopen the original Python and early Rust releases in clean Git repositories.

use crate::support::*;

const FIXTURE: &str = include_str!("../fixtures/python-v1.json");

/// The original timing record spells its delay as `2e-06`. The Git tree needs those exact bytes.
fn python_float(number: f64) -> String {
    let text = format!("{number:?}");
    match text.split_once('e') {
        Some((mantissa, exponent)) => {
            let exponent: i32 = exponent.parse().unwrap();
            format!("{mantissa}e{exponent:+03}")
        }
        None => text,
    }
}

fn python_write(value: &Value, out: &mut String, depth: usize) {
    let indent = "  ".repeat(depth + 1);
    match value {
        Value::Object(object) if !object.is_empty() => {
            let mut members: Vec<_> = object.iter().collect();
            members.sort_by_key(|(key, _)| key.as_str());
            out.push('{');
            for (i, (key, child)) in members.into_iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "\n" });
                out.push_str(&indent);
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push_str(": ");
                python_write(child, out, depth + 1);
            }
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push('}');
        }
        Value::Array(values) if !values.is_empty() => {
            out.push('[');
            for (i, child) in values.iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "\n" });
                out.push_str(&indent);
                python_write(child, out, depth + 1);
            }
            out.push('\n');
            out.push_str(&"  ".repeat(depth));
            out.push(']');
        }
        Value::Number(number) if number.is_f64() => {
            out.push_str(&python_float(number.as_f64().unwrap()));
        }
        other => out.push_str(&other.to_string()),
    }
}

/// Match `json.dumps(value, sort_keys=True, ensure_ascii=False, indent=2) + "\n"`.
/// Format-1 digests and the fixture commit depend on these exact bytes.
pub(super) fn python_json(value: &Value) -> String {
    let mut out = String::new();
    python_write(value, &mut out, 0);
    out.push('\n');
    out
}

/// Rebuild the fixture repository. Fixed identities and dates reproduce the original commit.
fn restore(p: &Project, files: &Value) -> String {
    p.git(&["init", "-q", "--object-format=sha1"]);
    for (name, value) in files.as_object().unwrap() {
        match value {
            Value::String(text) => p.write(name, text),
            record => p.write(name, python_json(record)),
        };
    }
    p.git(&["-c", "core.autocrlf=false", "add", "."]);
    let tree = p.git(&["write-tree"]);
    let mut commit = p.git_command();
    commit.args(["commit-tree", &tree, "-m", "Synthetic inputs"]);
    for role in ["AUTHOR", "COMMITTER"] {
        commit
            .env(format!("GIT_{role}_NAME"), "Example")
            .env(format!("GIT_{role}_EMAIL"), "fixture@example.invalid")
            .env(format!("GIT_{role}_DATE"), "2026-01-01T00:00:00 +0000");
    }
    let output = commit.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let commit = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    p.git(&["update-ref", "HEAD", &commit]);
    commit
}

#[test]
fn existing_revision_hashes_and_released_bom_survive() {
    let old: Value = serde_json::from_str(FIXTURE).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/original.json", release.to_string());
    assert_eq!(p.ok(&["verify", "original"]), *release);
    assert_eq!(p.ok(&["bom", "--release", "original"]), release["bom"]);
    for (pin, digest) in release["records"].as_object().unwrap() {
        assert_eq!(p.ok(&["show", pin])["digest"], *digest, "{pin}");
    }
    let next = p.cli(&["save", "-"], Some(old["edit"].clone()), 0);
    assert_eq!(next["data"], old["next"]);
    p.write("design/sensor.c", "changed");
    let report = p.fail(&["check", "--config", "kit"], 1);
    assert!(codes(&report).contains("changed"));
    assert_eq!(p.ok(&["verify", "original"]), *release);
}

#[test]
fn format_two_can_rebuild_its_unbound_bill_but_cannot_issue_it_again() {
    // Produced by the earlier Rust writer at 5cc942c, before design links.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-2.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/gauge.json", release.to_string());
    assert_eq!(p.ok(&["verify", "gauge"]), *release);
    assert_eq!(p.ok(&["bom", "--release", "gauge"]), release["bom"]);
    let blocked = p.fail(&["release", "new", "kit@1"], 1);
    assert_eq!(codes(&blocked), BTreeSet::from(["missing-material"]));
    assert_eq!(blocked["diagnostics"][0]["pin"], "spacer@1");
}

#[test]
fn silent_native_exclusions_are_preserved_in_history_and_reviewed_for_new_bills() {
    // Produced at 40367e9. The socket supplies R2, but the original bill never said so.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-3.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/socket.json", release.to_string());
    assert_eq!(p.ok(&["verify", "socket"]), *release);
    assert_eq!(p.ok(&["bom", "--release", "socket"]), release["bom"]);
    let blocked = p.fail(&["release", "silent", "kit@1"], 1);
    assert_eq!(codes(&blocked), BTreeSet::from(["critical-omission"]));
    assert_eq!(blocked["diagnostics"][0]["ref"], "R2");
    let review = p.ok(&["review", "kit"]);
    let flags = &review["native_omissions"];
    assert_eq!(flags[0]["position"], "circuit@1:H1");
    assert_eq!(flags[0]["exclude_from_bom"], true);
    assert_eq!(flags[0]["dnp"], false);
    assert_eq!(flags[1]["position"], "circuit@1:R2");
    assert_eq!(flags[1]["dnp"], true);
    assert_eq!(flags[1]["critical"], true);
    assert_eq!(flags[1]["coupled"], json!(["R1"]));
    assert_eq!(&p.ok(&["bom", "kit"])["native_omissions"], flags);

    p.revise(
        "parts",
        json!({"omit":[{"position":"circuit@1:R2","reason":"The socket supplies the low side"}]}),
    );
    p.revise("kit", json!({"roots":["parts@2"]}));
    let entry = &p.ok(&["review", "kit"])["omissions"][0];
    assert_eq!(entry["critical"], true);
    assert_eq!(entry["coupled"], json!(["R1"]));
    assert_eq!(entry["reason"], "The socket supplies the low side");
    assert_eq!(
        p.ok(&["check", "--config", "kit"])["critical_omissions"],
        json!([entry])
    );
    p.commit("Explain the absent critical role");
    let current = p.ok(&["release", "documented", "kit@2"]);
    assert_eq!(current["format"], RELEASE_FORMAT);
    assert_eq!(current["project_path"], ".");
    assert_eq!(current["retests"], json!([]));
    let bill = &current["bom"];
    assert_eq!(&bill["native_omissions"], flags);
    assert_eq!(bill["omissions"][0]["position"], "circuit@1:R2");
    assert_eq!(bill["totals"][0]["installed"], 1);
    p.write("fixture/source.json", "{}");
    assert_eq!(&p.ok(&["bom", "--release", "documented"]), bill);
    assert_eq!(p.ok(&["verify", "socket"]), *release);
}

#[test]
fn a_contradicted_baseline_is_recoverable_without_qualifying_the_design() {
    // At 0338229 a new ID for the same drawing concealed a failed measurement.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-4.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    let file = ".engtrace/releases/door.json";
    p.write(file, release.to_string());
    let check = p.fail(&["verify", "door"], 1);
    assert!(codes(&check).contains("conflicting-evidence"));
    assert_eq!(check["data"], *release);
    let bill = p.fail(&["bom", "--release", "door"], 1);
    assert_eq!(bill["data"], release["bom"]);
    assert_eq!(bill["diagnostics"], check["diagnostics"]);
    assert_eq!(
        p.fail(&["release", "again", "kit@1"], 1)["data"],
        Value::Null
    );
    assert!(!p.root.join(".engtrace/releases/again.json").exists());

    let mut forged = release.clone();
    forged.as_object_mut().unwrap().remove("digest");
    forged["bom"]["totals"] = json!([]);
    forged["digest"] = super::release::seal(&forged).into();
    p.write(file, forged.to_string());
    let rejected = p.fail(&["bom", "--release", "door"], 2);
    assert!(codes(&rejected).contains("modified"));
    assert!(rejected["data"].is_null());
}

#[test]
fn an_earlier_writer_could_leave_a_valid_repeat_out_of_the_frozen_records() {
    // At 0338229 the renumbered drawing needed no repeat. The original source
    // commit still has a reviewed repeat against the current drawing.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-4.json")).unwrap();
    let files = merge(old["files"].clone(), old["resolved"]["files"].clone());
    let release = &old["resolved"]["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &files), release["commit"]);
    p.write(".engtrace/releases/resolved.json", release.to_string());
    assert!(release["records"].get("probe@2").is_none());
    assert_eq!(p.ok(&["verify", "resolved"]), *release);
    assert_eq!(p.ok(&["bom", "--release", "resolved"]), release["bom"]);
    // The configuration explicitly selects reading@1 in every format.
    let mut missing = release.clone();
    missing.as_object_mut().unwrap().remove("digest");
    for key in ["records", "reviews"] {
        missing[key].as_object_mut().unwrap().remove("reading@1");
    }
    missing["digest"] = super::release::seal(&missing).into();
    p.write(".engtrace/releases/resolved.json", missing.to_string());
    assert!(codes(&p.fail(&["verify", "resolved"], 2)).contains("modified"));
    p.write(".engtrace/releases/resolved.json", release.to_string());

    let current = p.ok(&["release", "updated", "kit@1"]);
    assert_eq!(current["format"], RELEASE_FORMAT);
    assert!(current["records"]["probe@2"].is_string());
    let failed = p.ok(&["show", "probe@1"]);
    assert_eq!(
        current["retests"],
        json!([{
            "failure":"probe@1","failure_digest":failed["digest"],"repeat":"probe@2"
        }])
    );
    assert_eq!(
        p.ok(&["check", "--config", "kit"])["retests"],
        current["retests"]
    );
    assert_eq!(current["bom"], release["bom"]);
    assert_eq!(p.ok(&["verify", "updated"]), current);

    // Re-sealing an old selection under the new format cannot drop the repeat.
    let mut forged = release.clone();
    forged.as_object_mut().unwrap().remove("digest");
    forged["name"] = json!("updated");
    forged["format"] = current["format"].clone();
    forged["project_path"] = current["project_path"].clone();
    forged["retests"] = json!([]);
    forged["digest"] = super::release::seal(&forged).into();
    p.write(".engtrace/releases/updated.json", forged.to_string());
    assert!(codes(&p.fail(&["verify", "updated"], 2)).contains("modified"));
}

#[test]
fn separate_checks_of_derived_limits_do_not_establish_a_joint_fit() {
    // At 23ddf9d each drawing had a local constraint derived from the joint.
    // The writer credited two independent checks as proof of the fit.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-5.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/independent.json", release.to_string());
    let sides = json!(["hole@1", "pin@1"]);
    for cmd in [
        &["check", "--config", "unit@1"][..],
        &["release", "separate", "unit@1"],
        &["verify", "independent"],
    ] {
        let reply = p.fail(cmd, 1);
        assert_eq!(codes(&reply), BTreeSet::from(["fit"]));
        assert_eq!(reply["diagnostics"].as_array().unwrap().len(), 1);
        assert_eq!(reply["diagnostics"][0]["pin"], "joint@1");
        assert_eq!(reply["diagnostics"][0]["subjects"], sides);
        if cmd[0] == "verify" {
            assert_eq!(reply["data"], *release);
        }
    }

    p.save("slide","test","Check the clearance together",json!({
        "uses":["joint@1"],"mode":"measurement","method":"Fit gauge","conditions":"Maximum material"
    }));
    p.write("fit.log", "Minimum clearance 0.21 mm");
    p.save(
        "fit",
        "evidence",
        "Combined check",
        json!({
            "test":"slide@1","subjects":sides,"outcome":"pass","conditions":"Maximum material",
            "observed":"Minimum clearance 0.21 mm","sources":["fit.log"]
        }),
    );
    p.revise("unit", json!({"evidence":["hole-ok@1","pin-ok@1","fit@1"]}));
    p.commit("Measure the assembled clearance");
    let current = p.ok(&["release", "assembled", "unit@2"]);
    let joint = current["matrix"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["requirement"] == "joint@1")
        .unwrap();
    assert_eq!(joint["fit_subjects"], sides);
    assert_eq!(joint["passes"], json!(["fit@1"]));
    assert_eq!(p.ok(&["verify", "assembled"]), current);
    assert_eq!(p.fail(&["verify", "independent"], 1)["data"], *release);
}

#[test]
fn an_unusable_repeat_outside_the_old_selection_does_not_hide_the_frozen_bill() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-4.json")).unwrap();
    for changed in [false, true] {
        let p = Project::new();
        let mut files = merge(old["files"].clone(), old["resolved"]["files"].clone());
        if changed {
            files["fixture/test.txt"] = json!("Edited before the original release\n");
        } else {
            files.as_object_mut().unwrap().remove("fixture/test.txt");
        }
        let mut release = old["resolved"]["release"].clone();
        release["commit"] = json!(restore(&p, &files));
        release.as_object_mut().unwrap().remove("digest");
        release["digest"] = super::release::seal(&release).into();
        p.write(".engtrace/releases/resolved.json", release.to_string());
        let reply = p.fail(&["verify", "resolved"], 1);
        assert_eq!(reply["data"], release);
        assert_eq!(reply["diagnostics"].as_array().unwrap().len(), 1);
        assert_eq!(
            conflict(&reply)["rejected_retests"],
            json!([{"pin":"probe@2","reason":"stale"}])
        );
        let bill = p.fail(&["bom", "--release", "resolved"], 1);
        assert_eq!(bill["data"], release["bom"]);
        assert_eq!(bill["diagnostics"], reply["diagnostics"]);
        assert!(p.fail(&["release", "again", "kit@1"], 1)["data"].is_null());
    }
}

#[test]
fn a_derived_constraint_does_not_make_an_interface_an_implementation() {
    // At 16a55b6 an inspection of the channel map qualified the reader itself.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-7.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/original.json", release.to_string());
    for command in [
        &["check", "--config", "unit"][..],
        &["release", "partial", "unit@1"],
        &["verify", "original"],
    ] {
        let reply = p.fail(command, 1);
        assert_eq!(codes(&reply), BTreeSet::from(["unverified"]));
        assert_eq!(reply["diagnostics"][0]["pin"], "read@1");
        if command[0] == "verify" {
            assert_eq!(reply["data"], *release);
            assert_eq!(reply["data"]["matrix"][2]["passes"], json!(["reading@1"]));
        } else if command[0] == "check" {
            assert_eq!(
                reply["data"]["matrix"][2]["rejected"][0]["reason"],
                "no-implementation"
            );
        }
    }

    p.revise("reading", json!({"subjects":["map@1","sensor@1"]}));
    p.revise(
        "unit",
        json!({"evidence":["reading@2","channel@1","joint@1"]}),
    );
    p.commit("Check the reading on a sensor");
    let corrected = p.ok(&["release", "tested", "unit@2"]);
    assert_eq!(corrected["format"], RELEASE_FORMAT);
    assert_eq!(p.ok(&["verify", "tested"]), corrected);
    assert_eq!(p.fail(&["verify", "original"], 1)["data"], *release);
}

#[test]
fn a_shared_calculation_does_not_make_two_devices_one_test_subject() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-8.json")).unwrap();
    let partial = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), partial["commit"]);
    p.write(".engtrace/releases/partial.json", partial.to_string());
    p.write(
        ".engtrace/releases/complete.json",
        old["complete"].to_string(),
    );

    // Both results used the same design. Only one named both devices.
    assert_eq!(p.ok(&["verify", "complete"]), old["complete"]);
    for command in [
        &["check", "--config", "unit"][..],
        &["release", "again", "unit@1"],
        &["verify", "partial"],
    ] {
        let reply = p.fail(command, 1);
        assert_eq!(codes(&reply), BTreeSet::from(["untested-design"]));
        assert_eq!(reply["diagnostics"][0]["pin"], "sensor@1");
        if command[0] == "verify" {
            assert_eq!(reply["data"], *partial);
        } else if command[0] == "check" {
            assert_eq!(
                reply["data"]["matrix"][0]["missing_subjects"],
                json!(["sensor@1"])
            );
        }
    }
    p.ok(&["release", "qualified", "tested@1"]);
}

#[test]
fn coupling_declared_once_is_visible_from_either_leg_without_rewriting_a_bill() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-9.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/old.json", release.to_string());
    let lower = &release["bom"]["lines"][1];
    assert_eq!(lower["position"], "meter@1:R2");
    assert!(lower["details"].get("coupled").is_none());
    assert_eq!(p.ok(&["verify", "old"]), *release);
    assert_eq!(p.ok(&["bom", "--release", "old"]), release["bom"]);
    assert!(p.edit("lower").get("coupled").is_none());

    let bill = p.ok(&["bom", "kit"]);
    for (i, key, peer) in [(0, "meter:R1", "R2"), (1, "meter:R2", "R1")] {
        let why = p.ok(&["why", key, "--config", "kit"]);
        let fit = p.ok(&[
            "fit",
            key,
            "--nominal",
            "10000",
            "--unit",
            "ohm",
            "--tolerance",
            "1%",
        ]);
        assert_eq!(why["position"]["coupled"], json!([peer]));
        assert_eq!(fit["coupled"], json!([peer]));
        assert_eq!(bill["lines"][i]["details"]["coupled"], json!([peer]));
        let query = p.ok(&["impact", key, "--config", "kit"]);
        let affected = nodes(&query);
        assert!(affected.contains("upper@1") && affected.contains("lower@1"));
    }

    let updated = p.ok(&["release", "both", "kit@1"]);
    assert_eq!(updated["format"], RELEASE_FORMAT);
    assert_eq!(
        updated["bom"]["lines"][1]["details"]["coupled"],
        json!(["R1"])
    );
    assert_eq!(p.ok(&["verify", "both"]), updated);
    assert_eq!(p.ok(&["verify", "old"]), *release);
}

#[test]
fn shared_requirement_needs_coverage_on_each_implementation() {
    // At b47b8d5 temperature on A and logging on B could qualify B for temperature.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-6.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/baseline.json", release.to_string());
    for command in [
        &["check", "--config", "kit"][..],
        &["release", "partial", "kit@1"],
        &["verify", "baseline"],
    ] {
        let reply = p.fail(command, 1);
        assert_eq!(codes(&reply), BTreeSet::from(["partial-coverage"]));
        assert_eq!(reply["diagnostics"][0]["pin"], "temp@1");
        assert_eq!(reply["diagnostics"][0]["subjects"], json!(["modb@1"]));
        if command[0] == "verify" {
            assert_eq!(reply["data"], *release);
        }
        if command[0] == "check" {
            assert!(strings(&reply["data"]["needs_review"]).contains("modb@1"));
        }
    }
    let matrix = p.ok(&["matrix", "kit"]);
    assert_eq!(matrix[0], release["matrix"][0]);
    assert_eq!(matrix[1]["passes"], json!(["r-temp@1"]));
    assert_eq!(matrix[1]["missing_subjects"], json!(["modb@1"]));

    // Independent tests and a test of their common assembly are both valid.
    let temperature = |id: &str, subject: &str| {
        p.ok(&[
            "run",
            "--id",
            id,
            "--test",
            "ttemp@1",
            "--subject",
            subject,
            "--tool",
            "sh",
            "--reviewed-by",
            "Example",
            "--",
            "sh",
            "src/t.sh",
        ]);
    };
    temperature("second", "modb@1");
    p.revise("kit", json!({"evidence":["r-temp@1","second@1","r-log@1"]}));
    p.ok(&["check", "--config", "kit"]);
    p.save(
        "pair",
        "assembly",
        "Both displays",
        json!({"uses":["moda@1","modb@1"]}),
    );
    temperature("together", "pair@1");
    p.revise(
        "kit",
        json!({"roots":["pair@1"],"evidence":["together@1","r-log@1"]}),
    );
    p.commit("Check both modules in the assembly");
    let current = p.ok(&["release", "complete", "kit@3"]);
    assert_eq!(p.ok(&["verify", "complete"]), current);
    assert_eq!(current["matrix"][1]["passes"], json!(["together@1"]));
    assert_eq!(p.fail(&["verify", "baseline"], 1)["data"], *release);
}

#[test]
fn a_new_assembly_number_on_the_same_purchase_does_not_clear_a_failure() {
    // At 3092c43, both checks passed after the same lead received a new ID.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-10.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/old.json", release.to_string());
    p.write(".engtrace/releases/linked.json", old["linked"].to_string());

    let blocked = p.fail(&["check", "--config", "unit"], 1);
    let issue = conflict(&blocked);
    assert_eq!(issue["pin"], "short@1");
    assert_eq!(issue["subjects"], json!(["lead2@1"]));
    assert_eq!(
        strings(&issue["targets"]),
        BTreeSet::from(["route@1", "list@2"])
    );
    assert!(p.fail(&["release", "other", "unit@1"], 1)["data"].is_null());
    let verify = p.fail(&["verify", "old"], 1);
    assert_eq!(conflict(&verify)["pin"], "short@1");
    assert_eq!(verify["data"], *release);
    assert_eq!(
        p.fail(&["bom", "--release", "old"], 1)["data"],
        release["bom"]
    );
    assert_eq!(p.ok(&["verify", "linked"]), old["linked"]);
    let next = p.ok(&["release", "new", "checked@1"]);
    assert_eq!(next["format"], RELEASE_FORMAT);
    assert_eq!(next["retests"][0]["repeat"], "repeat@1");
    assert_eq!(p.ok(&["verify", "new"]), next);
    let brief = p.ok(&["context", "lead2", "--config", "checked@1"]);
    assert_eq!(brief["checks"][0]["retests"], json!(["short@1"]));
    let prior = &brief["outside"]["revisions"][0];
    assert_eq!(prior["pin"], "short@1");
    assert_eq!(prior["outcome"], "fail");
    assert!(prior.get("observed").is_none());

    // Another assembly and bill can use the same SKU and requirement.
    p.save(
        "spare",
        "assembly",
        "Spare harness",
        json!({"uses":["route@1"]}),
    );
    p.save(
        "spares",
        "bom",
        "Spares",
        json!({"uses":["spare@1"],
        "lines":[{"slot":"line","item":"cord@1","role":"Bridge the panels"}]}),
    );
    let mut test = p.edit("measure");
    test["id"] = json!("inspect");
    test["base"] = Value::Null;
    test["uses"] = json!(["route@1", "spares@1"]);
    p.review(test);
    let mut result = p.edit("fine");
    result["id"] = json!("spare-check");
    result["base"] = Value::Null;
    result["test"] = json!("inspect@1");
    result["subjects"] = json!(["spare@1"]);
    p.review(result);
    p.save(
        "second",
        "configuration",
        "Independent",
        json!({"roots":["spares@1"],"evidence":["spare-check@1"]}),
    );
    p.ok(&["check", "--config", "second"]);
}

#[test]
fn a_selected_parent_bill_pins_the_purchased_member_for_an_assembly_test() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-10.json")).unwrap();
    let p = Project::new();
    restore(&p, &old["files"]);
    p.save(
        "outer",
        "assembly",
        "Bench unit",
        json!({"uses":["lead2@1"]}),
    );
    p.save(
        "full",
        "bom",
        "Bench bill",
        json!({"uses":["outer@1"],"lines":[{"slot":"cable","item":"list@2"}]}),
    );
    p.revise("measure", json!({"uses":["route@1","full@1"]}));
    p.revise(
        "repeat",
        json!({"test":"measure@3","subjects":["outer@1","lead2@1"]}),
    );
    p.revise(
        "checked",
        json!({"roots":["full@1"],"evidence":["repeat@2"]}),
    );
    let outputs = p.ok(&["review", "checked"]);
    assert!(strings(&outputs["evidence"][0]["subject_designs"]).contains("lead2@1"));
    p.ok(&["check", "--config", "checked"]);
    p.revise("checked", json!({"roots":["list@2"]}));
    let unselected = p.ok(&["review", "checked"]);
    assert!(!strings(&unselected["evidence"][0]["subject_designs"]).contains("lead2@1"));
    let stale = p.fail(&["check", "--config", "checked"], 1);
    assert_eq!(stale["data"]["matrix"][0]["passes"], json!([]));
}

#[test]
fn an_objection_to_a_clarification_is_visible_on_the_earlier_requirement() {
    // At bc1627a an objection to the title correction was silently dropped.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-11.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/old.json", release.to_string());
    let recovered = p.fail(&["verify", "old"], 1);
    assert_eq!(recovered["data"], *release);
    assert_eq!(codes(&recovered), BTreeSet::from(["challenge"]));
    assert_eq!(recovered["diagnostics"][0]["pin"], "signal@1");
    assert_eq!(
        p.ok(&["find", "color@1", "--config", "kit"])["matches"][0]["challenge_in"],
        json!(["kit@1"])
    );
    let blocked = p.fail(&["context", "color", "--config", "kit"], 1);
    assert_eq!(blocked["data"]["target"]["pin"], "signal@1");
    assert_eq!(blocked["data"]["from_challenge"]["target"], "signal@2");
    assert_eq!(blocked["data"]["challenges"][0]["causes"], json!([]));
    assert!(p.fail(&["release", "held", "kit@1"], 1)["data"].is_null());
    p.revise("color",json!({"answer":"Only the indicator color is in this inspection. State identification has a separate test.","support":["seen@1"]}));
    p.commit("Answer the question on the clarification");
    let new = p.ok(&["release", "updated", "kit@1"]);
    assert_eq!(new["format"], RELEASE_FORMAT);
    assert_eq!(new["challenges"]["color@2"]["target"], "signal@2");
    assert_eq!(p.ok(&["verify", "updated"]), new);
    assert_eq!(p.fail(&["verify", "old"], 1)["data"], *release);
}

#[test]
fn releases_keep_leads_to_earlier_objections_apart_from_credited_answers() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-14.json")).unwrap();
    let release = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), release["commit"]);
    p.write(".engtrace/releases/old.json", release.to_string());
    assert_eq!(p.ok(&["verify", "old"]), *release);
    let current = p.ok(&["release", "replacement", "kit@2"]);
    assert_eq!(
        current["previous_questions"]["glare@1"],
        json!({
            "digest":p.ok(&["show","glare@1"])["digest"],
            "previous_selection":"kit@1","previous_target":"led@1","possible_replacements":["beacon@1"]
        })
    );
    assert!(current.get("challenges").is_none());
    assert_eq!(current["format"], RELEASE_FORMAT);
    p.revise("kit", json!({"reason":"Clarify the operating mode"}));
    p.commit("Add an explanation");
    let later = p.ok(&["release", "later", "kit@3"]);
    assert_eq!(later["previous_questions"], current["previous_questions"]);
    assert_eq!(p.ok(&["verify", "old"]), *release);
    assert_eq!(p.ok(&["verify", "replacement"]), current);
    assert_eq!(p.ok(&["verify", "later"]), later);
}

#[test]
fn a_format_26_kit_keeps_its_original_manifest_and_reports_the_failed_spare() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-26.json")).unwrap();
    let original = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), original["commit"]);
    p.write(".engtrace/releases/old.json", original.to_string());
    let verified = p.fail(&["verify", "old"], 1);
    assert_eq!(verified["data"], *original);
    assert_eq!(conflict(&verified)["subjects"], json!(["spare@1"]));
    let held = p.fail(&["release", "again", "kit@1"], 1);
    assert_eq!(conflict(&held)["pin"], "low@1");
    assert_eq!(conflict(&held)["subjects"], json!(["spare@1"]));
}

#[test]
fn an_old_run_with_a_dot_prefix_still_received_the_whole_file() {
    // The format 22 run checked 90 g. Format 24 accepted it after the mass
    // changed to 110 g because only the limit was bound to the evidence.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-24.json")).unwrap();
    let original = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), original["commit"]);
    p.write(".engtrace/releases/old.json", original.to_string());
    let saved = p.fail(&["verify", "old"], 1);
    assert_eq!(saved["data"], *original);
    assert_eq!(codes(&saved), BTreeSet::from(["execution-inputs"]));
    let held = p.fail(&["check", "--config", "kit"], 1);
    assert!(codes(&held).contains("execution-inputs"));
    assert_eq!(held["data"]["matrix"][0]["passes"], json!([]));
    let run = p.fail(
        &[
            "run",
            "--id",
            "repeat",
            "--test",
            "weigh@1",
            "--subject",
            "shoe@1",
            "--tool",
            "grep",
            "--",
            "grep",
            "-q",
            "90",
            "./design/guide.json",
        ],
        1,
    );
    assert!(run["data"]["hashes"]["design/guide.json"].is_string());
    assert_eq!(run["data"]["execution"]["exit"], 1);
}

#[test]
fn a_title_correction_cannot_split_a_joint_limit_across_matrix_rows() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-22.json")).unwrap();
    let original = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), original["commit"]);
    p.write(".engtrace/releases/old.json", original.to_string());
    let args = ["check", "--config", "kit"];
    let held = p.fail(&args, 1);
    assert!(codes(&held).contains("fit"));
    let rows = held["data"]["matrix"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row["fit_subjects"], json!(["arm@1", "shoe@1"]));
        assert_eq!(row["rejected"][0]["reason"], "missing-side");
    }
    let saved = p.fail(&["verify", "old"], 1);
    assert_eq!(saved["data"], *original);
    assert!(codes(&saved).contains("fit"));
    p.write("design/arm.txt", "Mass 42 g");
    p.revise("arm", json!({}));
    p.write("design/combined.txt", "Installed mass 97 g");
    p.save(
        "combined",
        "evidence",
        "Combined mass",
        json!({
            "subjects":["arm@2","shoe@1"],"test":"weigh@1","outcome":"pass",
            "observed":"97 g","conditions":"All parts installed","sources":["design/combined.txt"]
        }),
    );
    p.revise(
        "kit",
        json!({"roots":["arm@2","shoe@1"],"evidence":["combined@1"]}),
    );
    p.commit("Check both parts together");
    let new = p.ok(&["release", "fixed", "kit@2"]);
    for row in new["matrix"].as_array().unwrap() {
        assert_eq!(row["passes"], json!(["combined@1"]));
    }
    assert_eq!(p.ok(&["verify", "fixed"]), new);
}

#[test]
fn an_exact_chain_through_a_draft_keeps_the_failure_and_the_original_release() {
    // The format 21 writer accepted an independent pass on the final drawing.
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-21.json")).unwrap();
    let original = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), original["commit"]);
    p.write(".engtrace/releases/old.json", original.to_string());
    let held = p.fail(&["verify", "old"], 1);
    assert_eq!(held["data"], *original);
    assert_eq!(conflict(&held)["subjects"], json!(["lid@1"]));
    let check = p.fail(&["check", "--config", "kit"], 1);
    assert_eq!(conflict(&check)["pin"], "trial@1");
    p.revise("inspection", json!({"retests":["trial@1"]}));
    p.revise("kit", json!({"evidence":["inspection@2"]}));
    p.commit("Repeat the check on the final lid");
    let new = p.ok(&["release", "fixed", "kit@2"]);
    assert_eq!(new["retests"][0]["failure"], "trial@1");
    assert!(new["records"].get("sample@1").is_none());
    assert_eq!(p.ok(&["verify", "fixed"]), new);
    assert_eq!(p.fail(&["verify", "old"], 1)["data"], *original);
}

#[test]
fn a_trial_that_follows_a_new_number_also_points_to_the_earlier_question() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-20.json")).unwrap();
    let original = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), original["commit"]);
    p.write(".engtrace/releases/old.json", original.to_string());
    assert_eq!(p.ok(&["verify", "old"]), *original);
    let context = p.ok(&["context", "lid", "--config", "kit"]);
    let lead = &context["challenges"][0];
    assert_eq!(lead["pin"], "flex@1");
    assert_eq!(lead["status"], "previous-design");
    assert_eq!(lead["blocking"], false);
    assert_eq!(lead["previous_target"], "cover@1");
    assert_eq!(lead["possible_replacements"], json!(["lid@1"]));
    let found = p.ok(&["find", "flex", "--config", "kit"]);
    assert_eq!(found["matches"][0]["predecessor_in"], json!(["kit@1"]));
    p.commit("Keep the original release");
    let new = p.ok(&["release", "current", "kit@1"]);
    assert_eq!(new["format"], RELEASE_FORMAT);
    assert_eq!(new["retests"], original["retests"]);
    let question = &new["previous_questions"]["flex@1"];
    assert_eq!(question["previous_selection"], Value::Null);
    assert_eq!(question["possible_replacements"], json!(["lid@1"]));
    assert!(new.get("challenges").is_none());
    assert_eq!(p.ok(&["verify", "current"]), new);
    assert_eq!(p.ok(&["verify", "old"]), *original);
}

#[test]
fn an_explicit_predecessor_keeps_the_objection_open_in_the_first_selection() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/format-19.json")).unwrap();
    let original = &old["release"];
    let p = Project::new();
    assert_eq!(restore(&p, &old["files"]), original["commit"]);
    p.write(".engtrace/releases/old.json", original.to_string());
    let verification = p.fail(&["verify", "old"], 1);
    assert_eq!(verification["data"], *original);
    assert_eq!(codes(&verification), BTreeSet::from(["challenge"]));
    let context = p.fail(&["context", "beacon", "--config", "kit"], 1);
    let lead = &context["data"]["challenges"][0];
    assert_eq!(lead["status"], "open");
    assert_eq!(lead["blocking"], true);
    assert_eq!(lead["next"], json!(["history", "glare@1"]));
    assert_eq!(lead["target"], "led@1");
    assert_eq!(lead["selected"], "beacon@1");
    let found = p.ok(&["find", "glare", "--config", "kit"]);
    let row = &found["matches"][0];
    assert_eq!(row["key"], "glare@1");
    assert_eq!(row["challenge_in"], json!(["kit@3"]));
    p.save(
        "line",
        "configuration",
        "First numbered run",
        json!({"roots":["beacon@1"],"evidence":["seen@1"]}),
    );
    p.commit("Assign a number to the indicator");
    assert!(codes(&p.fail(&["release", "first", "line@1"], 1)).contains("challenge"));
    p.write(
        "design/daylight.txt",
        "Blue indication visible at 100 klx from the operator seat",
    );
    p.save(
        "day",
        "test",
        "Inspect in daylight",
        json!({
            "uses":["signal@1"],"mode":"inspection","method":"Read the indication from the seat",
            "conditions":"Direct sun at 100 klx"
        }),
    );
    p.save("sun","evidence","Daylight reading",json!({
        "test":"day@1","subjects":["beacon@1"],"outcome":"pass","observed":"Blue indication visible",
        "conditions":"Direct sun at 100 klx","sources":["design/daylight.txt"]
    }));
    p.revise("line", json!({"evidence":["sun@1"]}));
    p.revise("glare",json!({"answer":"The operator read the blue indication in direct sun.","support":["sun@1"]}));
    p.commit("Check visibility on the numbered unit");
    let current = p.ok(&["release", "first", "line@2"]);
    assert_eq!(current["format"], RELEASE_FORMAT);
    let answer = &current["challenges"]["glare@2"];
    assert_eq!(answer["target"], "led@1");
    assert_eq!(answer["support_by_subject"]["beacon@1"], json!(["sun@1"]));
    assert!(current.get("previous_questions").is_none());
    assert!(current["records"].get("led@1").is_none());
    assert_eq!(p.ok(&["verify", "first"]), current);
    assert_eq!(p.fail(&["verify", "old"], 1)["data"], *original);
}

#[test]
fn an_edited_replacement_keeps_the_failure_and_the_earlier_question() {
    // At dbdac22 a renumber followed by an edit lost the failure.
    // At 3a742c7 a draft edit followed by a renumber still lost it.
    // At 62cded4 an unrelated service assembly removed the hold.
    // At 63c9e8f selecting both numbers in a service kit did the same.
    for (fixture, subject, repeat) in [
        (
            include_str!("../fixtures/format-18.json"),
            "beacon@1",
            "seen@2",
        ),
        (
            include_str!("../fixtures/format-17.json"),
            "beacon@1",
            "seen@2",
        ),
        (
            include_str!("../fixtures/format-16.json"),
            "beacon@1",
            "seen@2",
        ),
        (
            include_str!("../fixtures/format-15.json"),
            "beacon@2",
            "seen@3",
        ),
    ] {
        let old: Value = serde_json::from_str(fixture).unwrap();
        let release = &old["release"];
        let p = Project::new();
        assert_eq!(restore(&p, &old["files"]), release["commit"]);
        p.write(".engtrace/releases/old.json", release.to_string());
        let recovered = p.fail(&["verify", "old"], 1);
        assert_eq!(recovered["data"], *release);
        assert_eq!(conflict(&recovered)["pin"], "bench@1");
        let blocked = p.fail(&["check", "--config", "kit"], 1);
        assert_eq!(conflict(&blocked)["subjects"], json!([subject]));
        let lead = &blocked["data"]["challenges"][0];
        assert_eq!(lead["pin"], "glare@1");
        assert_eq!(lead["status"], "previous-selection");
        assert_eq!(lead["possible_replacements"], json!([subject]));
        assert!(p.fail(&["release", "bypass", "kit@3"], 1)["data"].is_null());

        p.revise("seen", json!({"retests":["bench@1"]}));
        p.revise("kit", json!({"evidence":[repeat]}));
        p.commit("Record the repeat on the new revision");
        let corrected = p.ok(&["release", "corrected", "kit@4"]);
        assert_eq!(corrected["format"], RELEASE_FORMAT);
        assert_eq!(corrected["retests"][0]["repeat"], repeat);
        assert_eq!(
            corrected["previous_questions"]["glare@1"]["possible_replacements"],
            json!([subject])
        );
        assert!(corrected.get("challenges").is_none());
        assert_eq!(p.ok(&["verify", "corrected"]), corrected);
        assert_eq!(p.fail(&["verify", "old"], 1)["data"], *release);
    }
}

#[test]
fn neither_a_buzzer_nor_an_enclosure_check_on_the_unit_can_answer_for_the_lamp() {
    // Both results name the same assembly. The second test covers either
    // a different member (258cc69) or a requirement on the assembly (729d449).
    for (fixture, rejected) in [
        (include_str!("../fixtures/format-12.json"), "heard@1"),
        (include_str!("../fixtures/format-13.json"), "seated@1"),
    ] {
        let old: Value = serde_json::from_str(fixture).unwrap();
        let release = &old["release"];
        let p = Project::new();
        assert_eq!(restore(&p, &old["files"]), release["commit"]);
        p.write(".engtrace/releases/old.json", release.to_string());
        let recovered = p.fail(&["verify", "old"], 1);
        assert_eq!(recovered["data"], *release);
        assert_eq!(codes(&recovered), BTreeSet::from(["challenge"]));
        let held = p.fail(&["check", "--config", "kit"], 1);
        assert_eq!(codes(&held), BTreeSet::from(["challenge"]));
        let row = &held["data"]["challenges"][0];
        let causes = row["causes"].as_array().unwrap();
        assert_eq!(causes.len(), 1);
        assert_eq!(causes[0]["code"], "support-unrelated");
        assert_eq!(causes[0]["pin"], rejected);
        assert_eq!(row["applied_support"], json!([]));
        p.revise("glare",json!({"answer":"Only claim visibility in shade as observed with the lamp on.","support":["seen@1"]}));
        p.commit("Cite the lamp observation");
        let new = p.ok(&["release", "lamp", "kit@1"]);
        assert_eq!(new["format"], RELEASE_FORMAT);
        assert_eq!(new["challenges"]["glare@2"]["support"], json!(["seen@1"]));
        assert_eq!(p.ok(&["verify", "lamp"]), new);
        assert_eq!(p.fail(&["verify", "old"], 1)["data"], *release);
    }
}
