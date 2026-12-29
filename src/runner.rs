//! Run only a command supplied directly after --. Never evaluate commands from records.

use crate::activity::Event;
use crate::checks::{execution_inputs, require_current};
use crate::error::{Error, Result, ensure};
use crate::fields::{array, fields, object, string, text};
use crate::graph::{Graph, Pins};
use crate::model::{RUN_MODES, split_pin};
use crate::sources;
use crate::store::{Store, valid_digest};
use clap::Args;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io::{self, Read, Seek};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

#[derive(Args)]
pub struct Run {
    /// Result ID. Use the same ID for a repeat.
    #[arg(long)]
    id: String,
    /// Current result pin when repeating a check under the same ID.
    #[arg(long, value_name = "ID@REV")]
    base: Option<String>,
    /// Link a non-passing result when using a new result ID. Repeat for more pins.
    #[arg(long, value_name = "ID@REV")]
    retest: Vec<String>,
    /// Pin the exact test procedure.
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
    /// Keep up to 4096 bytes of stdout as the observation. Exclude secrets.
    #[arg(long)]
    capture_stdout: bool,
    /// Keep the last 4096 bytes of each stream in local activity. May include secrets.
    #[arg(long)]
    local_output: bool,
    /// Record the named review. Omit to inspect the draft result first.
    #[arg(long)]
    reviewed_by: Option<String>,
    /// Stop the process after this time and record no evidence.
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
            && RUN_MODES.contains(&mode)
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

fn observation(file: &mut std::fs::File, code: i32, capture: bool) -> Result<String> {
    if capture {
        file.rewind()?;
        let mut bytes = Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        let truncated = bytes.len() > 4096;
        bytes.truncate(4096);
        let text = String::from_utf8_lossy(&bytes);
        if !text.trim().is_empty() {
            let suffix = if truncated { "\n[truncated]" } else { "" };
            return Ok(format!("{}{suffix}", text.trim()));
        }
    }
    Ok(format!("Process exit {code}"))
}

impl Run {
    /// Existing project files named directly on the command line are inputs.
    /// A wrapper's own dependencies must still be declared on the test or subjects.
    fn local_files(&self, store: &Store, inputs: &Value) -> Result<BTreeSet<String>> {
        let mut files = BTreeSet::new();
        let pins = object(inputs, "inputs")?;
        for (index, arg) in self.argv.iter().enumerate() {
            if index == 0 && !arg.contains(std::path::is_separator) {
                continue; // The executable comes from PATH.
            }
            let path = store.root.join(arg);
            if !path.is_file() {
                continue;
            }
            // The caller's absolute path can name the checkout through an alias.
            // Resolve only the project boundary. Keep links inside it visible to capture().
            let relative = path.strip_prefix(&store.root).ok().or_else(|| {
                let alias = path
                    .ancestors()
                    .skip(1)
                    .find(|parent| parent.canonicalize().is_ok_and(|dir| dir == store.root))?;
                path.strip_prefix(alias).ok()
            });
            let Some(relative) = relative else {
                continue;
            };
            let name = relative
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            if !pins
                .keys()
                .any(|p| store.records[p]["hashes"].get(&name).is_some())
            {
                files.insert(name);
            }
        }
        Ok(files)
    }

    fn inputs(&self, store: &Store) -> Result<Value> {
        let graph = Graph::new(store, self.config.as_deref())?;
        let subjects: Vec<_> = self.subject.iter().map(String::as_str).collect();
        if graph.config.is_some() {
            let active = &graph.active;
            ensure!(
                subjects.iter().all(|p| active.contains(*p)),
                "wrong-subject",
                "Subject is outside this configuration"
            );
        }
        let inputs = execution_inputs(&graph, &self.test, &subjects);
        let pins = object(&inputs, "inputs")?.keys().cloned().collect::<Pins>();
        require_current(&graph, &pins)?;
        Ok(inputs)
    }

    pub fn execute(
        &self,
        store: &Store,
        event: &mut Event,
        stop: &AtomicBool,
    ) -> Result<(Value, Vec<Value>)> {
        event.attempt(&self.id, &self.test, &self.subject, self.timeout);
        event.selection(
            self.config
                .as_deref()
                .and_then(|key| store.resolve(key).ok())
                .as_deref(),
            None,
        );
        split_pin(&self.test)?;
        let test = &store.specs[&store.resolve(&self.test)?];
        ensure!(
            test["kind"] == "test" && RUN_MODES.contains(&text(test, "mode")),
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
        if !self.retest.is_empty() {
            spec["retests"] = json!(self.retest);
        }
        let reviewer = self.reviewed_by.as_deref();
        store.save(spec.clone(), reviewer, None, None, true)?;
        let before = self.inputs(store)?;
        let extra = self.local_files(store, &before)?;
        if !extra.is_empty() {
            spec["sources"] = json!(extra);
        }
        let direct = sources::capture(&store.root, &spec)?;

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
        ensure!(
            !stop.load(Ordering::Relaxed),
            "interrupted",
            "Check cancelled"
        );
        event.executing();
        let mut child = command
            .spawn()
            .map_err(|e| Error::new("skipped", format!("Cannot run {}: {e}", self.argv[0])))?;
        let deadline = Instant::now() + Duration::from_secs(self.timeout.into());
        let status = loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || stop.load(Ordering::Relaxed) {
                break Ok(None);
            }
            match child.wait_timeout(left.min(Duration::from_millis(50))) {
                Ok(None) => continue,
                result => break result,
            }
        };
        let Ok(Some(status)) = status else {
            #[cfg(unix)]
            if let Some(group) = rustix::process::Pid::from_raw(child.id() as i32) {
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            if let Err(e) = status {
                return Err(e.into());
            }
            event.process(None, &mut stdout, &mut stderr, self.local_output);
            ensure!(
                !stop.load(Ordering::Relaxed),
                "interrupted",
                "Check cancelled"
            );
            return Err(Error::new(
                "skipped",
                format!("Check did not complete within {} seconds", self.timeout),
            ));
        };
        let code = status.code().unwrap_or(-1);
        event.process(Some(code), &mut stdout, &mut stderr, self.local_output);
        let current = Store::load(&store.root)?;
        let result = json!({"argv":self.argv,"tool":self.tool,"exit":code,
            "stdout_sha256":stream_hash(&mut stdout)?,"stderr_sha256":stream_hash(&mut stderr)?,"inputs":before});
        spec["observed"] = json!(observation(&mut stdout, code, self.capture_stdout)?);
        spec["outcome"] = json!(if status.success() { "pass" } else { "fail" });
        let record = current.save(spec, reviewer, Some(result), None, true)?;
        ensure!(
            record["hashes"] == direct["hashes"] && self.inputs(&current)? == before,
            "stale",
            "Inputs changed during check"
        );
        ensure!(
            !stop.load(Ordering::Relaxed),
            "interrupted",
            "Check cancelled"
        );
        current.publish_record(&record)?;
        let mut findings = Vec::new();
        if !status.success() {
            findings.push(
                json!({"code":"failed","pin":record["pin"],"message":record["spec"]["observed"]}),
            );
        }
        Ok((record, findings))
    }
}
