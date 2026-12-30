use crate::support::*;
use std::os::unix::fs::PermissionsExt;

const RUN: &[&str] = &[
    "run",
    "--test",
    "select@1",
    "--subject",
    "app@1",
    "--id",
    "observed",
    "--tool",
    "POSIX sh",
    "--reviewed-by",
    "operator",
];
const CHECK: &[&str] = &["check", "--config", "target"];

fn line() -> Project {
    let p = Project::new();
    p.init();
    p.save(
        "line",
        "need",
        "Signal the active line",
        json!({"conditions":"Host","origin":"Brief",
        "criterion":"Return 1","verification":"native"}),
    );
    p.write("design/line.c", "int line(void) {return 1;}");
    p.save(
        "app",
        "software",
        "Select line",
        json!({"uses":["line@1"],"sources":["design/line.c"]}),
    );
    p.save(
        "select",
        "test",
        "Check line",
        json!({"mode":"native","method":"Exercise line()",
        "uses":["line@1"],"conditions":"Host"}),
    );
    p
}

fn target(p: &Project) {
    p.save(
        "target",
        "configuration",
        "Host",
        json!({
            "variant":"one","roots":["app@1"],"evidence":["observed@1"]
        }),
    );
    p.ok(CHECK);
}

#[test]
fn explicit_run_captures_success_then_failed_repeat_invalidates_it() {
    let p = line();
    let result = p.ok(&[RUN, &["--", "sh", "-c", "echo run > marker; echo one"]].concat());
    assert_eq!(result["execution"]["exit"], 0);
    assert_eq!(result["spec"]["outcome"], "pass");
    let marker = p.root.join("marker");
    fs::remove_file(&marker).unwrap();
    target(&p);
    assert!(!marker.exists());
    let bad = p.fail(
        &[RUN, &["--base", "observed@1", "--", "sh", "-c", "exit 4"]].concat(),
        1,
    );
    assert_eq!(bad["data"]["execution"]["exit"], 4);
    assert!(codes(&bad).contains("failed"));
    assert!(codes(&p.fail(CHECK, 1)).contains("outdated"));
}

#[test]
fn missing_tool_and_changed_input_never_create_a_pass() {
    let p = line();
    assert!(codes(&p.fail(&[RUN, &["--", "./missing-tool"]].concat(), 2)).contains("skipped"));
    let altered = p.fail(
        &[RUN, &["--", "sh", "-c", "echo edited > design/line.c"]].concat(),
        2,
    );
    assert!(codes(&altered).contains("stale"));
    p.fail(&[RUN, &["--", "sh", "-c", "echo 1"]].concat(), 2);
    p.fail(&["show", "observed"], 2);
}

#[test]
fn explicit_local_script_is_an_input_even_outside_discovery_patterns() {
    let p = line();
    let script = p.write("tools/check.sh", "#!/bin/sh\necho 'line returned 1'\n");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let run = p.ok(&[RUN, &["--", "./tools/check.sh"]].concat());
    assert!(run["hashes"].get("tools/check.sh").is_some());
    assert!(
        !run["spec"]["observed"]
            .as_str()
            .unwrap()
            .contains("line returned 1")
    );
    target(&p);
    fs::write(script, "#!/bin/sh\nexit 1\n").unwrap();
    assert!(BTreeSet::from(["changed", "stale"]).is_subset(&codes(&p.fail(CHECK, 1))));
    assert_eq!(p.ok(&["matrix", "target"])[0]["passes"], json!([]));
}

#[test]
fn a_file_passed_directly_to_the_command_needs_more_than_a_selected_json_object() {
    let p = line();
    let path = "design/limits.json";
    let write = |n| {
        p.write(
            path,
            json!({"device":{"conditions":"Dry"},"payload":n}).to_string(),
        )
    };
    write(40);
    p.revise("app", json!({"read":{"path":path,"pointer":"/device"}}));
    let run = [RUN, &["--", "sh", "-c", "grep -q 40 \"$1\"", "check", path]].concat();
    let run: Vec<_> = run
        .iter()
        .map(|arg| if *arg == "app@1" { "app@2" } else { *arg })
        .collect();
    let saved = p.ok(&run);
    p.save(
        "target",
        "configuration",
        "Host",
        json!({"roots":["app@2"],"evidence":["observed@1"]}),
    );
    p.ok(CHECK);
    write(60);
    let held = p.fail(CHECK, 1);
    assert!(saved["hashes"][path].is_string());
    assert_eq!(
        held["data"]["other_edits"],
        json!([{"pin":"app@2","path":path}])
    );
    assert!(codes(&held).contains("stale"));
    assert_eq!(held["data"]["matrix"][0]["passes"], json!([]));
}

#[test]
fn an_absolute_path_via_a_project_alias_still_binds_the_script() {
    let p = line();
    let alias = p.root.with_file_name("project alias");
    std::os::unix::fs::symlink(&p.root, &alias).unwrap();
    let script = p.write("tools/check.sh", "exit 0\n");
    let linked = alias.join("tools/current.sh");
    std::os::unix::fs::symlink(&script, &linked).unwrap();
    let path = alias.join("tools/check.sh");
    let run = p.ok(&[RUN, &["--", "/bin/sh", path.to_str().unwrap()]].concat());
    assert_eq!(run["spec"]["sources"], json!(["tools/check.sh"]));
    target(&p);
    fs::write(script, "exit 1\n").unwrap();
    assert!(BTreeSet::from(["changed", "stale"]).is_subset(&codes(&p.fail(CHECK, 1))));
    let link = p.fail(
        &[
            RUN,
            &[
                "--base",
                "observed@1",
                "--",
                "/bin/sh",
                linked.to_str().unwrap(),
            ],
        ]
        .concat(),
        2,
    );
    assert!(codes(&link).contains("symlink"));
}

#[test]
fn direct_script_must_stay_unchanged_during_execution() {
    let p = line();
    p.write("tools/change.sh", "echo '# new check' >> \"$0\"\n");
    let r = p.fail(&[RUN, &["--", "sh", "tools/change.sh"]].concat(), 2);
    assert!(codes(&r).contains("stale"));
    p.fail(&["show", "observed"], 2);
}

#[test]
fn a_missing_test_after_a_checkout_change_returns_a_diagnostic() {
    let p = line();
    let cmd = "rm .engtrace/records/select/000000001.json";
    let r = p.fail(&[RUN, &["--", "sh", "-c", cmd]].concat(), 2);
    assert!(codes(&r).contains("unknown"));
    p.fail(&["show", "observed"], 2);
}

#[test]
fn selective_stdout_capture_records_a_short_report_without_duplicate_bindings() {
    let p = line();
    p.write(
        "tools/check.sh",
        "echo 'line returned 1'\necho 'scratch' >&2\n",
    );
    let run = p.ok(&[
        RUN,
        &[
            "--capture-stdout",
            "--",
            "sh",
            "tools/check.sh",
            "design/line.c",
        ],
    ]
    .concat());
    assert_eq!(run["spec"]["observed"], "line returned 1");
    assert_eq!(run["spec"]["sources"], json!(["tools/check.sh"]));
    let report = "a".repeat(4096);
    p.write("report.txt", format!("{report}private tail"));
    let next = p.ok(&[
        RUN,
        &[
            "--base",
            "observed@1",
            "--capture-stdout",
            "--",
            "cat",
            "report.txt",
        ],
    ]
    .concat());
    assert_eq!(next["spec"]["observed"], format!("{report}\n[truncated]"));
}

#[test]
fn dry_run_and_discovery_before_installation_in_a_project() {
    let p = line();
    assert!(strings(&p.ok(&["schema", "evidence"])["required"]).contains("subjects"));
    let probe = json!({"id":"pending","kind":"software","title":"Next","uses":["line@1"]});
    let dry = p.cli(&["save", "-", "--dry-run"], Some(probe), 0);
    assert_eq!(dry["data"]["pin"], "pending@1");
    p.fail(&["show", "pending"], 2);
    assert_eq!(p.ok(&["list", "--kind", "software"])[0]["pin"], "app@1");
}

#[test]
fn timeout_and_measurement_mode_never_save_a_pass() {
    let p = line();
    let expired = p.fail(&[RUN, &["--timeout", "1", "--", "sleep", "10"]].concat(), 2);
    assert!(codes(&expired).contains("skipped"));
    p.fail(&["show", "observed"], 2);
    p.revise("select", json!({"mode":"measurement"}));
    let mut args = RUN.to_vec();
    args[2] = "select@2";
    args.extend(["--", "sh", "-c", "echo synthetic"]);
    p.fail(&args, 2);
    p.fail(&["show", "observed"], 2);
}

#[test]
fn process_evidence_cannot_be_substituted_for_a_different_input_set() {
    let p = line();
    let script = "head -c 1000000 /dev/zero; echo done >&2";
    let r = p.ok(&[RUN, &["--", "sh", "-c", script]].concat());
    let inputs: BTreeSet<_> = r["execution"]["inputs"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(inputs, BTreeSet::from(["select@1", "app@1", "line@1"]));
    target(&p);
    let edit = p.edit("observed");
    p.cli(
        &["save", "-", "--reviewed-by", "operator"],
        Some(edit.clone()),
        2,
    );
    p.review(merge(edit, json!({"observed":"New result"})));
    p.revise("target", json!({"evidence":["observed@2"]}));
    assert!(codes(&p.fail(CHECK, 1)).contains("no-source"));
}

#[test]
fn explicit_configuration_can_run_against_a_reused_board() {
    let p = Project::new();
    let (config, _) = reader(&p);
    let args = &[
        "run",
        "--test",
        "sweep@1",
        "--subject",
        "board@1",
        "--subject",
        "circuit@2",
        "--id",
        "new-run",
        "--tool",
        "Synthetic runner",
        "--reviewed-by",
        "operator",
    ][..];
    let command = &["--", "sh", "-c", "echo checked"][..];
    assert!(codes(&p.fail(&[args, command].concat(), 2)).contains("stale"));
    let result = p.ok(&[args, &["--config", "reader@1"], command].concat());
    let inputs = &result["execution"]["inputs"];
    assert!(inputs.get("circuit@2").is_some());
    assert!(inputs.get("circuit@1").is_none());
    p.save(
        "reader",
        "configuration",
        "Reader",
        merge(config, json!({"base":"reader@1","evidence":["new-run@1"]})),
    );
    p.ok(&["check", "--config", "reader"]);
}

#[test]
fn process_cannot_run_after_validation_of_a_bad_result_request() {
    let p = line();
    p.fail(
        &[RUN, &["--base", "observed@1", "--", "sh", "-c", ": > bad"]].concat(),
        2,
    );
    assert!(!p.root.join("bad").exists());
}

#[test]
fn cancelling_a_run_stops_its_children_and_records_only_an_interruption() {
    use rustix::process::{Pid, Signal, kill_process};
    use std::{
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };

    let p = line();
    let child = p
        .command()
        .args(RUN)
        .args([
            "--local-output",
            "--timeout",
            "6",
            "--",
            "sh",
            "-c",
            "echo launched >&2; (sleep 1; echo late > unwanted) & echo ready > started; wait",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !p.root.join("started").exists() {
        assert!(Instant::now() < deadline, "check did not start");
        thread::sleep(Duration::from_millis(10));
    }
    let active = p.ok(&["activity", "--operation", "run", "--findings"]);
    kill_process(Pid::from_raw(child.id() as i32).unwrap(), Signal::TERM).unwrap();
    let output = child.wait_with_output().unwrap();
    thread::sleep(Duration::from_millis(1100));
    assert!(
        !p.root.join("unwanted").exists(),
        "a descendant wrote after cancellation"
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(codes(&reply).contains("interrupted"));
    p.fail(&["show", "observed"], 2);
    let list = p.ok(&["activity", "--operation", "run"]);
    let events = list["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["outcome"], "interrupted");
    let id = events[0]["id"].as_str().unwrap();
    let detail = p.ok(&["activity", "--event", id, "--output"]);
    // The shell can append a job notice when the process group stops.
    let tail = detail["output"]["stderr"]["tail"].as_str().unwrap();
    assert!(tail.starts_with("launched\n"), "{tail:?}");
    let issues = p.ok(&["activity", "--operation", "run", "--findings"]);
    assert_eq!(active["findings"][0]["status"], "unknown");
    assert_eq!(active["findings"][0]["outcome"], "started");
    assert_eq!(active["findings"][0]["event"], id);
    assert_eq!(issues["findings"][0]["status"], "unknown");
    assert_eq!(issues["findings"][0]["code"], "interrupted");
}

#[test]
fn a_different_command_cannot_clear_a_failed_run_under_the_same_test_pin() {
    let p = line();
    p.fail(&[RUN, &["--", "sh", "-c", "exit 4"]].concat(), 1);
    p.ok(&[RUN, &["--base", "observed@1", "--", "sh", "-c", "true"]].concat());
    p.save(
        "target",
        "configuration",
        "Host",
        json!({
            "variant":"one","roots":["app@1"],"evidence":["observed@2"]
        }),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("conflicting-evidence"));

    p.write("review.log", "The source appears correct");
    p.revise(
        "observed",
        json!({"sources":["review.log"],"observed":"Looks correct"}),
    );
    p.revise("target", json!({"evidence":["observed@3"]}));
    rejected_repeat(&p, "observed@3", "run-required");

    p.write("design/check.sh", "grep -q 'return 1' design/line.c\n");
    p.revise(
        "select",
        json!({"method":"Check output in source","sources":["design/check.sh"]}),
    );
    p.ok(&[
        "run",
        "--test",
        "select@2",
        "--subject",
        "app@1",
        "--id",
        "observed",
        "--tool",
        "POSIX sh",
        "--reviewed-by",
        "operator",
        "--base",
        "observed@3",
        "--",
        "sh",
        "design/check.sh",
    ]);
    p.revise("target", json!({"evidence":["observed@4"]}));
    p.ok(CHECK);
}

#[test]
fn replacing_a_direct_check_script_does_not_repeat_the_old_procedure() {
    let p = line();
    p.write("check.sh", "exit 4\n");
    p.fail(&[RUN, &["--", "sh", "check.sh"]].concat(), 1);
    p.write("check.sh", "true\n");
    p.ok(&[RUN, &["--base", "observed@1", "--", "sh", "check.sh"]].concat());
    p.save(
        "target",
        "configuration",
        "Host",
        json!({
            "variant":"one","roots":["app@1"],"evidence":["observed@2"]
        }),
    );
    rejected_repeat(&p, "observed@2", "driver-changed");
}

#[test]
fn a_linked_process_repeat_rechecks_the_current_subject_under_its_own_id() {
    let p = line();
    let run = |id: &str, subject: &str, refs: &[&str], code| {
        p.cli(
            &[
                &[
                    "run",
                    "--test",
                    "select@1",
                    "--tool",
                    "grep",
                    "--subject",
                    subject,
                    "--id",
                    id,
                    "--reviewed-by",
                    "tester",
                ][..],
                refs,
                &["--", "grep", "-q", "return 1", "design/line.c"],
            ]
            .concat(),
            None,
            code,
        )
    };
    p.write("design/line.c", "int line(void) {return 0;}");
    p.revise("app", json!({}));
    run("initial", "app@2", &[], 1);
    p.write("design/line.c", "int line(void) {return 1;}");
    p.revise("app", json!({}));
    let findings = [
        "activity",
        "--operation",
        "run",
        "--findings",
        "--pin",
        "initial@1",
    ];
    p.ok(&[
        "run",
        "--test",
        "select@1",
        "--tool",
        "grep",
        "--subject",
        "app@3",
        "--id",
        "partial",
        "--retest",
        "initial@1",
        "--reviewed-by",
        "tester",
        "--",
        "grep",
        "return",
        "design/line.c",
    ]);
    assert_eq!(p.ok(&findings)["findings"][0]["status"], "unknown");
    p.save(
        "target",
        "configuration",
        "Host",
        json!({
            "variant":"one","roots":["app@3"],"evidence":["partial@1"]
        }),
    );
    assert!(codes(&p.fail(CHECK, 1)).contains("conflicting-evidence"));
    let repeat = run("corrected", "app@3", &["--retest", "initial@1"], 0);
    assert_eq!(repeat["data"]["spec"]["retests"], json!(["initial@1"]));
    p.revise("target", json!({"evidence":["corrected@1"]}));
    p.ok(CHECK);
    let status = p.ok(&findings);
    assert_eq!(status["findings"][0]["status"], "resolved");
    let event = p.ok(&["activity", "--operation", "run", "--pin", "corrected@1"]);
    assert_eq!(
        status["findings"][0]["compared_with"],
        event["events"][0]["id"]
    );
}

#[test]
fn diff_distinguishes_two_successful_processes_with_the_same_observation() {
    let p = line();
    let a = p.ok(&[RUN, &["--", "sh", "-c", "echo old"]].concat());
    let mut args = RUN.to_vec();
    *args.iter_mut().find(|arg| **arg == "POSIX sh").unwrap() = "Second tool";
    let b = p.ok(&[
        args.as_slice(),
        &["--base", "observed@1", "--", "sh", "-c", "echo new"],
    ]
    .concat());
    assert_eq!(a["spec"], b["spec"]);
    let change = p.ok(&["diff", "observed@1", "observed@2"]);
    for key in ["argv", "tool", "stdout_sha256"] {
        assert_eq!(
            change[format!("execution:{key}")],
            json!({
                "before":a["execution"][key],"after":b["execution"][key]
            })
        );
    }
    assert_eq!(change.as_object().unwrap().len(), 3);
}

fn rejected_repeat(p: &Project, repeat: &str, reason: &str) {
    let report = p.fail(CHECK, 1);
    let issue = conflict(&report);
    assert_eq!(
        issue["rejected_retests"],
        json!([{"pin":repeat,"reason":reason}])
    );
}

#[test]
fn an_argument_for_another_variant_needs_a_reviewed_test_revision() {
    let p = line();
    for (name, value) in [("left", 0), ("right", 1)] {
        let path = format!("design/{name}.c");
        p.write(&path, format!("int line(void) {{return {value};}}"));
        p.save(
            name,
            "software",
            "Variant",
            json!({"uses":["line@1"],"sources":[path]}),
        );
    }
    let trial = |name: &str, test: &str, id: &str, options: &[&str], exit| {
        p.cli(
            &[
                &[
                    "run",
                    "--test",
                    test,
                    "--id",
                    id,
                    "--subject",
                    "app@1",
                    "--subject",
                    &format!("{name}@1"),
                    "--tool",
                    "grep",
                    "--reviewed-by",
                    "tester",
                ][..],
                options,
                &[
                    "--",
                    "grep",
                    "-q",
                    "-F",
                    "-f",
                    "design/line.c",
                    &format!("design/{name}.c"),
                ],
            ]
            .concat(),
            None,
            exit,
        )
    };
    trial("left", "select@1", "failed", &[], 1);
    trial("right", "select@1", "variant", &["--retest", "failed@1"], 0);
    p.save(
        "target",
        "configuration",
        "Host variant",
        json!({
            "variant":"right","roots":["app@1","right@1"],"evidence":["variant@1"]
        }),
    );
    rejected_repeat(&p, "variant@1", "command-changed");
    p.revise(
        "select",
        json!({"method":"Check the selected variant against the shared reference"}),
    );
    trial(
        "right",
        "select@2",
        "variant",
        &["--base", "variant@1", "--retest", "failed@1"],
        0,
    );
    p.revise("target", json!({"evidence":["variant@2"]}));
    assert_eq!(p.ok(CHECK)["retests"][0]["repeat"], "variant@2");
}
