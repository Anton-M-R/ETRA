use crate::support::*;
use std::os::unix::fs::symlink;

#[test]
fn create_inspect_release_and_verify_with_no_python_in_path() {
    let mut p = Project::new();
    let tools = tempfile::tempdir().unwrap();
    let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .unwrap();
    symlink(git, tools.path().join("git")).unwrap();
    symlink(binary(), tools.path().join("engtrace")).unwrap();
    assert!(!Path::new(tools.path()).join("python3").exists());
    p.path = Some(tools.path().to_owned());
    p.git(&["init", "-q"]);
    let config = software(&p);
    p.save("unit", "configuration", "Reader", config);
    let head = p.commit("Record design");
    let why = p.ok(&["why", "firmware", "--config", "unit"]);
    assert!(nodes(&why).contains("read@1"));
    p.ok(&["check", "--config", "unit", "--base", &head]);
    let released = p.ok(&["release", "starter", "unit@1"]);
    assert_eq!(p.ok(&["verify", "starter"]), released);
}
