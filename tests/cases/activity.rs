use crate::support::*;

fn events(data: &Value) -> &[Value] {
    data["events"].as_array().unwrap()
}

fn log_text(dir: &Path) -> String {
    fs::read_dir(dir)
        .unwrap()
        .map(|item| {
            let path = item.unwrap().path();
            if path.is_dir() {
                log_text(&path)
            } else {
                fs::read_to_string(path).unwrap()
            }
        })
        .collect()
}

#[test]
fn files_and_artifacts_show_what_changed_without_copying_private_text() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.save("align", "need", "Private operator request", json!({}));
    p.write("design/model.txt", "generator v1");
    p.write("design/part.step", "geometry v1");
    let spec = json!({"id":"plate","kind":"mechanical","title":"Private geometry",
        "uses":["align@1"],"goal":"Reduce mass","constraints":["Fit the datum"],
        "sources":["design/model.txt"],"outputs":["design/part.step"]});
    let save = ["save", "-", "--reviewed-by", "Mechanical reviewer"];
    let mut cmd = p.command();
    cmd.env("ETRA_ACTOR", "first").args(save);
    let initial = reply(&mut cmd, Some(spec), 0);
    p.commit("Bind artifacts");
    p.write("design/part.step", "geometry v2");
    p.fail(&["check"], 1);
    let next = p.edit("plate");
    let mut cmd = p.command();
    cmd.env("ETRA_ACTOR", "first")
        .args(["--actor", "second"])
        .args(save);
    let second = reply(&mut cmd, Some(next), 0);
    let report = p.ok(&["activity", "--file", "design/part.step", "--since", "1h"]);
    assert_eq!(report["recording"], "enabled");
    let rows = events(&report);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["actor"], "first");
    assert_eq!(rows[0]["pin"], "plate@1");
    assert_eq!(rows[0]["digest"], initial["data"]["digest"]);
    assert_eq!(rows[1]["operation"], "check");
    assert_eq!(rows[1]["outcome"], "fail");
    assert_eq!(rows[1]["diagnostics"][0]["code"], "changed");
    assert!(rows[1]["duration_ms"].is_u64());
    assert_eq!(rows[2]["actor"], "second");
    assert_eq!(rows[2]["pin"], "plate@2");
    assert_eq!(rows[2]["digest"], second["data"]["digest"]);
    assert_eq!(
        rows[2]["files"],
        json!([{"path":"design/part.step","role":"output","change":"changed"}])
    );
    let time = rows[2]["time"].as_str().unwrap();
    let since = p.ok(&[
        "activity",
        "--since",
        time,
        "--actor",
        "second",
        "--operation",
        "save",
        "--outcome",
        "ok",
    ]);
    assert_eq!(events(&since), &rows[2..]);
    let until = p.ok(&["activity", "--until", time, "--pin", "plate"]);
    assert_eq!(events(&until), &rows[..2]);
    assert_eq!(events(&p.ok(&["activity", "--limit", "1"])), &rows[2..]);
    assert!(!log_text(&p.logs()).contains("Private"));
    assert!(!log_text(&p.logs()).contains("Mechanical reviewer"));
    assert!(!log_text(&p.logs()).contains("geometry v2"));
    assert_eq!(p.git(&["status", "--porcelain"]).lines().count(), 2);
    p.ok(&["check"]);
}

#[test]
fn decision_detail_links_existing_reason_and_evidence_and_survives_a_broken_register() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let config = software(&p);
    p.save("unit", "configuration", "Reader", config);
    p.commit("Select firmware");
    let release = p.ok(&["release", "first", "unit@1"]);
    assert_eq!(p.ok(&["verify", "first"]), release);
    let releases = p.ok(&["activity", "--operation", "release"]);
    assert_eq!(events(&releases)[0]["release"], "first");
    assert_eq!(events(&releases)[0]["commit"], release["commit"]);
    assert_eq!(events(&releases)[0]["configuration"], "unit@1");
    assert_eq!(
        p.git(&["ls-files", "--others"]),
        ".engtrace/releases/first.json"
    );
    let decision = p.ok(&["activity", "--pin", "select@1"]);
    let row = &events(&decision)[0];
    assert_eq!(row["kind"], "decision");
    assert_eq!(row["state"], "reviewed");
    let id = row["id"].as_str().unwrap();
    let detail = p.ok(&["activity", "--event", id]);
    assert_eq!(detail["record"]["reason"], "Fits in flash");
    assert_eq!(detail["record"]["choice"], "lookup@1");
    assert_eq!(detail["record"]["configurations"][0]["pin"], "unit@1");
    assert_eq!(
        detail["record"]["configurations"][0]["evidence"],
        json!(["run@1"])
    );
    assert!(!log_text(&p.logs()).contains("Fits in flash"));
    p.write(".engtrace/records/select/000000001.json", "broken");
    p.fail(&["check"], 2);
    let broken = p.ok(&["activity", "--event", id]);
    assert_eq!(events(&broken), std::slice::from_ref(row));
    assert_eq!(broken["record"], Value::Null);
    let errors = p.ok(&["activity", "--outcome", "error"]);
    assert_eq!(events(&errors)[0]["operation"], "check");
}

#[test]
fn reviews_and_failed_saves_are_visible_but_queries_and_dry_runs_are_quiet() {
    let p = Project::new();
    p.init();
    let data = p.draft("read", "need", "Read a dial", json!({}));
    let args = ["approve", "--reviewed-by", "Reviewer", "read@1"];
    p.ok(&[&args[..], &["--dry-run"]].concat());
    p.ok(&["show", "read"]);
    p.ok(&["history", "read"]);
    assert_eq!(events(&p.ok(&["activity"])).len(), 2);
    let approved = p.ok(&args);
    p.cli(&["save", "-"], Some(data["spec"].clone()), 2);
    let history = p.ok(&["activity"]);
    let rows = events(&history);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[2]["operation"], "approve");
    assert_eq!(rows[2]["pins"], json!(["read@1"]));
    assert_eq!(rows[2]["digest"], approved["digest"]);
    assert_eq!(rows[3]["operation"], "save");
    assert_eq!(rows[3]["diagnostics"][0]["code"], "conflict");
}

#[test]
fn parallel_agents_publish_independent_events_in_one_project() {
    let p = Project::new();
    p.init();
    std::thread::scope(|s| {
        for index in 0..24 {
            let p = &p;
            s.spawn(move || {
                let id = format!("work-{index}");
                let mut cmd = p.command();
                cmd.args(["--actor", &id, "save", "-"]);
                reply(
                    &mut cmd,
                    Some(json!({"id":id,"kind":"need","title":"Synthetic input"})),
                    0,
                );
            });
        }
    });
    let history = p.ok(&["activity", "--operation", "save"]);
    let rows = events(&history);
    assert_eq!(rows.len(), 24);
    let ids: BTreeSet<_> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), 24);
    for row in rows {
        assert_eq!(row["pin"], format!("{}@1", row["actor"].as_str().unwrap()));
    }
    let other = Project::new();
    let mut cmd = other.command();
    cmd.env("ETRA_LOG_DIR", p.logs()).args(["activity"]);
    assert!(events(&reply(&mut cmd, None, 0)["data"]).is_empty());
}

#[test]
fn activity_reads_legacy_settings_and_prefers_etra_when_both_are_set() {
    let p = Project::new();
    let mut init = p.command();
    init.env_remove("ETRA_LOG_DIR")
        .env("ENGTRACE_LOG_DIR", p.logs())
        .env("ENGTRACE_ACTOR", "legacy")
        .args(["init", "--name", "Meter", "--control", "design/**"]);
    reply(&mut init, None, 0);

    let mut check = p.command();
    check
        .env("ENGTRACE_LOG", "off")
        .env("ETRA_LOG", "on")
        .env("ENGTRACE_LOG_DIR", p.root.join("blocked"))
        .env("ETRA_LOG_DIR", p.logs())
        .env("ENGTRACE_ACTOR", "legacy")
        .env("ETRA_ACTOR", "current")
        .arg("check");
    reply(&mut check, None, 1);
    let activity = p.ok(&["activity"]);
    let rows = events(&activity);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["actor"], "legacy");
    assert_eq!(rows[1]["actor"], "current");
}

#[test]
fn disabled_unwritable_and_in_tree_logs_do_not_change_check_results() {
    let p = Project::new();
    p.init();
    let expected = p.fail(&["check"], 1);
    let blocked = p.write("not-a-directory", "file");
    let logger = p.root.join("design/log");
    for (name, value, status) in [
        ("ENGTRACE_LOG", PathBuf::from("off"), "disabled"),
        ("ETRA_LOG", PathBuf::from("off"), "disabled"),
        ("ETRA_LOG_DIR", blocked, "unavailable"),
        ("ETRA_LOG_DIR", logger.clone(), "unavailable"),
    ] {
        let mut cmd = p.command();
        cmd.env(name, &value).arg("check");
        assert_eq!(reply(&mut cmd, None, 1), expected);
        let mut cmd = p.command();
        cmd.env(name, value).arg("activity");
        assert_eq!(reply(&mut cmd, None, 0)["data"]["recording"], status);
    }
    assert!(!logger.exists());
    assert_eq!(events(&p.ok(&["activity"])).len(), 2);
}

const RUN: &[&str] = &[
    "run",
    "--id",
    "observed",
    "--test",
    "digits@1",
    "--subject",
    "firmware@1",
    "--tool",
    "sh",
];

fn event_output(p: &Project, event: &Value) -> Value {
    let id = event["id"].as_str().unwrap();
    let detail = p.ok(&["activity", "--event", id]);
    assert!(detail.get("output").is_none());
    assert!(events(&detail)[0].get("output").is_none());
    p.ok(&["activity", "--event", id, "--output"])["output"].take()
}

#[test]
fn explicit_local_output_is_bounded_and_separate_from_evidence() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    software(&p);
    p.write(
        "tools/check.sh",
        "echo 'private report'\necho 'error details' >&2\nexit 3\n",
    );
    let cmd = &["--", "sh", "tools/check.sh"][..];
    let failed = p.fail(&[RUN, &["--capture-stdout"], cmd].concat(), 1);
    assert_eq!(failed["data"]["spec"]["observed"], "private report");
    let history = p.ok(&["activity", "--operation", "run"]);
    let first = &events(&history)[0];
    assert_eq!(first["outcome"], "fail");
    assert_eq!(first["exit"], 3);
    assert_eq!(first["test"], "digits@1");
    assert_eq!(first["subjects"], json!(["firmware@1"]));
    assert_eq!(first["has_output"], false);
    assert!(event_output(&p, first).is_null());
    let local = log_text(&p.logs());
    for text in [
        "private report",
        "error details",
        "--capture-stdout",
        "argv",
    ] {
        assert!(!local.contains(text));
    }
    p.write(
        "tools/check.sh",
        "head -c 8192 /dev/zero\necho 'end of report'\necho 'line 17: mismatch' >&2\nexit 4\n",
    );
    let attempt = p.fail(
        &[RUN, &["--base", "observed@1", "--local-output"], cmd].concat(),
        1,
    );
    assert_eq!(attempt["data"]["spec"]["observed"], "Process exit 4");
    assert!(!attempt.to_string().contains("mismatch"));
    let history = p.ok(&["activity", "--pin", "observed"]);
    assert_eq!(events(&history).len(), 2);
    assert!(!history.to_string().contains("mismatch"));
    let second = &events(&history)[1];
    assert_eq!(second["has_output"], true);
    let output = event_output(&p, second);
    assert_eq!(output["stderr"]["tail"], "line 17: mismatch\n");
    assert_eq!(output["stdout"]["truncated"], true);
    assert_eq!(output["stdout"]["tail"].as_str().unwrap().len(), 4096);
    assert!(
        output["stdout"]["tail"]
            .as_str()
            .unwrap()
            .ends_with("end of report\n")
    );
    p.fail(&["activity", "--output"], 2);
    p.commit("Record two runs");
    assert_eq!(p.git(&["status", "--porcelain"]), "");
    assert_eq!(p.git(&["grep", "-l", "mismatch"]), "tools/check.sh");
}

#[test]
fn missing_tool_timeout_and_changed_inputs_retain_distinct_attempts() {
    let p = Project::new();
    software(&p);
    p.fail(&[RUN, &["--", "./not-present"]].concat(), 2);
    p.fail(
        &[
            RUN,
            &[
                "--local-output",
                "--timeout",
                "1",
                "--",
                "sh",
                "-c",
                "echo 'before timeout' >&2; sleep 20",
            ],
        ]
        .concat(),
        2,
    );
    p.fail(
        &[
            RUN,
            &[
                "--local-output",
                "--",
                "sh",
                "-c",
                "echo edit; echo stale > design/main.c",
            ],
        ]
        .concat(),
        2,
    );
    p.fail(&["show", "observed"], 2);
    let history = p.ok(&["activity", "--operation", "run", "--pin", "observed"]);
    let rows = events(&history);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["outcome"], "skipped");
    assert_eq!(rows[0]["diagnostics"][0]["code"], "skipped");
    assert_eq!(rows[1]["outcome"], "timeout");
    assert!(rows[1]["duration_ms"].as_u64().unwrap() >= 900);
    assert_eq!(rows[1]["timeout_s"], 1);
    assert_eq!(
        event_output(&p, &rows[1])["stderr"]["tail"],
        "before timeout\n"
    );
    assert_eq!(rows[2]["outcome"], "stale");
    assert_eq!(rows[2]["exit"], 0);
    assert_eq!(event_output(&p, &rows[2])["stdout"]["tail"], "edit\n");
    assert!(!log_text(&p.logs()).contains("not-present"));
    let findings = p.ok(&["activity", "--findings", "--operation", "run"]);
    let attempts: BTreeSet<_> = findings["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["outcome"].as_str().unwrap())
        .collect();
    assert_eq!(attempts, BTreeSet::from(["skipped", "timeout", "stale"]));
}

fn failed_check() -> Project {
    let p = Project::new();
    software(&p);
    p.write(
        "tools/probe.sh",
        r#"if grep -q 'return 2' design/main.c; then exit 0; fi
echo 'expected channel 2' >&2
exit 3
"#,
    );
    let mut cmd = p.command();
    cmd.env("ETRA_ACTOR", "builder").args(RUN).args([
        "--local-output",
        "--",
        "sh",
        "tools/probe.sh",
    ]);
    let fail = reply(&mut cmd, None, 1);
    assert_eq!(fail["data"]["execution"]["exit"], 3);
    p
}

fn status(p: &Project, operation: &str, code: &str) -> Value {
    let result = p.ok(&["activity", "--findings", "--operation", operation]);
    let matches: Vec<_> = result["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["code"] == code)
        .collect();
    assert_eq!(matches.len(), 1, "{result}");
    matches[0].clone()
}

#[test]
fn unchanged_test_can_resolve_a_failed_run_after_a_fix_but_a_skip_cannot() {
    let p = failed_check();
    let issue = status(&p, "run", "failed");
    assert_eq!(issue["status"], "open");
    assert_eq!(issue["pin"], "observed@1");
    assert_eq!(issue["actor"], "builder");
    p.fail(
        &[RUN, &["--base", "observed@1", "--", "./not-present"]].concat(),
        2,
    );
    assert_eq!(status(&p, "run", "failed")["status"], "open");
    assert_eq!(status(&p, "run", "skipped")["status"], "unknown");
    p.write("design/main.c", "int channel(void) {return 2;}\n");
    p.revise("firmware", json!({}));
    p.ok(&[
        "--actor",
        "fixer",
        "run",
        "--test",
        "digits@1",
        "--id",
        "observed",
        "--subject",
        "firmware@2",
        "--base",
        "observed@1",
        "--tool",
        "sh",
        "--",
        "sh",
        "tools/probe.sh",
    ]);
    let resolved = p.ok(&[
        "activity",
        "--findings",
        "--status",
        "resolved",
        "--actor",
        "builder",
        "--pin",
        "observed",
    ]);
    assert_eq!(resolved["findings"].as_array().unwrap().len(), 1);
    let finding = &resolved["findings"][0];
    assert_eq!(finding["event"], issue["event"]);
    assert_eq!(finding["status"], "resolved");
    let proof = p.ok(&[
        "activity",
        "--event",
        finding["compared_with"].as_str().unwrap(),
    ]);
    assert_eq!(events(&proof)[0]["pin"], "observed@2");
    assert_eq!(events(&proof)[0]["actor"], "fixer");
    assert_eq!(events(&proof)[0]["outcome"], "pass");
    let skipped = status(&p, "run", "skipped");
    assert_eq!(skipped["status"], "unknown");
    assert_eq!(skipped["compared_with"], finding["compared_with"]);
    assert_eq!(
        p.ok(&["activity", "--findings", "--status", "open"])["findings"],
        json!([])
    );
}

#[test]
fn a_new_harness_or_different_command_cannot_claim_a_fix() {
    for different_command in [false, true] {
        let p = failed_check();
        let cmd = if different_command {
            ["sh", "-c", "exit 0"].to_vec()
        } else {
            p.write("tools/probe.sh", "exit 0\n");
            vec!["sh", "tools/probe.sh"]
        };
        p.ok(&[RUN, &["--base", "observed@1", "--"], &cmd].concat());
        let finding = status(&p, "run", "failed");
        assert_eq!(finding["status"], "unknown");
        assert_eq!(finding["reason"], "definition-changed");
    }
}

#[test]
fn a_same_named_run_on_another_branch_cannot_resolve_a_failure() {
    let p = failed_check();
    p.git(&["init", "-q"]);
    p.commit("Keep failed run on one branch");
    p.write("design/main.c", "int channel(void) {return 2;}\n");
    p.revise("firmware", json!({}));
    p.ok(&[
        "run",
        "--test",
        "digits@1",
        "--id",
        "observed",
        "--subject",
        "firmware@2",
        "--base",
        "observed@1",
        "--tool",
        "sh",
        "--",
        "sh",
        "tools/probe.sh",
    ]);
    assert_eq!(status(&p, "run", "failed")["status"], "resolved");
    fs::remove_file(p.root.join(".engtrace/records/observed/000000002.json")).unwrap();
    let mut alternate = p.command();
    alternate.env("ETRA_LOG", "off").args([
        "run",
        "--test",
        "digits@1",
        "--id",
        "observed",
        "--subject",
        "firmware@2",
        "--base",
        "observed@1",
        "--tool",
        "sh",
        "--",
        "sh",
        "-c",
        "exit 0",
    ]);
    reply(&mut alternate, None, 0);
    let mut cmd = p.command();
    cmd.env("ETRA_LOG", "off").args(["activity", "--findings"]);
    assert_eq!(reply(&mut cmd, None, 0)["data"]["recording"], "disabled");
    let finding = status(&p, "run", "failed");
    assert_eq!(finding["status"], "unknown");
    assert_eq!(finding["reason"], "record-unavailable");
}

#[test]
fn only_a_comparable_complete_check_resolves_a_file_finding() {
    let p = Project::new();
    let config = software(&p);
    p.save("unit", "configuration", "Reader", config.clone());
    p.save(
        "other",
        "configuration",
        "Alternative configuration",
        config,
    );
    let original = fs::read(p.root.join("design/main.c")).unwrap();
    p.write("design/main.c", "changed");
    p.fail(&["check", "--config", "unit"], 1);
    assert_eq!(status(&p, "check", "changed")["status"], "open");
    p.write("design/main.c", &original);
    p.ok(&["check"]);
    p.ok(&["check", "--config", "other"]);
    p.fail(&["check", "--config", "missing"], 2);
    assert_eq!(status(&p, "check", "changed")["status"], "open");
    p.ok(&["check", "--config", "unit@1"]);
    assert_eq!(status(&p, "check", "changed")["status"], "resolved");
    let by_file = p.ok(&["activity", "--findings", "--file", "design/main.c"]);
    assert_eq!(by_file["findings"].as_array().unwrap().len(), 1);
    assert_eq!(by_file["findings"][0]["code"], "changed");
}

#[test]
fn a_narrower_policy_cannot_resolve_a_gap() {
    let p = Project::new();
    p.init();
    p.save("align", "need", "Read the dial", json!({}));
    p.write("design/unowned.txt", "old input");
    p.fail(&["check"], 1);
    let policy = p.root.join(".engtrace/project.json");
    fs::write(
        &policy,
        fs::read_to_string(&policy)
            .unwrap()
            .replace("design/**", "reduced/**"),
    )
    .unwrap();
    p.ok(&["check"]);
    let finding = status(&p, "check", "uncovered");
    assert_eq!(finding["status"], "unknown");
    assert_eq!(finding["reason"], "scope-changed");
}

#[test]
fn moving_git_bases_and_changed_selections_are_distinct_checks() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let config = software(&p);
    p.save("unit", "configuration", "Reader", config);
    let initial = p.commit("Capture initial selection");
    p.write("design/orphan", "unclaimed");
    let check = ["check", "--base", "HEAD", "--config", "unit"];
    let result = p.fail(&check, 1);
    assert_eq!(result["data"]["base"], initial);
    fs::remove_file(p.root.join("design/orphan")).unwrap();
    p.write("notes", "operator notes");
    let second = p.commit("Add unrelated notes");
    assert_eq!(p.ok(&check)["base"], second);
    assert_eq!(status(&p, "check", "uncovered")["status"], "unknown");
    p.revise("unit", json!({"title":"Other selection"}));
    p.ok(&["check", "--base", &initial, "--config", "unit"]);
    assert_eq!(status(&p, "check", "uncovered")["reason"], "scope-changed");
    p.ok(&["check", "--base", &initial, "--config", "unit@1"]);
    assert_eq!(status(&p, "check", "uncovered")["status"], "resolved");
}

#[test]
fn the_summary_counts_every_match_but_repeated_open_gaps_collapse() {
    let p = Project::new();
    p.init();
    p.save("align", "need", "Read the dial", json!({}));
    p.write("design/a", "old");
    for _ in 0..3 {
        p.fail(&["check", "--actor", "reader"], 1);
    }
    p.write("design/b", "new");
    p.fail(&["check", "--actor", "builder"], 1);
    let summary = p.ok(&["activity", "--summary", "--since", "1h"]);
    assert_eq!(summary["matched"], 6);
    assert_eq!(summary["operations"], json!({"init":1,"save":1,"check":4}));
    assert_eq!(summary["actors"], json!({"reader":3,"builder":1}));
    assert_eq!(summary["unattributed"], 2);
    assert_eq!(summary["outcomes"], json!({"ok":2,"fail":4}));
    assert!(summary.get("events").is_none());
    let issues = p.ok(&["activity", "--findings", "--status", "open"]);
    assert_eq!(issues["matched"], 2);
    let repeats: BTreeMap<_, _> = issues["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["path"].as_str().unwrap(),
                d["occurrences"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(repeats, BTreeMap::from([("design/a", 4), ("design/b", 1)]));
    let selected = p.ok(&[
        "activity",
        "--findings",
        "--actor",
        "reader",
        "--file",
        "design/a",
    ]);
    assert_eq!(selected["findings"][0]["occurrences"], 3);
}

#[test]
fn a_new_ownership_record_can_close_a_coverage_gap() {
    let p = Project::new();
    p.init();
    p.save("guide", "need", "Locate the guide", json!({}));
    p.write("design/guide.txt", "dimension A");
    p.fail(&["check"], 1);
    p.revise("guide", json!({"sources":["design/guide.txt"]}));
    p.ok(&["check"]);
    assert_eq!(status(&p, "check", "uncovered")["status"], "resolved");
}

#[test]
fn failed_release_and_reviewed_recovery_are_linked_to_the_same_selection() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let config = software(&p);
    p.commit("Save inputs");
    p.save("unit", "configuration", "Reader", config);
    p.fail(&["release", "first", "unit@1"], 1);
    assert_eq!(status(&p, "release", "uncommitted")["status"], "open");
    p.commit("Commit selection");
    p.ok(&["release", "first", "unit@1"]);
    assert_eq!(status(&p, "release", "uncommitted")["status"], "resolved");
}

#[test]
fn incomplete_fields_remain_separate_and_the_log_never_copies_the_diagnostic_text() {
    let p = Project::new();
    p.init();
    p.save("read", "need", "Read channel", json!({}));
    p.write("design/channel.c", "int channel;");
    p.save(
        "app",
        "software",
        "Read input",
        json!({"uses":["read@1"],"sources":["design/channel.c"]}),
    );
    p.save(
        "kit",
        "configuration",
        "Host",
        json!({"variant":"standard","roots":["app@1"]}),
    );
    p.fail(&["check", "--config", "kit"], 1);
    let status = p.ok(&["activity", "--findings", "--status", "open"]);
    let fields: BTreeSet<_> = status["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["code"] == "incomplete")
        .map(|r| r["field"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        fields,
        BTreeSet::from(["origin", "conditions", "criterion", "verification"])
    );
    assert!(!log_text(&p.logs()).contains("Missing criterion"));
}

#[test]
fn a_damaged_timeline_cannot_claim_a_resolved_finding() {
    let p = Project::new();
    p.init();
    p.save("read", "need", "Read channel", json!({}));
    p.write("design/extra.c", "int channel;");
    p.fail(&["check"], 1);
    fs::remove_file(p.root.join("design/extra.c")).unwrap();
    p.ok(&["check"]);
    p.write("design/extra.c", "int channel;");
    p.fail(&["check"], 1);
    let timeline = p.ok(&["activity", "--limit", "1"]);
    let id = events(&timeline)[0]["id"].as_str().unwrap();
    let dir = p
        .logs()
        .join("engtrace/activity-v1")
        .join(timeline["project"].as_str().unwrap());
    fs::write(dir.join(format!("{id}.json")), "truncated").unwrap();
    let readable = p.ok(&["activity"]);
    assert_eq!(readable["invalid"], 1);
    assert_eq!(events(&readable).len(), 4);
    assert_eq!(status(&p, "check", "uncovered")["status"], "unknown");
    assert!(codes(&p.fail(&["check"], 1)).contains("uncovered"));
}

#[test]
fn binding_the_same_bytes_as_an_output_is_a_change_of_role() {
    let p = Project::new();
    p.init();
    p.write("design/frame.step", "same solid");
    p.save("align", "need", "Align the frame", json!({}));
    p.save(
        "frame",
        "mechanical",
        "Frame",
        json!({"uses":["align@1"],"sources":["design/frame.step"],
        "constraints":["Fixture datum"],"goal":"Reduce mass"}),
    );
    p.revise(
        "frame",
        json!({"sources":[],"outputs":["design/frame.step"]}),
    );
    let report = p.ok(&["activity", "--file", "design/frame.step"]);
    assert_eq!(events(&report).len(), 2);
    assert_eq!(
        events(&report)[1]["files"],
        json!([{"path":"design/frame.step","change":"rebound","role":"output"}])
    );
}

#[test]
fn checking_a_new_configuration_revision_qualifies_the_old_findings() {
    let p = Project::new();
    p.git(&["init", "-q"]);
    let config = software(&p);
    p.save("unit", "configuration", "Reader", config);
    let base = p.commit("Capture the inputs");
    p.write("design/main.c", "int channel(void) {return 2;}\n");
    p.fail(&["check", "--config", "unit"], 1);
    p.revise("firmware", json!({}));
    p.revise("run", json!({"subjects":["firmware@2"]}));
    p.revise("unit", json!({"roots":["firmware@2"],"evidence":["run@2"]}));
    p.ok(&["check", "--config", "unit@2", "--base", &base]);
    let changes = status(&p, "check", "changed");
    assert_eq!(changes["status"], "unknown");
    assert_eq!(changes["reason"], "scope-changed");
    assert_eq!(changes["configuration"], "unit@1");
    let later = p.ok(&[
        "activity",
        "--event",
        changes["compared_with"].as_str().unwrap(),
    ]);
    assert_eq!(events(&later)[0]["configuration"], "unit@2");
    assert_eq!(
        p.ok(&["activity", "--findings", "--status", "open"])["matched"],
        0
    );
}

#[test]
fn unknown_filters_are_usage_errors_and_an_invalid_actor_is_visible_without_its_text() {
    let p = Project::new();
    p.init();
    for args in [["--outcome", "failed"], ["--operation", "runs"]] {
        assert!(codes(&p.fail(&["activity", args[0], args[1]], 2)).contains("usage"));
    }
    let mut cmd = p.command();
    cmd.env("ETRA_ACTOR", "Private display name").arg("check");
    reply(&mut cmd, None, 1);
    let rows = p.ok(&["activity", "--operation", "check"]);
    assert_eq!(events(&rows)[0]["invalid_actor"], true);
    assert!(events(&rows)[0]["actor"].is_null());
    assert!(!log_text(&p.logs()).contains("Private display name"));
    p.save("read", "need", "Read the indicator", json!({}));
    p.ok(&["check"]);
    assert_eq!(status(&p, "check", "empty")["status"], "resolved");
}

#[test]
fn passing_checks_do_not_displace_failures_and_only_retained_reruns_get_credit() {
    let p = Project::new();
    let config = software(&p);
    p.save("unit", "configuration", "Reader", config);
    p.write("design/extra.c", "unregistered");
    p.fail(&["check", "--config", "unit"], 1);
    p.fail(&["check", "--config", "unit"], 1);
    p.fail(&["check"], 1);
    fs::remove_file(p.root.join("design/extra.c")).unwrap();
    for _ in 0..258 {
        p.ok(&["check"]);
    }
    let findings = p.ok(&["activity", "--findings", "--operation", "check"]);
    let issues = findings["findings"].as_array().unwrap();
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[0]["configuration"], "unit@1");
    assert_eq!(issues[0]["status"], "unknown");
    assert_eq!(issues[0]["reason"], "retention-limit");
    assert_eq!(issues[0]["occurrences"], 2);
    assert_eq!(issues[1]["status"], "resolved");
    let summary = p.ok(&["activity", "--operation", "check", "--summary"]);
    assert_eq!(summary["outcomes"], json!({"fail":3,"pass":256}));
}

#[test]
fn an_unused_log_is_distinct_from_a_blocked_location() {
    let p = Project::new();
    assert_eq!(p.ok(&["activity"])["recording"], "not-started");
    assert!(!p.logs().exists());
    p.init();
    for (path, reason) in [
        (p.root.join("state"), "inside-project"),
        (p.write("ordinary.txt", "plain file"), "not-directory"),
        (PathBuf::from("relative"), "invalid-path"),
    ] {
        let mut cmd = p.command();
        cmd.env("ETRA_LOG_DIR", path)
            .args(["activity", "--summary"]);
        let data = &reply(&mut cmd, None, 0)["data"];
        assert_eq!(data["recording"], "unavailable");
        assert_eq!(data["storage_issue"], reason);
    }
}

#[test]
fn an_activity_query_expires_abandoned_history_without_following_symlinks() {
    use std::{os::unix::fs::symlink, time::SystemTime};
    let p = Project::new();
    let other = Project::new();
    p.init();
    let mut cmd = other.command();
    cmd.env("ETRA_LOG_DIR", p.logs()).args([
        "init",
        "--name",
        "Prior project",
        "--control",
        "design/**",
    ]);
    reply(&mut cmd, None, 0);
    let mut cmd = other.command();
    cmd.env("ETRA_LOG_DIR", p.logs()).arg("activity");
    let prior = reply(&mut cmd, None, 0)["data"].take();
    let base = p.logs().join("engtrace/activity-v1");
    let abandoned = base.join(prior["project"].as_str().unwrap());
    let name = events(&prior)[0]["id"].as_str().unwrap();
    let expired = format!("00000000000000000001{}.json", &name[20..]);
    fs::rename(
        abandoned.join(format!("{name}.json")),
        abandoned.join(&expired),
    )
    .unwrap();
    fs::write(abandoned.join("notes"), "retain").unwrap();
    fs::File::open(&abandoned)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    let outside = p.write(&expired, "outside");
    symlink(&p.root, base.join("f".repeat(64))).unwrap();
    fs::File::open(&p.root)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    drop(other);
    let report = p.ok(&["activity"]);
    assert_eq!(report["retained"], 1);
    assert!(!abandoned.join(expired).exists());
    assert!(abandoned.join("notes").exists());
    assert!(outside.exists());
}
