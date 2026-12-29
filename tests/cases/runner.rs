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
