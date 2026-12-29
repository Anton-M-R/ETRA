//! Run only a command supplied directly after --. Never evaluate commands from records.

use crate::checks::{execution_inputs, sources_current};
use crate::error::{Error, Result, ensure};
use crate::fields::{array, fields, object, string, text};
use crate::graph::{Graph, Pins};
use crate::model::split_pin;
use crate::store::{Store, valid_digest};
use clap::Args;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{self, Seek};
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

#[derive(Args)]
pub struct Run {
    /// Result ID. Use the same ID for a repeat.
    #[arg(long)]
    id: String,
    #[arg(long, value_name = "ID@REV")]
    base: Option<String>,
    #[arg(long, value_name = "ID@REV")]
    test: String,
    /// Repeat for each tested revision.
    #[arg(long, value_name = "ID@REV", required = true)]
    subject: Vec<String>,
    /// Apply this configuration's selections, including board compatibility.
    #[arg(long)]
    config: Option<String>,
    /// Identify the tool and version.
    #[arg(long)]
    tool: String,
    #[arg(long)]
    reviewed_by: Option<String>,
    #[arg(long,default_value_t=300,value_name="SECONDS",value_parser=clap::value_parser!(u32).range(1..))]
    timeout: u32,
    /// Explicit program and arguments. These strings are stored in the register.
    #[arg(last=true,required=true,num_args=1..,value_name="COMMAND")]
    argv: Vec<String>,
}

pub fn validate(result: &Value, spec: &Value, test: &Value) -> Result<()> {
    let keys = [
        "argv",
        "tool",
        "exit",
        "stdout_sha256",
        "stderr_sha256",
        "inputs",
    ];
    fields(result, &keys, &keys, "execution")?;
    let args = array(&result["argv"], "argv")?;
    let mode = text(test, "mode");
    let status = result["exit"]
        .as_i64()
        .ok_or_else(|| Error::invalid("Expected process exit status"))?;
    ensure!(
        spec["kind"] == "evidence"
            && matches!(mode, "native" | "simulation" | "calculation")
            && spec["outcome"] == if status == 0 { "pass" } else { "fail" }
            && spec["conditions"] == test["conditions"],
        "invalid",
        "Execution conflicts with the test method or outcome"
    );
    string(&result["tool"], "tool")?;
    ensure!(
        !args.is_empty()
            && args.iter().all(Value::is_string)
            && valid_digest(&result["stdout_sha256"])
            && valid_digest(&result["stderr_sha256"])
            && object(&result["inputs"], "inputs")?
                .values()
                .all(valid_digest),
        "invalid",
        "Invalid command or execution fingerprints"
    );
    Ok(())
}

fn stream_hash(file: &mut std::fs::File) -> Result<String> {
    file.rewind()?;
    let mut sha = Sha256::new();
    io::copy(file, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()))
}

impl Run {
    fn inputs(&self, store: &Store) -> Result<Value> {
        let graph = Graph::new(store, self.config.as_deref())?;
        let subjects: Vec<_> = self.subject.iter().map(String::as_str).collect();
        if graph.config.is_some() {
            let active = graph.active();
            ensure!(
                subjects.iter().all(|p| active.contains(*p)),
                "wrong-subject",
                "Subject is outside this configuration"
            );
        }
        let inputs = execution_inputs(&graph, &self.test, &subjects);
        let pins = object(&inputs, "inputs")?.keys().cloned().collect::<Pins>();
        for pin in &pins {
            ensure!(
                graph.latest(pin) == pin,
                "stale",
                "Review superseded input {pin}"
            );
        }
        let mut findings = Vec::new();
        sources_current(&graph, &pins, &mut Vec::new(), &mut findings)?;
        if let Some(first) = findings.first() {
            return Err(Error::new(
                "stale",
                format!(
                    "Check input {} at {}",
                    text(first, "pin"),
                    text(first, "path")
                ),
            ));
        }
        Ok(inputs)
    }

    pub fn execute(&self, store: &Store) -> Result<(Value, Vec<Value>)> {
        split_pin(&self.test)?;
        let test = &store.specs[&store.resolve(&self.test)?];
        ensure!(
            test["kind"] == "test"
                && matches!(text(test, "mode"), "native" | "simulation" | "calculation"),
            "invalid",
            "A process cannot attest a measurement or inspection"
        );
        ensure!(
            !self.tool.trim().is_empty(),
            "invalid",
            "Identify the tool and version"
        );
        let mut spec = json!({"id":self.id,"base":self.base,"kind":"evidence","title":test["title"],"test":self.test,
            "subjects":self.subject,"conditions":test["conditions"],"observed":"Pending execution","outcome":"inconclusive"});
        let reviewer = self.reviewed_by.as_deref();
        store.save(spec.clone(), reviewer, None, None, true)?;
        let before = self.inputs(store)?;

        // Files prevent pipe deadlocks and avoid holding tool output in memory.
        let mut stdout = tempfile::tempfile()?;
        let mut stderr = tempfile::tempfile()?;
        let mut command = Command::new(&self.argv[0]);
        command
            .args(&self.argv[1..])
            .current_dir(&store.root)
            .stdin(Stdio::null())
            .stdout(stdout.try_clone()?)
            .stderr(stderr.try_clone()?);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command
            .spawn()
            .map_err(|e| Error::new("skipped", format!("Cannot run {}: {e}", self.argv[0])))?;
        let status = child.wait_timeout(Duration::from_secs(self.timeout.into()));
        let Ok(Some(status)) = status else {
            #[cfg(unix)]
            if let Some(group) = rustix::process::Pid::from_raw(child.id() as i32) {
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(
                "skipped",
                format!("Check did not complete within {} seconds", self.timeout),
            ));
        };
        let current = Store::load(&store.root)?;
        current.save(spec.clone(), reviewer, None, None, true)?;
        ensure!(
            self.inputs(&current)? == before,
            "stale",
            "Inputs changed during check"
        );
        let code = status.code().unwrap_or(-1);
        let result = json!({"argv":self.argv,"tool":self.tool,"exit":code,
            "stdout_sha256":stream_hash(&mut stdout)?,"stderr_sha256":stream_hash(&mut stderr)?,"inputs":before});
        spec["observed"] = json!(format!("Process exit {code}"));
        spec["outcome"] = json!(if status.success() { "pass" } else { "fail" });
        let record = current.save(spec, reviewer, Some(result), None, false)?;
        let mut findings = Vec::new();
        if !status.success() {
            findings.push(
                json!({"code":"failed","pin":record["pin"],"message":record["spec"]["observed"]}),
            );
        }
        Ok((record, findings))
    }
}
