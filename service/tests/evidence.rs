use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};
use tempfile::{TempDir, tempdir};

struct Store(TempDir);

fn ok(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["protocol"], 1);
    assert!(result["project"].is_string());
    result
}

impl Store {
    fn new() -> Self {
        let store = Self(tempdir().unwrap());
        ok(store.run(&["create", "store"], ""));
        fs::create_dir_all(store.0.path().join("tree/evidence/test")).unwrap();
        fs::write(store.0.path().join("tree/unit.txt"), "build").unwrap();
        store.write("source.txt", "Use the interface trace.");
        store
    }

    fn write(&self, name: &str, data: &str) {
        fs::write(self.0.path().join("tree/evidence/test").join(name), data).unwrap();
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(
            std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
        )
        .current_dir(self.0.path())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn save(&self, name: &str, method: &Value, runs: Value) -> Value {
        self.write("method.json", &method.to_string());
        self.write("observations.json", &runs.to_string());
        ok(self.run(
            &[
                "open",
                "store",
                "capture",
                name,
                "tree",
                "--request-id",
                name,
            ],
            "",
        ))["checkpoint"]
            .clone()
    }

    fn request(&self, request: Value) -> Output {
        self.run(&["api", "store"], &request.to_string())
    }

    fn api(&self, request: Value) -> Value {
        ok(self.request(request))
    }

    fn owner(&self, mut request: Value) -> Value {
        let revision = self.api(json!({"op":"status"}))["revision"].clone();
        request["expected_revision"] = revision.clone();
        request["request_id"] = json!(format!("owner-{revision}"));
        request["reason"] = json!("Check this trial.");
        self.api(request)
    }

    fn assess(&self, checkpoint: &Value) -> Value {
        self.api(json!({"op":"evidence.assess","checkpoint":checkpoint,"claim":"test"}))
    }
}

fn method() -> Value {
    json!({
        "schema":"etra.method/1","scope":"delay","subject":"unit.txt","specimen":"unit A","inputs":[],
        "modes":["start"],"repeats":1,"conditions":"20 C",
        "tool":"timer@1","environment":"bench@1","settings":"1 ms",
        "controls":[{"signal":"trigger","point":"input","unit":"count","lower":1}],
        "criteria":[{"signal":"time","point":"input","unit":"ms","upper":120,"prediction":[80,90]}]
    })
}

fn reading(signal: &str, unit: &str, min: i64, max: i64) -> Value {
    json!({"signal":signal, "point":"input","unit":unit,"bounds":[min,max]})
}

fn run(trial: &str, readings: Value) -> Value {
    json!({
        "trial":trial,"specimen":"unit A","at":"2026-12-30T12:00Z",
        "mode":"start","conditions":"20 C","status":"completed",
        "tool":"timer@1","environment":"bench@1","settings":"1 ms",
        "inputs":[{"path":"unit.txt","sha256":format!("{:x}",Sha256::digest("build"))}],
        "unobserved":[],"readings":readings
    })
}

fn timing(trial: &str, min: i64, max: i64) -> Value {
    run(
        trial,
        json!([
            reading("trigger", "count", 1, 1),
            reading("time", "ms", min, max)
        ]),
    )
}

#[test]
fn comparison_separates_applicability_model_and_limit_and_retains_disputes() {
    let store = Store::new();
    let mut runs = vec![
        timing("delay", 105, 111),
        timing("boundary", 119, 121),
        timing("failure", 130, 140),
    ];
    for (field, value) in [
        ("tool", json!("timer@2")),
        ("status", json!("unconverged")),
        ("unobserved", json!(["defaults"])),
        ("inputs", json!([])),
    ] {
        let mut sample = timing(field, 80, 90);
        sample[field] = value;
        runs.push(sample);
    }
    let cp = store.save("trial", &method(), json!(runs));
    let report = store.assess(&cp);
    let assessment = &report["baseline"]["observations"];
    let samples = assessment["runs"].as_array().unwrap();
    assert_eq!(samples[0]["applicability"], "applicable");
    assert_eq!(samples[0]["agreement"], "contradicted");
    assert_eq!(samples[0]["criterion"], "met");
    assert_eq!(samples[1]["criterion"], "inconclusive");
    assert_eq!(samples[2]["criterion"], "violated");
    assert_eq!(assessment["criterion"], "violated");
    assert_eq!(assessment["conflict"], true);
    for sample in &samples[3..] {
        assert_ne!(sample["applicability"], "applicable");
        assert_eq!(sample["criterion"], "inconclusive");
        assert!(!sample["gaps"].as_array().unwrap().is_empty());
    }
    assert_eq!(report["physical_credit"], false);
    assert_eq!(report["qualification"]["qualified"], false);
}

#[test]
fn relative_shift_survives_a_challenge_and_never_proves_absolute_accuracy() {
    let store = Store::new();
    let mut rule = method();
    rule["scope"] = json!("paired shift");
    rule["criteria"] = json!([{"signal":"heated","point":"input","unit":"ppm","upper":8,
                                "subtract":{"signal":"pair","point":"input"}}]);
    let pairs: Vec<_> = [(7, 0), (10, 3)]
        .into_iter()
        .map(|(a, b)| {
            run(
                &format!("run-{a}"),
                json!([
                    reading("trigger", "count", 1, 1),
                    reading("heated", "ppm", a, a),
                    reading("pair", "ppm", b, b)
                ]),
            )
        })
        .collect();
    let cp = store.save("heater", &rule, json!(pairs));
    let alias = store.save("same-bytes", &rule, json!(pairs));
    store.write("source.txt", "Timing check.");
    let other = store.save("other", &method(), json!([timing("slow", 105, 111)]));
    store.owner(json!({"op":"select","checkpoint":cp}));
    let status = store.api(json!({"op":"status"}));
    assert_eq!(status["evidence"]["claims"], json!(["test"]));
    store.owner(json!({"op":"observe","checkpoint":other,"text":"Unrelated."}));
    let before = store.assess(&cp);
    assert_eq!(before["concerns"], json!([]));
    assert_eq!(
        status["evidence"]["method_sha256"]["test"],
        before["baseline"]["artifact"]["sha256"]
    );
    let pending =
        store.owner(json!({"op":"observe","checkpoint":cp,"text":"The pair was heated too."}));
    let challenged = store.assess(&cp);
    assert_eq!(challenged["reliance"], "challenged");
    assert_eq!(challenged["concerns"][0]["id"], pending["id"]);
    assert_eq!(before["baseline"], challenged["baseline"]);
    let packet = store.api(json!({"op":"evidence.packet","claim":"test","checkpoint":alias}));
    assert_eq!(packet["concerns"][0]["id"], pending["id"]);
    assert!(!packet.to_string().contains("The pair was heated too."));
    assert_eq!(
        packet["retained_inputs"]["unit.txt"],
        pairs[0]["inputs"][0]["sha256"]
    );
    for run in challenged["baseline"]["observations"]["runs"]
        .as_array()
        .unwrap()
    {
        assert_eq!(run["criteria"][0]["bounds"], json!([7, 7]));
        assert_eq!(run["criteria"][0]["relative"], true);
    }
    store.owner(json!({"op":"resolve","observation":pending["id"],"text":"Keep only the relative comparison."}));
    store.owner(json!({"op":"select","checkpoint":other}));
    assert_eq!(store.assess(&cp)["reliance"], "stale");
    store.owner(json!({"op":"observe","text":"Bench calibration under review."}));
    assert_eq!(store.assess(&cp)["concerns"].as_array().unwrap().len(), 1);
}

#[test]
fn dry_controls_do_not_pass_and_neither_method_change_can_approve_itself() {
    let store = Store::new();
    let mut original = method();
    original["scope"] = json!("visible water only");
    original["repeats"] = json!(3);
    original["controls"] = json!([{"signal":"exposed","point":"input","unit":"count","lower":1}]);
    original["criteria"] = json!([
        {"signal":"inlet","point":"input","unit":"count","upper":0},
        {"signal":"flood","point":"input","unit":"count","upper":0}
    ]);
    let series = |wet, flooded| {
        (1..=3)
            .map(|id| {
                let mut sample = run(
                    &format!("cycle-{id}"),
                    json!([
                        reading("inlet", "count", 0, 0),
                        reading("exposed", "count", wet, wet),
                        reading("flood", "count", flooded, flooded)
                    ]),
                );
                sample["at"] = json!(format!("2026-12-30T12:0{id}Z"));
                sample
            })
            .collect::<Vec<_>>()
    };
    let good = series(1, 0);
    store.write("reference.json", &json!(good).to_string());
    store.write("counterexample.json", &json!(series(1, 1)).to_string());
    let cp = store.save("both-dry", &original, json!(series(0, 0)));
    let packet = store.api(json!({"op":"evidence.packet","claim":"test","checkpoint":cp}));
    assert_eq!(packet["source"], "Use the interface trace.");
    assert!(packet.get("baseline").is_none());
    assert!(!packet.to_string().contains("visible water only"));
    assert_eq!(packet["raw"]["observations"], json!(series(0, 0)));
    let mut proposal = original.clone();
    proposal["controls"] = json!([]);
    // The proposal's own observations would fail. Replay must use the original bytes.
    let weak = store.save("looser", &proposal, json!(series(1, 1)));
    assert_eq!(
        store.assess(&weak)["baseline"]["observations"]["criterion"],
        "violated"
    );
    let compare = |new: &Value| {
        store.api(json!({"op":"evidence.compare","claim":"test","checkpoint":cp,"proposed":new}))
    };
    let result = compare(&weak);
    assert_eq!(
        result["baseline"]["observations"]["criterion"],
        "inconclusive"
    );
    assert_eq!(result["proposed"]["observations"]["criterion"], "met");
    assert_eq!(result["changes"], json!(["controls"]));
    assert_eq!(result["baseline"]["reference"]["criterion"], "met");
    assert_eq!(
        result["proposed"]["counterexample"]["criterion"],
        "violated"
    );
    assert_eq!(result["qualification"]["qualified"], false);
    assert_eq!(result["raw"], packet["raw"]);
    assert_eq!(
        result["raw"]["observations"][0]["readings"][1]["bounds"],
        json!([0, 0])
    );
    proposal["controls"] = json!([original["controls"][0],{"signal":"humidity","point":"input","unit":"pct","upper":80}]);
    let strict = store.save("stricter", &proposal, json!(good));
    let second = compare(&strict);
    assert_eq!(second["proposed"]["reference"]["criterion"], "inconclusive");
    assert_eq!(second["qualification"]["qualified"], false);
    assert_eq!(store.assess(&cp)["baseline"], result["baseline"]);
    assert_eq!(store.api(json!({"op":"status"}))["decisions"], json!([]));
    for action in [
        json!({"op":"evidence.adopt","checkpoint":cp,"claim":"test","reviewer":"successor"}),
        json!({"op":"evidence.assess","checkpoint":cp,"claim":"test","verdict":"met"}),
        json!({"op":"evidence.compare","checkpoint":cp,"claim":"test","proposed":weak,"independent":true}),
        json!({"op":"evidence.assess","checkpoint":cp,"claim":"../outside"}),
    ] {
        assert!(!store.request(action).status.success());
    }
}

#[test]
fn actual_interface_values_and_sampled_modes_matter_even_with_matching_labels() {
    let store = Store::new();
    let mut rule = method();
    rule["scope"] = json!("commanded impulse");
    rule["criteria"] =
        json!([{"signal":"impulse","point":"input","unit":"mN.s","lower":4448,"upper":4449}]);
    let sample = |value| {
        run(
            "impulse",
            json!([
                reading("trigger", "count", 1, 1),
                reading("impulse", "mN.s", value, value)
            ]),
        )
    };
    for (name, value, expected) in [
        ("unconverted", 1000, "violated"),
        ("converted", 4448, "met"),
    ] {
        let cp = store.save(name, &rule, json!([sample(value)]));
        assert_eq!(
            store.assess(&cp)["baseline"]["observations"]["criterion"],
            expected
        );
    }
    rule["scope"] = json!("initialization execution trace");
    rule["modes"] = json!(["start", "after-transition"]);
    rule["criteria"] = json!([
        {"mode":"start","signal":"calls","point":"input","unit":"count","lower":1},
        {"mode":"after-transition","signal":"calls","point":"input","unit":"count","upper":0}
    ]);
    let start = run(
        "trace",
        json!([
            reading("trigger", "count", 1, 1),
            reading("calls", "count", 1, 1)
        ]),
    );
    let missing = store.save("missing", &rule, json!([start]));
    let result = store.assess(&missing);
    assert_eq!(
        result["baseline"]["observations"]["modes"]["after-transition"]["criterion"],
        "unchecked"
    );
    assert_ne!(result["baseline"]["observations"]["criterion"], "met");
    let mut after = start.clone();
    after["mode"] = json!("after-transition");
    after["readings"][1]["bounds"] = json!([0, 0]);
    let complete = store.save("complete", &rule, json!([start, after]));
    assert_eq!(
        store.assess(&complete)["baseline"]["observations"]["criterion"],
        "met"
    );
    after["readings"][1]["bounds"] = json!([1, 1]);
    let faulty = store.save("continues", &rule, json!([start, after]));
    assert_eq!(
        store.assess(&faulty)["baseline"]["observations"]["criterion"],
        "violated"
    );
}

#[test]
fn duplicate_samples_changed_points_and_corrupt_bytes_cannot_fill_gaps() {
    let store = Store::new();
    let mut rule = method();
    rule["repeats"] = json!(2);
    let sample = timing("same", 90, 90);
    let runs = json!([sample, sample]);
    store.write("reference.json", &json!([sample]).to_string());
    let cp = store.save("trial", &rule, runs.clone());
    let result = store.assess(&cp);
    assert_eq!(
        result["baseline"]["observations"]["criterion"],
        "inconclusive"
    );
    assert_eq!(
        result["qualification"]["independence"]["evidence"],
        "duplicate"
    );
    rule["criteria"][0]["point"] = json!("upstream");
    store.write("source.txt", "Check before the fixture.");
    let changed = store.save("upstream", &rule, runs);
    store.owner(json!({"op":"observe","checkpoint":changed,"text":"Unverified change."}));
    let comparison = store
        .api(json!({"op":"evidence.compare","checkpoint":cp,"claim":"test","proposed":changed}));
    assert_ne!(
        comparison["proposed"]["observations"]["runs"][0]["applicability"],
        "applicable"
    );
    assert_eq!(comparison["changes"], json!(["criteria", "source"]));
    assert!(
        comparison["qualification"]["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("proposed method challenged"))
    );
    let path = store
        .0
        .path()
        .join("store/objects/sha256")
        .join(format!("{:x}", Sha256::digest("build")));
    fs::remove_file(&path).unwrap();
    fs::write(&path, "bogus").unwrap();
    let output = store.request(json!({"op":"evidence.assess","claim":"test","checkpoint":cp}));
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("digest"));
}

#[test]
fn raw_files_cannot_supply_a_verdict_or_remove_a_required_mode() {
    let store = Store::new();
    let mut invalid = method();
    invalid["modes"] = json!(["start", "run"]);
    invalid["criteria"][0]["mode"] = json!("start");
    let sample = timing("synthetic", 80, 90);
    let cp = store.save("missing-rule", &invalid, json!([sample]));
    let assess =
        |cp: &Value| store.request(json!({"op":"evidence.assess","claim":"test","checkpoint":cp}));
    assert!(!assess(&cp).status.success());
    let mut forged = sample.clone();
    forged["verdict"] = json!("approved");
    let cp = store.save("worker-verdict", &method(), json!([forged]));
    assert!(!assess(&cp).status.success());
    let mut unpinned = sample.clone();
    unpinned["inputs"][0]["sha256"] = json!("invented");
    let cp = store.save("unpinned", &method(), json!([unpinned]));
    let report = store.assess(&cp);
    assert_eq!(
        report["baseline"]["observations"]["criterion"],
        "inconclusive"
    );
    assert_eq!(
        report["baseline"]["observations"]["runs"][0]["criteria"][0]["criterion"],
        "unchecked"
    );
}

fn has_reason(report: &Value, reason: &str) -> bool {
    report["qualification"]["reasons"]
        .as_array()
        .unwrap()
        .contains(&json!(reason))
}

#[test]
fn one_failed_rule_cannot_hide_a_weakened_rule_or_a_refitted_prediction() {
    let store = Store::new();
    let mut rule = method();
    rule["criteria"] = json!([
        {"signal":"inlet","point":"input","unit":"count","upper":0},
        {"signal":"flood","point":"input","unit":"count","upper":0,"prediction":[0,0]}
    ]);
    let sample = |trial, inlet, flood| {
        run(
            trial,
            json!([
                reading("trigger", "count", 1, 1),
                reading("inlet", "count", inlet, inlet),
                reading("flood", "count", flood, flood)
            ]),
        )
    };
    store.write("reference.json", &json!([sample("good", 0, 0)]).to_string());
    let mut invalid = sample("unobserved", 1, 1001);
    invalid["unobserved"] = json!(["settings"]);
    store.write(
        "counterexample.json",
        &json!([sample("both", 1, 5), invalid]).to_string(),
    );
    let raw = json!([sample("flood", 0, 5)]);
    let a = store.save("original", &rule, raw.clone());
    rule["scope"] = json!("screen");
    rule["criteria"][1]["upper"] = json!(1000);
    rule["criteria"][1]["prediction"] = json!([0, 1000]);
    let b = store.save("weaker", &rule, raw);
    let result =
        store.api(json!({"op":"evidence.compare","checkpoint":a,"proposed":b,"claim":"test"}));
    assert_eq!(result["baseline"]["observations"]["criterion"], "violated");
    assert_eq!(result["proposed"]["observations"]["criterion"], "met");
    assert_eq!(
        result["proposed"]["counterexample"]["criterion"],
        "violated"
    );
    assert!(has_reason(&result, "method or source changed"));
    assert!(has_reason(&result, "prediction changed"));
    assert_eq!(result["baseline"]["counterexample_gaps"], json!({}));
    assert_eq!(
        result["proposed"]["counterexample_gaps"],
        json!({"start":[1]})
    );
}

#[test]
fn related_concerns_follow_claim_artifacts_without_changing_owner_scope_or_revealing_notes() {
    let store = Store::new();
    let raw = json!([timing("first", 80, 90)]);
    let a = store.save("original", &method(), raw.clone());
    store.owner(json!({"op":"select","checkpoint":a}));
    let observation =
        store.owner(json!({"op":"observe","checkpoint":a,"text":"Timer was uncalibrated."}));
    fs::write(store.0.path().join("tree/README"), "unrelated edit").unwrap();
    let b = store.save("edited", &method(), raw.clone());
    store.owner(json!({"op":"select","checkpoint":b}));
    let status = store.api(json!({"op":"status"}));
    assert_eq!(status["evidence"]["challenged"], true);
    assert_eq!(
        status["evidence"]["related_concerns"][0]["id"],
        observation["id"]
    );
    let packet = store.api(json!({"op":"evidence.packet","checkpoint":b,"claim":"test"}));
    assert_eq!(packet["concerns"], json!([]));
    assert_eq!(
        packet["related_concerns"],
        json!([{"id":observation["id"],"pending":true}])
    );
    assert!(!packet.to_string().contains("uncalibrated"));
    let report = store.assess(&b);
    assert_eq!(report["reliance"], "challenged");
    assert_eq!(report["related_concerns"][0]["id"], observation["id"]);
    assert!(has_reason(&report, "related concern"));
    store.owner(json!({"op":"check","checkpoint":b,"purpose":"source-review"}));

    let mut change = method();
    change["scope"] = json!("revised");
    let other = json!([timing("second", 10, 20)]);
    for (name, source, m, samples) in [
        ("raw", "new", &change, &raw),
        ("method", "new", &method(), &other),
        ("source", "Use the interface trace.", &change, &other),
    ] {
        store.write("source.txt", source);
        let cp = store.save(name, m, samples.clone());
        assert_eq!(
            store.assess(&cp)["related_concerns"][0]["id"],
            observation["id"],
            "{name}"
        );
    }
    let dir = store.0.path().join("tree/evidence");
    fs::rename(dir.join("test"), dir.join("elsewhere")).unwrap();
    fs::create_dir(dir.join("test")).unwrap();
    store.write("source.txt", "new");
    let unrelated = store.save("unrelated", &change, other);
    let report = store.assess(&unrelated);
    assert_eq!(report["related_concerns"], json!([]));
    assert!(
        !report
            .to_string()
            .contains(observation["id"].as_str().unwrap())
    );
    store.owner(json!({"op":"resolve","observation":observation["id"],"text":"Recalibrated."}));
    assert_eq!(store.assess(&b)["related_concerns"], json!([]));
    assert_eq!(
        store.api(json!({"op":"status"}))["evidence"]["challenged"],
        false
    );
}

#[test]
fn dropped_modes_stay_visible_and_counterexamples_only_cover_their_own_modes() {
    let store = Store::new();
    let mut two_modes = method();
    two_modes["modes"] = json!(["start", "Start"]);
    let mut failed = timing("late", 900, 900);
    failed["mode"] = json!("Start");
    let raw = json!([timing("ok", 80, 90), failed]);
    store.write("counterexample.json", &json!([failed]).to_string());
    let a = store.save("both", &two_modes, raw.clone());
    let b = store.save("one", &method(), raw);
    let result =
        store.api(json!({"op":"evidence.compare","checkpoint":a,"proposed":b,"claim":"test"}));
    let after = &result["proposed"]["observations"];
    assert_eq!(after["runs"][1]["gaps"], json!(["mode"]));
    assert_eq!(after["runs"][1]["applicability"], "outside");
    assert_eq!(after["outside_runs"], 1);
    assert_eq!(result["baseline"]["observations"]["outside_runs"], 0);
    assert_eq!(
        result["baseline"]["counterexample_gaps"],
        json!({"start":[0]})
    );
    assert!(has_reason(&result, "runs outside declared modes"));
}

#[test]
fn a_damaged_selected_manifest_leaves_owner_status_available() {
    let store = Store::new();
    let cp = store.save("damaged", &method(), json!([]));
    let intact = store.save("intact", &method(), json!([timing("good", 80, 90)]));
    store.owner(json!({"op":"select","checkpoint":cp}));
    store.owner(json!({"op":"observe","checkpoint":cp,"text":"Unverified source."}));
    let db = rusqlite::Connection::open(store.0.path().join("store/project.sqlite")).unwrap();
    db.execute("UPDATE manifest SET entries=x'00' WHERE digest=(SELECT manifest FROM draft WHERE checkpoint=?)", [cp.as_str().unwrap()]).unwrap();
    drop(db);
    let status = store.api(json!({"op":"status"}));
    assert_eq!(status["intent"], cp);
    assert_eq!(status["evidence"]["verification"], "unavailable");
    assert_eq!(status["evidence"]["error"], "manifest integrity failure");
    assert!(status["evidence"]["claims"].is_null());
    assert_eq!(status["evidence"]["physical_credit"], false);
    let assessment = store.assess(&intact);
    assert_eq!(assessment["related_concerns_incomplete"], true);
    assert!(has_reason(&assessment, "related concerns unavailable"));
    assert!(!assessment.to_string().contains("Unverified source."));
}

#[test]
fn unknown_context_and_bad_dates_do_not_support_a_result() {
    let store = Store::new();
    let mut unknown = timing("unknown", 80, 90);
    let mut rule = method();
    for field in ["conditions", "tool", "settings", "specimen", "environment"] {
        rule[field] = json!(" unknown ");
        unknown[field] = rule[field].clone();
    }
    unknown["at"] = json!("unknown");
    let cp = store.save("unknown", &rule, json!([unknown]));
    let report = store.assess(&cp);
    let sample = &report["baseline"]["observations"]["runs"][0];
    assert_eq!(sample["criterion"], "inconclusive");
    assert_eq!(sample["gaps"].as_array().unwrap().len(), 6);
    let mut bad = timing("invalid", 80, 90);
    bad["at"] = json!("2026-02-29T12:00Z");
    let cp = store.save("date", &method(), json!([bad]));
    assert_eq!(
        store.assess(&cp)["baseline"]["observations"]["runs"][0]["gaps"],
        json!(["time"])
    );
}

#[test]
fn relabelled_copies_are_one_trial() {
    let store = Store::new();
    let mut repeated = method();
    repeated["repeats"] = json!(2);
    let cp = store.save(
        "copies",
        &repeated,
        json!([timing("A", 80, 90), timing("B", 80, 90)]),
    );
    let report = store.assess(&cp);
    assert_eq!(
        report["baseline"]["observations"]["criterion"],
        "inconclusive"
    );
    assert_eq!(
        report["baseline"]["observations"]["modes"]["start"]["distinct_met_trials"],
        1
    );
    assert!(has_reason(&report, "duplicate evidence"));
    // A second reading in the original trial cannot make a renamed copy a new trial.
    let mut samples = vec![
        timing("A", 80, 90),
        timing("A", 81, 91),
        timing("B", 80, 90),
    ];
    for name in ["copies-and-samples", "reordered"] {
        let cp = store.save(name, &repeated, json!(samples));
        let report = store.assess(&cp);
        assert_eq!(
            report["baseline"]["observations"]["criterion"],
            "inconclusive"
        );
        samples.reverse();
    }
}
