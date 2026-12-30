//! Rebuild a baseline from the Git object database, including the selected BOM.

use crate::checks::{check, check_graph};
use crate::error::{Error, Result, ensure};
use crate::fields::{items, names, text};
use crate::graph::{Graph, Pins};
use crate::json::seal;
use crate::model::{identifier, split_pin};
use crate::repository::{POLICY, Tree, history};
use crate::store::{Store, file_for, review_path};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: u64 = 27;

fn files(store: &Store, tree: &Tree, pins: &Pins) -> BTreeSet<String> {
    let mut files: BTreeSet<_> = tree
        .entries
        .keys()
        .filter(|p| store.policy.controls(p))
        .cloned()
        .collect();
    for pin in pins {
        files.extend(
            store.records[pin]["hashes"]
                .as_object()
                .unwrap()
                .keys()
                .cloned(),
        );
    }
    files
}

fn manifest(
    store: &Store,
    tree: &Tree,
    name: &str,
    config: &str,
    report: &Value,
    format: u64,
) -> Result<Value> {
    let mut records = json!({});
    let mut reviews = json!({});
    let mut approvals = json!({});
    let mut native = json!({});
    let mut has_bom = false;
    for pin in names(report, "pins") {
        let record = &store.records[pin];
        records[pin] = record["digest"].clone();
        reviews[pin] = record["reviewer"].clone();
        if let Some(events) = record.get("approvals") {
            approvals[pin] = events.clone();
        }
        for path in record["hashes"].as_object().unwrap().keys() {
            native[path] = json!(tree.entries[path].oid);
        }
        has_bom |= store.specs[pin]["kind"] == "bom";
    }
    let mut bom = if has_bom {
        let graph = Graph::at_format(store, Some(config), (format < FORMAT).then_some(format))?;
        crate::bill_for(&graph, config, None, None, None, false, None)?
    } else {
        Value::Null
    };
    if format >= 2
        && let Some(lines) = bom.get_mut("lines").and_then(Value::as_array_mut)
    {
        for line in lines {
            line.as_object_mut().unwrap().remove("alternatives");
        }
    }
    if format < 4
        && let Some(bill) = bom.as_object_mut()
    {
        bill.remove("native_omissions");
    }
    let mut body = json!({"name":name,"format":format,"configuration":config,"commit":tree.commit,
        "policy":tree.entries[POLICY].oid,"records":records,"reviews":reviews,"native":native,
        "matrix":report["matrix"],"physical_verification":false,"bom":bom});
    if format >= 2 {
        if approvals != json!({}) {
            body["approvals"] = approvals;
        }
        if !items(report, "clarifications").is_empty() {
            body["clarifications"] = report["clarifications"].clone();
        }
        body["necessity_verified"] = json!(false);
        body["assumptions"] = report["assumptions"].clone();
    }
    if format >= 5 {
        body["retests"] = report["retests"].clone();
    }
    if format >= 7 {
        body["project_path"] = json!(tree.project_path);
    }
    // Keep review answers separate from the design inputs. Older releases
    // have no such records and reproduce without an empty new field.
    let mut resolved = BTreeMap::<_, Vec<_>>::new();
    for row in items(report, "challenges")
        .iter()
        .filter(|r| r["status"] == "resolved")
    {
        resolved.entry(text(row, "pin")).or_default().push(row);
    }
    for (pin, rows) in resolved {
        let row = rows[0];
        let record = &store.records[pin];
        let mut answer = json!({"digest":record["digest"],"reviewer":record["reviewer"],
            "approvals":record["approvals"],"target":row["target"],"support":row["applied_support"]});
        // A kit can retain the original alongside a numbered replacement.
        // Preserve each association as well as the full list of results.
        if format >= 24
            && rows.iter().any(|r| {
                store.specs[text(r, "selected")]["id"] != store.specs[text(r, "target")]["id"]
            })
        {
            let mut support = BTreeSet::new();
            for entry in rows {
                answer["support_by_subject"][text(entry, "selected")] =
                    entry["applied_support"].clone();
                support.extend(names(entry, "applied_support"));
            }
            answer["support"] = json!(support);
        }
        body["challenges"][pin] = answer;
    }
    if format >= 15 {
        for row in items(report, "challenges")
            .iter()
            .filter(|r| r.get("previous_target").is_some())
        {
            let pin = text(row, "pin");
            body["previous_questions"][pin] = json!({"digest":store.records[pin]["digest"],
                "previous_selection":row["previous_selection"],"previous_target":row["previous_target"],
                "possible_replacements":row["possible_replacements"]});
        }
    }
    if format >= 19 {
        let roles: Vec<_> = items(report, "prompts")
            .iter()
            .filter(|row| row["code"] == "separate-roles")
            .map(|row| {
                let failure = text(row, "failure");
                let group = text(row, "together_in");
                let mut role = json!({"subject":row["pin"],"other_subject":row["other_subject"],
                    "failure":failure,"failure_digest":store.records[failure]["digest"],
                    "together_in":group,"configuration_digest":store.records[group]["digest"]});
                if let Some(named) = row.get("named_replacements") {
                    role["named_replacements"] = named.clone();
                }
                role
            })
            .collect();
        if !roles.is_empty() {
            body["separate_roles"] = json!(roles);
        }
    }
    if format >= 26 {
        for row in items(report, "prompts")
            .iter()
            .filter(|r| r["code"] == "removed-target")
        {
            let failure = text(row, "failure");
            body["previous_trials"][failure] = json!({"digest":store.records[failure]["digest"],
                "test":row["test"],"subjects":row["subjects"],"previous_targets":row["previous_targets"]});
        }
    }
    Ok(seal(body))
}

fn rebuild(
    tree: &Tree,
    name: &str,
    config: &str,
    format: u64,
    previous: Option<&Value>,
) -> Result<(Value, Vec<Value>)> {
    let temp = tempfile::tempdir()?;
    let mut blobs = tree.blobs()?;
    let mut archived = tree.load_register(&mut blobs, temp.path())?;
    if format == 1 {
        // Early records predate input fingerprints. Only an immutable source commit
        // can supply their context. They cannot pass the current release gate.
        archived.unbound.clear();
    }
    let graph = Graph::new(&archived, Some(config))?;
    let mut paths = files(&archived, tree, &graph.active);
    // Reconstruct inferred repeats from the original rules. A new match can
    // change both the required source files and the frozen repeat list.
    let mut original = if format < FORMAT {
        let mut old = Graph::at_format(&archived, Some(config), Some(format))?;
        if format < 5
            && let Some(release) = previous
        {
            old.active = old.legacy_pins(config, &release["records"]);
            old.inputs
                .get_mut(config)
                .unwrap()
                .retain(|p| old.active.contains(p));
        }
        // A newly inferred repeat may rely on a missing file. Report that
        // conflict but still require every file in the frozen selection.
        paths.retain(|p| tree.entries.contains_key(p));
        paths.extend(files(&archived, tree, &old.active));
        Some(old)
    } else {
        None
    };
    tree.restore(&mut blobs, temp.path(), paths.iter().map(String::as_str))?;
    let (mut report, mut findings) = check_graph(&graph, vec![])?;
    let mut new_findings = Vec::new();
    if let Some(old) = &mut original {
        // A newly inferred repeat may itself be stale. Keep the conflict,
        // then evaluate coverage on the frozen inputs without that repeat.
        new_findings.extend(findings.into_iter().filter(|d| {
            match text(d, "code") {
                "conflicting-evidence" | "challenge" | "execution-inputs" => true,
                "fit" => format >= 6, // Earlier matrices are checked on their frozen inputs below.
                _ => false,
            }
        }));
        old.adverse
            .retain(|a| a.retest.as_ref().is_some_and(|p| old.active.contains(p)));
        if format < 9 {
            old.historical_format = None;
            let (_, coverage) = check_graph(old, vec![])?;
            new_findings.extend(coverage.into_iter().filter(|d| match text(d, "code") {
                "fit" => format < 6,
                "empty-design" | "partial-coverage" | "untested-design" | "unverified" => true,
                _ => false,
            }));
            old.historical_format = Some(format);
        }
        (report, findings) = check_graph(old, vec![])?;
    }
    // Older releases did not bind each fabricated design to a BOM line.
    // Reproduce their original bills, without qualifying them for a new release.
    if format < 3 {
        findings.retain(|d| d["code"] != "missing-material");
    }
    if format < 4 {
        findings.retain(|d| d["code"] != "critical-omission");
    }
    if !findings.is_empty() {
        for finding in new_findings {
            if !findings.contains(&finding) {
                findings.push(finding);
            }
        }
        return Ok((Value::Null, findings));
    }
    Ok((
        manifest(&archived, tree, name, config, &report, format)?,
        new_findings,
    ))
}

pub fn release(
    store: &Store,
    name: &str,
    config: &str,
    base: Option<&str>,
    event: &mut crate::activity::Event,
) -> Result<(Value, Vec<Value>)> {
    identifier(name)?;
    split_pin(config)?;
    ensure!(
        !store.releases.contains_key(name),
        "conflict",
        "Release already exists: {name}"
    );
    let (mut report, mut findings) = check(store, Some(config))?;
    if let Some(base) = base {
        history(store, base, &mut report, &mut findings, false)?;
    }
    event.checked(store, &report);
    if !findings.is_empty() {
        return Ok((Value::Null, findings));
    }

    let tree = Tree::read(&store.root, "HEAD")?;
    let pins = names(&report, "pins").map(String::from).collect::<Pins>();
    let mut paths = files(store, &tree, &pins);
    paths.extend(tree.register().map(String::from));
    paths.insert(POLICY.into());
    let questions = items(&report, "challenges")
        .iter()
        .filter(|r| r["status"] == "resolved" || r.get("previous_target").is_some())
        .map(|r| text(r, "pin"));
    let trials = items(&report, "prompts")
        .iter()
        .filter_map(|row| row["failure"].as_str());
    for pin in pins
        .iter()
        .map(String::as_str)
        .chain(questions)
        .chain(trials)
    {
        paths.insert(file_for(pin)?);
        if let Some(events) = store.records[pin]["approvals"].as_object() {
            paths.extend(events.keys().map(|id| review_path(id)));
        }
    }
    for note in items(&report, "clarifications") {
        paths.insert(file_for(text(note, "pin"))?);
    }
    paths.extend(store.policy.inventory(&store.root)?);
    let mut blobs = tree.blobs()?;
    for path in paths {
        if !blobs.matches(&store.root.join(&path), tree.entries.get(&path))? {
            findings.push(tree.mismatch(&path));
        }
    }
    if !findings.is_empty() {
        return Ok((Value::Null, findings));
    }
    let expected = manifest(store, &tree, name, config, &report, FORMAT)?;
    let (archived, findings) = rebuild(&tree, name, config, FORMAT, None)?;
    if !findings.is_empty() {
        return Ok((Value::Null, findings));
    }
    ensure!(
        expected == archived,
        "modified",
        "Working selection differs from the commit"
    );
    store.publish_release(name, &archived)?;
    Ok((archived, findings))
}

pub fn verify(store: &Store, name: &str) -> Result<(Value, Vec<Value>)> {
    let result = store
        .releases
        .get(name)
        .ok_or_else(|| Error::new("unknown", format!("Unknown release: {name}")))?;
    let format = result["format"]
        .as_u64()
        .filter(|f| (1..=FORMAT).contains(f))
        .ok_or_else(|| Error::invalid("Unknown release format"))?;
    let reference = text(result, "commit");
    let original = (format >= 7).then(|| text(result, "project_path"));
    let tree = Tree::read_at(&store.root, reference, original).map_err(|error| {
        if error.code != "git" {
            return error;
        }
        Error::new(&error.code, format!(
            "Cannot read commit {reference} for release {name}. Fetch the branch or tag that retains it. Deepen a shallow clone. {error}"
        ))
    })?;
    ensure!(
        tree.commit == reference,
        "modified",
        "Expected an exact Git commit"
    );
    ensure!(
        tree.entries.contains_key(POLICY),
        "project-path",
        "No project policy at this path in {reference}. For a release before format 7, verify from a checkout containing the manifest at its original location."
    );
    let (mut expected, mut findings) = rebuild(
        &tree,
        name,
        text(result, "configuration"),
        format,
        Some(result),
    )?;
    if expected.is_null() {
        return Ok((Value::Null, findings));
    }
    if format == 1
        && items(result, "matrix")
            .iter()
            .all(|row| row.get("fit_subjects").is_none())
    {
        // The first format-1 matrix omitted the subject list. Keep the same checks.
        for row in expected["matrix"].as_array_mut().unwrap() {
            row.as_object_mut().unwrap().remove("fit_subjects");
        }
        expected.as_object_mut().unwrap().remove("digest");
        expected = seal(expected);
    }
    ensure!(
        &expected == result,
        "modified",
        "The release differs from its source commit"
    );
    if !tree.retained()? {
        findings.push(json!({
            "code":"unretained-commit", "commit":reference,
            "message":format!("No branch, tag or HEAD retains {reference}. Create and publish a branch or tag for this commit before Git removes it.")
        }));
    }
    Ok((expected, findings))
}
