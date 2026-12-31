use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::{TempDir, tempdir};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn fresh() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("request-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn etrad(cwd: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(
        std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
    )
    .current_dir(cwd)
    .args(args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    // A refused store can exit before it reads the request.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

struct World(TempDir);

struct Store {
    dir: PathBuf,
    name: String,
    id: String,
}

impl World {
    fn new() -> Self {
        Self(tempdir().unwrap())
    }

    fn store(&self, name: &str) -> Store {
        let out = etrad(self.0.path(), &["create", name], "");
        assert!(out.status.success(), "{out:?}");
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        Store {
            dir: self.0.path().into(),
            name: name.into(),
            id: result["project"].as_str().unwrap().into(),
        }
    }
}

impl Store {
    fn send(&self, request: &Value) -> Output {
        etrad(&self.dir, &["api", &self.name], &request.to_string())
    }

    fn read(&self, request: Value) -> Value {
        let out = self.send(&request);
        assert!(out.status.success(), "{request} {out:?}");
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["protocol"], 1);
        assert_eq!(result["project"], self.id);
        result
    }

    fn write(&self, request: Value) -> Value {
        self.read(owner(request))
    }

    fn refuse(&self, request: Value, reason: &str) {
        let out = self.send(&request);
        assert!(
            !out.status.success() && out.stdout.is_empty(),
            "{request} {out:?}"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "wanted {reason}: {out:?}"
        );
    }

    fn capture(&self, proposal: &str, files: &[(&str, &[u8])]) -> String {
        let tree = fresh();
        fs::create_dir(self.dir.join(&tree)).unwrap();
        for (name, bytes) in files {
            fs::write(self.dir.join(&tree).join(name), bytes).unwrap();
        }
        let args = ["open", &self.name, "capture", proposal, &tree];
        let id = fresh();
        let out = etrad(&self.dir, &[&args[..], &["--request-id", &id]].concat(), "");
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["checkpoint"]
            .as_str()
            .unwrap()
            .into()
    }

    fn save(&self, title: &str, applies_to: Value) -> Value {
        self.write(json!({"op":"library.save", "content": content(title, applies_to)}))
    }

    /// A raw copy, or a restore by the recovery module.
    fn copy(&self, name: &str, backup: bool) -> Store {
        if backup {
            let package = format!("{name}-backup");
            self.read(json!({"op":"recovery.backup", "destination":package}));
            self.read(json!({"op":"recovery.restore", "backup":package, "destination":name}));
        } else {
            let status = Command::new("cp")
                .arg("-R")
                .arg(self.dir.join(&self.name))
                .arg(self.dir.join(name))
                .status();
            assert!(status.unwrap().success());
        }
        Store {
            dir: self.dir.clone(),
            name: name.into(),
            id: self.id.clone(),
        }
    }

    fn grant(&self, to: &Store, entry: &Value, access: &str, onward: bool) {
        self.write(
            json!({"op":"library.grant", "destination":to.id, "entry":entry,
            "access":access, "allow":true, "onward":onward}),
        );
    }

    fn send_to(&self, to: &Store, revision: &Value) -> Value {
        let package = self.export(to, revision);
        to.write(json!({"op":"library.import", "package":package}))
    }

    fn export(&self, to: &Store, revision: &Value) -> Value {
        self.write(json!({"op":"library.export", "destination":to.id, "revision":revision}))
            ["package"]
            .clone()
    }

    fn bind(&self, subject: &str, expected: Value, conditions: Value, uses: Value) -> Value {
        self.write(
            json!({"op":"library.bind", "subject":subject, "expected":expected,
            "roles":["cable"], "conditions":conditions, "uses":uses}),
        )
    }

    /// Find one row of a review by its subject and the revision it is about.
    fn finding(&self, section: &str, subject: &str, revision: &Value) -> Value {
        let review = self.read(json!({"op":"library.review"}));
        find(&review, section, subject, revision)
    }
}

fn find(review: &Value, section: &str, subject: &str, revision: &Value) -> Value {
    let subjects = review["subjects"].as_array().unwrap();
    let row = subjects.iter().find(|s| s["subject"] == subject).unwrap();
    let rows = row[section].as_array().unwrap();
    rows.iter()
        .find(|r| r["revision"] == *revision)
        .unwrap_or_else(|| panic!("no {section} for {revision}: {review}"))
        .clone()
}

fn owner(mut request: Value) -> Value {
    request["request_id"] = json!(fresh());
    request["reason"] = json!("trial");
    request
}

fn content(title: &str, applies_to: Value) -> Value {
    json!({"kind":"method", "title":title, "applies_to":applies_to, "body":{"text":title}})
}

fn above_40() -> Value {
    json!({"conditions":{"ambient":{"unit":"degC", "above":"40"}}})
}

fn celsius(value: &str) -> Value {
    json!({"ambient":{"unit":"degC", "value":value, "basis":"measurement"}})
}

#[test]
fn local_edits_keep_history_and_only_adoption_creates_an_obligation() {
    let world = World::new();
    let a = world.store("a");
    let request =
        owner(json!({"op":"library.save", "content":content("drop", json!({"roles":["cable"]}))}));
    let first = a.read(request.clone());
    assert_eq!(a.read(request.clone()), first);
    let mut changed = request.clone();
    changed["content"]["title"] = json!("other");
    a.refuse(changed, "request_mismatch");
    a.bind("feed", Value::Null, json!({}), json!([]));
    let rule = |r: &Value| a.finding("rules", "feed", r)["effect"].clone();
    assert_eq!(rule(&first["revision"]), "lead");
    let adopt = |revision: &Value, expected: &Value| json!({"op":"library.adopt", "entry":first["entry"], "revision":revision, "expected":expected});
    a.write(adopt(&first["revision"], &Value::Null));
    assert_eq!(rule(&first["revision"]), "obligation");

    let edit = json!({"op":"library.save", "entry":first["entry"], "expected":first["revision"],
        "content":content("drop with return", json!({"roles":["cable"]}))});
    let second = a.write(edit.clone());
    a.refuse(owner(edit), "head_changed");
    // The previous method still judges the design until the owner adopts the edit.
    assert_eq!(rule(&first["revision"]), "obligation");
    assert_eq!(rule(&second["revision"]), "lead");
    a.refuse(
        owner(adopt(&second["revision"], &Value::Null)),
        "adoption_changed",
    );
    a.write(adopt(&second["revision"], &first["revision"]));
    assert_eq!(rule(&second["revision"]), "obligation");
    let history = a.read(json!({"op":"library.history", "entry":first["entry"]}));
    assert_eq!(history["revisions"].as_array().unwrap().len(), 2);
    assert_eq!(history["adoptions"].as_array().unwrap().len(), 2);
    assert_eq!(history["revisions"][0]["content"]["title"], "drop");
    let diff = a.read(
        json!({"op":"library.compare", "left":first["revision"], "right":second["revision"]}),
    );
    assert_eq!(diff["changes"]["title"]["before"], "drop");
    assert!(diff["changes"].get("kind").is_none());

    let binding = a.read(json!({"op":"library.status"}))["bindings"][0]["binding"].clone();
    a.write(json!({"op":"library.bind", "subject":"feed", "expected":binding, "active":false}));
    let retired = a.read(json!({"op":"library.status"}))["bindings"][0].clone();
    assert_eq!(retired["active"], false);
    assert_eq!(
        a.read(json!({"op":"library.review"}))["subjects"],
        json!([])
    );
    a.bind("feed", retired["binding"].clone(), json!({}), json!([]));
    let receipt = a.read(json!({"op":"library.receipt", "request_id":request["request_id"]}));
    assert_eq!(receipt["receipt"]["revision"], first["revision"]);
    let universal = a.save("always true", json!({}));
    a.refuse(
        owner(json!({"op":"library.adopt", "entry":universal["entry"], "revision":universal["revision"]})),
        "scope_required",
    );
    let mut typo = owner(json!({"op":"library.save", "content":content("x", json!({}))}));
    typo["content"]["aplies_to"] = json!({});
    a.refuse(typo, "unknown field");
    a.refuse(
        json!({"op":"library.save", "content":content("x", json!({}))}),
        "request_id",
    );
}

#[test]
fn sharing_requires_an_exact_grant_and_retained_material_survives_its_source() {
    let world = World::new();
    let (a, b, c) = (world.store("a"), world.store("b"), world.store("c"));
    let bytes = b"\x00\xffraw trace";
    let checkpoint = a.capture("trace", &[("trace.bin", bytes)]);
    let example = a.write(json!({"op":"library.save", "content":{
        "kind":"counterexample", "title":"wrong side of filter", "body":{},
        "artifacts":[{"name":"trace", "checkpoint":checkpoint, "path":"trace.bin"}]}}));
    let hidden = a.save("RESTRICTED-MARKER", json!({"roles":["cable"]}));
    let mut method = content("delivery check", json!({"roles":["cable"]}));
    method["requires"] = json!([example["revision"], hidden["revision"]]);
    method["body"] = json!({"gain":0.1, "note":"é"});
    let method = a.write(json!({"op":"library.save", "content":method}));

    let discover = json!({"op":"library.discover", "destination":b.id});
    assert_eq!(a.read(discover.clone())["results"], json!([]));
    let export = json!({"op":"library.export", "destination":b.id, "revision":method["revision"]});
    a.refuse(owner(export.clone()), "not_permitted");
    a.grant(&b, &method["entry"], "search", false);
    let found = a.read(discover.clone());
    assert_eq!(found["results"].as_array().unwrap().len(), 1);
    assert_eq!(found["results"][0]["title"], "delivery check");
    assert!(found["results"][0].get("body").is_none());
    assert!(!found.to_string().contains("RESTRICTED"));
    // Permission to find something is not permission to copy it.
    a.refuse(owner(export.clone()), "not_permitted");
    a.grant(&b, &method["entry"], "transfer", false);
    a.grant(&b, &example["entry"], "transfer", false);
    let request = owner(export.clone());
    let sent = a.read(request.clone());
    assert_eq!(a.read(request.clone()), sent);
    assert!(!sent.to_string().contains("RESTRICTED"));
    let package = &sent["package"];
    assert_eq!(package["missing"][0]["revision"], hidden["revision"]);
    c.refuse(
        owner(json!({"op":"library.import", "package":package})),
        "wrong_destination",
    );
    let mut altered = package.clone();
    altered["revisions"][0]["onward"] = json!(true);
    b.refuse(
        owner(json!({"op":"library.import", "package":altered})),
        "package_integrity",
    );
    let received = b.write(json!({"op":"library.import", "package":package}));
    assert_eq!(received["added"].as_array().unwrap().len(), 2);
    assert_eq!(received["missing"][0]["revision"], hidden["revision"]);
    let again = b.write(json!({"op":"library.import", "package":package}));
    assert_eq!(again["added"], json!([]));

    a.write(
        json!({"op":"library.grant", "destination":b.id, "entry":method["entry"],
        "access":"transfer", "allow":false}),
    );
    a.refuse(request, "not_permitted");
    fs::remove_dir_all(world.0.path().join("a")).unwrap();
    let shown = b.read(json!({"op":"library.show", "revision":method["revision"]}));
    assert_eq!(shown["content"]["body"], json!({"gain":0.1, "note":"é"}));
    let artifact =
        b.read(json!({"op":"library.artifact", "revision":example["revision"], "name":"trace"}));
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(artifact["hex"], hex);

    // Neither the copy nor a fork of it can pass a restriction on.
    b.refuse(
        owner(
            json!({"op":"library.save", "entry":method["entry"], "expected":method["revision"],
            "content":content("x", json!({}))}),
        ),
        "foreign_entry",
    );
    let fork = b.write(json!({"op":"library.fork", "from":method["revision"]}));
    b.grant(&c, &json!("*"), "transfer", true);
    b.grant(&c, &json!("*"), "search", true);
    for revision in [&method["revision"], &fork["revision"]] {
        b.refuse(
            owner(json!({"op":"library.export", "destination":c.id, "revision":revision})),
            "not_permitted",
        );
    }
    assert_eq!(
        b.read(json!({"op":"library.discover", "destination":c.id}))["results"],
        json!([])
    );
}

#[test]
fn corrections_reach_known_and_unlinked_uses_without_replacing_a_fork() {
    let world = World::new();
    let origin = world.store("origin");
    let (a, b, c) = (world.store("a"), world.store("b"), world.store("c"));
    let method = origin.save("rise", json!({"roles":["cable"]}));
    for store in [&a, &b, &c] {
        origin.grant(store, &method["entry"], "transfer", false);
    }
    let mut forks = vec![];
    for (store, ambient) in [(&a, "22"), (&b, "60")] {
        origin.send_to(store, &method["revision"]);
        let fork = store.write(json!({"op":"library.fork", "from":method["revision"]}));
        let mut edit = content("rise for this route", json!({"roles":["cable"]}));
        edit["body"] = json!({"route":ambient});
        let edit = store.write(json!({"op":"library.save", "entry":fork["entry"],
            "expected":fork["revision"], "content":edit}));
        store.bind(
            "feed",
            Value::Null,
            celsius(ambient),
            json!([edit["revision"]]),
        );
        forks.push(edit);
    }
    c.bind("feed", Value::Null, json!({}), json!([]));
    let fixed = origin.write(json!({"op":"library.save", "entry":method["entry"],
        "expected":method["revision"], "content":content("rise v2", json!({"roles":["cable"]})),
        "correction":{"affects":above_40(), "reason":"Use the hot resistance."}}));
    let correction = &fixed["revision"];
    // C never received the method. Its grant still makes the correction visible as undelivered.
    let pending = origin.read(json!({"op":"library.pending"}));
    assert_eq!(pending["pending"].as_array().unwrap().len(), 3);
    for store in [&a, &b, &c] {
        // A package that is lost on the way leaves the correction pending.
        origin.export(store, correction);
        let got = origin.send_to(store, correction);
        assert_eq!(got["corrections"], json!([correction]));
        let sent = origin.read(json!({"op":"library.pending"}))["pending"].clone();
        assert!(
            sent.as_array()
                .unwrap()
                .iter()
                .any(|p| p["destination"] == store.id)
        );
        origin.write(
            json!({"op":"library.acknowledge", "destination":store.id, "package":got["package"]}),
        );
    }
    origin.refuse(
        owner(json!({"op":"library.acknowledge", "destination":a.id, "package":a.id})),
        "unknown_package",
    );
    assert_eq!(
        origin.read(json!({"op":"library.pending"}))["pending"],
        json!([])
    );

    let effect = |s: &Store| s.finding("corrections", "feed", correction);
    assert_eq!(effect(&a)["effect"], "excluded");
    assert_eq!(effect(&b)["effect"], "assess");
    assert_eq!(effect(&b)["linked"], true);
    assert_eq!(effect(&c)["effect"], "question");
    assert_eq!(effect(&c)["linked"], false);
    // The older method arrives after its correction and does not become the head.
    origin.send_to(&c, &method["revision"]);
    let late = c.read(json!({"op":"library.history", "entry":method["entry"]}));
    assert_eq!(late["revisions"][0]["head"], false);
    assert_eq!(late["revisions"][1]["head"], true);
    let kept = b.read(json!({"op":"library.show", "revision":forks[1]["revision"]}));
    assert_eq!(kept["head"], true);
    assert_eq!(kept["content"]["body"]["route"], "60");
    assert_eq!(kept["origin"]["revision"], method["revision"]);

    let dismiss = |premises: Value| {
        json!({"op":"library.dispose", "correction":correction, "subject":"feed",
            "action":"dismiss", "premises":premises})
    };
    a.refuse(owner(dismiss(json!([]))), "premise");
    c.refuse(owner(dismiss(json!(["ambient"]))), "premise");
    a.write(dismiss(json!(["ambient"])));
    assert_eq!(effect(&a)["effect"], "settled");
    let uses = json!([forks[0]["revision"]]);
    let binding = a.read(json!({"op":"library.status"}))["bindings"][0]["binding"].clone();
    a.bind("feed", binding, celsius("60"), uses);
    let reopened = effect(&a);
    assert_eq!(reopened["effect"], "assess");
    assert_eq!(reopened["reopened"], true);

    // Rebase the fork on the corrected source. The correction is then part of its lineage.
    let rebased = b.write(json!({"op":"library.save", "entry":forks[1]["entry"],
        "expected":forks[1]["revision"], "content":content("rise merged", json!({"roles":["cable"]})),
        "base":correction}));
    let binding = b.read(json!({"op":"library.status"}))["bindings"][0]["binding"].clone();
    b.bind("feed", binding, celsius("60"), json!([rebased["revision"]]));
    assert_eq!(effect(&b)["effect"], "incorporated");
    let old = origin.read(json!({"op":"library.show", "revision":method["revision"]}));
    assert_eq!(old["content"]["title"], "rise");
}

#[test]
fn a_personal_store_keeps_an_equivalence_and_passes_on_only_what_it_may() {
    let world = World::new();
    let (a, b, me) = (world.store("a"), world.store("b"), world.store("personal"));
    let left = a.save("rise", json!({"roles":["cable"]}));
    let right = b.save("heating", json!({"roles":["cable"]}));
    a.grant(&me, &left["entry"], "transfer", true);
    b.grant(&me, &right["entry"], "transfer", false);
    a.send_to(&me, &left["revision"]);
    b.send_to(&me, &right["revision"]);
    let mut judgment = content(
        "same below 40",
        json!({"roles":["cable"],
        "conditions":{"ambient":{"unit":"degC", "max":"40"}}}),
    );
    judgment["relations"] = json!([
        {"type":"equivalent", "revision":left["revision"]},
        {"type":"equivalent", "revision":right["revision"]}]);
    let judgment = me.write(json!({"op":"library.save", "content":judgment}));
    me.grant(&b, &json!("*"), "transfer", false);
    let got = me.send_to(&b, &judgment["revision"]);
    // B already owns the method that the personal store could not return.
    assert_eq!(got["added"].as_array().unwrap().len(), 2);
    assert_eq!(got["missing"], json!([]));
    me.grant(&a, &json!("*"), "transfer", false);
    let got = me.send_to(&a, &judgment["revision"]);
    assert_eq!(got["missing"][0]["revision"], right["revision"]);
    fs::remove_dir_all(world.0.path().join("a")).unwrap();
    let related = me.read(json!({"op":"library.show", "revision":left["revision"]}));
    assert_eq!(related["related_from"][0]["revision"], judgment["revision"]);
}

#[test]
fn scope_boundaries_are_exact_and_missing_facts_stay_questions() {
    let world = World::new();
    let a = world.store("a");
    let mut scope = above_40();
    scope["roles"] = json!(["cable"]);
    let method = a.save("hot", scope);
    let mut binding = Value::Null;
    let mut expect = |fact: Value, wanted: &str| {
        let facts = if fact.is_null() {
            json!({})
        } else {
            json!({"ambient":fact})
        };
        binding = a.bind("feed", binding.clone(), facts, json!([]))["binding"].clone();
        let review = a.read(json!({"op":"library.review"}));
        let rows = review["subjects"][0]["rules"].as_array().unwrap();
        let got = rows.iter().find(|r| r["revision"] == method["revision"]);
        assert_eq!(
            got.map_or("none", |r| r["match"].as_str().unwrap()),
            wanted,
            "{fact}"
        );
    };
    let at = |v: &str, unit: &str| json!({"value":v, "unit":unit, "basis":"bound"});
    expect(at("40.000", "degC"), "none");
    expect(at("40.0000000000000000000001", "degC"), "inside");
    expect(at("-273", "degC"), "none");
    expect(at("313", "K"), "unknown");
    expect(
        json!({"min":"20", "max":"60", "unit":"degC", "basis":"bound"}),
        "unknown",
    );
    expect(
        json!({"min":"41", "unit":"degC", "basis":"bound"}),
        "inside",
    );
    expect(Value::Null, "unknown");
    a.refuse(
        owner(json!({"op":"library.bind", "subject":"other", "conditions":{"ambient":at("4e1", "degC")}})),
        "decimal",
    );
}

#[test]
fn a_checkpoint_exposes_matching_occurrences_without_a_recorded_link() {
    let world = World::new();
    let a = world.store("a");
    let method = a.save("hot", json!({"roles":["load"]}));
    a.write(json!({"op":"library.adopt", "entry":method["entry"], "revision":method["revision"]}));
    let design = json!({"schema":"etra.engineering/1",
        "definitions":{"sensor":{"roles":["load"]}, "hub":{}},
        "occurrences":{"A":{"definition":"sensor"}, "H":{"definition":"hub"}, "X":{"definition":"lost"}}});
    let checkpoint = a.capture("design", &[("etra.json", design.to_string().as_bytes())]);
    let review = a.read(json!({"op":"library.review", "checkpoint":checkpoint}));
    let effect = |s| find(&review, "rules", s, &method["revision"])["effect"].clone();
    assert_eq!(effect("A"), "obligation");
    assert_eq!(effect("H"), "excluded");
    assert_eq!(effect("X"), "question");
}

fn lot(store: &Store, count: u64) -> Value {
    store.write(json!({"op":"library.stock.open"}));
    store.write(
        json!({"op":"library.stock.observe", "item":"M4 stud", "location":"drawer",
        "unit":"piece", "usable":count, "observed_at":now()-10}),
    )["lot"]
        .clone()
}

fn reserve(holder: &Store, lot: &Value, quantity: u64) -> Value {
    owner(
        json!({"op":"library.stock.reserve", "holder":holder.id, "purpose":"build",
        "lines":[{"lot":lot, "quantity":quantity}]}),
    )
}

fn stock(store: &Store) -> Value {
    store.read(json!({"op":"library.stock.status"}))["lots"][0].clone()
}

fn run_bill(project: &Store, checkpoint: &str, stock: &Store) -> Output {
    etrad(
        &project.dir,
        &[
            "open",
            &project.name,
            "bill",
            checkpoint,
            "--stock",
            &stock.name,
        ],
        "",
    )
}

fn bill(project: &Store, checkpoint: &str, stock: &Store) -> Value {
    let out = run_bill(project, checkpoint, stock);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

const WORKSHOP: &[u8] = include_bytes!("../examples/engineering/workshop/etra.json");

#[test]
fn current_bill_reprices_the_exact_workshop_checkpoint_without_changing_either_store() {
    let world = World::new();
    let (a, b, me) = (world.store("a"), world.store("b"), world.store("personal"));
    let checkpoint = a.capture("workshop", &[("etra.json", WORKSHOP)]);
    a.capture("other", &[("note", b"no bill here")]);
    let original = || a.read(json!({"op":"engineering", "checkpoint":checkpoint}));
    let saved = original();
    assert_eq!(saved["bill"]["lines"]["stud"]["buy"], 8);

    me.write(json!({"op":"library.stock.open"}));
    let counted = now() - 10;
    let lot = me.write(
        json!({"op":"library.stock.observe", "item":"stud", "location":"bin-4",
        "unit":"each", "usable":6, "observed_at":counted}),
    )["lot"]
        .clone();
    let held = me.read(reserve(&b, &lot, 5));
    me.refuse(reserve(&a, &lot, 2), "insufficient_stock");
    me.write(
        json!({"op":"library.stock.settle", "action":held["receipt"]["action"],
        "expected":"held", "outcome":"consumed", "consumed_at":now(),
        "used":[{"lot":lot, "quantity":3}]}),
    );
    let status = || me.read(json!({"op":"library.stock.status"}));
    let before = status();
    assert_eq!(before["lots"][0]["available"], 3);
    assert_eq!(original()["bill"]["lines"]["stud"]["buy"], 8);

    let start = now();
    let report = bill(&a, &checkpoint, &me);
    assert_eq!(report["project"], a.id);
    assert_eq!(report["checkpoint"], checkpoint);
    assert_eq!(report["manifest"], saved["manifest"]);
    assert_eq!(report["snapshot"], saved["bill"]);
    let current = &report["current"];
    assert_eq!(current["planning_only"], true);
    assert_eq!(current["orders_checked"], false);
    assert_eq!(current["authority"], me.id);
    assert_eq!(current["generation"], 1);
    assert!((start..=now()).contains(&current["as_of"].as_u64().unwrap()));
    assert_eq!(
        current["lots"][lot.as_str().unwrap()]["observed_at"],
        counted
    );
    let line = &current["lines"]["stud"];
    assert_eq!(line["fitted"], 12);
    assert_eq!(line["free"], 3);
    assert_eq!(line["held_for_jobs"], 0);
    assert_eq!(line["missing"], 9);
    assert_eq!(line["packs"], 3);
    assert_eq!(line["buy"], 12);
    assert_eq!(line["cost"], "4.15");
    assert_eq!(current["subtotal"]["EUR"], "4.15");
    assert_eq!(current["unpriced"], json!(["pad"]));
    assert_eq!(current["excluded"], saved["bill"]["excluded"]);
    assert_eq!(current["incomplete"], true);
    assert_eq!(current["lines"]["pad"]["stock_issue"], "no_matching_lot");
    assert_eq!(status(), before);
    assert_eq!(original(), saved);

    me.read(reserve(&b, &lot, 2));
    assert_eq!(
        bill(&a, &checkpoint, &me)["current"]["lines"]["stud"]["free"],
        1
    );
    me.refuse(reserve(&a, &lot, 3), "insufficient_stock");
}

#[test]
fn current_bill_requires_matching_stock_and_a_reconciled_count() {
    let world = World::new();
    let (a, me) = (world.store("a"), world.store("personal"));
    let checkpoint = a.capture("workshop", &[("etra.json", WORKSHOP)]);
    let rejected = |store: &Store, reason: &str| {
        let out = run_bill(&a, &checkpoint, store);
        assert!(!out.status.success() && out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
    };
    let unknown = |store: &Store, reason: &str| {
        let report = bill(&a, &checkpoint, store);
        let line = &report["current"]["lines"]["stud"];
        assert_eq!(line["stock_issue"], reason);
        assert!(line["missing"].is_null() && line["buy"].is_null());
        assert!(report["current"]["subtotal"]["EUR"].is_null());
        assert_eq!(report["snapshot"]["lines"]["stud"]["buy"], 8);
    };
    rejected(&me, "stock_authority_required");
    me.write(json!({"op":"library.stock.open"}));
    let count = |item: &str, location: &str, unit: &str| {
        me.write(
            json!({"op":"library.stock.observe", "item":item, "location":location,
            "unit":unit, "usable":12, "observed_at":now()}),
        )["lot"]
            .clone()
    };
    count("stud", "elsewhere", "each");
    count("bolt", "bin-4", "each");
    unknown(&me, "no_matching_lot");
    let copy = me.copy("copy", false);
    count("stud", "bin-4", "pack");
    unknown(&me, "unit_mismatch");
    rejected(&copy, "stock_uncertain");
    recover(&copy);
    rejected(&copy, "reconciliation_required");
    copy.write(reconcile(json!({})));
    let lot = copy.write(
        json!({"op":"library.stock.observe", "item":"stud", "location":"bin-4",
        "unit":"each", "usable":12, "observed_at":now()}),
    )["lot"]
        .clone();
    let hold = copy.read(reserve(&a, &lot, 4));
    unknown(&copy, "unassigned_hold");
    let restored = copy.copy("restored", false);
    recover(&restored);
    restored.write(reconcile(json!({a.id.clone():[hold["receipt"]]})));
    unknown(&restored, "count_required");
    restored.write(json!({"op":"library.stock.observe","lot":lot,"usable":2,"observed_at":now()}));
    unknown(&restored, "shortage");
}

#[test]
fn current_bill_keeps_mixed_tax_scopes_separate_before_and_after_a_zero_count() {
    let world = World::new();
    let (a, me) = (world.store("a"), world.store("personal"));
    let mut plan: Value = serde_json::from_slice(WORKSHOP).unwrap();
    plan["items"]["pad"]["offer"] = json!({
        "date":"2026-12-01", "pack":1, "price":"2.00", "currency":"EUR", "tax":"excluded"
    });
    let checkpoint = a.capture("workshop", &[("etra.json", plan.to_string().as_bytes())]);
    me.write(json!({"op":"library.stock.open"}));
    let count = |item: &str, location: &str, usable: u64| {
        me.write(
            json!({"op":"library.stock.observe", "item":item, "location":location,
            "unit":"each", "usable":usable, "observed_at":now()}),
        );
    };
    count("stud", "bin-4", 3);
    let current = || bill(&a, &checkpoint, &me)["current"].clone();
    let unknown = current();
    assert!(unknown["subtotal"]["EUR"].is_null(), "{unknown}");
    assert_eq!(
        unknown["subtotal_by_tax"]["EUR"],
        json!({"included":"4.15"})
    );
    count("pad", "bin-2", 0);
    let zero = current();
    assert!(zero["subtotal"]["EUR"].is_null());
    assert_eq!(
        zero["subtotal_by_tax"]["EUR"],
        json!({"included":"4.15","excluded":"4"})
    );
}

#[test]
fn current_bill_credits_only_this_projects_explicit_job_holds_up_to_demand() {
    let world = World::new();
    let (a, b, me) = (world.store("a"), world.store("b"), world.store("personal"));
    let checkpoint = a.capture("workshop", &[("etra.json", WORKSHOP)]);
    me.write(json!({"op":"library.stock.open"}));
    let lot = me.write(
        json!({"op":"library.stock.observe", "item":"stud", "location":"bin-4",
        "unit":"each", "usable":12, "observed_at":now()}),
    )["lot"]
        .clone();
    let hold = |holder: &Store, quantity: u64, job: &str| {
        let mut request = reserve(holder, &lot, quantity);
        request["purpose"] = json!(format!("etra:job:{job}"));
        me.read(request)["receipt"].clone()
    };
    hold(&b, 3, "job-B");
    let receipt = hold(&a, 6, "job-A");
    a.write(json!({"op":"library.stock.retain", "receipt":receipt}));
    let line = || bill(&a, &checkpoint, &me)["current"]["lines"]["stud"].clone();
    let stud = line();
    assert_eq!(stud["free"], 3);
    assert_eq!(stud["held_for_jobs"], 4);
    assert_eq!(stud["missing"], 5);
    assert_eq!(stud["buy"], 8);
    let settle = |expected: &str, outcome: &str| {
        me.write(
            json!({"op":"library.stock.settle", "action":receipt["action"],
            "expected":expected,"outcome":outcome}),
        );
    };
    settle("held", "uncertain");
    let uncertain = line();
    assert_eq!(uncertain["held_for_jobs"], 0);
    assert_eq!(uncertain["stock_issue"], "uncertain_hold");
    assert!(uncertain["buy"].is_null());
    settle("uncertain", "released");
    let released = line();
    assert_eq!(released["held_for_jobs"], 0);
    assert_eq!(released["free"], 9);
    assert_eq!(released["buy"], 4);
}

/// Two projects reuse one job ID. A pack holds four studs.
fn studs(jobs: Value, item: Value) -> Vec<u8> {
    let mut plan = json!({"schema":"etra.engineering/1", "definitions":{}, "occurrences":{},
        "items":{"stud":item}});
    for (job, quantity) in jobs.as_object().unwrap() {
        plan["definitions"][format!("{job}-parts")] = json!({"parts":{"stud":quantity}});
        plan["occurrences"][job] = json!({"definition":format!("{job}-parts")});
    }
    plan["occurrences"]["extra"] = json!({"definition":"job-A-parts", "usage":"spare"});
    if plan["items"]["stud"].is_null() {
        plan["items"] = json!({});
    }
    plan.to_string().into_bytes()
}

fn stud() -> Value {
    json!({"unit":"each", "location":"bin-4", "variant":"M4", "offer":{"date":"2026-12-01",
        "pack":4, "price":"1.25", "fee":"0.40", "currency":"EUR", "tax":"included"}})
}

fn demand(project: &Store, jobs: Value, item: Value) -> Value {
    let checkpoint = project.capture(&fresh(), &[("etra.json", &studs(jobs, item))]);
    project.read(json!({"op":"library.stock.demand", "checkpoint":checkpoint}))
}

fn combined(plans: Value) -> Value {
    json!({"op":"library.stock.bill", "plans":plans})
}

#[test]
fn a_combined_bill_rounds_once_and_credits_each_project_job_once() {
    let world = World::new();
    let (a, b, me) = (world.store("a"), world.store("b"), world.store("personal"));
    let ours = demand(&a, json!({"job-A":5, "job-B":8}), stud());
    assert_eq!(ours["jobs"], json!(["job-A", "job-B"]));
    let theirs = demand(&b, json!({"job-A":3}), stud());
    let plans = json!([{"demand":ours["demand"], "jobs":["job-A"]}, {"demand":theirs["demand"]}]);
    me.refuse(combined(plans.clone()), "stock_authority_required");
    me.write(json!({"op":"library.stock.open"}));
    let lot = me.write(
        json!({"op":"library.stock.observe", "item":"stud", "location":"bin-4",
        "unit":"each", "usable":0, "observed_at":now()-100}),
    )["lot"]
        .clone();
    let line = || me.read(combined(plans.clone()))["lines"]["stud"].clone();
    // Separate bills would buy eight and four.
    let first = me.read(combined(plans.clone()));
    let stud = &first["lines"]["stud"];
    assert_eq!(
        [
            &stud["fitted"],
            &stud["missing"],
            &stud["packs"],
            &stud["buy"]
        ],
        [8, 8, 2, 8]
    );
    assert_eq!(first["subtotal"]["EUR"], "2.9");
    assert_eq!(first["plans"][0]["jobs"], json!(["job-A"]));
    assert_eq!(
        first["plans"][1]["checkpoint"],
        theirs["demand"]["checkpoint"]
    );
    assert_eq!(first["excluded"].as_array().unwrap().len(), 2);
    assert_eq!(first["authority"], me.id);
    assert_eq!(
        (&first["planning_only"], &first["orders_checked"]),
        (&json!(true), &json!(false))
    );

    // Each credit belongs to one project, although both use the same job ID.
    me.write(json!({"op":"library.stock.observe", "lot":lot, "usable":1, "observed_at":now()-50}));
    let mut hold = reserve(&a, &lot, 1);
    hold["purpose"] = json!("etra:job:job-A");
    me.read(hold);
    let order = |holder: &Store, job: &str, quantity: u64| {
        me.write(
            json!({"op":"library.stock.order", "source":fresh(), "holder":holder.id,
            "job":job, "item":"stud", "location":"bin-4", "unit":"each", "quantity":quantity}),
        )
    };
    order(&b, "job-A", 2);
    // A known job outside the selection keeps its own order.
    order(&a, "job-B", 8);
    let before = me.read(json!({"op":"library.stock.status"}));
    let stud = line();
    assert_eq!(
        [
            &stud["free"],
            &stud["held_for_jobs"],
            &stud["covered_by_orders"],
            &stud["pending"],
            &stud["missing"],
            &stud["uncovered"],
            &stud["buy"]
        ],
        [0, 1, 2, 2, 7, 5, 8]
    );
    assert_eq!(stud["orders"][0]["holder"], b.id);
    assert_eq!(me.read(json!({"op":"library.stock.status"})), before);

    order(&b, "job-X", 1);
    let stud = line();
    assert_eq!(stud["stock_issue"], "order_unmatched");
    assert!(stud["buy"].is_null() && stud["missing"].is_null());
}

#[test]
fn a_combined_bill_does_not_guess_between_conflicting_plans() {
    let world = World::new();
    let (a, b, me) = (world.store("a"), world.store("b"), world.store("personal"));
    lot(&me, 0);
    me.write(
        json!({"op":"library.stock.observe", "item":"stud", "location":"bin-4",
        "unit":"each", "usable":1, "observed_at":now()-5}),
    );
    let ours = demand(&a, json!({"job-A":5}), stud())["demand"].clone();
    let with = |field: &str, value: Value| {
        let mut item = stud();
        item[field] = value;
        let theirs = demand(&b, json!({"job-A":3}), item)["demand"].clone();
        me.read(combined(json!([{"demand":ours}, {"demand":theirs}])))
    };
    for (field, value) in [("variant", "M5"), ("location", "bin-5"), ("unit", "pack")] {
        let bill = with(field, json!(value));
        let line = &bill["lines"]["stud"];
        assert_eq!(line["stock_issue"], "item_conflict", "{bill}");
        assert!(line["buy"].is_null() && line["missing"].is_null());
        // Different items have no common total. Each project keeps its own quantity.
        assert!(line["fitted"].is_null() && line["held_for_jobs"].is_null());
        for (n, (project, quantity)) in [(&a, 5), (&b, 3)].into_iter().enumerate() {
            assert_eq!(line["paths"][n]["project"], project.id);
            assert_eq!(line["paths"][n]["quantity"], quantity);
        }
        assert_eq!(bill["conflicts"]["stud"][1]["project"], b.id);
        assert_eq!(bill["incomplete"], true);
    }
    // A project that does not describe the item leaves its unit unknown.
    let theirs = demand(&b, json!({"job-A":3}), Value::Null)["demand"].clone();
    let bill = me.read(combined(json!([{"demand":ours}, {"demand":theirs}])));
    assert_eq!(bill["lines"]["stud"]["stock_issue"], "item_conflict");
    assert!(bill["lines"]["stud"]["fitted"].is_null());
    assert!(bill["conflicts"]["stud"][1]["item"].is_null());
    // Different offers leave the units known and the packs open.
    let mut offer = stud()["offer"].clone();
    offer["pack"] = json!(10);
    let bill = with("offer", offer);
    assert_eq!(bill["lines"]["stud"]["uncovered"], 7);
    assert!(bill["lines"]["stud"]["buy"].is_null());
    assert_eq!(bill["unpriced"], json!(["stud"]));
    assert_eq!(bill["conflicts"]["stud"].as_array().unwrap().len(), 2);
    // One offer serves a project that has none.
    let bill = with("offer", Value::Null);
    assert_eq!(bill["lines"]["stud"]["buy"], 8);
    assert_eq!(
        (&bill["conflicts"], &bill["incomplete"]),
        (&json!({}), &json!(false))
    );

    me.refuse(combined(json!([])), "no plans");
    me.refuse(
        combined(json!([{"demand":ours}, {"demand":ours}])),
        "duplicate_project",
    );
    for job in ["extra", "job-X"] {
        me.refuse(
            combined(json!([{"demand":ours, "jobs":[job]}])),
            "unknown_job",
        );
    }
    me.refuse(combined(json!([{"demand":ours, "jobs":[]}])), "no jobs");
}

#[test]
fn shared_stock_is_promised_once_and_a_lost_reply_keeps_its_hold() {
    let world = World::new();
    let (a, b, me) = (world.store("a"), world.store("b"), world.store("personal"));
    a.refuse(
        owner(
            json!({"op":"library.stock.observe", "item":"x", "location":"y", "unit":"piece",
            "usable":1, "observed_at":1}),
        ),
        "stock_authority_required",
    );
    let lot = lot(&me, 6);
    let first = reserve(&a, &lot, 4);
    let receipt = me.read(first.clone());
    assert_eq!(me.read(first.clone()), receipt);
    assert_eq!(stock(&me)["available"], 2);
    me.refuse(reserve(&b, &lot, 8), "insufficient_stock");
    let mut twice = reserve(&b, &lot, 1);
    twice["lines"] = json!([{"lot":lot, "quantity":2}, {"lot":lot, "quantity":2}]);
    me.refuse(twice, "duplicate lot");
    // Two processes compete for the last two pieces.
    let outcomes: Vec<bool> = std::thread::scope(|scope| {
        let tasks: Vec<_> = (0..4)
            .map(|_| {
                let request = reserve(&b, &lot, 2);
                let me = &me;
                scope.spawn(move || {
                    loop {
                        let out = me.send(&request);
                        if !String::from_utf8_lossy(&out.stderr).contains("store busy") {
                            break out.status.success();
                        }
                    }
                })
            })
            .collect();
        tasks.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(outcomes.iter().filter(|ok| **ok).count(), 1);
    assert_eq!(stock(&me)["available"], 0);

    a.write(json!({"op":"library.stock.retain", "receipt":receipt["receipt"]}));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let listed = me.read(json!({"op":"library.stock.status"}))["actions"].clone();
    a.write(json!({"op":"library.stock.retain", "receipt":listed[0]}));
    b.refuse(
        owner(json!({"op":"library.stock.retain", "receipt":receipt["receipt"]})),
        "wrong_holder",
    );
    let held = a.read(json!({"op":"library.stock.status"}));
    assert_eq!(held["received"][0]["status"], "held");
    assert_eq!(held["authority"], false);

    let settle = |expected: &str, outcome: Value| {
        let mut r =
            json!({"op":"library.stock.settle", "action":first["request_id"], "expected":expected});
        r.as_object_mut()
            .unwrap()
            .extend(outcome.as_object().unwrap().clone());
        r
    };
    me.write(settle("held", json!({"outcome":"uncertain"})));
    assert_eq!(stock(&me)["committed"], 6);
    me.refuse(
        owner(settle("held", json!({"outcome":"released"}))),
        "action_changed",
    );
    let used =
        json!({"outcome":"consumed", "consumed_at":now(), "used":[{"lot":lot, "quantity":3}]});
    let mut over = used.clone();
    over["used"][0]["quantity"] = json!(5);
    me.refuse(owner(settle("uncertain", over)), "exceeds");
    let done = me.write(settle("uncertain", used));
    assert_eq!(done["receipt"]["status"], "consumed");
    let after = stock(&me);
    assert_eq!(
        (&after["usable"], &after["available"]),
        (&json!(3), &json!(1))
    );
    a.write(json!({"op":"library.stock.retain", "receipt":done["receipt"]}));
    // An older receipt can arrive late. It cannot replace the newer state.
    a.write(json!({"op":"library.stock.retain", "receipt":receipt["receipt"]}));
    let held = a.read(json!({"op":"library.stock.status"}));
    assert_eq!(held["received"][0]["status"], "consumed");
}

#[test]
fn a_late_count_exposes_a_shortage_and_does_not_charge_consumption_twice() {
    let world = World::new();
    let (a, me) = (world.store("a"), world.store("personal"));
    let lot = lot(&me, 6);
    let hold = reserve(&a, &lot, 4);
    me.read(hold.clone());
    let observe = |count: u64, at: u64| json!({"op":"library.stock.observe", "lot":lot, "usable":count, "observed_at":at});
    me.refuse(owner(observe(9, now() - 1000)), "stale_observation");
    me.refuse(owner(observe(9, now() + 1000)), "future");
    std::thread::sleep(std::time::Duration::from_millis(2100));
    // The builder took four pieces before this count, but recorded it afterwards.
    let taken = now() - 1;
    me.write(observe(2, now()));
    assert_eq!(stock(&me)["shortage"], 2);
    me.refuse(reserve(&a, &lot, 1), "insufficient_stock");
    me.write(
        json!({"op":"library.stock.settle", "action":hold["request_id"], "expected":"held",
        "outcome":"consumed", "consumed_at":taken, "used":[{"lot":lot, "quantity":4}]}),
    );
    let after = stock(&me);
    assert_eq!(
        (&after["usable"], &after["shortage"]),
        (&json!(2), &json!(0))
    );
    assert_eq!(after["available"], 2);
}

/// Take a snapshot, retire the source and let the copy take over.
fn recover(copy: &Store) {
    copy.write(json!({"op":"library.stock.recover", "former_writer_retired":true}));
}

fn reconcile(holders: Value) -> Value {
    json!({"op":"library.stock.reconcile", "all_receipts_supplied":true, "holders":holders})
}

#[test]
fn a_restored_authority_promises_nothing_until_every_holder_is_reconciled() {
    for backup in [false, true] {
        let world = World::new();
        let (a, b) = (world.store("a"), world.store("b"));
        let me = world.store("personal");
        let lot = lot(&me, 6);
        let before = me.read(reserve(&a, &lot, 1));
        let copy = me.copy("copy", backup);
        // These actions follow the snapshot. Only the project keeps their receipts.
        let later = me.read(reserve(&a, &lot, 4));
        let spent = me.read(reserve(&a, &lot, 1));
        let spent = me.write(json!({"op":"library.stock.settle", "action":spent["receipt"]["action"],
            "expected":"held", "outcome":"consumed", "consumed_at":now(), "used":[{"lot":lot, "quantity":1}]}));
        copy.refuse(reserve(&a, &lot, 1), "stock_uncertain");
        copy.refuse(
            owner(json!({"op":"library.stock.recover", "former_writer_retired":false})),
            "former writer",
        );
        recover(&copy);
        copy.refuse(
            owner(
                json!({"op":"library.stock.observe", "lot":lot, "usable":6, "observed_at":now()-5}),
            ),
            "stale_observation",
        );
        copy.write(
            json!({"op":"library.stock.observe", "lot":lot, "usable":5, "observed_at":now()}),
        );
        assert_eq!(stock(&copy)["available"], 0);
        copy.refuse(reserve(&b, &lot, 5), "reconciliation_required");
        let lookup = |receipt: &Value| {
            copy.read(json!({"op":"library.receipt", "request_id":receipt["receipt"]["action"]}))
        };
        let absent = lookup(&later);
        assert_eq!(
            (&absent["recorded"], &absent["conclusive"]),
            (&json!(false), &json!(false))
        );

        copy.refuse(owner(reconcile(json!({b.id.clone():[]}))), "holder_missing");
        let receipts =
            json!({a.id.clone():[before["receipt"], later["receipt"], spent["receipt"]]});
        let mut unsure = reconcile(receipts.clone());
        unsure["all_receipts_supplied"] = json!(false);
        copy.refuse(owner(unsure), "all receipts");
        let done = copy.write(reconcile(receipts));
        assert_eq!(done["added"].as_array().unwrap().len(), 2);
        for (receipt, status) in [(&later, "uncertain"), (&spent, "consumed")] {
            let found = lookup(receipt);
            assert_eq!(
                (&found["recorded"], &found["conclusive"]),
                (&json!(true), &json!(true))
            );
            assert_eq!(found["receipt"]["receipt"]["status"], status);
        }
        let unknown = copy.read(json!({"op":"library.receipt", "request_id":"never sent"}));
        assert_eq!(
            (&unknown["recorded"], &unknown["conclusive"]),
            (&json!(false), &json!(true))
        );
        // The new count can fall in the second of the last consumption. It is then
        // charged again, which hides one piece and never promises one twice.
        copy.write(
            json!({"op":"library.stock.observe", "lot":lot, "usable":6, "observed_at":now()}),
        );
        copy.refuse(reserve(&b, &lot, 2), "insufficient_stock");
        assert_eq!(stock(&copy)["committed"], 5);
        copy.refuse(owner(reconcile(json!({}))), "already reconciled");
        // A receipt that surfaces later still restores its hold and exposes the shortage.
        let lost = me.read(json!({"op":"library.stock.status"}))["actions"][0].clone();
        copy.refuse(
            owner(json!({"op":"library.stock.reinstate", "receipt":lost})),
            "action_exists",
        );
    }
}

#[test]
fn a_recreated_lot_cannot_split_the_stock_of_one_location() {
    let world = World::new();
    let (a, b, me) = (world.store("a"), world.store("b"), world.store("personal"));
    me.write(json!({"op":"library.stock.open"}));
    let copy = me.copy("copy", false);
    let new_lot = json!({"op":"library.stock.observe", "item":"M4 stud", "location":"drawer",
        "unit":"piece", "usable":6, "observed_at":now()});
    let original = me.write(new_lot.clone())["lot"].clone();
    let held = me.read(reserve(&a, &original, 6));
    recover(&copy);
    let mut recount = new_lot;
    recount["observed_at"] = json!(now());
    let mut wrong_unit = held["receipt"].clone();
    wrong_unit["lines"][0]["unit"] = json!("pack");
    let recreated = copy.write(recount)["lot"].clone();
    copy.refuse(
        owner(json!({"op":"library.stock.reinstate", "receipt":wrong_unit})),
        "lot_conflict",
    );
    copy.write(json!({"op":"library.stock.reinstate", "receipt":held["receipt"]}));
    copy.write(reconcile(json!({a.id.clone():[held["receipt"]]})));
    copy.refuse(
        owner(
            json!({"op":"library.stock.observe", "lot":original, "usable":6, "observed_at":now()}),
        ),
        "unknown_lot",
    );
    let state = copy.read(json!({"op":"library.stock.status"}));
    assert_eq!(state["lots"].as_array().unwrap().len(), 1);
    assert_eq!(
        (&state["lots"][0]["lot"], &state["lots"][0]["committed"]),
        (&recreated, &json!(6))
    );
    copy.refuse(reserve(&b, &recreated, 1), "insufficient_stock");
}

#[test]
fn older_snapshots_cannot_start_a_second_stock_authority() {
    let world = World::new();
    let (a, me) = (world.store("a"), world.store("personal"));
    // The recovery module marks a restore even if the library was never used.
    let again = me.copy("again", true);
    me.read(json!({"op":"library.status"}));
    let copy = me.copy("copy", false);
    let lot = lot(&me, 6);
    let first = me.read(reserve(&a, &lot, 2));
    copy.refuse(owner(json!({"op":"library.stock.open"})), "stock_uncertain");
    recover(&copy);
    copy.write(reconcile(json!({a.id.clone():[first["receipt"]]})));
    copy.write(json!({"op":"library.stock.observe", "lot":lot, "usable":6, "observed_at":now()}));
    let second = copy.read(reserve(&a, &lot, 3));
    // The same old snapshot replaces the first replacement.
    recover(&again);
    again.write(reconcile(
        json!({a.id.clone():[first["receipt"], second["receipt"]]}),
    ));
    let state = again.read(json!({"op":"library.stock.status"}));
    assert_eq!(state["generation"], 3);
    again.write(json!({"op":"library.stock.observe", "lot":lot, "usable":6, "observed_at":now()}));
    assert_eq!(stock(&again)["available"], 1);
}

#[test]
fn onward_permission_follows_the_grant_order_of_the_source() {
    let world = World::new();
    let (a, b, c) = (world.store("a"), world.store("b"), world.store("c"));
    let method = a.save("RESTRICTED-MARKER", json!({"roles":["cable"]}));
    let export =
        owner(json!({"op":"library.export", "destination":b.id, "revision":method["revision"]}));
    a.grant(&b, &method["entry"], "transfer", true);
    let open = a.read(export.clone())["package"].clone();
    a.grant(&b, &method["entry"], "transfer", false);
    let closed = a.export(&b, &method["revision"]);
    // A retry must not hand out the wider permission again.
    a.refuse(export, "not_permitted");
    b.grant(&c, &json!("*"), "transfer", false);
    let relay =
        || owner(json!({"op":"library.export", "destination":c.id, "revision":method["revision"]}));
    for package in [&closed, &open] {
        b.write(json!({"op":"library.import", "package":package}));
        b.refuse(relay(), "not_permitted");
    }
    a.grant(&b, &method["entry"], "transfer", true);
    a.send_to(&b, &method["revision"]);
    b.read(relay());
    assert_eq!(
        a.read(json!({"op":"library.status"}))["grants"][0]["active"],
        true
    );
}

#[test]
fn a_copied_store_shares_nothing_until_the_owner_grants_again() {
    for backup in [false, true] {
        let world = World::new();
        let (a, b) = (world.store("a"), world.store("b"));
        let open = a.save("shared", json!({"roles":["cable"]}));
        let private = a.save("RESTRICTED-MARKER", json!({"roles":["cable"]}));
        for access in ["search", "transfer"] {
            a.grant(&b, &json!("*"), access, false);
            a.write(
                json!({"op":"library.grant", "destination":b.id, "entry":private["entry"],
                "access":access, "allow":false}),
            );
        }
        let sent =
            owner(json!({"op":"library.export", "destination":b.id, "revision":open["revision"]}));
        a.read(sent.clone());
        let copy = a.copy("copy", backup);
        let discover =
            || copy.read(json!({"op":"library.discover", "destination":b.id}))["results"].clone();
        assert_eq!(discover(), json!([]));
        copy.refuse(sent, "not_permitted");
        let status = copy.read(json!({"op":"library.status"}));
        let grants = status["grants"].as_array().unwrap();
        assert!(
            grants.iter().all(|g| g["active"] == (g["allow"] == false)),
            "{grants:?}"
        );
        copy.grant(&b, &json!("*"), "search", false);
        copy.grant(&b, &json!("*"), "transfer", false);
        // An explicit refusal survives the copy.
        assert_eq!(discover().as_array().unwrap().len(), 1);
        copy.refuse(
            owner(
                json!({"op":"library.export", "destination":b.id, "revision":private["revision"]}),
            ),
            "not_permitted",
        );
        copy.export(&b, &open["revision"]);
        let lookup = json!({"op":"library.receipt", "request_id":"lost"});
        assert_eq!(copy.read(lookup.clone())["conclusive"], false);
        assert_eq!(a.read(lookup)["conclusive"], true);
    }
}
