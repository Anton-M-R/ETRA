#![cfg(target_os = "macos")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(command: &mut Command) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?} {output:?}");
}

fn service() -> PathBuf {
    std::env::var_os("ETRAD_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into())
}

fn build(dir: &Path, etrad: &Path) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    run(Command::new("bash")
        .arg(root.join("mac/build.sh"))
        .arg(dir)
        .arg(etrad)
        .current_dir(dir));
    let app = dir.join("ETRA.app");
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app));
    app.join("Contents/MacOS/etrad")
}

#[test]
fn mac_signs_an_unsigned_helper_without_modifying_the_input() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().canonicalize().unwrap();
    let helper = dir.join("unsigned");
    fs::copy(service(), &helper).unwrap();
    run(Command::new("codesign")
        .arg("--remove-signature")
        .arg(&helper));
    let original = fs::read(&helper).unwrap();
    let embedded = build(&dir, &helper);
    run(Command::new("codesign").arg("--verify").arg(embedded));
    assert!(fs::read(helper).unwrap() == original);
}

#[test]
fn mac_owner_flow_uses_the_bundled_service() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path().canonicalize().unwrap();
    let signed = dir.join("signed");
    fs::copy(service(), &signed).unwrap();
    run(Command::new("codesign")
        .args(["--force", "--sign", "-", "--identifier", "local.etra.test"])
        .arg(&signed));
    let embedded = build(&dir, &signed);
    assert!(fs::read(&signed).unwrap() == fs::read(embedded).unwrap());
    let binary = dir.join("owner-flow");
    run(Command::new("xcrun")
        .args(["swiftc", "-swift-version", "6"])
        .arg(root.join("mac/Project.swift"))
        .arg(root.join("mac/Session.swift"))
        .arg(root.join("mac/Tests/OwnerFlow.swift"))
        .arg("-o")
        .arg(&binary));
    run(Command::new(binary)
        .env("CFFIXED_USER_HOME", &dir)
        .current_dir(dir));
}
