use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::{TempDir, tempdir};

fn etrad_bin() -> std::ffi::OsString {
    std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into())
}

fn run_cli(cwd: &Path, args: &[&str]) -> Output {
    Command::new(etrad_bin())
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap()
}

fn cli_ok(cwd: &Path, args: &[&str]) -> Value {
    let output = run_cli(cwd, args);
    assert!(
        output.status.success(),
        "cli failed {args:?}: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let val: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(val["protocol"], 1);
    val
}

fn run_api(cwd: &Path, store: &str, request: &Value) -> Output {
    let mut child = Command::new(etrad_bin())
        .current_dir(cwd)
        .args(["api", store])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(&serde_json::to_vec(request).unwrap())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn api_ok(cwd: &Path, store: &str, request: &Value) -> Value {
    let output = run_api(cwd, store, request);
    assert!(
        output.status.success(),
        "api failed {request}: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let val: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(val["protocol"], 1);
    assert!(val["project"].is_string());
    val
}

fn api_fail(cwd: &Path, store: &str, request: &Value, expected_substr: &str) {
    let output = run_api(cwd, store, request);
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "expected failure containing {expected_substr:?} for {request}, got {output:?}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_substr),
        "expected stderr to contain {expected_substr:?}, got: {stderr}"
    );
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, cur: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(cur).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path.strip_prefix(base).unwrap().to_path_buf();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                out.insert(rel, Vec::new());
                walk(base, &path, out);
            } else {
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn set_tree_readonly(root: &Path, readonly: bool) {
    let mut dirs = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if !readonly {
            fs::set_permissions(&dir, Permissions::from_mode(0o700)).unwrap();
        }
        dirs.push(dir.clone());
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                stack.push(path);
            } else if !readonly {
                fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
            } else {
                fs::set_permissions(&path, Permissions::from_mode(0o400)).unwrap();
            }
        }
    }
    if readonly {
        for dir in dirs.into_iter().rev() {
            fs::set_permissions(&dir, Permissions::from_mode(0o500)).unwrap();
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn sample_project() -> (TempDir, String, String, String) {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("tree/board/empty")).unwrap();
    fs::write(root.join("tree/board/export.bin"), [0, 255, 10, 42]).unwrap();
    fs::write(
        root.join("tree/opening.txt"),
        "center_y_mm=-7.75\nwidth_mm=3.5\n",
    )
    .unwrap();
    fs::write(root.join("tree/.hidden"), "keep-hidden").unwrap();
    fs::write(root.join("tree/tool.sh"), "#!/bin/sh\necho ok\n").unwrap();
    fs::set_permissions(root.join("tree/tool.sh"), Permissions::from_mode(0o751)).unwrap();

    cli_ok(root, &["create", "store"]);
    let c1 = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "baseline",
            "tree",
            "--request-id",
            "base-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let c2 = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "narrow",
            &c1,
            "--request-id",
            "br-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &c2, "work"]);
    fs::write(
        root.join("work/opening.txt"),
        "center_y_mm=-7.25\nwidth_mm=2.5\n",
    )
    .unwrap();
    let c3 = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "narrow",
            "work",
            "--expected",
            &c2,
            "--request-id",
            "nar-2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    (dir, c1, c2, c3)
}

#[test]
fn backup_verify_and_full_recovery_preserve_all_committed_data_without_mutating_backup() {
    let (dir, c1, c2, c3) = sample_project();
    let root = dir.path();

    // Seed a committed decision row and an uncheckpointed WAL transaction, plus an orphan object.
    {
        let db = rusqlite::Connection::open(root.join("store/project.sqlite")).unwrap();
        db.set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
            true,
        )
        .unwrap();
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS api_clock (
                 singleton INTEGER PRIMARY KEY REFERENCES project(singleton),
                 revision INTEGER NOT NULL CHECK (revision > 0)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS decision (
                 revision INTEGER PRIMARY KEY,
                 request_id TEXT UNIQUE NOT NULL,
                 request_hash TEXT NOT NULL,
                 receipt TEXT NOT NULL,
                 id TEXT AS (json_extract(receipt, '$.id')) UNIQUE NOT NULL,
                 checkpoint TEXT AS (json_extract(receipt, '$.checkpoint')) REFERENCES draft(checkpoint),
                 CHECK (revision = json_extract(receipt, '$.revision')),
                 CHECK (request_id = json_extract(receipt, '$.request_id'))
             ) STRICT;",
        )
        .unwrap();
        let dec_id = uuid::Uuid::new_v4().to_string();
        let receipt = json!({
            "id": dec_id,
            "revision": 1,
            "op": "select",
            "checkpoint": c3,
            "reason": "Fixed upper edge",
            "request_id": "dec-1",
            "recorded_at": 1700000000i64,
        })
        .to_string();
        db.execute("INSERT INTO api_clock VALUES (1, 1)", [])
            .unwrap();
        db.execute(
            "INSERT INTO decision (revision, request_id, request_hash, receipt) VALUES (1, 'dec-1', 'h1', ?)",
            [&receipt],
        )
        .unwrap();
        db.close().unwrap();
    }
    assert!(
        fs::metadata(root.join("store/project.sqlite-wal"))
            .map(|m| m.len() > 0)
            .unwrap_or(false),
        "expected live uncheckpointed WAL frames before backup"
    );

    // Place an unreferenced orphan object and a stray staging file in source store.
    let orphan = root.join("store/objects/sha256").join("f".repeat(64));
    fs::write(&orphan, b"unreferenced-orphan").unwrap();
    fs::write(root.join("store/staging/extra.tmp"), b"transient").unwrap();

    // Backup to NEW exclusive destination.
    let backup_res = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.backup",
            "destination": "backup-1"
        }),
    );
    assert_eq!(backup_res["op"], "recovery.backup");
    assert_eq!(backup_res["verified"], true);
    assert_eq!(backup_res["cutoff_seq"], 3);
    assert_eq!(backup_res["draft_count"], 3);
    assert_eq!(backup_res["manifest_count"], 2);
    assert_eq!(backup_res["omitted_unreferenced_objects"], 1);
    assert_eq!(backup_res["source_authority_generation"], 1);
    let src_auth = backup_res["source_authority_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Backup must not contain transient sidecars, staging, or orphan object.
    assert!(!root.join("backup-1/database.sqlite-wal").exists());
    assert!(!root.join("backup-1/database.sqlite-shm").exists());
    assert!(!root.join("backup-1/staging").exists());
    assert!(
        !root
            .join("backup-1/objects/sha256")
            .join("f".repeat(64))
            .exists()
    );

    // Backing up to an existing (even empty) destination must fail.
    fs::create_dir(root.join("existing-empty")).unwrap();
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.backup",
            "destination": "existing-empty"
        }),
        "exists",
    );

    // Make the backup strictly read-only on disk and snapshot its exact contents.
    let backup_path = root.join("backup-1");
    let before_snapshot = snapshot_tree(&backup_path);
    set_tree_readonly(&backup_path, true);

    // Verify backup invoked on the backed-up store itself.
    let verify_orig = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.verify",
            "backup": "backup-1"
        }),
    );
    assert_eq!(verify_orig["target"], "backup");
    assert_eq!(verify_orig["verified"], true);
    assert_eq!(verify_orig["backup_id"], backup_res["backup_id"]);
    assert_eq!(verify_orig["backup_project"], backup_res["project"]);

    // Verify and restore invoked on a fresh unrelated host store (original store not required).
    cli_ok(root, &["create", "host"]);
    let verify_host = api_ok(
        root,
        "host",
        &json!({
            "op": "recovery.verify",
            "backup": "backup-1"
        }),
    );
    assert_eq!(verify_host["verified"], true);
    assert_eq!(verify_host["backup_project"], backup_res["project"]);

    // Restore invoked on the backed-up store to NEW exclusive store `recovered`.
    let restore_res = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.restore",
            "backup": "backup-1",
            "destination": "recovered"
        }),
    );
    assert_eq!(restore_res["verified"], true);
    assert_eq!(restore_res["restored_project"], backup_res["project"]);
    assert_eq!(restore_res["previous_authority_id"], src_auth);
    assert_eq!(restore_res["previous_authority_generation"], 1);
    assert_eq!(restore_res["authority_generation"], 2);
    assert_ne!(restore_res["authority_id"], src_auth);

    // Restore invoked on fresh `host` store also succeeds to a second NEW store.
    let restore_host = api_ok(
        root,
        "host",
        &json!({
            "op": "recovery.restore",
            "backup": "backup-1",
            "destination": "recovered-from-host"
        }),
    );
    assert_eq!(restore_host["restored_project"], backup_res["project"]);
    assert_eq!(restore_host["authority_generation"], 2);

    // Confirm backup was NEVER mutated (even under 0500/0400 permissions!).
    set_tree_readonly(&backup_path, false);
    assert_eq!(snapshot_tree(&backup_path), before_snapshot);

    // Verify recovered store integrity and exact committed data.
    let verify_store = api_ok(root, "recovered", &json!({"op": "recovery.verify"}));
    assert_eq!(verify_store["target"], "store");
    assert_eq!(verify_store["verified"], true);
    assert_eq!(verify_store["draft_count"], 3);
    assert_eq!(verify_store["unreferenced_objects"], 0);

    let orig_list = cli_ok(root, &["open", "store", "list"]);
    let rec_list = cli_ok(root, &["open", "recovered", "list"]);
    assert_eq!(orig_list, rec_list);

    // Restore every historical checkpoint from the recovered store and verify exact bytes/modes.
    for (cp, name, expected_opening) in [
        (&c1, "out-c1", "center_y_mm=-7.75\nwidth_mm=3.5\n"),
        (&c2, "out-c2", "center_y_mm=-7.75\nwidth_mm=3.5\n"),
        (&c3, "out-c3", "center_y_mm=-7.25\nwidth_mm=2.5\n"),
    ] {
        cli_ok(root, &["open", "recovered", "restore", cp, name]);
        assert!(root.join(name).join("board/empty").is_dir());
        assert_eq!(
            fs::read(root.join(name).join("board/export.bin")).unwrap(),
            [0, 255, 10, 42]
        );
        assert_eq!(
            fs::read_to_string(root.join(name).join("opening.txt")).unwrap(),
            expected_opening
        );
        assert_eq!(
            fs::read_to_string(root.join(name).join(".hidden")).unwrap(),
            "keep-hidden"
        );
        assert_eq!(
            fs::metadata(root.join(name).join("tool.sh"))
                .unwrap()
                .mode()
                & 0o111,
            0o111
        );
    }

    // Verify committed decision & api_clock rows survived recovery verbatim!
    let rec_db = rusqlite::Connection::open(root.join("recovered/project.sqlite")).unwrap();
    let rev: i64 = rec_db
        .query_row(
            "SELECT revision FROM api_clock WHERE singleton = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let dec_req: String = rec_db
        .query_row(
            "SELECT request_id FROM decision WHERE revision = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rev, 1);
    assert_eq!(dec_req, "dec-1");

    // Restoring to an existing destination must fail.
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.restore",
            "backup": "backup-1",
            "destination": "existing-empty"
        }),
        "exists",
    );
}

#[test]
fn recovery_rotates_authority_and_detaches_native_workspace_preserving_intake_receipts() {
    let (dir, c1, _c2, c3) = sample_project();
    let root = dir.path();
    let orig_workspace_dir = root.join("work").canonicalize().unwrap();
    let orig_workspace_str = orig_workspace_dir.to_string_lossy().to_string();

    // Populate exact `native.rs` tables: `native_workspace` (host paths) + immutable
    // `intake_receipt`, `native_pin`, and `native_interruption`.
    {
        let db = rusqlite::Connection::open(root.join("store/project.sqlite")).unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS native_workspace (
                 proposal TEXT PRIMARY KEY, destination TEXT UNIQUE NOT NULL, identity TEXT NOT NULL,
                 original TEXT NOT NULL REFERENCES draft(checkpoint), head TEXT NOT NULL REFERENCES draft(checkpoint),
                 source TEXT, published INTEGER NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS intake_receipt (
                 checkpoint TEXT PRIMARY KEY REFERENCES draft(checkpoint), origin TEXT NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS native_pin (
                 source TEXT NOT NULL, pin TEXT NOT NULL, sha256 TEXT NOT NULL,
                 original TEXT NOT NULL REFERENCES draft(checkpoint),
                 PRIMARY KEY(source, pin)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS native_interruption (
                 checkpoint TEXT PRIMARY KEY REFERENCES draft(checkpoint)
             ) STRICT;",
        )
        .unwrap();
        db.execute(
            "INSERT INTO native_workspace VALUES ('narrow', ?, '1:2', ?, ?, '/original/source', 1)",
            rusqlite::params![&orig_workspace_str, &c1, &c3],
        )
        .unwrap();
        let origin_json = json!({
            "source_id": sha256_hex(b"synthetic-source"),
            "include": ["."],
            "adopted_at": c1,
        })
        .to_string();
        db.execute(
            "INSERT INTO intake_receipt VALUES (?, ?)",
            rusqlite::params![&c1, &origin_json],
        )
        .unwrap();
        db.execute(
            "INSERT INTO native_pin VALUES ('proj-a', 'pin-1', 'abcd', ?)",
            [&c1],
        )
        .unwrap();
        db.execute("INSERT INTO native_interruption VALUES (?)", [&c3])
            .unwrap();
        db.close().unwrap();
    }

    let backup = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.backup",
            "destination": "bk"
        }),
    );
    let auth_gen1 = backup["source_authority_id"].as_str().unwrap().to_owned();
    assert_eq!(
        backup["detached_workspaces"],
        json!([{"table": "native_workspace", "detached_count": 1, "proposals": ["narrow"]}])
    );

    // Source store's `native_workspace` must NOT have been mutated by backup sanitization.
    {
        let src_db = rusqlite::Connection::open(root.join("store/project.sqlite")).unwrap();
        let ws_count: i64 = src_db
            .query_row("SELECT COUNT(*) FROM native_workspace", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ws_count, 1);
    }

    // Restore into new store `rec1`.
    let rec1 = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.restore",
            "backup": "bk",
            "destination": "rec1"
        }),
    );
    let auth_gen2 = rec1["authority_id"].as_str().unwrap().to_owned();
    assert_eq!(rec1["authority_generation"], 2);
    assert_ne!(auth_gen1, auth_gen2);

    // Replaying stale generation-1 authority against recovered copy MUST fail!
    api_fail(
        root,
        "rec1",
        &json!({
            "op": "recovery.status",
            "expected_authority_id": auth_gen1
        }),
        "stale_authority",
    );
    api_fail(
        root,
        "rec1",
        &json!({
            "op": "recovery.status",
            "expected_authority_generation": 1
        }),
        "stale_authority",
    );

    // Current generation-2 authority succeeds and exposes retired lineage & detached workspaces.
    let status = api_ok(
        root,
        "rec1",
        &json!({
            "op": "recovery.status",
            "expected_authority_id": auth_gen2,
            "expected_authority_generation": 2
        }),
    );
    assert_eq!(status["live_authorizations_disabled"], true);
    assert_eq!(status["retired_authorities"].as_array().unwrap().len(), 1);
    assert_eq!(status["retired_authorities"][0]["authority_id"], auth_gen1);
    assert!(
        !status.to_string().contains(&orig_workspace_str),
        "recovered status must never expose original host working directory path"
    );

    // Inspect recovered DB: `native_workspace` detached, immutable native history retained!
    {
        let rec_db = rusqlite::Connection::open(root.join("rec1/project.sqlite")).unwrap();
        let ws_count: i64 = rec_db
            .query_row("SELECT COUNT(*) FROM native_workspace", [], |r| r.get(0))
            .unwrap();
        let intake_count: i64 = rec_db
            .query_row("SELECT COUNT(*) FROM intake_receipt", [], |r| r.get(0))
            .unwrap();
        let pin_count: i64 = rec_db
            .query_row("SELECT COUNT(*) FROM native_pin", [], |r| r.get(0))
            .unwrap();
        let intr_count: i64 = rec_db
            .query_row("SELECT COUNT(*) FROM native_interruption", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ws_count, 0);
        assert_eq!(intake_count, 1);
        assert_eq!(pin_count, 1);
        assert_eq!(intr_count, 1);
    }

    // Chained recovery (gen 2 -> gen 3) retires BOTH gen 1 and gen 2!
    api_ok(
        root,
        "rec1",
        &json!({
            "op": "recovery.backup",
            "destination": "bk2"
        }),
    );
    let rec2 = api_ok(
        root,
        "rec1",
        &json!({
            "op": "recovery.restore",
            "backup": "bk2",
            "destination": "rec2"
        }),
    );
    assert_eq!(rec2["authority_generation"], 3);
    api_fail(
        root,
        "rec2",
        &json!({"op": "recovery.status", "expected_authority_id": auth_gen1}),
        "stale_authority",
    );
    api_fail(
        root,
        "rec2",
        &json!({"op": "recovery.status", "expected_authority_id": auth_gen2}),
        "stale_authority",
    );

    // Tampering a backup to smuggle back an attached `native_workspace` row MUST fail verify/restore!
    set_tree_readonly(&root.join("bk"), false);
    {
        let bk_db = rusqlite::Connection::open(root.join("bk/database.sqlite")).unwrap();
        bk_db
            .execute(
                "INSERT INTO native_workspace VALUES ('narrow', '/tmp/smuggled', '1:2', ?, ?, NULL, 1)",
                rusqlite::params![&c1, &c3],
            )
            .unwrap();
        bk_db.close().unwrap();
    }
    let new_db_bytes = fs::read(root.join("bk/database.sqlite")).unwrap();
    let mut mf: Value =
        serde_json::from_slice(&fs::read(root.join("bk/backup-manifest.json")).unwrap()).unwrap();
    mf["database"]["sha256"] = json!(sha256_hex(&new_db_bytes));
    mf["database"]["size"] = json!(new_db_bytes.len() as u64);
    fs::write(
        root.join("bk/backup-manifest.json"),
        serde_json::to_vec_pretty(&mf).unwrap(),
    )
    .unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk"}),
        "attached managed workspace",
    );
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk", "destination": "should-not-exist"}),
        "attached managed workspace",
    );
    assert!(!root.join("should-not-exist").exists());
}

#[test]
fn tampered_backup_links_sidecars_locks_and_aliases_are_rejected() {
    let (dir, _c1, _c2, _c3) = sample_project();
    let root = dir.path();

    // Exclusive Project lock prevents concurrent recovery API calls.
    let lock = etrad::Project::open(&root.join("store").canonicalize().unwrap()).unwrap();
    api_fail(root, "store", &json!({"op": "recovery.status"}), "busy");
    drop(lock);

    api_ok(
        root,
        "store",
        &json!({"op": "recovery.backup", "destination": "bk"}),
    );

    // Path safety: symlinks, `..`, inside store.
    symlink("bk", root.join("bk-alias")).unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk-alias"}),
        "symlink",
    );
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk/../bk"}),
        "unsafe",
    );
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.backup", "destination": "store/staging/bk-inside"}),
        "unsafe",
    );
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk", "destination": "store/rec-inside"}),
        "unsafe",
    );
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk", "destination": "bk/rec-inside"}),
        "unsafe",
    );

    // Unexpected sidecar file in backup.
    fs::write(root.join("bk/database.sqlite-wal"), b"wal").unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk"}),
        "unexpected entry",
    );
    fs::remove_file(root.join("bk/database.sqlite-wal")).unwrap();

    // Hard link on an object in backup.
    let first_obj = fs::read_dir(root.join("bk/objects/sha256"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let saved_obj_bytes = fs::read(&first_obj).unwrap();
    fs::hard_link(&first_obj, root.join("external-hardlink")).unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk"}),
        "unsafe",
    );
    fs::remove_file(root.join("external-hardlink")).unwrap();

    // Symlink replacing an object in backup.
    fs::set_permissions(&first_obj, Permissions::from_mode(0o600)).unwrap();
    fs::remove_file(&first_obj).unwrap();
    fs::write(root.join("decoy"), &saved_obj_bytes).unwrap();
    symlink(root.join("decoy"), &first_obj).unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk"}),
        "symlink",
    );
    fs::remove_file(&first_obj).unwrap();

    // Corrupted object byte in backup.
    let mut bad = saved_obj_bytes.clone();
    bad[0] ^= 0xFF;
    fs::write(&first_obj, &bad).unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk"}),
        "integrity",
    );
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk", "destination": "never-created"}),
        "integrity",
    );
    assert!(!root.join("never-created").exists());

    // Restore valid object bytes -> verify passes again.
    fs::write(&first_obj, &saved_obj_bytes).unwrap();
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk"}),
    );

    // Unknown field injected into backup-manifest.json is rejected (`deny_unknown_fields`).
    let mf_path = root.join("bk/backup-manifest.json");
    fs::set_permissions(&mf_path, Permissions::from_mode(0o600)).unwrap();
    let mut mf: Value = serde_json::from_slice(&fs::read(&mf_path).unwrap()).unwrap();
    mf["grant"] = json!("admin");
    fs::write(&mf_path, serde_json::to_vec_pretty(&mf).unwrap()).unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk"}),
        "invalid backup-manifest.json",
    );

    // Damaged object in source store blocks backup without leaving destination.
    let src_obj = fs::read_dir(root.join("store/objects/sha256"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::set_permissions(&src_obj, Permissions::from_mode(0o600)).unwrap();
    fs::write(&src_obj, b"corrupted").unwrap();
    api_fail(
        root,
        "store",
        &json!({"op": "recovery.backup", "destination": "bad-bk"}),
        "integrity",
    );
    assert!(!root.join("bad-bk").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn data_volume_alias_cannot_escape_recovery_store_boundary() {
    let (dir, _c1, _c2, _c3) = sample_project();
    let root = dir.path();
    let canonical = root.canonicalize().unwrap();
    let alias = Path::new("/System/Volumes/Data").join(canonical.strip_prefix("/").unwrap());
    let Ok(other) = fs::metadata(&alias) else {
        return;
    };
    let current = fs::metadata(&canonical).unwrap();
    if (other.dev(), other.ino()) != (current.dev(), current.ino()) {
        return;
    }
    let inside_alias = alias.join("store/staging/bk-alias");
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.backup",
            "destination": inside_alias.to_str().unwrap()
        }),
        "unsafe overlap",
    );
    assert!(!root.join("store/staging/bk-alias").exists());
}

#[test]
fn offline_exchange_transfers_proposals_safely_without_trusting_unverified_bytes() {
    let (dir, c1, _c2, _c3) = sample_project();
    let root = dir.path();

    // Clone project via backup + restore into an offline copy `copy_b`.
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.backup", "destination": "bk-seed"}),
    );
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk-seed", "destination": "copy_b"}),
    );

    // Offline work on copy_b: branch from c1 and edit a different file + add a note.
    let b_branch = cli_ok(
        root,
        &[
            "open",
            "copy_b",
            "branch",
            "offline-fix",
            &c1,
            "--request-id",
            "b-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "copy_b", "restore", &b_branch, "b_work"]);
    fs::write(root.join("b_work/board/note.txt"), "offline calibration\n").unwrap();
    let b_tip = cli_ok(
        root,
        &[
            "open",
            "copy_b",
            "capture",
            "offline-fix",
            "b_work",
            "--expected",
            &b_branch,
            "--request-id",
            "b-2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    // Export from copy_b with full ancestors AND another without ancestors (explicit external_parents).
    let exp = api_ok(
        root,
        "copy_b",
        &json!({
            "op": "recovery.export",
            "proposal": "offline-fix",
            "destination": "pkg-b"
        }),
    );
    assert_eq!(exp["verified"], true);
    assert_eq!(exp["draft_count"], 3);
    assert_eq!(exp["external_parents"], json!([]));

    let exp_partial = api_ok(
        root,
        "copy_b",
        &json!({
            "op": "recovery.export",
            "checkpoint": b_tip,
            "include_ancestors": false,
            "destination": "pkg-partial"
        }),
    );
    assert_eq!(exp_partial["draft_count"], 1);
    assert_eq!(exp_partial["external_parents"], json!([b_branch]));

    // Make incoming package strictly read-only and snapshot before import.
    let pkg_path = root.join("pkg-b");
    let pkg_before = snapshot_tree(&pkg_path);
    set_tree_readonly(&pkg_path, true);

    // Import into original `store` as a new proposal attached to local base `c1`.
    let imp = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-b",
            "proposal": "from-b",
            "base": c1,
            "request_id": "imp-1"
        }),
    );
    assert_eq!(imp["proposal"], "from-b");
    assert_eq!(imp["parent"], c1);
    assert_eq!(imp["source_checkpoint"], b_tip);
    assert_ne!(imp["checkpoint"], b_tip); // project-local checkpoint UUID
    assert_eq!(imp["foreign_authority_ignored"], true);
    assert_eq!(imp["incomplete_ancestry"], false);

    // Incoming package must never be mutated.
    set_tree_readonly(&pkg_path, false);
    assert_eq!(snapshot_tree(&pkg_path), pkg_before);

    // Restoring the imported proposal produces exact bytes from copy_b.
    let imp_cp = imp["checkpoint"].as_str().unwrap();
    cli_ok(root, &["open", "store", "restore", imp_cp, "imported-out"]);
    assert_eq!(
        fs::read_to_string(root.join("imported-out/board/note.txt")).unwrap(),
        "offline calibration\n"
    );

    // Idempotency: delete package and retry exact same request_id -> returns saved receipt!
    fs::remove_dir_all(&pkg_path).unwrap();
    let retry = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-b",
            "proposal": "from-b",
            "base": c1,
            "request_id": "imp-1"
        }),
    );
    assert_eq!(retry, imp);

    // Reusing request_id with changed body fails with request_mismatch.
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-partial",
            "proposal": "other-prop",
            "request_id": "imp-1"
        }),
        "request_mismatch",
    );

    // Importing over existing proposal without expected head fails with head_changed.
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-partial",
            "proposal": "from-b",
            "request_id": "imp-2"
        }),
        "head_changed",
    );

    // Untrusted / tampered exchange packages must all be rejected:
    // 1. Unknown authority/grant field in exchange-manifest.json
    set_tree_readonly(&root.join("pkg-partial"), false);
    let mf_path = root.join("pkg-partial/exchange-manifest.json");
    let orig_mf_bytes = fs::read(&mf_path).unwrap();
    let mut bad_mf: Value = serde_json::from_slice(&orig_mf_bytes).unwrap();
    bad_mf["grant"] = json!("owner");
    fs::write(&mf_path, serde_json::to_vec_pretty(&bad_mf).unwrap()).unwrap();
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-partial",
            "proposal": "bad-1",
            "request_id": "imp-bad-1"
        }),
        "invalid exchange-manifest.json",
    );

    // 2. Missing parent not disclosed in external_parents -> incomplete_ancestry
    let mut bad_anc: Value = serde_json::from_slice(&orig_mf_bytes).unwrap();
    bad_anc["external_parents"] = json!([]);
    fs::write(&mf_path, serde_json::to_vec_pretty(&bad_anc).unwrap()).unwrap();
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-partial",
            "proposal": "bad-2",
            "request_id": "imp-bad-2"
        }),
        "incomplete_ancestry",
    );

    // 3. Duplicate source_checkpoint with DIFFERENT manifest content -> identity_conflict!
    let mut conflicting_mf: Value = serde_json::from_slice(&orig_mf_bytes).unwrap();
    let empty_entries = b"[]";
    let empty_digest = sha256_hex(empty_entries);
    fs::write(
        root.join(format!("pkg-partial/manifests/{empty_digest}.json")),
        empty_entries,
    )
    .unwrap();
    // Remove old manifests & objects so the package itself is internally valid, but claims
    // the SAME (source_project, source_checkpoint) with a DIFFERENT manifest!
    for entry in fs::read_dir(root.join("pkg-partial/manifests")).unwrap() {
        let p = entry.unwrap().path();
        if p.file_name().unwrap() != format!("{empty_digest}.json").as_str() {
            fs::remove_file(p).unwrap();
        }
    }
    for entry in fs::read_dir(root.join("pkg-partial/objects/sha256")).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    conflicting_mf["drafts"][0]["manifest"] = json!(empty_digest);
    conflicting_mf["manifests"] = json!([{"digest": empty_digest, "size": 2}]);
    conflicting_mf["objects"] = json!([]);
    fs::write(
        &mf_path,
        serde_json::to_vec_pretty(&conflicting_mf).unwrap(),
    )
    .unwrap();
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-partial",
            "proposal": "bad-conflict",
            "request_id": "imp-bad-3"
        }),
        "identity_conflict",
    );

    // 4. Malicious manifest path (`../escape`) inside exchange package -> rejected!
    let bad_entries = br#"[{"path":"../escape","kind":"directory"}]"#;
    let bad_digest = sha256_hex(bad_entries);
    fs::remove_file(root.join(format!("pkg-partial/manifests/{empty_digest}.json"))).unwrap();
    fs::write(
        root.join(format!("pkg-partial/manifests/{bad_digest}.json")),
        bad_entries,
    )
    .unwrap();
    conflicting_mf["drafts"][0]["checkpoint"] = json!(uuid::Uuid::new_v4().to_string());
    conflicting_mf["roots"] = json!([conflicting_mf["drafts"][0]["checkpoint"]]);
    conflicting_mf["drafts"][0]["manifest"] = json!(bad_digest);
    conflicting_mf["manifests"] = json!([{"digest": bad_digest, "size": bad_entries.len()}]);
    fs::write(
        &mf_path,
        serde_json::to_vec_pretty(&conflicting_mf).unwrap(),
    )
    .unwrap();
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-partial",
            "proposal": "bad-path",
            "request_id": "imp-bad-4"
        }),
        "unsafe manifest path",
    );
}

#[test]
fn three_way_merge_combines_clean_edits_reports_conflicts_and_honors_intentional_alternatives() {
    let (dir, c1, _c2, c3) = sample_project();
    let root = dir.path();

    // Branch `theirs` from c1: modifies board/export.bin, adds board/spec.txt, does NOT touch opening.txt.
    let b_start = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "theirs-line",
            &c1,
            "--request-id",
            "t-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &b_start, "t_work"]);
    fs::write(root.join("t_work/board/export.bin"), [9, 8, 7, 6]).unwrap();
    fs::write(root.join("t_work/board/spec.txt"), "rev=2\n").unwrap();
    let t1 = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "theirs-line",
            "t_work",
            "--expected",
            &b_start,
            "--request-id",
            "t-2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    // Clean three-way merge with auto-LCA (base omitted!): c3 edited opening.txt, t1 edited board/*.
    let dry = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": c3,
            "theirs": t1,
            "dry_run": true
        }),
    );
    assert_eq!(dry["status"], "clean");
    assert_eq!(dry["committed"], false);
    assert_eq!(dry["base"], c1);
    assert_eq!(dry["conflicts"], json!([]));
    assert_eq!(dry["evaluation_required"], true);

    let merged = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": c3,
            "theirs": t1,
            "proposal": "combined",
            "request_id": "m-1"
        }),
    );
    assert_eq!(merged["status"], "merged");
    assert_eq!(merged["committed"], true);
    assert_eq!(merged["base"], c1);
    assert_eq!(merged["conflicts"], json!([]));
    assert_eq!(merged["evaluation_required"], true);

    // Retry with same request_id returns exact saved receipt; changed body fails with request_mismatch.
    assert_eq!(
        api_ok(
            root,
            "store",
            &json!({
                "op": "recovery.merge",
                "ours": c3,
                "theirs": t1,
                "proposal": "combined",
                "request_id": "m-1"
            }),
        ),
        merged
    );
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": c3,
            "theirs": t1,
            "proposal": "other",
            "request_id": "m-1"
        }),
        "request_mismatch",
    );

    // Restore merged checkpoint and verify BOTH sides' edits survived!
    let merged_cp = merged["checkpoint"].as_str().unwrap();
    cli_ok(root, &["open", "store", "restore", merged_cp, "merged-out"]);
    assert_eq!(
        fs::read_to_string(root.join("merged-out/opening.txt")).unwrap(),
        "center_y_mm=-7.25\nwidth_mm=2.5\n"
    );
    assert_eq!(
        fs::read(root.join("merged-out/board/export.bin")).unwrap(),
        [9, 8, 7, 6]
    );
    assert_eq!(
        fs::read_to_string(root.join("merged-out/board/spec.txt")).unwrap(),
        "rev=2\n"
    );

    // Now create conflicting edits on opening.txt (modify_modify), .hidden (delete_modify),
    // same edit on equal.txt (taken once!), and conflicting new.txt (both_added_differently).
    let o_br = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "conf-ours",
            &c1,
            "--request-id",
            "co-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &o_br, "co_work"]);
    fs::write(root.join("co_work/opening.txt"), "ours-opening\n").unwrap();
    fs::remove_file(root.join("co_work/.hidden")).unwrap();
    fs::write(root.join("co_work/equal.txt"), "same-bytes\n").unwrap();
    fs::write(root.join("co_work/new.txt"), "ours-new\n").unwrap();
    let co = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "conf-ours",
            "co_work",
            "--expected",
            &o_br,
            "--request-id",
            "co-2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let t_br = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "conf-theirs",
            &c1,
            "--request-id",
            "ct-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &t_br, "ct_work"]);
    fs::write(root.join("ct_work/opening.txt"), "theirs-opening\n").unwrap();
    fs::write(root.join("ct_work/.hidden"), "theirs-hidden\n").unwrap();
    fs::write(root.join("ct_work/equal.txt"), "same-bytes\n").unwrap();
    fs::write(root.join("ct_work/new.txt"), "theirs-new\n").unwrap();
    let ct = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "conf-theirs",
            "ct_work",
            "--expected",
            &t_br,
            "--request-id",
            "ct-2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let list_before = cli_ok(root, &["open", "store", "list"]);

    // Unresolved conflicts MUST NOT commit, MUST NOT consume request_id, and report all conflicts!
    let conflict_res = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": co,
            "theirs": ct,
            "proposal": "resolved",
            "request_id": "m-conf"
        }),
    );
    assert_eq!(conflict_res["status"], "conflict");
    assert_eq!(conflict_res["committed"], false);
    assert!(conflict_res["checkpoint"].is_null());
    assert_eq!(cli_ok(root, &["open", "store", "list"]), list_before);

    let conflicts = conflict_res["conflicts"].as_array().unwrap();
    let kinds: BTreeMap<&str, &str> = conflicts
        .iter()
        .map(|c| (c["path"].as_str().unwrap(), c["kind"].as_str().unwrap()))
        .collect();
    assert_eq!(
        kinds,
        BTreeMap::from([
            (".hidden", "delete_modify"),
            ("new.txt", "both_added_differently"),
            ("opening.txt", "modify_modify"),
        ])
    );
    // equal.txt was edited identically on both sides -> NOT a conflict!
    assert!(!kinds.contains_key("equal.txt"));

    // Reject a resolution targeting a non-conflicting path!
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": co,
            "theirs": ct,
            "proposal": "resolved",
            "request_id": "m-conf",
            "resolutions": {
                "equal.txt": "ours",
                ".hidden": "theirs",
                "new.txt": "ours",
                "opening.txt": "base"
            }
        }),
        "non-conflicting path",
    );

    // Commit with explicit intentional alternatives (using the SAME request_id "m-conf" since it wasn't consumed!).
    let resolved = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": co,
            "theirs": ct,
            "proposal": "resolved",
            "request_id": "m-conf",
            "resolutions": {
                ".hidden": "theirs",
                "new.txt": "ours",
                "opening.txt": "base"
            }
        }),
    );
    assert_eq!(resolved["status"], "merged");
    assert_eq!(resolved["committed"], true);
    let res_cp = resolved["checkpoint"].as_str().unwrap();
    cli_ok(root, &["open", "store", "restore", res_cp, "resolved-out"]);
    assert_eq!(
        fs::read_to_string(root.join("resolved-out/.hidden")).unwrap(),
        "theirs-hidden\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("resolved-out/new.txt")).unwrap(),
        "ours-new\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("resolved-out/opening.txt")).unwrap(),
        "center_y_mm=-7.75\nwidth_mm=3.5\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("resolved-out/equal.txt")).unwrap(),
        "same-bytes\n"
    );

    // Original proposals co and ct must remain completely untouched.
    cli_ok(root, &["open", "store", "restore", &co, "check-co"]);
    assert_eq!(
        fs::read_to_string(root.join("check-co/opening.txt")).unwrap(),
        "ours-opening\n"
    );
    cli_ok(root, &["open", "store", "restore", &ct, "check-ct"]);
    assert_eq!(
        fs::read_to_string(root.join("check-ct/opening.txt")).unwrap(),
        "theirs-opening\n"
    );
}

#[test]
fn three_way_merge_handles_structural_tree_conflicts_and_criss_cross_base_ambiguity() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    cli_ok(root, &["create", "store"]);

    // Base: sub/old.txt and x.txt = "0"
    fs::create_dir_all(root.join("base_tree/sub")).unwrap();
    fs::write(root.join("base_tree/sub/old.txt"), "v1").unwrap();
    fs::write(root.join("base_tree/x.txt"), "0").unwrap();
    let base = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "main",
            "base_tree",
            "--request-id",
            "b0",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    // Structural conflict: ours deletes `sub/` completely, theirs modifies `sub/old.txt` and adds `sub/new.txt`.
    let o_br = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "del-dir",
            &base,
            "--request-id",
            "dd1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &o_br, "dd_work"]);
    fs::remove_dir_all(root.join("dd_work/sub")).unwrap();
    let del_dir = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "del-dir",
            "dd_work",
            "--expected",
            &o_br,
            "--request-id",
            "dd2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let t_br = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "edit-sub",
            &base,
            "--request-id",
            "es1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &t_br, "es_work"]);
    fs::write(root.join("es_work/sub/old.txt"), "v2").unwrap();
    fs::write(root.join("es_work/sub/new.txt"), "added").unwrap();
    let edit_sub = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "edit-sub",
            "es_work",
            "--expected",
            &t_br,
            "--request-id",
            "es2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let struct_conf = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": del_dir,
            "theirs": edit_sub,
            "dry_run": true
        }),
    );
    assert_eq!(struct_conf["status"], "conflict");
    let paths: Vec<&str> = struct_conf["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, vec!["sub", "sub/new.txt", "sub/old.txt"]);

    // Contradictory structural resolution (delete `sub` while keeping `sub/new.txt`) must be rejected!
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": del_dir,
            "theirs": edit_sub,
            "dry_run": true,
            "resolutions": {
                "sub": "ours",
                "sub/old.txt": "ours",
                "sub/new.txt": "theirs"
            }
        }),
        "structural_conflict",
    );

    // Consistent structural resolution (keep theirs) commits cleanly and restores valid directory!
    let kept = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": del_dir,
            "theirs": edit_sub,
            "proposal": "struct-resolved",
            "request_id": "sr-1",
            "resolutions": {
                "sub": "theirs",
                "sub/old.txt": "theirs",
                "sub/new.txt": "theirs"
            }
        }),
    );
    assert_eq!(kept["status"], "merged");
    cli_ok(
        root,
        &[
            "open",
            "store",
            "restore",
            kept["checkpoint"].as_str().unwrap(),
            "struct-out",
        ],
    );
    assert_eq!(
        fs::read_to_string(root.join("struct-out/sub/new.txt")).unwrap(),
        "added"
    );

    // Clean directory-to-file replacement on one side when other side didn't touch `sub` succeeds!
    let rep_br = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "rep-dir",
            &base,
            "--request-id",
            "rd1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &rep_br, "rd_work"]);
    fs::remove_dir_all(root.join("rd_work/sub")).unwrap();
    fs::write(root.join("rd_work/sub"), "now-a-file").unwrap();
    let rep_dir = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "rep-dir",
            "rd_work",
            "--expected",
            &rep_br,
            "--request-id",
            "rd2",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let clean_rep = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": rep_dir,
            "theirs": base,
            "dry_run": true
        }),
    );
    assert_eq!(clean_rep["status"], "clean");

    // Criss-cross merge base_ambiguity:
    // A1 sets x="A", B1 sets x="B".
    // A2 merges (A1, B1) choosing x="A"; B2 merges (B1, A1) choosing x="B".
    // Merging (A2, B2) without explicit `base` has TWO LCAs (A1 and B1) yielding different answers!
    let a1_br = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "line-a",
            &base,
            "--request-id",
            "a1-b",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &a1_br, "a1_w"]);
    fs::write(root.join("a1_w/x.txt"), "A").unwrap();
    let a1 = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "line-a",
            "a1_w",
            "--expected",
            &a1_br,
            "--request-id",
            "a1-c",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let b1_br = cli_ok(
        root,
        &[
            "open",
            "store",
            "branch",
            "line-b",
            &base,
            "--request-id",
            "b1-b",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "store", "restore", &b1_br, "b1_w"]);
    fs::write(root.join("b1_w/x.txt"), "B").unwrap();
    let b1 = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "line-b",
            "b1_w",
            "--expected",
            &b1_br,
            "--request-id",
            "b1-c",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let a2 = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "base": base,
            "ours": a1,
            "theirs": b1,
            "proposal": "line-a",
            "expected": a1,
            "request_id": "a2-m",
            "resolutions": {"x.txt": "ours"}
        }),
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let b2 = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "base": base,
            "ours": b1,
            "theirs": a1,
            "proposal": "line-b",
            "expected": b1,
            "request_id": "b2-m",
            "resolutions": {"x.txt": "ours"}
        }),
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    let ambig = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": a2,
            "theirs": b2,
            "proposal": "criss-cross",
            "request_id": "cc-1"
        }),
    );
    assert_eq!(ambig["status"], "base_ambiguity");
    assert_eq!(ambig["committed"], false);
    assert!(ambig["checkpoint"].is_null());
    let cands: Vec<&str> = ambig["base_candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(cands.contains(&a1.as_str()) && cands.contains(&b1.as_str()));

    // Supplying explicit `base` resolves the ambiguity deterministically.
    let explicit = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "base": base,
            "ours": a2,
            "theirs": b2,
            "dry_run": true
        }),
    );
    assert_eq!(explicit["status"], "conflict");

    // Unrelated roots with no common ancestor fail with no_common_base.
    fs::create_dir(root.join("unrelated")).unwrap();
    let root2 = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "separate",
            "unrelated",
            "--request-id",
            "sep-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": base,
            "theirs": root2,
            "dry_run": true
        }),
        "no_common_base",
    );
}

#[test]
fn real_delegated_agent_attempt_and_effects_are_neutralized_without_grant_replay() {
    let (dir, c1, _c2, _c3) = sample_project();
    let root = dir.path();

    // Establish an owner goal, then create a real delegation, assignment, live attempt (bearer grant),
    // a reserved effect, and a dispatching effect via the real `etrad api` channel!
    let status0 = api_ok(root, "store", &json!({"op": "status"}));
    let rev0 = status0["revision"].as_i64().unwrap();
    let goal = api_ok(
        root,
        "store",
        &json!({
            "op": "goal",
            "text": "Keep the upper edge fixed.",
            "request_id": "goal-1",
            "expected_revision": rev0,
            "reason": "test goal"
        }),
    );
    let rev1 = goal["revision"].as_i64().unwrap();

    let del = api_ok(
        root,
        "store",
        &json!({
            "op": "agent.delegate",
            "request_id": "del-req-1",
            "expected_revision": rev1,
            "purpose": "Check inlet opening",
            "mode": "pursue",
            "deliverable": "Supported opening width",
            "stop_rule": "Stop when verified",
            "questions": ["Which width fits?"],
            "models": [{"provider": "test", "model": "model-a"}],
            "checkpoints": [c1],
            "read_paths": ["opening.txt"],
            "destinations": ["test"],
            "budget": {"unit": "usd_micros", "limit": 500}
        }),
    );
    let delegation_id = del["delegation"].as_str().unwrap().to_owned();

    let asg = api_ok(
        root,
        "store",
        &json!({
            "op": "agent.assign",
            "request_id": "asg-req-1",
            "delegation": delegation_id,
            "question": "Which width fits?",
            "approach": "Compute clearance",
            "base": c1,
            "next_check": "Compare with plug"
        }),
    );
    let assignment_id = asg["assignment"].as_str().unwrap().to_owned();

    let start_req = json!({
        "op": "agent.start",
        "request_id": "start-req-1",
        "assignment": assignment_id,
        "provider": "test",
        "model": "model-a"
    });
    let started = api_ok(root, "store", &start_req);
    let attempt_id = started["attempt"].as_str().unwrap().to_owned();
    let live_grant = started["grant"].as_str().unwrap().to_owned();
    assert!(!live_grant.is_empty());

    // Confirm the live grant works on the original store before backup.
    api_ok(
        root,
        "store",
        &json!({"op": "agent.brief", "grant": live_grant}),
    );

    // Reserve two effects; dispatch one so we verify BOTH `reserved` and `dispatching` become `unknown`.
    let eff1 = api_ok(
        root,
        "store",
        &json!({
            "op": "agent.reserve",
            "request_id": "res-eff-1",
            "attempt": attempt_id,
            "destination": "test",
            "operation": "model call 1",
            "input_sha256": "0".repeat(64),
            "maximum": 100
        }),
    )["action"]
        .as_str()
        .unwrap()
        .to_owned();
    let eff2 = api_ok(
        root,
        "store",
        &json!({
            "op": "agent.reserve",
            "request_id": "res-eff-2",
            "attempt": attempt_id,
            "destination": "test",
            "operation": "model call 2",
            "input_sha256": "1".repeat(64),
            "maximum": 100
        }),
    )["action"]
        .as_str()
        .unwrap()
        .to_owned();
    api_ok(
        root,
        "store",
        &json!({
            "op": "agent.dispatch",
            "request_id": "disp-eff-2",
            "action": eff2
        }),
    );

    // Backup, verify, and restore into a new store `rec-agent`.
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.backup", "destination": "bk-agent"}),
    );
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.verify", "backup": "bk-agent"}),
    );
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk-agent", "destination": "rec-agent"}),
    );

    // 1. Original store's live grant and delegation must remain untouched!
    api_ok(
        root,
        "store",
        &json!({"op": "agent.brief", "grant": live_grant}),
    );

    // 2. On recovered store, presenting the pre-recovery bearer grant MUST be denied!
    api_fail(
        root,
        "rec-agent",
        &json!({"op": "agent.brief", "grant": live_grant}),
        "denied",
    );
    api_fail(
        root,
        "rec-agent",
        &json!({
            "op": "agent.submit",
            "request_id": "sub-replay",
            "grant": live_grant,
            "outcome": "progress",
            "summary": "stale worker"
        }),
        "denied",
    );

    // 3. Replaying the cached `agent.start` request_id on recovered store MUST NOT return a grant!
    let replayed = api_ok(root, "rec-agent", &start_req);
    assert_eq!(replayed["replayed"], true);
    assert!(
        replayed.get("grant").is_none(),
        "replayed agent.start must not return cached bearer grant: {replayed}"
    );
    assert_eq!(replayed["grant_revoked_by_recovery"], true);

    // 4. Starting a fresh attempt on the revoked delegation or dispatching the reserved effect MUST fail!
    api_fail(
        root,
        "rec-agent",
        &json!({
            "op": "agent.start",
            "request_id": "start-req-fresh",
            "assignment": assignment_id,
            "provider": "test",
            "model": "model-a"
        }),
        "revoked",
    );
    api_fail(
        root,
        "rec-agent",
        &json!({
            "op": "agent.dispatch",
            "request_id": "disp-eff-1-after-recovery",
            "action": eff1
        }),
        "revoked",
    );

    // 5. Inspect `agent.status` on recovered store: delegation/attempt revoked, historical
    // `read_paths` preserved intact, assignment closed, BOTH `reserved` and `dispatching` effects `unknown`!
    let astatus = api_ok(root, "rec-agent", &json!({"op": "agent.status"}));
    assert_eq!(astatus["delegations"][0]["state"], "revoked");
    assert_eq!(astatus["assignments"][0]["state"], "closed");
    assert_eq!(astatus["attempts"][0]["state"], "revoked");
    let rec_db = rusqlite::Connection::open(root.join("rec-agent/project.sqlite")).unwrap();
    let del_body: String = rec_db
        .query_row(
            "SELECT body FROM agent_delegation WHERE id = ?",
            [&delegation_id],
            |r| r.get(0),
        )
        .unwrap();
    let del_body_json: Value = serde_json::from_str(&del_body).unwrap();
    assert_eq!(del_body_json["read_paths"], json!(["opening.txt"]));

    let effects: BTreeMap<&str, &str> = astatus["effects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["action"].as_str().unwrap(), e["state"].as_str().unwrap()))
        .collect();
    assert_eq!(effects.get(eff1.as_str()), Some(&"unknown"));
    assert_eq!(effects.get(eff2.as_str()), Some(&"unknown"));
}

#[test]
fn real_library_grants_revoked_while_stock_holds_and_personal_decisions_preserved() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let owner_id = cli_ok(root, &["create", "lib-store"])["project"]
        .as_str()
        .unwrap()
        .to_owned();
    let other_id = cli_ok(root, &["create", "other-store"])["project"]
        .as_str()
        .unwrap()
        .to_owned();

    // Save two library entries and adopt E1 (personal decision!).
    let e1 = api_ok(
        root,
        "lib-store",
        &json!({
            "op": "library.save",
            "request_id": "lib-save-1",
            "reason": "save method 1",
            "content": {
                "kind": "method",
                "title": "thermal derating",
                "applies_to": {"roles": ["cable"]},
                "body": {"text": "derate above 40C"}
            }
        }),
    );
    let e1_entry = e1["entry"].as_str().unwrap().to_owned();
    let e1_rev = e1["revision"].as_str().unwrap().to_owned();

    let e2 = api_ok(
        root,
        "lib-store",
        &json!({
            "op": "library.save",
            "request_id": "lib-save-2",
            "reason": "save method 2",
            "content": {
                "kind": "method",
                "title": "clearance rule",
                "applies_to": {"roles": ["housing"]},
                "body": {"text": "keep 2.5mm"}
            }
        }),
    );
    let e2_rev = e2["revision"].as_str().unwrap().to_owned();

    api_ok(
        root,
        "lib-store",
        &json!({
            "op": "library.adopt",
            "request_id": "lib-adopt-1",
            "reason": "adopt personal method",
            "entry": e1_entry,
            "revision": e1_rev,
            "expected": null
        }),
    );

    // Grant both wildcard `*` AND entry override `E1`, for BOTH `search` and `transfer` (with `onward: true`).
    for (req_id, entry, access, onward) in [
        ("g-wild-s", "*", "search", false),
        ("g-wild-t", "*", "transfer", true),
        ("g-e1-s", e1_entry.as_str(), "search", false),
        ("g-e1-t", e1_entry.as_str(), "transfer", true),
    ] {
        api_ok(
            root,
            "lib-store",
            &json!({
                "op": "library.grant",
                "request_id": req_id,
                "reason": "grant test",
                "destination": other_id,
                "entry": entry,
                "access": access,
                "allow": true,
                "onward": onward
            }),
        );
    }

    // Confirm discovery & export work BEFORE backup.
    let disc_before = api_ok(
        root,
        "lib-store",
        &json!({"op": "library.discover", "destination": other_id}),
    );
    assert_eq!(disc_before["results"].as_array().unwrap().len(), 2);
    let export_req = json!({
        "op": "library.export",
        "request_id": "lib-exp-1",
        "reason": "share e1",
        "destination": other_id,
        "revision": e1_rev
    });
    api_ok(root, "lib-store", &export_req);

    // Open shared stock, observe 10 units, and reserve 4 units (creating a `held` reservation!).
    api_ok(
        root,
        "lib-store",
        &json!({"op": "library.stock.open", "request_id": "st-open", "reason": "open stock"}),
    );
    let lot = api_ok(
        root,
        "lib-store",
        &json!({
            "op": "library.stock.observe",
            "request_id": "st-obs",
            "reason": "initial count",
            "item": "M3 screw",
            "location": "bin-A1",
            "unit": "pcs",
            "usable": 10,
            "observed_at": 1700000000i64
        }),
    )["lot"]
        .as_str()
        .unwrap()
        .to_owned();
    let hold_action = api_ok(
        root,
        "lib-store",
        &json!({
            "op": "library.stock.reserve",
            "request_id": "st-hold-1",
            "reason": "reserve for build",
            "holder": other_id,
            "purpose": "prototype",
            "lines": [{"lot": lot, "quantity": 4}]
        }),
    )["receipt"]["action"]
        .as_str()
        .unwrap()
        .to_owned();

    // Backup, verify, and restore into `rec-lib`.
    let bk = api_ok(
        root,
        "lib-store",
        &json!({"op": "recovery.backup", "destination": "bk-lib"}),
    );
    assert_eq!(bk["verified"], true);
    api_ok(
        root,
        "lib-store",
        &json!({"op": "recovery.verify", "backup": "bk-lib"}),
    );
    api_ok(
        root,
        "lib-store",
        &json!({"op": "recovery.restore", "backup": "bk-lib", "destination": "rec-lib"}),
    );

    // 1. All `library_grant` permissions (wildcard + entry override, search + transfer) are REVOKED!
    let disc_after = api_ok(
        root,
        "rec-lib",
        &json!({"op": "library.discover", "destination": other_id}),
    );
    assert_eq!(disc_after["results"], json!([]));
    api_fail(
        root,
        "rec-lib",
        &json!({
            "op": "library.export",
            "request_id": "lib-exp-e1-after",
            "reason": "should fail",
            "destination": other_id,
            "revision": e1_rev
        }),
        "not_permitted",
    );
    api_fail(
        root,
        "rec-lib",
        &json!({
            "op": "library.export",
            "request_id": "lib-exp-e2-after",
            "reason": "should fail",
            "destination": other_id,
            "revision": e2_rev
        }),
        "not_permitted",
    );
    // Even replaying the original cached export request_id MUST fail `not_permitted`!
    api_fail(root, "rec-lib", &export_req, "not_permitted");

    // `library.pending` must report NO `allowed: true` entries.
    let pending = api_ok(root, "rec-lib", &json!({"op": "library.pending"}));
    for item in pending["pending"].as_array().unwrap() {
        assert_eq!(item["allowed"], false);
    }

    // 2. Personal library entries, adoptions, and valid destination UUIDs are preserved verbatim!
    let lib_status = api_ok(root, "rec-lib", &json!({"op": "library.status"}));
    assert_eq!(lib_status["project"], owner_id);
    assert_eq!(lib_status["entries"].as_array().unwrap().len(), 2);
    for g in lib_status["grants"].as_array().unwrap() {
        assert_eq!(g["destination"], other_id);
        assert_eq!(g["allow"], false);
        assert_eq!(g["onward"], false);
    }
    let hist = api_ok(
        root,
        "rec-lib",
        &json!({"op": "library.history", "entry": e1_entry}),
    );
    assert_eq!(hist["adoptions"].as_array().unwrap().len(), 1);
    assert_eq!(hist["adoptions"][0]["revision"], e1_rev);

    // 3. Stock recovery detection: `certain == false`, held reservation retained WITHOUT authority!
    let stock_status = api_ok(root, "rec-lib", &json!({"op": "library.stock.status"}));
    assert_eq!(stock_status["authority"], true);
    assert_eq!(stock_status["certain"], false);
    assert_eq!(stock_status["lots"][0]["committed"], 4);
    assert_eq!(stock_status["lots"][0]["available"], 0);
    assert_eq!(stock_status["actions"].as_array().unwrap().len(), 1);
    assert_eq!(stock_status["actions"][0]["action"], hold_action);
    assert_eq!(stock_status["actions"][0]["status"], "held");

    // Stock writes are blocked until explicit `library.stock.recover`!
    api_fail(
        root,
        "rec-lib",
        &json!({
            "op": "library.stock.reserve",
            "request_id": "st-hold-2",
            "reason": "must block",
            "holder": other_id,
            "purpose": "blocked",
            "lines": [{"lot": lot, "quantity": 1}]
        }),
        "stock_uncertain",
    );

    // Explicit `library.stock.recover` transitions held reservations to `uncertain` and bumps generation!
    let st_rec = api_ok(
        root,
        "rec-lib",
        &json!({
            "op": "library.stock.recover",
            "request_id": "st-rec-1",
            "reason": "former writer retired",
            "former_writer_retired": true
        }),
    );
    assert_eq!(st_rec["generation"], 2);
    assert_eq!(st_rec["uncertain"], 1);
    let stock_after = api_ok(root, "rec-lib", &json!({"op": "library.stock.status"}));
    assert_eq!(stock_after["certain"], true);
    assert_eq!(stock_after["actions"][0]["status"], "uncertain");

    // 4. Tampering a backup to re-enable a library grant MUST fail verify/restore!
    set_tree_readonly(&root.join("bk-lib"), false);
    {
        let bk_db = rusqlite::Connection::open(root.join("bk-lib/database.sqlite")).unwrap();
        bk_db
            .execute(
                "INSERT INTO library_grant (destination, entry, access, allow, onward, reason, recorded_at)
                 VALUES (?, '*', 'transfer', 1, 1, 'smuggled', 1700000001)",
                [&other_id],
            )
            .unwrap();
        bk_db.close().unwrap();
    }
    let db_bytes = fs::read(root.join("bk-lib/database.sqlite")).unwrap();
    let mut mf: Value =
        serde_json::from_slice(&fs::read(root.join("bk-lib/backup-manifest.json")).unwrap())
            .unwrap();
    mf["database"]["sha256"] = json!(sha256_hex(&db_bytes));
    mf["database"]["size"] = json!(db_bytes.len() as u64);
    fs::write(
        root.join("bk-lib/backup-manifest.json"),
        serde_json::to_vec_pretty(&mf).unwrap(),
    )
    .unwrap();
    api_fail(
        root,
        "lib-store",
        &json!({"op": "recovery.verify", "backup": "bk-lib"}),
        "active library grants",
    );
}

#[test]
fn empty_store_and_special_uri_characters_recover_cleanly() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    cli_ok(root, &["create", "empty-store"]);

    let weird_backup = "bk #1 50% ?test";
    let weird_restore = "rec #1 50% ?test";
    let bk = api_ok(
        root,
        "empty-store",
        &json!({"op": "recovery.backup", "destination": weird_backup}),
    );
    assert_eq!(bk["cutoff_seq"], 0);
    assert_eq!(bk["draft_count"], 0);
    assert_eq!(bk["object_count"], 0);

    set_tree_readonly(&root.join(weird_backup), true);
    let ver = api_ok(
        root,
        "empty-store",
        &json!({"op": "recovery.verify", "backup": weird_backup}),
    );
    assert_eq!(ver["verified"], true);
    let rec = api_ok(
        root,
        "empty-store",
        &json!({"op": "recovery.restore", "backup": weird_backup, "destination": weird_restore}),
    );
    assert_eq!(rec["authority_generation"], 2);
    assert_eq!(rec["draft_count"], 0);
    set_tree_readonly(&root.join(weird_backup), false);

    let list = cli_ok(root, &["open", weird_restore, "list"]);
    assert_eq!(list["drafts"], json!([]));
}

#[test]
fn file_vs_descendant_and_offline_clone_exchange_merge_end_to_end() {
    let (dir, c1, _c2, c3) = sample_project();
    let root = dir.path();

    // Clone store via backup + restore into offline copy `copy_b`.
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.backup", "destination": "bk-e2e"}),
    );
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk-e2e", "destination": "copy_b"}),
    );

    // Offline copy_b branches from c1: modifies board/export.bin, conflicts on opening.txt,
    // and adds directory `slot/child.txt`.
    let b_br = cli_ok(
        root,
        &[
            "open",
            "copy_b",
            "branch",
            "prop-b",
            &c1,
            "--request-id",
            "eb-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();
    cli_ok(root, &["open", "copy_b", "restore", &b_br, "b_tree"]);
    fs::write(root.join("b_tree/board/export.bin"), [1, 2, 3, 4]).unwrap();
    fs::write(root.join("b_tree/opening.txt"), "from-copy-b\n").unwrap();
    fs::create_dir(root.join("b_tree/slot")).unwrap();
    fs::write(root.join("b_tree/slot/child.txt"), "dir-child").unwrap();
    cli_ok(
        root,
        &[
            "open",
            "copy_b",
            "capture",
            "prop-b",
            "b_tree",
            "--expected",
            &b_br,
            "--request-id",
            "eb-2",
        ],
    );

    // On original `store`, continue `narrow` by also adding a regular FILE named `slot`!
    cli_ok(root, &["open", "store", "restore", &c3, "a_tree"]);
    fs::write(root.join("a_tree/slot"), "regular-file-slot").unwrap();
    let a_tip = cli_ok(
        root,
        &[
            "open",
            "store",
            "capture",
            "narrow",
            "a_tree",
            "--expected",
            &c3,
            "--request-id",
            "ea-1",
        ],
    )["checkpoint"]
        .as_str()
        .unwrap()
        .to_owned();

    // Export from copy_b and import into original `store` anchored at c1.
    api_ok(
        root,
        "copy_b",
        &json!({"op": "recovery.export", "proposal": "prop-b", "destination": "pkg-e2e"}),
    );
    let imp = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-e2e",
            "proposal": "from-copy-b",
            "base": c1,
            "request_id": "imp-e2e"
        }),
    );
    let b_local = imp["checkpoint"].as_str().unwrap().to_owned();

    // Merge a_tip and b_local with auto-LCA (finds c1!):
    // Expects conflicts on opening.txt (modify_modify), slot (both_added_differently),
    // and slot/child.txt (file_vs_descendant).
    let conf = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": a_tip,
            "theirs": b_local,
            "dry_run": true
        }),
    );
    assert_eq!(conf["status"], "conflict");
    assert_eq!(conf["base"], c1);
    let conflict_paths: Vec<&str> = conf["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        conflict_paths,
        vec!["opening.txt", "slot", "slot/child.txt"]
    );

    // Contradictory resolution (keep file `slot` from ours AND keep `slot/child.txt` from theirs) fails!
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": a_tip,
            "theirs": b_local,
            "dry_run": true,
            "resolutions": {
                "opening.txt": "ours",
                "slot": "ours",
                "slot/child.txt": "theirs"
            }
        }),
        "structural_conflict",
    );

    // Consistent resolution (choose ours file `slot` and ours absence of `slot/child.txt`, ours `opening.txt`) commits!
    let merged = api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "ours": a_tip,
            "theirs": b_local,
            "proposal": "e2e-merged",
            "request_id": "merge-e2e",
            "resolutions": {
                "opening.txt": "ours",
                "slot": "ours",
                "slot/child.txt": "ours"
            }
        }),
    );
    assert_eq!(merged["status"], "merged");
    cli_ok(
        root,
        &[
            "open",
            "store",
            "restore",
            merged["checkpoint"].as_str().unwrap(),
            "e2e-out",
        ],
    );
    assert_eq!(
        fs::read(root.join("e2e-out/board/export.bin")).unwrap(),
        [1, 2, 3, 4]
    );
    assert_eq!(
        fs::read_to_string(root.join("e2e-out/opening.txt")).unwrap(),
        "center_y_mm=-7.25\nwidth_mm=2.5\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("e2e-out/slot")).unwrap(),
        "regular-file-slot"
    );

    // Verify recovery.status records both the import and the merge provenance.
    let status = api_ok(root, "store", &json!({"op": "recovery.status"}));
    assert_eq!(status["imports"].as_array().unwrap().len(), 1);
    assert_eq!(status["merges"].as_array().unwrap().len(), 1);
}

#[test]
fn recovery_outputs_reject_managed_workspace_and_source_and_detach_on_restore() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("orig_source/sub")).unwrap();
    fs::write(root.join("orig_source/opening.txt"), "width_mm=3.5\n").unwrap();
    fs::write(root.join("orig_source/sub/part.txt"), "part-v1\n").unwrap();

    cli_ok(root, &["create", "store"]);
    let adopted = api_ok(
        root,
        "store",
        &json!({
            "op": "native.adopt",
            "source": "orig_source",
            "include": ["."],
            "proposal": "cad",
            "destination": "managed_ws",
            "request_id": "adopt-1"
        }),
    );
    let cp = adopted["checkpoint"].as_str().unwrap().to_owned();

    // Backup and export destinations inside the managed workspace OR original source MUST be refused!
    for dest in [
        "managed_ws/bk",
        "managed_ws/sub/bk",
        "orig_source/bk",
        "orig_source/sub/bk",
    ] {
        api_fail(
            root,
            "store",
            &json!({"op": "recovery.backup", "destination": dest}),
            "Error:",
        );
        assert!(!root.join(dest).exists());
        api_fail(
            root,
            "store",
            &json!({"op": "recovery.export", "checkpoint": cp, "destination": dest}),
            "Error:",
        );
        assert!(!root.join(dest).exists());
    }

    // Independent sibling destination succeeds.
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.backup", "destination": "bk-ok"}),
    );
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.export", "checkpoint": cp, "destination": "pkg-ok"}),
    );

    // `recovery.import` and `recovery.merge` MUST refuse advancing a live managed proposal (`cad`)!
    let list_before = cli_ok(root, &["open", "store", "list"]);
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-ok",
            "proposal": "cad",
            "expected": cp,
            "request_id": "imp-managed-fail"
        }),
        "Error:",
    );
    api_fail(
        root,
        "store",
        &json!({
            "op": "recovery.merge",
            "base": cp,
            "ours": cp,
            "theirs": cp,
            "proposal": "cad",
            "expected": cp,
            "request_id": "merge-managed-fail"
        }),
        "Error:",
    );
    assert_eq!(cli_ok(root, &["open", "store", "list"]), list_before);
    // Targeting an unmanaged proposal succeeds cleanly.
    api_ok(
        root,
        "store",
        &json!({
            "op": "recovery.import",
            "package": "pkg-ok",
            "proposal": "unmanaged-import",
            "request_id": "imp-unmanaged-ok"
        }),
    );

    // Restore destination inside the host store's managed workspace OR original source MUST be refused!
    for dest in ["managed_ws/rec", "orig_source/rec"] {
        api_fail(
            root,
            "store",
            &json!({"op": "recovery.restore", "backup": "bk-ok", "destination": dest}),
            "Error:",
        );
        assert!(!root.join(dest).exists());
    }

    // Restore to an independent sibling succeeds and detaches `native_workspace`!
    api_ok(
        root,
        "store",
        &json!({"op": "recovery.restore", "backup": "bk-ok", "destination": "rec-ok"}),
    );

    // Mutate the original managed workspace on disk: the recovered store's `native.sync`
    // must NEVER read or reattach it, while `native.inspect` keeps retained `intake_receipt` provenance.
    fs::write(root.join("managed_ws/opening.txt"), "width_mm=9.9\n").unwrap();
    let rec_sync = api_ok(root, "rec-ok", &json!({"op": "native.sync"}));
    assert_eq!(rec_sync["workspaces"], json!([]));
    let inspected = api_ok(
        root,
        "rec-ok",
        &json!({"op": "native.inspect", "checkpoint": cp}),
    );
    assert!(inspected["provenance"].is_object());
    assert!(
        !inspected["provenance"].to_string().contains("orig_source")
            && !inspected["provenance"].to_string().contains("managed_ws"),
        "retained intake_receipt must not contain host paths: {}",
        inspected["provenance"]
    );

    // Original store still tracks `managed_ws` and sees the edit on sync.
    let orig_sync = api_ok(root, "store", &json!({"op": "native.sync"}));
    assert_eq!(orig_sync["workspaces"].as_array().unwrap().len(), 1);
    assert_eq!(orig_sync["workspaces"][0]["proposal"], "cad");
}
