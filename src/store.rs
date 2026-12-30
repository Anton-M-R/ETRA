//! Append-only JSON records. The on-disk files are the only persistent index.

use crate::error::{Error, Result, ensure};
use crate::fields::{fields, object, string, text};
use crate::graph::{Graph, Pins};
use crate::json::{encode, read, seal, unseal};
use crate::model::{
    ACCEPTANCE_FIELDS, OBLIGATIONS, identifier, split_pin, validate, validate_links,
};
use crate::sources::{self, Policy};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct Store {
    pub root: PathBuf,
    pub policy: Policy,
    pub specs: BTreeMap<String, Value>,
    pub records: BTreeMap<String, Value>,
    pub heads: BTreeMap<String, String>,
    pub releases: BTreeMap<String, Value>,
    pub unbound: BTreeSet<String>,
}

pub enum Review<'a> {
    Approve(&'a str),
    Retire(&'a str),
}

fn can_retire(spec: &Value, record: &Value) -> Result<()> {
    if record["state"] == "draft" {
        return Ok(());
    }
    ensure!(
        spec["kind"] != "challenge",
        "invalid",
        "Answer a reviewed challenge in a new revision. Only a draft can be withdrawn."
    );
    ensure!(
        !OBLIGATIONS.contains(&text(spec, "kind")),
        "invalid",
        "Account for requirements in the configuration. Use exclude for an inapplicable requirement."
    );
    Ok(())
}

fn publish(path: &Path, record: &Value) -> Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".pending-")
        .tempfile_in(dir)?;
    tmp.write_all(&encode(record))?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path).map_err(|err| {
        if err.error.kind() == std::io::ErrorKind::AlreadyExists {
            Error::new(
                "conflict",
                format!(
                    "{} already exists. Read the current revision.",
                    path.display()
                ),
            )
        } else {
            err.error.into()
        }
    })?;
    Ok(())
}

pub fn init(root: &Path, name: &str, control: &[String], ignore: &[String]) -> Result<Value> {
    let mut data = json!({"name":name,"format":1,"control":control});
    if !ignore.is_empty() {
        data["ignore"] = json!(ignore);
    }
    Policy::new(&data)?;
    let folder = root.join(".engtrace");
    ensure!(
        !folder.is_symlink() && !folder.exists(),
        "conflict",
        ".engtrace already exists"
    );
    fs::create_dir(&folder)?;
    publish(&folder.join("project.json"), &data)?;
    Ok(data)
}

pub fn file_for(pin: &str) -> Result<String> {
    let (id, rev) = split_pin(pin)?;
    Ok(format!(".engtrace/records/{id}/{rev:09}.json"))
}

pub fn review_path(digest: &str) -> String {
    format!(".engtrace/reviews/{digest}.json")
}

pub(crate) fn register_file(path: &Path) -> Result<bool> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name == ".DS_Store" || name.starts_with(".pending-") {
        return Ok(false);
    }
    ensure!(
        path.extension().is_some_and(|ext| ext == "json"),
        "unexpected",
        "Unexpected file: {}",
        path.display()
    );
    Ok(true)
}

pub fn register_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut dirs = vec![root.join(".engtrace")];
    while let Some(dir) = dirs.pop() {
        for file in fs::read_dir(dir)? {
            let file = file?;
            let path = file.path();
            let kind = file.file_type()?;
            ensure!(
                !kind.is_symlink(),
                "symlink",
                "Symlink under .engtrace: {}",
                path.display()
            );
            if kind.is_dir() {
                dirs.push(path);
                continue;
            }
            if !register_file(&path)? {
                continue;
            }
            ensure!(
                kind.is_file(),
                "unexpected",
                "Unexpected file: {}",
                path.display()
            );
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn same_inputs(a: &Value, b: &Value) -> bool {
    ["snapshot", "inputs", "hashes"]
        .iter()
        .all(|k| a[*k] == b[*k])
}

/// A reviewed spelling correction may preserve older evidence. Never infer equivalence.
fn validate_clarification(record: &Value, previous: Option<&Value>) -> Result<()> {
    let Some(note) = record.get("clarification") else {
        return Ok(());
    };
    let prior = previous
        .ok_or_else(|| Error::invalid("A clarification needs a prior reviewed revision"))?;
    fields(
        note,
        &["base", "reason"],
        &["base", "reason"],
        "clarification",
    )?;
    string(&note["reason"], "clarification reason")?;
    let spec = &record["spec"];
    let mut before = prior["spec"].clone();
    ensure!(
        note["base"] == prior["pin"]
            && record["state"] == "reviewed"
            && prior["state"] == "reviewed"
            && OBLIGATIONS.contains(&text(spec, "kind"))
            && ACCEPTANCE_FIELDS.iter().all(|k| spec.get(k).is_some()),
        "invalid",
        "Clarify only a reviewed requirement with a defined acceptance check"
    );
    ensure!(
        before["title"] != spec["title"] && spec.get("title").is_some(),
        "invalid",
        "Change only the requirement title"
    );
    before["title"] = spec["title"].clone();
    ensure!(
        &before == spec && same_inputs(record, prior),
        "invalid",
        "A clarification cannot change requirements, inputs or sources"
    );
    Ok(())
}

impl Store {
    /// Compare a proposed change with the last review and the intervening
    /// drafts. A title correction does not start a new review period.
    pub(crate) fn prior_for_review(&self, pin: &str) -> Vec<&str> {
        let (id, rev) = split_pin(self.before_clarifications(pin)).unwrap();
        let mut prior = Vec::new();
        for n in (1..rev).rev() {
            let (key, record) = self.records.get_key_value(&format!("{id}@{n}")).unwrap();
            // Retirement changes the working set, not the review history.
            prior.push(key.as_str());
            if record["state"] == "reviewed" {
                break;
            }
        }
        prior.reverse();
        prior
    }

    /// Only a reviewed title clarification preserves the preceding obligation.
    /// Keep the exact pin in the graph and in every fingerprint.
    pub(crate) fn before_clarifications<'a>(&'a self, mut pin: &'a str) -> &'a str {
        while let Some(note) = self.records[pin].get("clarification") {
            pin = text(note, "base");
        }
        pin
    }

    /// Advisory for a revision after the current head. Only add it to display
    /// data. A caller can publish the sealed result of save later.
    pub fn next_export_review(&self, record: &Value) -> Option<Value> {
        let spec = &record["spec"];
        if spec["kind"] != "schematic" || spec["read"]["format"] != "kicad" {
            return None;
        }
        let path = text(&spec["read"], "path");
        let previous = &self.records[self.heads.get(text(spec, "id"))?];
        let base = previous["export_review"]["base"]
            .as_str()
            .map_or(previous, |p| &self.records[p]);
        if base["spec"]["read"]["format"] != "kicad" || base["spec"]["read"]["path"] != path {
            return None;
        }
        let old = base["hashes"].as_object()?;
        let new = record["hashes"].as_object()?;
        let changed: BTreeSet<_> = old
            .keys()
            .chain(new.keys())
            .filter(|s| s.ends_with(".kicad_sch") && old.get(*s) != new.get(*s))
            .collect();
        if record["hashes"][path] != base["hashes"][path] {
            if !changed.is_empty() || record["snapshot"] == base["snapshot"] {
                return None;
            }
            let sheets: Vec<_> = new.keys().filter(|s| s.ends_with(".kicad_sch")).collect();
            return (!sheets.is_empty()).then(|| json!({"code":"unchanged-schematic","pin":record["pin"],
                "base":base["pin"],"path":path,"sources":sheets,
                "message":"The imported netlist changed but the bound schematic did not. Compare a fresh KiCad export."}));
        }
        (!changed.is_empty()).then(|| json!({"code":"unchanged-export","pin":record["pin"],
            "base":base["pin"],"path":path,"sources":changed,
            "message":"The schematic changed but the netlist bytes did not. Compare a fresh KiCad export."}))
    }

    pub fn load(root: &Path) -> Result<Self> {
        let folder = root.join(".engtrace");
        let project = folder.join("project.json");
        ensure!(
            !folder.is_symlink() && !project.is_symlink() && project.is_file(),
            "project",
            "No .engtrace/project.json here. Use --root or init."
        );
        let policy = Policy::new(&read(&project)?)?;
        let files = register_files(root)?;
        let records = files
            .iter()
            .filter(|p| **p != project)
            .map(|p| Ok((p.strip_prefix(root).unwrap(), read(p)?)));
        Self::from_records(root, policy, records)
    }

    /// Validate the same sorted, project-relative records from disk or Git.
    pub(crate) fn from_records<'a>(
        root: &Path,
        policy: Policy,
        records: impl Iterator<Item = Result<(&'a Path, Value)>>,
    ) -> Result<Self> {
        let folder = Path::new(".engtrace");
        let mut store = Self {
            root: root.to_path_buf(),
            policy,
            specs: BTreeMap::new(),
            records: BTreeMap::new(),
            heads: BTreeMap::new(),
            releases: BTreeMap::new(),
            unbound: BTreeSet::new(),
        };
        for record in records {
            let (path, data) = record?;
            let label = path.to_string_lossy();
            unseal(&data, &label)?;
            // Sorted paths place the immutable records before their reviews.
            if path.parent() == Some(folder.join("reviews").as_path()) {
                store.apply_review(&data, &label)?;
                continue;
            }
            if path.parent() == Some(folder.join("releases").as_path()) {
                let name = identifier(string(&data["name"], "release name")?)?;
                ensure!(
                    path.file_stem().is_some_and(|stem| stem == name),
                    "modified",
                    "Wrong release path: {name}"
                );
                split_pin(string(&data["configuration"], "configuration")?)?;
                string(&data["commit"], "commit")?;
                store.releases.insert(name.into(), data);
                continue;
            }
            let required = [
                "pin", "previous", "state", "reviewer", "spec", "hashes", "digest",
            ];
            let allowed = [
                required.as_slice(),
                &["inputs", "snapshot", "execution", "clarification"],
            ]
            .concat();
            fields(&data, &allowed, &required, "envelope")?;
            let pin = string(&data["pin"], "pin")?;
            let (id, rev) = split_pin(pin)?;
            ensure!(
                Path::new(&file_for(pin)?) == path,
                "modified",
                "Wrong path for {pin}"
            );
            let previous = store.heads.get(id);
            if rev > 1 {
                ensure!(
                    previous.is_some_and(|p| p == &format!("{id}@{}", rev - 1)),
                    "modified",
                    "Missing predecessor of {pin}"
                );
            }
            let expected = previous
                .map(|p| &store.records[p]["digest"])
                .unwrap_or(&Value::Null);
            ensure!(
                &data["previous"] == expected,
                "modified",
                "Broken revision chain for {pin}"
            );
            let spec = sources::effective(&data)?;
            validate(&spec).map_err(|e| Error::new(&e.code, format!("{pin}: {e}")))?;
            ensure!(
                spec["id"] == id && previous.is_none_or(|p| store.specs[p]["kind"] == spec["kind"]),
                "modified",
                "Identity changed for {pin}"
            );
            let hashes = object(&data["hashes"], "hashes")?;
            if spec["kind"] == "challenge"
                && let Some(base) = previous
            {
                crate::challenges::revision(&store.specs[base], &spec)?;
            }
            ensure!(
                hashes.keys().cloned().collect::<BTreeSet<_>>() == sources::files(&spec)?
                    && hashes.values().all(valid_digest),
                "modified",
                "Invalid sources for {pin}"
            );
            match text(&data, "state") {
                "reviewed" => {
                    string(&data["reviewer"], "reviewer")?;
                }
                "draft" if data["reviewer"].is_null() => (),
                _ => return Err(Error::invalid(format!("Invalid state for {pin}"))),
            }
            let note = store.next_export_review(&data);
            store.heads.insert(id.into(), pin.into());
            store.specs.insert(pin.into(), spec);
            let pin = pin.to_owned();
            let mut data = data;
            if let Some(note) = note {
                data["export_review"] = note;
            }
            store.records.insert(pin, data);
        }
        for (pin, spec) in &store.specs {
            let record = &store.records[pin];
            if record.get("clarification").is_some() {
                let (id, rev) = split_pin(pin)?;
                validate_clarification(record, store.records.get(&format!("{id}@{}", rev - 1)))?;
            }
            let expected = store.pinned(spec)?;
            if let Some(execution) = record.get("execution") {
                ensure!(
                    spec["kind"] == "evidence",
                    "invalid",
                    "Only evidence can record a process"
                );
                crate::runner::validate(execution, spec, &store.specs[text(spec, "test")])?;
                for (input, digest) in object(&execution["inputs"], "execution inputs")? {
                    ensure!(
                        store
                            .records
                            .get(input)
                            .is_some_and(|r| r["digest"] == *digest),
                        "pin-content",
                        "{pin} was run against different content for {input}"
                    );
                }
            }
            if let Some(inputs) = record.get("inputs") {
                if inputs != &expected {
                    let changed = object(inputs, "inputs")?
                        .keys()
                        .chain(object(&expected, "inputs")?.keys())
                        .find(|key| inputs.get(*key) != expected.get(*key))
                        .unwrap();
                    return Err(Error::new(
                        "pin-content",
                        format!(
                            "{pin} was saved against different content for {changed}. Reconcile the Git conflict before review."
                        ),
                    ));
                }
            } else if expected != json!({}) {
                ensure!(
                    spec["kind"] != "challenge",
                    "pin-content",
                    "Missing challenge inputs on {pin}"
                );
                store.unbound.insert(pin.clone());
            }
        }
        Ok(store)
    }

    /// Overlay review metadata after validating the original sealed revision.
    /// The digest still identifies the untouched file, including its initial draft state.
    fn apply_review(&mut self, data: &Value, path: &str) -> Result<()> {
        let action = if data.get("retire").is_some() {
            "retire"
        } else {
            "reviewer"
        };
        let keys = ["digest", "records", action];
        fields(data, &keys, &keys, "review")?;
        let digest = text(data, "digest");
        ensure!(
            path == review_path(digest),
            "modified",
            "Wrong review path: {path}"
        );
        let note = string(&data[action], action)?;
        let records = object(&data["records"], "reviewed records")?;
        ensure!(!records.is_empty(), "invalid", "Empty review");
        for (pin, expected) in records {
            let record = self
                .records
                .get_mut(pin)
                .ok_or_else(|| Error::new("unknown", format!("Review refers to missing {pin}")))?;
            ensure!(
                &record["digest"] == expected,
                "pin-content",
                "The review of {pin} belongs to different content. Reconcile the Git conflict."
            );
            if action == "retire" {
                record["retirement"] = json!({"reason":note,"digest":digest});
            } else {
                // Independent reviewers can attest the same draft.
                if record.get("approvals").is_none() {
                    ensure!(
                        record["state"] == "draft",
                        "invalid",
                        "Expected an original draft: {pin}"
                    );
                    record["state"] = json!("reviewed");
                    record["reviewer"] = json!(note);
                }
                record["approvals"][digest] = json!(note);
            }
            // A merge can bring an approval and withdrawal in either order.
            if let Some(retirement) = record.get("retirement")
                && let Err(error) = can_retire(&self.specs[pin], record)
            {
                if let Some(approval) = record["approvals"]
                    .as_object()
                    .and_then(|a| a.keys().next())
                {
                    return Err(Error::invalid(format!(
                        "Conflicting reviews of {pin}. Approval {} conflicts with withdrawal {}. Preserve both branches. Start from the accepted base in Git and reapply the agreed changes.",
                        review_path(approval),
                        review_path(text(retirement, "digest"))
                    )));
                }
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn working_heads(&self) -> impl Iterator<Item = &String> + Clone {
        self.heads
            .values()
            .filter(|pin| self.records[*pin].get("retirement").is_none())
    }

    pub fn review(&self, pins: &[String], action: Review<'_>, dry_run: bool) -> Result<Value> {
        let (field, note) = match action {
            Review::Approve(reviewer) => ("reviewer", reviewer),
            Review::Retire(reason) => ("retire", reason),
        };
        ensure!(
            !note.trim().is_empty() && !pins.is_empty(),
            "invalid",
            "Specify {field} and at least one pin"
        );
        let mut records = json!({});
        let mut inputs = Pins::new();
        for pin in pins {
            split_pin(pin)?;
            let record = &self.records[&self.resolve(pin)?];
            ensure!(
                records.get(pin).is_none() && record.get("retirement").is_none(),
                "conflict",
                "Expected a distinct active pin: {pin}"
            );
            records[pin] = record["digest"].clone();
            if matches!(action, Review::Retire(_)) {
                can_retire(&self.specs[pin], record)?;
                continue;
            }
            ensure!(
                record["state"] == "draft",
                "conflict",
                "Already reviewed: {pin}"
            );
            inputs.insert(pin.clone());
            if let Some(run) = record["execution"]["inputs"].as_object() {
                inputs.extend(run.keys().cloned());
            }
        }
        let prompts = if matches!(action, Review::Approve(_)) {
            let graph = Graph::new(self, None)?;
            crate::checks::require_current(&graph, &inputs)?;
            let mut prompts =
                crate::reasoning::prompts(&graph, &pins.iter().cloned().collect(), &[]);
            for pin in pins {
                let spec = &self.specs[pin];
                if spec["kind"] == "challenge" && spec.get("answer").is_some() {
                    prompts.push(json!({"code":"answer-scope","pin":pin,"next":["find",pin],
                        "question":"This approval does not check the answer against a selection. Check the causes and applied support in each configuration listed in challenge_in."}));
                }
            }
            Some(prompts)
        } else {
            None
        };
        let mut event = seal(json!({(field):note,"records":records}));
        if !dry_run {
            publish(&self.root.join(review_path(text(&event, "digest"))), &event)?;
        }
        // The review file binds only the reviewer and immutable records.
        if let Some(prompts) = prompts {
            event["prompts"] = json!(prompts);
            event["next"] = json!(["check"]);
        }
        Ok(event)
    }

    fn pinned(&self, spec: &Value) -> Result<Value> {
        let mut result = json!({});
        for pin in validate_links(spec, &self.specs)? {
            result[&pin] = self.records[&pin]["digest"].clone();
        }
        Ok(result)
    }

    pub fn resolve(&self, key: &str) -> Result<String> {
        if self.records.contains_key(key) {
            return Ok(key.to_owned());
        }
        self.heads
            .get(key)
            .cloned()
            .ok_or_else(|| Error::new("unknown", format!("Unknown record: {key}")))
    }

    pub fn save(
        &self,
        mut data: Value,
        reviewer: Option<&str>,
        execution: Option<Value>,
        clarification: Option<&str>,
        dry_run: bool,
    ) -> Result<Value> {
        let spec = data
            .as_object_mut()
            .ok_or_else(|| Error::invalid("Expected a JSON record"))?;
        let base = spec.remove("base").unwrap_or(Value::Null);
        let id = identifier(string(&data["id"], "id")?)?;
        let previous = self.heads.get(id);
        ensure!(
            base == json!(previous),
            "conflict",
            "Expected base {} for {id}. Read the current revision.",
            previous.map_or("null", String::as_str)
        );
        if let Some(name) = reviewer {
            ensure!(!name.trim().is_empty(), "invalid", "Expected a reviewer");
        }
        if let Some(pin) = previous
            && execution.is_none()
        {
            let prior = &self.records[pin];
            ensure!(
                prior.get("execution").is_none() || prior["spec"] != data,
                "invalid",
                "Use approve for an unchanged draft run or run to repeat {pin}"
            );
        }
        let mut record = sources::capture(&self.root, &data)?;
        let merged = sources::effective(&record)?;
        validate(&merged)?;
        let rev = if let Some(pin) = previous {
            ensure!(
                self.specs[pin]["kind"] == merged["kind"],
                "invalid",
                "Cannot change a record's kind"
            );
            if merged["kind"] == "challenge" {
                crate::challenges::revision(&self.specs[pin], &merged)?;
            }
            split_pin(pin)?.1 + 1
        } else {
            1
        };
        let pin = format!("{id}@{rev}");
        record["inputs"] = self.pinned(&merged)?;
        record["pin"] = json!(pin);
        record["previous"] = json!(previous.map(|p| &self.records[p]["digest"]));
        record["state"] = json!(if reviewer.is_some() {
            "reviewed"
        } else {
            "draft"
        });
        record["reviewer"] = json!(reviewer);
        if let Some(result) = execution {
            record["execution"] = result;
        }
        if let Some(reason) = clarification {
            record["clarification"] = json!({"base":previous,"reason":reason});
            validate_clarification(&record, previous.map(|p| &self.records[p]))?;
        }
        // Measurements, runs and counts can repeat with identical results.
        // A configuration can return to draft for review. Reissuing an
        // unchanged design input would invalidate its consumers on approval.
        if let Some(base) = previous
            && !matches!(text(&merged, "kind"), "evidence" | "stock" | "build")
        {
            let prior = &self.records[base];
            ensure!(
                prior.get("retirement").is_some()
                    || (prior["state"] != record["state"]
                        && (prior["state"] == "draft" || merged["kind"] == "configuration"))
                    || prior["spec"] != record["spec"]
                    || !same_inputs(prior, &record),
                "unchanged",
                "No change to {base}. Keep this pin or record the reason for a new revision."
            );
        }
        let record = seal(record);
        if !dry_run {
            self.publish_record(&record)?;
        }
        Ok(record)
    }

    pub(crate) fn publish_record(&self, record: &Value) -> Result<()> {
        publish(&self.root.join(file_for(text(record, "pin"))?), record)
    }

    /// Validate each later consumer against the sealed input it will actually read.
    pub(crate) fn stage(&mut self, draft: Value) -> Result<()> {
        let pin = text(&draft, "pin").to_owned();
        let spec = sources::effective(&draft)?;
        self.heads.insert(text(&spec, "id").into(), pin.clone());
        self.specs.insert(pin.clone(), spec);
        self.records.insert(pin, draft);
        Ok(())
    }

    pub(crate) fn publish_drafts(&self, drafts: &[Value]) -> Result<()> {
        for (i, draft) in drafts.iter().enumerate() {
            let pin = text(draft, "pin");
            self.publish_record(&self.records[pin]).map_err(|e| {
                Error::new(
                    &e.code,
                    format!(
                        "Published {i} drafts before {pin} failed. Inspect history. {}",
                        e.message
                    ),
                )
            })?;
        }
        Ok(())
    }

    /// One draft per ID, inputs before their consumers. Validation errors
    /// leave the register alone. Publication uses the usual per-pin no-clobber.
    pub fn save_drafts(mut self, specs: Vec<Value>, dry_run: bool) -> Result<Value> {
        ensure!(!specs.is_empty(), "invalid", "Supply at least one draft");
        let before = crate::checks::working_owners(&self)?;
        let mut ids = BTreeSet::new();
        let mut drafts = Vec::new();
        for (i, spec) in specs.into_iter().enumerate() {
            let id = text(&spec, "id").to_owned();
            ensure!(
                ids.insert(id.clone()),
                "invalid",
                "Supply only one draft for {id}"
            );
            let record = self.save(spec, None, None, None, true).map_err(|e| {
                Error::new(&e.code, format!("Draft {} ({id}): {}", i + 1, e.message))
            })?;
            let mut shown = record.clone();
            if let Some(advice) = self.next_export_review(&record) {
                shown["export_review"] = advice;
            }
            drafts.push(shown);
            self.stage(record)?;
        }
        let after = crate::checks::working_owners(&self)?;
        let inventory = self.policy.inventory(&self.root)?;
        let changed = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
            a.difference(b)
                .filter(|p| inventory.contains(*p))
                .cloned()
                .collect::<Vec<_>>()
        };
        let coverage = json!({"newly_owned":changed(&after,&before),"newly_uncovered":changed(&before,&after),
            "uncovered_count":inventory.difference(&after).count()});
        if !dry_run {
            self.publish_drafts(&drafts)?;
        }
        Ok(json!({"drafts":drafts,"coverage":coverage}))
    }

    pub fn publish_release(&self, name: &str, data: &Value) -> Result<()> {
        identifier(name)?;
        publish(
            &self.root.join(format!(".engtrace/releases/{name}.json")),
            data,
        )
    }
}

pub fn valid_digest(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
}
