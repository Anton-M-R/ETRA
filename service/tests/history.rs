use serde_json::{Value, json};
use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use tempfile::{TempDir, tempdir};

fn command(cwd: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(
        std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
    );
    command.current_dir(cwd).args(args);
    command
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    command(cwd, args).output().unwrap()
}

fn ok(cwd: &Path, args: &[&str]) -> Value {
    let output = run(cwd, args);
    assert!(output.status.success(), "{args:?} {output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["protocol"], 1);
    result
}

fn fail(cwd: &Path, args: &[&str], reason: &str) {
    let output = run(cwd, args);
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{args:?} {output:?}"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(reason),
        "{args:?} {output:?}"
    );
}

const LIST: &[&str] = &["open", "store", "list"];
const DIGEST: &str = "712450d3c4a79eea9509e75dc1dacdeff58034df538536cfae2da882bd8a0c50";

fn capture<'a>(
    proposal: &'a str,
    tree: &'a str,
    request: &'a str,
    expected: Option<&'a str>,
) -> Vec<&'a str> {
    let mut args = vec![
        "open",
        "store",
        "capture",
        proposal,
        tree,
        "--request-id",
        request,
    ];
    if let Some(head) = expected {
        args.extend(["--expected", head]);
    }
    args
}

fn branch<'a>(proposal: &'a str, from: &'a str, request: &'a str) -> [&'a str; 7] {
    [
        "open",
        "store",
        "branch",
        proposal,
        from,
        "--request-id",
        request,
    ]
}

fn sample() -> TempDir {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("tree/board/empty")).unwrap();
    fs::write(root.join("tree/board/a.bin"), [0, 255, 10]).unwrap();
    fs::write(root.join("tree/run"), [0, 255, 10]).unwrap();
    fs::set_permissions(root.join("tree/run"), Permissions::from_mode(0o751)).unwrap();
    let created = ok(root, &["create", "store"]);
    assert!(created["project"].is_string());
    assert_eq!(created["project"], ok(root, LIST)["project"]);
    dir
}

#[test]
fn exact_restore_survives_restart_and_creates_independent_files() {
    let dir = sample();
    let root = dir.path();
    let receipt = ok(root, &capture("base", "tree", "r1", None));
    let id = receipt["checkpoint"].as_str().unwrap();
    let show = ok(root, &["open", "store", "show", id]);
    assert_eq!(show["manifest"], receipt["manifest"]);
    assert_eq!(
        show["entries"],
        json!([
            {"path": "board", "kind": "directory"},
            {"path": "board/a.bin", "kind": "file", "sha256": DIGEST, "size": 3, "execute": 0},
            {"path": "board/empty", "kind": "directory"},
            {"path": "run", "kind": "file", "sha256": DIGEST, "size": 3, "execute": 0o111}
        ])
    );
    fs::remove_dir_all(root.join("tree")).unwrap();
    assert_eq!(ok(root, &capture("base", "tree", "r1", None)), receipt);
    assert_eq!(ok(root, &capture("base", "tree/", "r1", None)), receipt);
    let restore = ["open", "store", "restore", id, "next"];
    ok(root, &restore);
    assert!(root.join("next/board/empty").is_dir());
    let run = root.join("next/run");
    let file = root.join("next/board/a.bin");
    assert_eq!(fs::read(&run).unwrap(), [0, 255, 10]);
    assert_eq!(fs::metadata(&run).unwrap().mode() & 0o111, 0o111);
    assert_eq!(fs::metadata(&file).unwrap().mode() & 0o111, 0);
    assert_eq!(fs::metadata(&file).unwrap().nlink(), 1);
    fs::write(&run, "changed").unwrap();
    fail(root, &restore, "exists");
    assert_eq!(fs::read(&run).unwrap(), b"changed");
    assert_eq!(fs::read(file).unwrap(), [0, 255, 10]);
    ok(root, &["open", "store", "restore", id, "again"]);
    assert_eq!(fs::read(root.join("again/run")).unwrap(), [0, 255, 10]);
}

#[test]
fn branch_from_an_old_draft_and_guard_each_proposal_head() {
    let dir = sample();
    let root = dir.path();
    let first = ok(root, &capture("base", "tree", "r1", None));
    let a = first["checkpoint"].as_str().unwrap();
    fs::remove_file(root.join("tree/run")).unwrap();
    fs::write(root.join("tree/.note"), b"new").unwrap();
    let second = ok(root, &capture("base", "tree", "r2", Some(a)));
    assert_eq!(second["parent"], a);
    assert_ne!(second["manifest"], first["manifest"]);
    assert_eq!(ok(root, &capture("base", "tree", "r1", None)), first);
    // Resolve conflicts before reading an obsolete or unavailable workspace.
    fail(
        root,
        &capture("base", "missing-tree", "r3", Some(a)),
        "head_changed",
    );
    fail(root, &capture("base", "tree", "r3", None), "head_changed");
    let fork = branch("option", a, "r3");
    let branched = ok(root, &fork);
    assert_eq!(branched["parent"], a);
    assert_eq!(branched["manifest"], first["manifest"]);
    let b = branched["checkpoint"].as_str().unwrap();
    assert_ne!(a, b);
    fail(root, &branch("option", a, "r4"), "head_changed");
    fail(
        root,
        &branch("other", "unknown", "r4"),
        "unknown_checkpoint",
    );
    fail(
        root,
        &capture("option", "tree", "r4", Some(a)),
        "head_changed",
    );
    let continued = ok(root, &capture("option", "tree", "r4", Some(b)));
    assert_eq!(continued["parent"], b);
    assert_eq!(ok(root, &fork), branched);
    fail(
        root,
        &capture("other", "tree", "r1", None),
        "request_mismatch",
    );
    fail(root, &branch("other", a, "r1"), "request_mismatch");
    let list = ok(root, LIST);
    let drafts = list["drafts"].as_array().unwrap();
    assert_eq!(drafts.len(), 4);
    for (row, (receipt, head)) in drafts.iter().zip([
        (&first, false),
        (&second, true),
        (&branched, false),
        (&continued, true),
    ]) {
        assert_eq!(row["checkpoint"], receipt["checkpoint"]);
        assert_eq!(row["head"], head);
        assert_eq!(row["proposal"], receipt["proposal"]);
        assert_eq!(row["parent"], receipt["parent"]);
    }
    ok(root, &["open", "store", "restore", a, "before"]);
    assert!(root.join("before/run").exists());
    let current = second["checkpoint"].as_str().unwrap();
    ok(root, &["open", "store", "restore", current, "after"]);
    assert!(!root.join("after/run").exists());
    assert_eq!(fs::read(root.join("after/.note")).unwrap(), b"new");
}

#[test]
fn explicit_creation_and_exclusive_open() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fail(root, LIST, "store");
    assert!(!root.join("store").exists());
    fs::create_dir(root.join("empty")).unwrap();
    fail(root, &["open", "empty", "list"], "store");
    assert_eq!(fs::read_dir(root.join("empty")).unwrap().count(), 0);
    fail(root, &["create", "empty"], "exists");
    ok(root, &["create", "store"]);
    fail(root, &["create", "store"], "exists");
    let lock = etrad::Project::open(&root.join("store").canonicalize().unwrap()).unwrap();
    fail(root, LIST, "busy");
    drop(lock);
    ok(root, LIST);
}

#[test]
fn reopen_after_killed_capture_only_clears_the_abandoned_staging_file() {
    let dir = sample();
    let root = dir.path();
    let staging = root.join("store/staging");
    let prior = ok(root, &capture("base", "tree", "r1", None));
    let id = prior["checkpoint"].as_str().unwrap();
    let next = capture("base", "large", "r2", Some(id));
    fs::create_dir(root.join("large")).unwrap();
    let input = root.join("large/input");
    fs::File::create_new(&input)
        .unwrap()
        .set_len(128 * 1024 * 1024)
        .unwrap();
    let mut child = command(root, &next).spawn().unwrap();
    let start = Instant::now();
    let abandoned = loop {
        if let Some(entry) = fs::read_dir(&staging).unwrap().next() {
            let entry = entry.unwrap();
            if entry.metadata().is_ok_and(|m| m.len() > 0) {
                child.kill().unwrap();
                assert!(!child.wait().unwrap().success());
                break entry.path();
            }
        }
        assert!(
            child.try_wait().unwrap().is_none(),
            "capture finished before interruption"
        );
        // Allow slow debug builds to hash the entire input before staging starts.
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("capture did not reach staging");
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(abandoned.exists());
    let unknown = staging.join(format!(".etrad-{}.part", uuid::Uuid::new_v4()));
    fs::write(&unknown, "keep").unwrap();
    fs::set_permissions(&unknown, Permissions::from_mode(0o600)).unwrap();
    let orphan = root.join("store/objects/sha256").join("0".repeat(64));
    fs::write(&orphan, "orphan").unwrap();
    assert_eq!(ok(root, LIST)["drafts"].as_array().unwrap().len(), 1);
    assert!(!abandoned.exists(), "incomplete object survived reopen");
    assert_eq!(fs::read(&unknown).unwrap(), b"keep");
    ok(root, &["open", "store", "restore", id, "old"]);
    assert_eq!(fs::read(root.join("old/run")).unwrap(), [0, 255, 10]);

    // Even the exact staging name must not authorize removing links.
    symlink(&input, &abandoned).unwrap();
    ok(root, LIST);
    assert!(abandoned.is_symlink());
    fs::remove_file(&abandoned).unwrap();
    fs::hard_link(&input, &abandoned).unwrap();
    ok(root, LIST);
    assert_eq!(fs::metadata(&input).unwrap().nlink(), 2);
    fs::remove_file(&abandoned).unwrap();
    fs::write(input, "retry").unwrap();
    assert_eq!(ok(root, &next)["parent"], id);
    assert_eq!(fs::read(unknown).unwrap(), b"keep");
    assert_eq!(fs::read(orphan).unwrap(), b"orphan");
}

#[test]
fn unsafe_trees_and_restore_destinations_leave_no_result() {
    let dir = sample();
    let root = dir.path();
    symlink("tree", root.join("alias")).unwrap();
    symlink("store", root.join("alias-store")).unwrap();
    fail(root, &["open", "alias-store", "list"], "symlink");
    for path in [
        ".",
        "store",
        "store/staging",
        "alias",
        "alias/board",
        "tree/../tree",
    ] {
        fail(root, &capture("base", path, "r1", None), "unsafe");
    }
    let link = root.join("tree/board/z");
    symlink("../../store", &link).unwrap();
    fail(root, &capture("base", "tree", "r1", None), "unsafe");
    fs::remove_file(&link).unwrap();
    fs::write(root.join("outside"), "private").unwrap();
    fs::hard_link(root.join("outside"), &link).unwrap();
    fail(root, &capture("base", "tree", "r1", None), "board/z");
    fs::remove_file(&link).unwrap();
    assert_eq!(ok(root, LIST)["drafts"], json!([]));
    let first = ok(root, &capture("base", "tree", "r1", None));
    let id = first["checkpoint"].as_str().unwrap();
    for path in ["store/staging/next", "tree/../next", "alias/next"] {
        fail(root, &["open", "store", "restore", id, path], "unsafe");
    }
    fail(
        root,
        &["open", "store", "restore", id, "tree/board/empty"],
        "exists",
    );
    assert!(!root.join("store/staging/next").exists());
    assert!(!root.join("next").exists());
    assert!(!root.join("tree/next").exists());
}

#[test]
fn directory_read_failures_report_the_relative_path() {
    let dir = sample();
    let root = dir.path();
    fs::create_dir_all(root.join("deep").join("sub/".repeat(32))).unwrap();
    let capture = command(root, &capture("base", "deep", "r1", None));
    // Adjacent limits exercise both opening and enumerating a directory, even as root.
    for limit in [32, 33] {
        let output = Command::new("sh")
            .current_dir(root)
            .arg("-c")
            .arg(format!(r#"ulimit -n {limit} && exec "$@""#))
            .arg("sh")
            .arg(capture.get_program())
            .args(capture.get_args())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("sub/sub/"),
            "{output:?}"
        );
    }
}

#[test]
fn capture_only_needs_staging_for_new_bytes() {
    let dir = sample();
    let root = dir.path();
    fs::write(root.join("tree/board/a.bin"), b"alt").unwrap();
    let first = ok(root, &capture("base", "tree", "r1", None));
    let id = first["checkpoint"].as_str().unwrap();
    let project = first["project"].as_str().unwrap();
    let reserved = root.join(format!("store/staging/.etrad-{project}.part"));
    fs::create_dir(&reserved).unwrap();

    // Same-size edit to bytes already retained under a different path.
    let run = root.join("tree/run");
    fs::write(&run, b"alt").unwrap();
    let second = ok(root, &capture("base", "tree", "r2", Some(id)));
    assert_ne!(second["manifest"], first["manifest"]);

    fs::write(run, b"new").unwrap();
    let head = second["checkpoint"].as_str().unwrap();
    fail(
        root,
        &capture("base", "tree", "r3", Some(head)),
        "cannot capture \"run\"",
    );
    assert!(reserved.is_dir());
}

#[test]
fn damaged_or_missing_objects_cannot_publish_a_tree_or_a_branch() {
    let dir = sample();
    let root = dir.path();
    fs::write(root.join("tree/aaa"), "restore this file first").unwrap();
    let first = ok(root, &capture("base", "tree", "r1", None));
    let id = first["checkpoint"].as_str().unwrap();
    let object = root.join("store/objects/sha256").join(DIGEST);
    fs::set_permissions(&object, Permissions::from_mode(0o600)).unwrap();
    fs::write(&object, b"bad").unwrap();
    let restore = ["open", "store", "restore", id, "next"];
    let fork = branch("option", id, "r2");
    fail(root, &restore, "integrity");
    assert!(!root.join("next").exists());
    fail(root, &fork, "integrity");
    fail(root, &capture("option", "tree", "r2", None), "integrity");
    assert_eq!(fs::read(&object).unwrap(), b"bad");
    fs::remove_file(&object).unwrap();
    fail(root, &restore, "integrity");
    fail(root, &fork, "integrity");
    symlink(root.join("tree/run"), &object).unwrap();
    fail(root, &restore, "integrity");
    assert!(!root.join("next").exists());
    assert_eq!(ok(root, LIST)["drafts"].as_array().unwrap().len(), 1);
}

#[test]
fn opening_a_foreign_database_must_not_change_its_journal_mode() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("store/objects/sha256")).unwrap();
    fs::create_dir(root.join("store/staging")).unwrap();
    let db = root.join("store/project.sqlite");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("PRAGMA journal_mode=DELETE; PRAGMA user_version=1;")
        .unwrap();
    let before = fs::read(&db).unwrap();
    let wal = root.join("store/project.sqlite-wal");
    let shm = root.join("store/project.sqlite-shm");
    fs::write(&wal, "unrelated wal").unwrap();
    fs::write(&shm, "unrelated shm").unwrap();
    fail(root, LIST, "store");
    assert!(fs::read(&db).unwrap() == before, "foreign database changed");
    assert_eq!(fs::read(&wal).unwrap(), b"unrelated wal");
    assert_eq!(fs::read(&shm).unwrap(), b"unrelated shm");
}

#[test]
fn rejected_open_leaves_a_foreign_wal_and_its_index_untouched() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("store/objects/sha256")).unwrap();
    fs::create_dir(root.join("store/staging")).unwrap();
    let db = root.join("store/project.sqlite");
    let wal = root.join("store/project.sqlite-wal");
    let shm = root.join("store/project.sqlite-shm");
    let foreign = rusqlite::Connection::open(&db).unwrap();
    foreign
        .set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
            true,
        )
        .unwrap();
    foreign
        .execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE example (value TEXT);")
        .unwrap();
    foreign.close().unwrap();
    let files = [db, wal, shm];
    let snapshot = || files.each_ref().map(|file| fs::read(file).unwrap());
    let before = snapshot();
    assert!(!before[1].is_empty());
    fail(root, LIST, "not an ETRA store");
    assert!(snapshot() == before, "foreign database or sidecar changed");
}

#[cfg(target_os = "macos")]
#[test]
fn data_volume_alias_cannot_cross_the_store_boundary() {
    let dir = sample();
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
    let first = ok(root, &capture("base", "tree", "r1", None));
    let id = first["checkpoint"].as_str().unwrap();
    let destination = alias.join("store/staging/next");
    fail(
        root,
        &[
            "open",
            "store",
            "restore",
            id,
            destination.to_str().unwrap(),
        ],
        "unsafe overlap",
    );
    assert!(!root.join("store/staging/next").exists());
    let inside = alias.join("store/staging");
    for path in [&inside, &alias] {
        fail(
            root,
            &capture("alias", path.to_str().unwrap(), "r2", None),
            "unsafe overlap",
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn reopen_preserves_a_case_variant_of_the_reserved_staging_name() {
    let dir = sample();
    let root = dir.path();
    let project = ok(root, LIST);
    let name = format!(".ETRAD-{}.PART", project["project"].as_str().unwrap());
    let other = root.join("store/staging").join(name);
    fs::write(&other, "keep").unwrap();
    fs::set_permissions(&other, Permissions::from_mode(0o600)).unwrap();
    ok(root, LIST);
    assert_eq!(fs::read(other).unwrap(), b"keep");
}

#[test]
fn restore_nested_files_beyond_the_full_path_limit() {
    use rustix::fs::{Mode, OFlags, mkdirat, openat};
    use std::fs::File;
    use std::io::{Read, Write};

    let dir = sample();
    let root = dir.path();
    let component = "d".repeat(180);
    let deepest = |tree: &str, create: bool| {
        let mut parent = File::open(root.join(tree)).unwrap();
        for _ in 0..24 {
            if create {
                mkdirat(&parent, &component, Mode::RWXU).unwrap();
            }
            parent = File::from(
                openat(
                    &parent,
                    &component,
                    OFlags::DIRECTORY | OFlags::RDONLY,
                    Mode::empty(),
                )
                .unwrap(),
            );
        }
        parent
    };
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL;
    File::from(
        openat(
            deepest("tree", true),
            "data",
            flags,
            Mode::RUSR | Mode::WUSR,
        )
        .unwrap(),
    )
    .write_all(b"deep")
    .unwrap();
    let first = ok(root, &capture("base", "tree", "r1", None));
    let id = first["checkpoint"].as_str().unwrap();
    ok(root, &["open", "store", "restore", id, "restored"]);
    let mut bytes = Vec::new();
    File::from(
        openat(
            deepest("restored", false),
            "data",
            OFlags::RDONLY,
            Mode::empty(),
        )
        .unwrap(),
    )
    .read_to_end(&mut bytes)
    .unwrap();
    assert_eq!(bytes, b"deep");
}

#[test]
fn a_request_key_and_its_checkpoint_are_local_to_one_store() {
    let dir = sample();
    let root = dir.path();
    let first = ok(root, &capture("base", "tree", "r1", None));
    ok(root, &["create", "another"]);
    let id = first["checkpoint"].as_str().unwrap();
    fail(
        root,
        &[
            "open",
            "another",
            "branch",
            "option",
            id,
            "--request-id",
            "r1",
        ],
        "unknown_checkpoint",
    );
    let other = ok(
        root,
        &[
            "open",
            "another",
            "capture",
            "option",
            "tree",
            "--request-id",
            "r1",
        ],
    );
    assert_ne!(other["project"], first["project"]);
    assert_ne!(other["checkpoint"], first["checkpoint"]);
    assert_eq!(other["manifest"], first["manifest"]);
}
