use etrad::Project;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;

#[test]
fn rescan_needs_no_scratch_copy_of_unchanged_files() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let store = root.join("store");
    let input = root.join("input");
    let writer = root.join("writer");
    fs::create_dir(&input)?;
    fs::File::create(input.join("large.bin"))?.set_len(4 << 20)?;
    fs::write(input.join("edit.txt"), "old")?;
    Project::create(&store)?;
    let base = Project::open(&store)?.api(&json!({
        "op":"native.adopt","proposal":"one","destination":writer,
        "source":input,"include":["."],"request_id":"adopt"
    }))?;
    fs::write(writer.join("edit.txt"), "new")?;

    // The limit allows the edit and database writes, but no copy of large.bin.
    let request = root.join("request.json");
    fs::write(&request, r#"{"op":"native.rescan","proposal":"one"}"#)?;
    let result = Command::new("sh")
        .args(["-c", r#"ulimit -f 2048 && exec "$@""#, "sh"])
        .arg(std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()))
        .arg("api")
        .arg(&store)
        .stdin(fs::File::open(request)?)
        .output()?;
    assert!(result.status.success(), "{result:?}");
    let saved: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(saved["saved"], true, "{saved}");
    assert_eq!(saved["parent"], base["checkpoint"]);
    Ok(())
}
