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
    cmd.env("ENGTRACE_ACTOR", "first").args(save);
    let initial = reply(&mut cmd, Some(spec), 0);
    p.commit("Bind artifacts");
    p.write("design/part.step", "geometry v2");
    p.fail(&["check"], 1);
    let next = p.edit("plate");
    let mut cmd = p.command();
    cmd.env("ENGTRACE_ACTOR", "first")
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
    cmd.env("ENGTRACE_LOG_DIR", p.logs()).args(["activity"]);
    assert!(events(&reply(&mut cmd, None, 0)["data"]).is_empty());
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
        ("ENGTRACE_LOG_DIR", blocked, "unavailable"),
        ("ENGTRACE_LOG_DIR", logger.clone(), "unavailable"),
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
}
