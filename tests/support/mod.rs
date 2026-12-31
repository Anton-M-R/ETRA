//! Each test drives a real CLI process from outside its disposable project.
mod board;
pub mod examples;
pub use board::reader;
pub use serde_json::{Value, json};
pub use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use std::{
    io::{Read, Write},
    process::{Command, Output, Stdio},
    time::Duration,
};
use tempfile::TempDir;
use wait_timeout::ChildExt;

pub const RELEASE_FORMAT: u64 = 27;

pub struct Project {
    _temp: TempDir,
    pub root: PathBuf,
    pub path: Option<PathBuf>,
}

pub fn binary() -> PathBuf {
    std::env::var_os("ETRA_BIN")
        .or_else(|| std::env::var_os("ENGTRACE_BIN"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_etra")))
        .canonicalize()
        .expect("locate etra")
}

impl Project {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap().join("project");
        fs::create_dir(&root).unwrap();
        Self {
            root,
            _temp: temp,
            path: None,
        }
    }

    pub fn logs(&self) -> PathBuf {
        self._temp.path().join("state")
    }

    pub fn isolate(&self, command: &mut Command) {
        // Hooks can export absolute paths to a different worktree and index.
        for (name, _) in std::env::vars_os() {
            if name.as_encoded_bytes().starts_with(b"GIT_") {
                command.env_remove(name);
            }
        }
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CEILING_DIRECTORIES",
                self._temp.path().canonicalize().unwrap(),
            )
            .env("ETRA_LOG_DIR", self.logs())
            .env_remove("ETRA_LOG")
            .env_remove("ETRA_ACTOR")
            .env_remove("ENGTRACE_LOG_DIR")
            .env_remove("ENGTRACE_LOG")
            .env_remove("ENGTRACE_ACTOR");
    }

    pub fn command(&self) -> Command {
        let mut cmd = match &self.path {
            Some(path) => {
                let mut cmd = Command::new("etra");
                cmd.env("PATH", path);
                cmd
            }
            None => Command::new(binary()),
        };
        self.isolate(&mut cmd);
        cmd.current_dir(self._temp.path())
            .arg("--root")
            .arg(&self.root);
        cmd
    }

    pub fn cli(&self, args: &[&str], spec: Option<Value>, code: i32) -> Value {
        let mut cmd = self.command();
        cmd.args(args);
        reply(&mut cmd, spec, code)
    }

    pub fn ok(&self, args: &[&str]) -> Value {
        self.cli(args, None, 0)["data"].take()
    }

    pub fn fail(&self, args: &[&str], code: i32) -> Value {
        self.cli(args, None, code)
    }

    pub fn init(&self) {
        self.ok(&["init", "--name", "Tilt stand", "--control", "design/**"]);
    }

    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub fn save(&self, id: &str, kind: &str, title: &str, fields: Value) -> Value {
        self.review(merge(json!({"id":id,"kind":kind,"title":title}), fields))
    }

    pub fn draft(&self, id: &str, kind: &str, title: &str, fields: Value) -> Value {
        let spec = merge(json!({"id":id,"kind":kind,"title":title}), fields);
        self.cli(&["save", "-"], Some(spec), 0)["data"].take()
    }

    pub fn edit(&self, id: &str) -> Value {
        self.ok(&["edit", id])
    }

    pub fn review(&self, spec: Value) -> Value {
        self.cli(&["save", "-", "--reviewed-by", "bench-team"], Some(spec), 0)["data"].take()
    }

    pub fn revise(&self, id: &str, changes: Value) -> Value {
        self.review(merge(self.edit(id), changes))
    }

    pub fn git_command(&self) -> Command {
        let mut cmd = Command::new("git");
        self.isolate(&mut cmd);
        if let Some(path) = &self.path {
            cmd.env("PATH", path);
        }
        cmd.current_dir(&self.root).args([
            "-c",
            "user.name=Builder",
            "-c",
            "user.email=builder@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ]);
        cmd
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = self.git_command().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    pub fn commit(&self, title: &str) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-qm", title]);
        self.git(&["rev-parse", "HEAD"])
    }
}

// Read both pipes while waiting. A large graph can exceed the pipe capacity.
pub(crate) fn run_with_timeout(command: &mut Command, spec: Option<Value>, seconds: u64) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let status = std::thread::scope(|s| {
        s.spawn(|| stdout.read_to_end(&mut out).unwrap());
        s.spawn(|| stderr.read_to_end(&mut err).unwrap());
        if let Some(value) = spec {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(&serde_json::to_vec(&value).unwrap())
                .unwrap();
        }
        match child.wait_timeout(Duration::from_secs(seconds)).unwrap() {
            Some(status) => status,
            None => {
                let _ = child.kill();
                child.wait().unwrap();
                panic!("Process exceeded {seconds} seconds: {command:?}")
            }
        }
    });
    Output {
        status,
        stdout: out,
        stderr: err,
    }
}

pub fn reply(command: &mut Command, spec: Option<Value>, code: i32) -> Value {
    reply_with_timeout(command, spec, code, 30)
}

fn reply_with_timeout(
    command: &mut Command,
    spec: Option<Value>,
    code: i32,
    seconds: u64,
) -> Value {
    let Output {
        status,
        stdout: out,
        stderr: err,
    } = run_with_timeout(command, spec, seconds);
    assert_eq!(
        status.code(),
        Some(code),
        "{command:?}\n{}\n{}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    assert!(
        err.is_empty(),
        "{command:?}: {}",
        String::from_utf8_lossy(&err)
    );
    let value: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(value["format"], 1, "{value}");
    assert_eq!(value["ok"], code == 0, "{value}");
    value
}

pub fn merge(mut base: Value, patch: Value) -> Value {
    base.as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    base
}

pub fn codes(reply: &Value) -> BTreeSet<&str> {
    reply["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect()
}

pub fn conflict(reply: &Value) -> &Value {
    reply["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "conflicting-evidence")
        .unwrap_or_else(|| panic!("Expected a conflict in {}", reply["diagnostics"]))
}

pub fn strings(array: &Value) -> BTreeSet<&str> {
    array
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect()
}

pub fn nodes(data: &Value) -> BTreeSet<&str> {
    data["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["pin"].as_str().unwrap())
        .collect()
}

pub fn software(p: &Project) -> Value {
    p.init();
    p.save(
        "read",
        "need",
        "Show the selected channel",
        json!({
            "criterion":"Return one digit","conditions":"Host simulation",
            "origin":"Operator","verification":"native"
        }),
    );
    let proposal = json!({"goal":"Limit memory","reason":"Small table","uses":["read@1"],
        "reopen":"Larger channel count"});
    p.save("lookup", "proposal", "Lookup", proposal.clone());
    p.draft("decoder", "proposal", "Decoder", proposal);
    p.save(
        "select",
        "decision",
        "Choose a table",
        json!({
            "options":["lookup@1","decoder@1"],"choice":"lookup@1","reason":"Fits in flash",
            "assessment":{"without":"No digit appears.","existing":"There is no decoder.",
                          "simpler":"A constant would hide changes."}
        }),
    );
    p.write("design/main.c", "int channel(void) {return 1;}\n");
    p.save(
        "firmware",
        "software",
        "Select channel",
        json!({"uses":["lookup@1"],"sources":["design/main.c"]}),
    );
    p.save(
        "digits",
        "test",
        "Check digits",
        json!({"uses":["read@1"],"mode":"native",
        "method":"Exercise every channel","conditions":"Host simulation"}),
    );
    p.write("design/log.txt", "8/8 correct");
    p.save(
        "run",
        "evidence",
        "Channel test",
        json!({"test":"digits@1","subjects":["firmware@1"],
        "outcome":"pass","observed":"8/8 correct","conditions":"Host simulation",
        "sources":["design/log.txt"]}),
    );
    json!({"roots":["firmware@1"],"decisions":["select@1"],"evidence":["run@1"],"variant":"standard"})
}
