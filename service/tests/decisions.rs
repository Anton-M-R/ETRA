use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use tempfile::{TempDir, tempdir};

struct Store(TempDir);

fn ok(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["protocol"], 1);
    assert!(result["project"].is_string());
    result
}

fn fail(output: Output, reason: &str) {
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{output:?}"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(reason),
        "{output:?}"
    );
}

impl Store {
    fn new() -> Self {
        let store = Self(tempdir().unwrap());
        ok(store.run(&["create", "store"], ""));
        fs::create_dir(store.0.path().join("tree")).unwrap();
        store
    }

    fn start(&self, args: &[&str], input: &str) -> std::process::Child {
        let mut child = Command::new(
            std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
        )
        .current_dir(self.0.path())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        self.start(args, input).wait_with_output().unwrap()
    }

    fn capture(&self, proposal: &str, data: &str) -> Value {
        fs::write(self.0.path().join("tree/input"), data).unwrap();
        ok(self.run(
            &[
                "open",
                "store",
                "capture",
                proposal,
                "tree",
                "--request-id",
                proposal,
            ],
            "",
        ))
    }

    fn api(&self, request: Value) -> Output {
        self.run(&["api", "store"], &request.to_string())
    }

    fn status(&self) -> Value {
        ok(self.api(json!({"op":"status"})))
    }

    fn decide(&self, request: Value) -> Value {
        let rev = self.status()["revision"].as_i64().unwrap();
        ok(self.api(write(rev, request)))
    }
}

fn write(rev: i64, mut request: Value) -> Value {
    request["expected_revision"] = json!(rev);
    request["request_id"] = json!(format!("request-{rev}"));
    request["reason"] = json!("Retain the mounting position.");
    request
}

#[test]
fn status_comparison_and_undo_preserve_independent_work() {
    let store = Store::new();
    let first = store.capture("one", "3.5");
    let left = &first["checkpoint"];
    fs::create_dir(store.0.path().join("tree/sub")).unwrap();
    let right = &store.capture("two", "2.5")["checkpoint"];
    let database = store.0.path().join("store/project.sqlite");
    let before = fs::read(&database).unwrap();
    let initial = store.status();
    assert_eq!(
        initial["drafts"],
        ok(store.run(&["open", "store", "list"], ""))["drafts"]
    );
    assert_eq!(initial["goal"], "");
    assert_eq!(initial["paused"], false);
    assert!(initial["intent"].is_null());
    for name in ["concerns", "decisions", "checks", "releases"] {
        assert_eq!(initial[name], json!([]));
    }
    let comparison = ok(store.api(json!({"op":"compare","left":left,"right":right})));
    assert_eq!(comparison["changes"][0]["kind"], "modified");
    assert_eq!(comparison["changes"][0]["path"], "input");
    assert_ne!(
        comparison["changes"][0]["before"]["sha256"],
        comparison["changes"][0]["after"]["sha256"]
    );
    assert_eq!(comparison["changes"][1]["kind"], "added");
    let reverse = ok(store.api(json!({"op":"compare","left":right,"right":left})));
    assert_eq!(reverse["changes"][1]["kind"], "removed");
    assert!(fs::read(&database).unwrap() == before);

    let words = "  Keep the upper edge fixed.\n";
    store.decide(json!({"op":"goal","text":words}));
    let original = store.decide(json!({"op":"select","checkpoint":left}));
    store.decide(json!({"op":"observe","text":"Review the overlap.","checkpoint":right}));
    assert_eq!(store.status()["authority_revision"], original["revision"]);
    let moved = store.decide(json!({"op":"select","checkpoint":right}));
    assert_eq!(moved["basis"]["intent"], *left);
    let pause = store.decide(json!({"op":"pause","paused":true}));
    assert_eq!(pause["basis"]["paused"], false);
    let current = store.status();
    assert_eq!(current["undo_target"], pause["id"]);
    assert_eq!(current["intent"], *right);
    assert_eq!(current["goal"], words);
    assert_eq!(current["checks"], json!([]));
    fail(
        store.api(write(
            current["revision"].as_i64().unwrap(),
            json!({"op":"undo","target":original["id"]}),
        )),
        "undo_conflict",
    );
    store.decide(json!({"op":"undo","target":moved["id"]}));
    let undone = store.status();
    assert_eq!(undone["authority_revision"], undone["revision"]);
    assert_eq!(undone["intent"], *left);
    assert_eq!(undone["paused"], true);
    assert_eq!(undone["drafts"], initial["drafts"]);
    assert_eq!(undone["decisions"][3]["id"], moved["id"]);
    assert_eq!(undone["concerns"], current["concerns"]);
    store.decide(json!({"op":"undo"}));
    assert_eq!(store.status()["paused"], false);
    store.decide(json!({"op":"goal","text":""}));
    assert_eq!(store.status()["goal"], "");
    store.decide(json!({"op":"undo"}));
    assert_eq!(store.status()["goal"], words);
}

#[test]
fn owner_writes_are_guarded_and_have_one_durable_receipt() {
    let store = Store::new();
    let request = write(0, json!({"op":"goal","text":"first"}));
    let receipt = ok(store.api(request.clone()));
    assert_eq!(receipt["revision"], 1);
    store.decide(json!({"op":"goal","text":"changed"}));
    store.decide(json!({"op":"goal","text":"first"}));
    assert_eq!(ok(store.api(request.clone())), receipt);
    let mut scoped_retry = request;
    scoped_retry["project"] = receipt["project"].clone();
    scoped_retry["protocol"] = json!(1);
    assert_eq!(ok(store.api(scoped_retry)), receipt);
    fail(
        store.api(write(0, json!({"op":"goal","text":"different"}))),
        "request_mismatch",
    );
    let mut stale = write(1, json!({"op":"pause","paused":true}));
    stale["request_id"] = json!("stale");
    fail(store.api(stale), "refresh_required");
    fail(
        store.run(
            &[
                "open",
                "store",
                "capture",
                "new",
                "tree",
                "--request-id",
                "request-0",
            ],
            "",
        ),
        "request_mismatch",
    );
    store.capture("draft", "test");
    let mut reused = write(3, json!({"op":"pause","paused":true}));
    reused["request_id"] = json!("draft");
    fail(store.api(reused), "request_mismatch");
    assert_eq!(store.status()["decisions"].as_array().unwrap().len(), 3);
}

#[test]
fn reject_ambiguous_or_untrusted_actions_before_writing() {
    let store = Store::new();
    let body = r#"{"op":"goal","request_id":"g","expected_revision":0,"reason":"test","text":"old","te\u0078t":"new"}"#;
    fail(store.run(&["api", "store"], body), "duplicate");
    fail(
        store.run(&["api", "store"], r#"{"op":"status"} {}"#),
        "trailing",
    );
    for (request, error) in [
        (json!({"op":"status","project":"foreign"}), "project"),
        (json!({"op":"status","protocol":2}), "protocol"),
        (json!({"op":"goal","text":"absent"}), "request_id"),
        (write(0, json!({"op":"pause","paused":"true"})), "paused"),
        (
            write(0, json!({"op":"select","checkpoint":"missing"})),
            "unknown_checkpoint",
        ),
        (
            write(0, json!({"op":"goal","text":"replace","actor":"guest"})),
            "unknown field",
        ),
        (write(0, json!({"op":"undo"})), "nothing_to_undo"),
    ] {
        fail(store.api(request), error);
    }
    assert_eq!(store.status()["revision"], 0);
}

#[test]
fn late_knowledge_preserves_publication_and_blocks_reliance() {
    let store = Store::new();
    let first = store.capture("one", "3.5");
    let other = store.capture("two", "2.5");
    let checkpoint = &first["checkpoint"];
    let check = json!({"op":"check","purpose":"source-review","checkpoint":checkpoint});
    let verified = store.decide(check.clone());
    assert_eq!(verified["manifest"], first["manifest"]);
    assert_eq!(verified["basis"]["revision"], 0);
    let release = json!({"op":"release","purpose":"source-review","checkpoint":checkpoint,"check":verified["id"]});
    let publication = store.decide(release.clone());
    assert_eq!(verified["physical_credit"], false);
    assert_eq!(publication["physical_credit"], false);
    assert_eq!(publication["exceptions"], json!([]));
    store.decide(json!({"op":"check","purpose":"restore","checkpoint":other["checkpoint"]}));
    let mut stale = write(3, release.clone());
    stale["request_id"] = json!("lost-race");
    let notice = store.decide(json!({"op":"observe","text":"Earlier capture missed the board.","observed_at":100,"checkpoint":checkpoint}));
    fail(store.api(stale), "refresh_required");
    fail(store.api(write(4, release.clone())), "pending");
    fail(store.api(write(4, check.clone())), "pending");
    let status = store.status();
    assert_eq!(status["concerns"][0]["pending"], true);
    assert_eq!(status["concerns"][0]["observed_at"], 100);
    assert_eq!(status["checks"][0]["current"], false);
    assert_eq!(status["checks"][1]["current"], true);
    assert_eq!(status["releases"][0]["current"], false);
    assert_eq!(
        status["releases"][0]["invalidated_by"],
        json!([notice["id"]])
    );
    assert_eq!(status["decisions"][1]["basis"], publication["basis"]);
    assert_eq!(ok(store.api(write(1, release.clone()))), publication);
    store.decide(
        json!({"op":"resolve","observation":notice["id"],"text":"Wrong setup. Check again."}),
    );
    fail(store.api(write(5, release)), "stale_check");
    let fresh = store.decide(check);
    let refreshed = store.status();
    assert_eq!(refreshed["checks"][2]["id"], fresh["id"]);
    assert_eq!(refreshed["checks"][2]["current"], true);
    assert_eq!(refreshed["releases"][0]["current"], false);
    assert_eq!(refreshed["concerns"], json!([]));
    assert_eq!(refreshed["decisions"][3]["text"], notice["text"]);
    store.decide(json!({"op":"observe","text":"Specimen unknown."}));
    assert!(
        store.status()["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["current"] == false)
    );
}

#[test]
fn overview_reports_authority_and_challenges_without_verification_credit() {
    let store = Store::new();
    let checkpoint = &store.capture("one", "3.5")["checkpoint"];
    store.decide(json!({"op":"goal","text":"Inspect the source."}));
    store.decide(json!({"op":"select","checkpoint":checkpoint}));
    let check =
        store.decide(json!({"op":"check","purpose":"source-review","checkpoint":checkpoint}));
    store.decide(json!({"op":"release","purpose":"source-review","checkpoint":checkpoint,"check":check["id"]}));
    store.decide(json!({"op":"pause","paused":true}));
    let overview = || ok(store.api(json!({"op":"overview"})));
    let fast = overview();
    let verified = store.status();
    for field in [
        "project",
        "revision",
        "authority_revision",
        "goal",
        "intent",
        "paused",
        "drafts",
        "decisions",
        "concerns",
        "undo_target",
    ] {
        assert_eq!(fast[field], verified[field], "{field}");
    }
    for field in ["checks", "releases"] {
        assert_eq!(verified[field][0]["current"], true);
        assert_eq!(verified[field][0]["available"], true);
        assert_eq!(verified[field][0]["verification"], "verified");
        assert_eq!(fast[field][0]["current"], false);
        assert_eq!(fast[field][0].get("available"), Some(&Value::Null));
        assert_eq!(fast[field][0]["verification"], "pending");
    }
    let observation = store.decide(json!({"op":"observe","text":"Incorrect source."}));
    let fast = overview();
    assert_eq!(fast["concerns"][0]["id"], observation["id"]);
    for field in ["checks", "releases"] {
        assert_eq!(fast[field][0]["invalidated_by"], json!([observation["id"]]));
        assert_eq!(fast[field][0]["verification"], "pending");
    }
}

#[test]
fn release_requires_service_evidence_on_exact_retained_inputs() {
    let store = Store::new();
    let a = store.capture("one", "3.5");
    let b = store.capture("two", "3.5");
    let checkpoint = &a["checkpoint"];
    let verify = json!({"op":"check","purpose":"restore","checkpoint":checkpoint});
    let mut forged = verify.clone();
    forged["verdict"] = json!("pass");
    fail(store.api(write(0, forged)), "unknown field");
    fail(
        store.api(write(
            0,
            json!({"op":"check","purpose":"airflow","checkpoint":checkpoint}),
        )),
        "unsupported",
    );
    let check = store.decide(verify.clone());
    let release =
        json!({"op":"release","purpose":"restore","checkpoint":checkpoint,"check":check["id"]});
    let mut mismatched = release.clone();
    mismatched["checkpoint"] = b["checkpoint"].clone();
    fail(store.api(write(1, mismatched)), "check_mismatch");
    let mut wrong_purpose = release.clone();
    wrong_purpose["purpose"] = json!("source-review");
    fail(store.api(write(1, wrong_purpose)), "check_mismatch");
    let manifest = ok(store.run(&["open", "store", "show", checkpoint.as_str().unwrap()], ""));
    let sha = manifest["entries"][0]["sha256"].as_str().unwrap();
    fs::remove_file(store.0.path().join("store/objects/sha256").join(sha)).unwrap();
    fail(store.api(write(1, release)), "integrity");
    fail(store.api(write(1, verify)), "integrity");
    assert_eq!(
        fs::read_dir(store.0.path().join("store/staging"))
            .unwrap()
            .count(),
        0
    );
    let status = store.status();
    assert_eq!(status["checks"][0]["current"], false);
    assert_eq!(status["checks"][0]["verification"], "unavailable");
    let overview = ok(store.api(json!({"op":"overview"})));
    assert_eq!(overview["checks"][0]["verification"], "pending");
    assert_eq!(status["releases"], json!([]));
}

#[test]
fn interrupted_restore_check_removes_only_its_own_scratch_on_reopen() {
    let store = Store::new();
    let root = store.0.path();
    fs::File::create_new(root.join("tree/large"))
        .unwrap()
        .set_len(2 * 1024 * 1024)
        .unwrap();
    let checkpoint = &store.capture("one", "3.5")["checkpoint"];
    let request = write(
        0,
        json!({"op":"check","purpose":"restore","checkpoint":checkpoint}),
    );
    let staging = root.join("store/staging");
    let unrelated = staging.join(".tmp-unrelated");
    fs::create_dir(&unrelated).unwrap();
    fs::write(unrelated.join("keep"), "original").unwrap();
    for remove_tree in [false, true] {
        let mut child = store.start(&["api", "store"], &request.to_string());
        let started = Instant::now();
        let scratch = loop {
            let copying = fs::read_dir(&staging).unwrap().flatten().find(|entry| {
                entry
                    .path()
                    .join("tree/large")
                    .metadata()
                    .is_ok_and(|m| m.len() > 0)
            });
            if let Some(entry) = copying {
                child.kill().unwrap();
                assert!(!child.wait().unwrap().success());
                break entry.path();
            }
            assert!(
                child.try_wait().unwrap().is_none(),
                "test restore finished before interruption"
            );
            if started.elapsed() > Duration::from_secs(10) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("test restore did not reach staging");
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        if remove_tree {
            // Simulate interruption between removing the tree and its ownership marker.
            fs::remove_dir_all(scratch.join("tree")).unwrap();
        } else {
            // On Linux a setgid parent passes this bit to newly created directories.
            for path in [&scratch, &scratch.join("tree")] {
                fs::set_permissions(path, fs::Permissions::from_mode(0o2700)).unwrap();
            }
        }
        assert_eq!(store.status()["revision"], 0);
        assert_eq!(fs::read_dir(&staging).unwrap().count(), 1);
    }
    assert_eq!(fs::read(unrelated.join("keep")).unwrap(), b"original");
    assert_eq!(ok(store.api(request))["revision"], 1);
}

#[test]
fn a_restore_scratch_collision_never_consumes_an_unrelated_tree() {
    let store = Store::new();
    let root = store.0.path();
    let draft = store.capture("one", "3.5");
    let scratch = root.join("store/staging").join(format!(
        ".etrad-{}.restore",
        draft["project"].as_str().unwrap()
    ));
    let request = write(
        0,
        json!({"op":"check","purpose":"restore","checkpoint":draft["checkpoint"]}),
    );
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(scratch.join("tree"))
        .unwrap();
    fs::write(scratch.join("tree/keep"), "original").unwrap();
    let incomplete = scratch.with_extension("restore-unmarked");
    fs::create_dir(&incomplete).unwrap();
    let check = ok(store.api(request));
    assert_eq!(store.status()["revision"], 1);
    assert_eq!(fs::read(scratch.join("tree/keep")).unwrap(), b"original");
    let original = root.join("keep");
    fs::rename(&scratch, &original).unwrap();
    symlink(&original, &scratch).unwrap();
    store.decide(json!({"op":"release","purpose":"restore","checkpoint":draft["checkpoint"],"check":check["id"]}));
    assert!(incomplete.is_dir());
    assert!(scratch.is_symlink());
    assert_eq!(fs::read(original.join("tree/keep")).unwrap(), b"original");
}
