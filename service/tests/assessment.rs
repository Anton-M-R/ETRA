use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::{TempDir, tempdir};

fn run(root: &Path, args: &[&str], body: Value) -> Output {
    let mut child = Command::new(
        std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
    )
    .current_dir(root)
    .args(args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    if !body.is_null() {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.to_string().as_bytes())
            .unwrap();
    }
    child.wait_with_output().unwrap()
}

fn ok(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["protocol"], 1);
    result
}

fn fail(output: Output, why: &str) {
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{output:?}"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(why),
        "{output:?}"
    );
}

fn fixture() -> TempDir {
    let dir = tempdir().unwrap();
    ok(run(dir.path(), &["create", "store"], Value::Null));
    fs::create_dir(dir.path().join("tree")).unwrap();
    dir
}

fn save(root: &Path, name: &str) -> Value {
    ok(run(
        root,
        &[
            "open",
            "store",
            "capture",
            name,
            "tree",
            "--request-id",
            name,
        ],
        Value::Null,
    ))
}

fn assess(root: &Path, checkpoint: &Value, mut fields: Value) -> Output {
    fields["op"] = json!("engineering");
    fields["checkpoint"] = checkpoint.clone();
    run(root, &["api", "store"], fields)
}

#[test]
fn report_uses_immutable_models_and_files_for_both_selections() {
    let dir = fixture();
    let root = dir.path();
    let model = root.join("tree/etra.json");
    let file = root.join("tree/board.txt");
    let mut document: Value =
        serde_json::from_str(include_str!("../examples/engineering/power/etra.json")).unwrap();
    document["quantities"]["load"]["uses"] = json!(["file:board.txt"]);
    fs::write(&model, document.to_string()).unwrap();
    fs::write(&file, "before").unwrap();
    let first = save(root, "one");
    document["quantities"]["load"]["value"] = json!("1700");
    fs::write(&model, document.to_string()).unwrap();
    fs::write(&file, "after").unwrap();
    let next = save(root, "two");
    fs::remove_dir_all(root.join("tree")).unwrap();
    let earlier = ok(assess(root, &first["checkpoint"], json!({})));
    assert_eq!(earlier["checks"]["budget"]["criterion"], "met");
    let later = ok(assess(
        root,
        &next["checkpoint"],
        json!({"previous":first["checkpoint"]}),
    ));
    assert_eq!(later["project"], first["project"]);
    assert_eq!(later["manifest"], next["manifest"]);
    assert_eq!(later["checkpoint"], next["checkpoint"]);
    assert_eq!(later["previous"], first["checkpoint"]);
    assert_eq!(later["previous_manifest"], first["manifest"]);
    assert_eq!(later["revision"], 0);
    assert_eq!(later["physical_credit"], false);
    assert_eq!(later["checks"]["budget"]["criterion"], "violated");
    assert!(
        later["impact"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["path"] == json!(["file:board.txt", "load", "budget"]))
    );
    let manifest = ok(run(
        root,
        &[
            "open",
            "store",
            "show",
            first["checkpoint"].as_str().unwrap(),
        ],
        Value::Null,
    ));
    let sha = manifest["entries"][0]["sha256"].as_str().unwrap();
    fs::remove_file(root.join("store/objects/sha256").join(sha)).unwrap();
    fail(
        assess(
            root,
            &next["checkpoint"],
            json!({"previous":first["checkpoint"]}),
        ),
        "board.txt",
    );
}

#[test]
fn missing_model_reports_a_gap_without_losing_a_valid_current_result() {
    let dir = fixture();
    let root = dir.path();
    let before = save(root, "empty");
    let absent = ok(assess(root, &before["checkpoint"], json!({})));
    assert_eq!(absent["coverage"], "missing_input");
    assert_eq!(absent["physical_credit"], false);
    assert_eq!(absent["checks"], json!({}));
    assert_eq!(absent["uncovered"][0]["checkpoint"], before["checkpoint"]);
    assert!(
        absent["findings"][0]["title"]
            .as_str()
            .unwrap()
            .contains("etra.json")
    );
    fs::write(
        root.join("tree/etra.json"),
        include_str!("../examples/engineering/power/etra.json"),
    )
    .unwrap();
    let next = save(root, "next");
    let partial = ok(assess(
        root,
        &next["checkpoint"],
        json!({"previous":before["checkpoint"]}),
    ));
    assert_eq!(partial["coverage"], "missing_input");
    assert_eq!(partial["checks"]["budget"]["criterion"], "met");
    assert_eq!(partial["impact"], json!([]));
    assert!(
        partial["uncovered"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap["checkpoint"] == before["checkpoint"])
    );
}

#[test]
fn reject_ambiguous_models_and_substituted_inputs() {
    let dir = fixture();
    let root = dir.path();
    let model = root.join("tree/etra.json");
    fs::write(
        &model,
        r#"{"schema":"etra.engineering/1","records":{"wire":{},"wi\u0072e":{"kind":"test"}}}"#,
    )
    .unwrap();
    let duplicate = save(root, "duplicate");
    let id = &duplicate["checkpoint"];
    fail(assess(root, id, json!({"files":{}})), "unknown field");
    fail(assess(root, id, json!({"document":{}})), "unknown field");
    fail(assess(root, id, json!({})), "duplicate");
    fs::File::create(&model)
        .unwrap()
        .set_len(2 * 1024 * 1024 + 1)
        .unwrap();
    let huge = save(root, "huge");
    fail(
        assess(root, &huge["checkpoint"], json!({})),
        "etra.json too large",
    );
}
