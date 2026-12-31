use etrad::Project;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::tempdir;

fn command(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(
        std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
    );
    command.current_dir(root).args(args);
    command
}

fn api(root: &Path, request: Value) -> Child {
    let mut child = command(root, &["api", "store"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &request).unwrap();
    child
}

fn ok(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["protocol"], 1);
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

#[test]
fn concurrent_captures_and_owner_reads_need_no_client_retries() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    ok(command(root, &["create", "store"]).output().unwrap());
    fs::create_dir(root.join("tree")).unwrap();
    fs::write(root.join("tree/input"), "shared input").unwrap();

    const WRITERS: usize = 6;
    const CAPTURES: usize = 20;
    let start = &Barrier::new(WRITERS + 1);
    thread::scope(|scope| {
        let mut writers = Vec::new();
        for writer in 0..WRITERS {
            writers.push(scope.spawn(move || {
                start.wait();
                let mut receipts = Vec::new();
                for step in 0..CAPTURES {
                    let id = format!("write-{writer}-{step}");
                    let args = ["open", "store", "capture", &id, "tree", "--request-id", &id];
                    let mut receipt = ok(command(root, &args).output().unwrap());
                    assert_eq!(receipt["proposal"], id);
                    assert_eq!(receipt["request_id"], id);
                    let fields = receipt.as_object_mut().unwrap();
                    fields.remove("protocol");
                    fields.remove("project");
                    receipt["head"] = json!(true);
                    receipts.push(receipt);
                }
                receipts
            }));
        }
        start.wait();
        let mut previous = Vec::new();
        for _ in 0..100 {
            let mut view = ok(api(root, json!({"op":"status"}))
                .wait_with_output()
                .unwrap());
            let drafts = view["drafts"].as_array_mut().unwrap();
            assert!(drafts.starts_with(&previous));
            previous = std::mem::take(drafts);
        }

        let mut receipts: Vec<_> = writers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect();
        receipts.sort_by_key(|r| r["seq"].as_u64().unwrap());
        assert_eq!(receipts.len(), WRITERS * CAPTURES);
        for (i, receipt) in receipts.iter().enumerate() {
            assert_eq!(receipt["seq"], i + 1);
        }
        assert!(receipts.starts_with(&previous));
        let final_view = ok(command(root, &["open", "store", "list"]).output().unwrap());
        assert_eq!(final_view["drafts"].as_array().unwrap(), &receipts);
    });
}

#[test]
fn a_held_lock_times_out_without_dispatching_the_owner_request() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    ok(command(root, &["create", "store"]).output().unwrap());
    let mut lock = Project::open(&root.join("store").canonicalize().unwrap()).unwrap();
    let pause = json!({"op":"pause", "paused":true, "request_id":"p", "expected_revision":0,
                       "reason":"Check inputs."});
    let start = Instant::now();
    let mut child = api(root, pause.clone());
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(8) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("busy store did not time out");
        }
        thread::sleep(Duration::from_millis(10));
    }
    fail(child.wait_with_output().unwrap(), "store busy");
    assert!(start.elapsed() >= Duration::from_secs(3));
    let view = lock.api(&json!({"op":"status"})).unwrap();
    assert_eq!(view["paused"], false);
    assert_eq!(view["decisions"], json!([]));
    drop(lock);

    let receipt = ok(api(root, pause).wait_with_output().unwrap());
    let view = ok(api(root, json!({"op":"status"}))
        .wait_with_output()
        .unwrap());
    assert_eq!(view["paused"], true);
    assert_eq!(view["decisions"].as_array().unwrap().len(), 1);
    assert_eq!(view["decisions"][0]["id"], receipt["id"]);
    assert_eq!(view["decisions"][0]["request_id"], "p");
}

#[test]
fn a_store_error_that_mentions_busy_is_returned_immediately() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("store busy")).unwrap();
    let start = Instant::now();
    let output = command(root, &["open", "store busy", "list"])
        .output()
        .unwrap();
    fail(output, "invalid store");
    assert!(start.elapsed() < Duration::from_secs(3));
}
