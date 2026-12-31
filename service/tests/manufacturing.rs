use etrad::{Project, engineering};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

// Five synthetic boards, a common check and a separate pinned trial per serial.
fn sensors(tree: &Path) -> Value {
    fs::create_dir(tree).unwrap();
    fs::write(
        tree.join("trace.csv"),
        include_bytes!("../examples/engineering/timing/trace.csv"),
    )
    .unwrap();
    let mut model: Value =
        serde_json::from_str(include_str!("../examples/engineering/timing/etra.json")).unwrap();
    let trial = model["observations"]["trial"].take();
    let reading = model["quantities"]["reading"].take();
    model["quantities"]
        .as_object_mut()
        .unwrap()
        .remove("reading");
    model["quantities"]["forecast"]["subject"] = json!("receiver");
    model["checks"]["delay"]["op"] = json!("all");
    model["checks"]["delay"]["select"] = json!({"roles":["timed-input"]});
    model["definitions"]["heater"] = json!({"parts":{"standard":1}});
    model["definitions"]["sensor"] = json!({"parts":{"ic":1}});
    model["definitions"]["wire"] = json!({"parts":{"lead":1}});
    for item in ["standard", "alternate", "ic", "lead"] {
        model["items"][item] = json!({"unit":"each","location":"lab","offer":{
            "date":"2026-12-01","pack":1,"price":"1.00","currency":"EUR","tax":"included"}});
    }
    for key in ["occurrences", "installations", "observations"] {
        model[key] = json!({});
    }
    let mut units = json!({});
    let mut heaters = vec![];
    for i in 1..=5 {
        let board = format!("board{i}");
        let serial = format!("SN{i}");
        units[&serial] = json!(board);
        model["occurrences"][&board] = json!({"definition":"receiver"});
        for n in 1..=21 {
            let position = format!("{board}.P{n}");
            let definition = match n {
                1 | 2 => {
                    heaters.push(position.clone());
                    "heater"
                }
                3..=14 => "sensor",
                _ => "wire",
            };
            model["occurrences"][position] = json!({"definition":definition,"parent":board});
        }
        let installation = format!("install{i}");
        model["installations"][&installation] =
            json!({"unit":serial,"occurrence":board,"configuration":"r1","at":"2026-12-01T10:00Z"});
        let quantity = format!("reading{i}");
        model["quantities"][&quantity] = reading.clone();
        model["quantities"][&quantity]["subject"] = json!(board);
        let observation = &mut model["observations"][format!("trial{i}")];
        *observation = trial.clone();
        observation["quantity"] = json!(quantity);
        observation["subjects"] =
            json!({board:{"installation":installation,"unit":serial,"configuration":"r1"}});
    }
    model["checks"]["delay"]["uses"] = json!(heaters);
    model["occurrences"]["optional"] =
        json!({"definition":"heater","parent":"board5","usage":"alternative"});
    let report = engineering::evaluate(&json!({"document":model,"files":trial["files"]})).unwrap();
    for observation in model["observations"].as_object_mut().unwrap().values_mut() {
        for (board, subject) in observation["subjects"].as_object_mut().unwrap() {
            subject["design_sha256"] = report["occurrences"][board]["design_sha256"].clone();
        }
    }
    let mut joint = model["observations"]["trial1"].clone();
    for i in 2..=5 {
        let board = format!("board{i}");
        joint["subjects"][&board] =
            model["observations"][format!("trial{i}")]["subjects"][&board].clone();
    }
    model["observations"]["joint"] = joint;
    fs::write(tree.join("etra.json"), model.to_string()).unwrap();
    units
}

#[test]
fn bulk_confirmation_preserves_the_plan_and_localizes_the_heater_substitution() {
    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let store = root.join("store");
    let tree = root.join("board");
    let units = sensors(&tree);
    Project::create(&store).unwrap();
    let mut project = Project::open(&store).unwrap();
    let list = json!({"op":"manufacturing.list"});
    assert_eq!(project.api(&list).unwrap()["batches"], json!([]));
    let draft = project.capture("plan", "sensor", &tree, None).unwrap();
    let checkpoint = draft["checkpoint"].as_str().unwrap();
    let plan = json!({"op":"engineering","checkpoint":checkpoint});
    let before = project.api(&plan).unwrap();
    assert_eq!(before["checks"]["delay"]["support"], "met");
    let create = json!({"op":"manufacturing.create","batch":"pilot","checkpoint":checkpoint,"units":units,"request_id":"new"});
    let mut swapped = create.clone();
    swapped["units"]["SN1"] = json!("board2");
    swapped["units"]["SN2"] = json!("board1");
    assert!(project.api(&swapped).is_err());
    let created = project.api(&create).unwrap();
    assert_eq!(created["version"], 0);
    assert_eq!(created, project.api(&create).unwrap());
    let inspect = json!({"op":"manufacturing.inspect","batch":"pilot"});
    let initial = project.api(&inspect).unwrap();
    assert_eq!(
        initial["units"]["SN1"]["positions"]["board1.P1"]["state"],
        "unobserved"
    );

    let record = json!({"op":"manufacturing.record","batch":"pilot","request_id":"bench-1","expected_version":0,
    "at":"2026-12-01T10:15Z","source":"assembly sheet 7","confirm_plan":true,"lots":{"standard":"A","alternate":"B"},
    "observations":{"SN5":{
        "board5.P1":{"state":"installed","item":"alternate"},
        "board5.P2":{"state":"installed","item":"alternate"}
    }}});
    let receipt = project.api(&record).unwrap();
    assert_eq!(receipt["version"], 1);
    drop(project);
    let mut project = Project::open(&store).unwrap();
    assert_eq!(project.api(&record).unwrap(), receipt);
    let build = project.api(&inspect).unwrap();
    assert_eq!(build["physical_credit"], false);
    assert_eq!(build["manifest"], draft["manifest"]);
    assert_eq!(build["checkpoint"], checkpoint);
    for i in 1..=5 {
        let unit = &build["units"][format!("SN{i}")];
        assert_eq!(unit["positions"].as_object().unwrap().len(), 21);
        assert_eq!(unit["evidence"].as_object().unwrap().len(), 2);
        let joint = &unit["evidence"]["joint"];
        assert_eq!(joint["checkpoint_applicability"], "applicable");
        assert_eq!(joint["applicability"], "unresolved");
        assert_eq!(joint["positions"], json!(["board5.P1", "board5.P2"]));
        let trial = &unit["evidence"][format!("trial{i}")];
        assert_eq!(trial["checkpoint_applicability"], "applicable");
        for n in 1..=21 {
            let planned = match n {
                1 | 2 => "standard",
                3..=14 => "ic",
                _ => "lead",
            };
            let (state, actual, lot) = match (i, n) {
                (5, 1 | 2) => ("substituted", "alternate", json!("B")),
                (_, 1 | 2) => ("matched", planned, json!("A")),
                _ => ("matched", planned, Value::Null),
            };
            assert_eq!(
                unit["positions"][format!("board{i}.P{n}")],
                json!({"planned":planned,"state":state,"actual":actual,"lot":lot,
                    "at":"2026-12-01T10:15Z","source":"assembly sheet 7","request_id":"bench-1"})
            );
        }
        if i == 5 {
            assert_eq!(
                unit["affected_checks"]["delay"],
                json!(["board5.P1", "board5.P2"])
            );
            assert_eq!(trial["applicability"], "unresolved");
            assert_eq!(trial["positions"], unit["affected_checks"]["delay"]);
        } else {
            assert_eq!(unit["affected_checks"], json!({}));
            assert_eq!(trial["applicability"], "unchanged");
        }
    }
    assert_eq!(before, project.api(&plan).unwrap());
    project.api(&json!({"op":"manufacturing.record","batch":"pilot","request_id":"rework","expected_version":1,
        "at":"2026-12-01T13:00Z","source":"rework log","observations":{"SN5":{
            "board5.P1":{"state":"installed","item":"standard"},
            "board5.P2":{"state":"installed","item":"standard"}
        }}})).unwrap();
    let repaired = project.api(&inspect).unwrap();
    let trial = &repaired["units"]["SN5"]["evidence"]["trial5"];
    assert_eq!(trial["applicability"], "unresolved");
    assert_eq!(trial["after_trial"], json!(["board5.P1", "board5.P2"]));
    for i in 1..=5 {
        for n in 1..=21 {
            let (serial, position) = (format!("SN{i}"), format!("board{i}.P{n}"));
            let mut expected = build["units"][&serial]["positions"][&position].clone();
            if i == 5 && n <= 2 {
                expected = json!({"planned":"standard","state":"matched","actual":"standard",
                    "lot":null,"at":"2026-12-01T13:00Z","source":"rework log","request_id":"rework"});
            }
            assert_eq!(repaired["units"][&serial]["positions"][&position], expected);
        }
    }

    // A new price changes the bill. It leaves the trials and the reworked batch alone.
    let mut model: Value =
        serde_json::from_slice(&fs::read(tree.join("etra.json")).unwrap()).unwrap();
    model["items"]["standard"]["offer"]["price"] = json!("9.00");
    fs::write(tree.join("etra.json"), model.to_string()).unwrap();
    let repriced = project.capture("price", "repriced", &tree, None).unwrap();
    let after = project
        .api(&json!({"op":"engineering","checkpoint":repriced["checkpoint"]}))
        .unwrap();
    assert_ne!(after["bill"]["subtotal"], before["bill"]["subtotal"]);
    assert_eq!(after["assessments"], before["assessments"]);
    assert_eq!(after["checks"], before["checks"]);
    assert_eq!(project.api(&inspect).unwrap(), repaired);
    assert_eq!(
        project.api(&list).unwrap()["batches"],
        json!([{"batch":"pilot","checkpoint":checkpoint,"version":2}])
    );
    fs::write(tree.join("etra.json"), r#"{"schema":"etra.engineering/1"}"#).unwrap();
    project
        .capture("revised", "sensor", &tree, Some(checkpoint))
        .unwrap();
    assert_eq!(project.api(&inspect).unwrap(), repaired);
    assert_eq!(
        project
            .api(&json!({"op":"manufacturing.inspect","batch":"pilot","version":1}))
            .unwrap(),
        build
    );
    assert_eq!(
        project
            .api(&json!({"op":"manufacturing.inspect","batch":"pilot","version":0}))
            .unwrap(),
        initial
    );
}

#[test]
fn partial_history_rejects_conflicts_without_overwriting_other_positions() {
    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let store = root.join("store");
    let tree = root.join("tree");
    fs::create_dir(&tree).unwrap();
    let mut model = json!({
        "schema":"etra.engineering/1",
        "definitions":{"board":{},"heater":{"parts":{"standard":1}}},
        "occurrences":{"card":{"definition":"board"},"H1":{"definition":"heater","parent":"card"},
            "H2":{"definition":"heater","parent":"card"},"spare":{"definition":"heater","parent":"card","usage":"spare"}},
        "items":{"standard":{"unit":"each","location":"lab"}}
    });
    fs::write(tree.join("etra.json"), model.to_string()).unwrap();
    Project::create(&store).unwrap();
    let mut project = Project::open(&store).unwrap();
    let plan = project.capture("plan", "sensor", &tree, None).unwrap();
    let mut create = json!({"op":"manufacturing.create","batch":"pair","request_id":"new",
        "checkpoint":"missing","units":{"SN1":"card","SN2":"card"}});
    assert!(project.api(&create).is_err());
    create["checkpoint"] = plan["checkpoint"].clone();
    project.api(&create).unwrap();
    create["request_id"] = json!("duplicate");
    assert!(project.api(&create).is_err());
    create["batch"] = json!("other");
    assert!(project.api(&create).is_err());
    create["units"] = json!({"SN3":"spare"});
    assert!(project.api(&create).is_err());
    model["definitions"]["heater"]["parts"]["standard"] = json!(2);
    fs::write(tree.join("etra.json"), model.to_string()).unwrap();
    create["checkpoint"] = project
        .capture("grouped", "aggregate", &tree, None)
        .unwrap()["checkpoint"]
        .clone();
    create["units"] = json!({"SN3":"card"});
    assert!(project.api(&create).is_err());

    let inspect = json!({"op":"manufacturing.inspect","batch":"pair"});
    let record = json!({"op":"manufacturing.record","batch":"pair","request_id":"first","expected_version":0,
        "source":"bench","at":"2026-12-01T10:00Z","confirm_plan":true,
        "lots":{"standard":"A"},"observations":{
            "SN1":{"H2":{"state":"installed","item":"standard","lot":null}},
            "SN2":{"H1":{"state":"empty"},"H2":{"state":"unobserved"}}}});
    let receipt = project.api(&record).unwrap();
    let first = project.api(&inspect).unwrap();
    let second = &first["units"]["SN2"];
    assert_eq!(second["positions"]["H1"]["state"], "empty");
    assert_eq!(second["positions"]["H2"]["state"], "unobserved");
    assert_eq!(second["positions"]["H2"]["source"], "bench");
    assert!(second["positions"]["H1"]["actual"].is_null());
    assert_eq!(second["applicability"], "unresolved");
    assert_eq!(first["units"]["SN1"]["positions"]["H1"]["state"], "matched");
    assert_eq!(first["units"]["SN1"]["positions"]["H1"]["lot"], "A");
    assert_eq!(first["units"]["SN1"]["positions"]["H2"]["lot"], Value::Null);

    let mut update = json!({"op":"manufacturing.record","batch":"pair","request_id":"first","expected_version":1,
        "source":"recheck","at":"2026-12-01T10:15Z",
        "lots":{"standard":"X"},"observations":{"SN2":{"H2":{"state":"installed","item":"standard"}}}});
    assert!(
        project
            .api(&update)
            .unwrap_err()
            .to_string()
            .contains("request_mismatch")
    );
    update["request_id"] = json!("second");
    for (field, invalid) in [
        ("expected_version", json!(0)),
        ("at", json!("2026-02-29T10:15Z")),
        ("at", json!("2026-11-30T10:00Z")),
        ("source", json!(" ")),
        ("confirm_plan", json!(true)),
        ("observations", json!({})),
        ("observations", json!({"missing":{"H1":{"state":"empty"}}})),
        (
            "observations",
            json!({"SN2":{"H1":{"state":"installed","item":"missing"}}}),
        ),
        (
            "observations",
            json!({"SN2":{"H1":{"state":"empty","lot":"X"}}}),
        ),
        (
            "observations",
            json!({"SN2":{"H2":{"state":"empty"},"spare":{"state":"empty"}}}),
        ),
    ] {
        let mut bad = update.clone();
        bad[field] = invalid;
        assert!(project.api(&bad).is_err(), "{bad}");
    }
    assert_eq!(project.api(&inspect).unwrap(), first);
    project.api(&update).unwrap();
    let next = project.api(&inspect).unwrap();
    assert_eq!(next["version"], 2);
    assert_eq!(
        next["units"]["SN2"]["positions"]["H1"],
        second["positions"]["H1"]
    );
    assert_eq!(next["units"]["SN2"]["positions"]["H2"]["lot"], "X");
    assert_eq!(next["units"]["SN2"]["positions"]["H2"]["state"], "matched");
    assert_eq!(project.api(&record).unwrap(), receipt);
    assert_eq!(
        project
            .api(&json!({"op":"manufacturing.inspect","batch":"pair","version":1}))
            .unwrap(),
        first
    );
    assert!(
        project
            .api(&json!({"op":"manufacturing.inspect","batch":"pair","version":3}))
            .is_err()
    );
    let mut found = json!({"op":"manufacturing.record","batch":"pair","request_id":"found","expected_version":2,
        "source":"inspection","at":"2026-12-01T10:20Z",
        "observations":{"SN2":{"H1":{"state":"unlisted","description":" ","lot":"B"}}}});
    assert!(project.api(&found).is_err());
    found["observations"]["SN2"]["H1"]["description"] = json!("marking X42");
    project.api(&found).unwrap();
    let latest = project.api(&inspect).unwrap();
    let unlisted = &latest["units"]["SN2"]["positions"]["H1"];
    assert_eq!(unlisted["state"], "unlisted");
    assert_eq!(unlisted["description"], "marking X42");
    assert_eq!(unlisted["lot"], "B");
    assert!(unlisted["actual"].is_null());
}

// A receiver trial at one position uses the heater at a sibling position.
// Another check covers the assembly. A third covers just the receiver.
fn timed_card(dir: &Path, premise: &str) -> Project {
    let root = dir.canonicalize().unwrap();
    let tree = root.join("tree");
    fs::create_dir(&tree).unwrap();
    fs::write(
        tree.join("trace.csv"),
        include_bytes!("../examples/engineering/timing/trace.csv"),
    )
    .unwrap();
    let mut model: Value =
        serde_json::from_str(include_str!("../examples/engineering/timing/etra.json")).unwrap();
    model["definitions"]["card"] = json!({});
    model["definitions"]["heater"] = json!({"parts":{"standard":1}});
    for item in ["standard", "alternate"] {
        model["items"][item] = json!({"unit":"each","location":"lab","offer":{
            "date":"2026-12-01","pack":1,"price":"1.00","currency":"EUR","tax":"included"}});
    }
    model["occurrences"]["assembly"] = json!({"definition":"card"});
    model["occurrences"]["port"]["parent"] = json!("assembly");
    model["occurrences"]["H1"] = json!({"definition":"heater","parent":"assembly"});
    model["quantities"]["load"] = json!({"subject":"assembly","kind":"power",
        "mode":"reconnect","basis":"estimate","value":"1","unit":"W"});
    model["checks"]["delay"]["uses"] = json!([premise]);
    for (id, subject) in [("whole", "assembly"), ("sibling", "port")] {
        model["checks"][id] = json!({"kind":"latency","basis":"estimate","unit":"ms","op":"all",
            "modes":["reconnect"],"upper":"120","uses":[subject],"inputs":["forecast"]});
    }
    let report = engineering::evaluate(
        &json!({"document":model,"files":model["observations"]["trial"]["files"]}),
    )
    .unwrap();
    model["observations"]["trial"]["subjects"]["port"]["design_sha256"] =
        report["occurrences"]["port"]["design_sha256"].clone();
    fs::write(tree.join("etra.json"), model.to_string()).unwrap();
    let store = root.join("store");
    Project::create(&store).unwrap();
    let mut project = Project::open(&store).unwrap();
    let draft = project.capture("plan", "board", &tree, None).unwrap();
    project
        .api(
            &json!({"op":"manufacturing.create","batch":"card","request_id":"new",
        "checkpoint":draft["checkpoint"],"units":{"serial-01":"assembly"}}),
        )
        .unwrap();
    project
}

fn install(project: &mut Project, version: i64, at: &str, item: &str) -> Value {
    project.api(&json!({"op":"manufacturing.record","batch":"card","request_id":format!("step{version}"),
        "expected_version":version,"source":"bench","at":at,
        "observations":{"serial-01":{"H1":{"state":"installed","item":item,"lot":format!("lot{version}")}}}})).unwrap();
    project
        .api(&json!({"op":"manufacturing.inspect","batch":"card"}))
        .unwrap()["units"]["serial-01"]
        .take()
}

#[test]
fn the_trial_depends_on_a_sibling_and_the_assembly_check_covers_its_children() {
    let dir = tempdir().unwrap();
    let mut project = timed_card(dir.path(), "H1");
    let unit = install(&mut project, 0, "2026-12-01T10:15Z", "alternate");
    let trial = &unit["evidence"]["trial"];
    assert_eq!(trial["checkpoint_applicability"], "applicable");
    assert_eq!(trial["applicability"], "unresolved");
    assert_eq!(trial["positions"], json!(["H1"]));
    assert_eq!(
        unit["affected_checks"],
        json!({"delay":["H1"],"whole":["H1"]})
    );
}

#[test]
fn matching_the_plan_after_the_trial_does_not_restore_evidence() {
    let dir = tempdir().unwrap();
    let mut project = timed_card(dir.path(), "H1");
    let initial = install(&mut project, 0, "2026-12-01T11:00:00Z", "standard");
    assert_eq!(initial["evidence"]["trial"]["applicability"], "unchanged");
    install(&mut project, 1, "2026-12-01T12:00Z", "alternate");
    let reworked = install(&mut project, 2, "2026-12-01T13:00Z", "standard");
    assert_eq!(reworked["positions"]["H1"]["state"], "matched");
    assert_eq!(reworked["evidence"]["trial"]["applicability"], "unresolved");
    assert_eq!(reworked["evidence"]["trial"]["after_trial"], json!(["H1"]));
    assert_eq!(reworked["affected_checks"]["delay"], json!(["H1"]));
    assert_eq!(reworked["applicability"], "unresolved");
}

#[test]
fn an_assembly_quantity_affects_the_trial_without_implicating_an_unrelated_sibling() {
    let dir = tempdir().unwrap();
    let mut project = timed_card(dir.path(), "load");
    let during = install(&mut project, 0, "2026-12-01T10:15Z", "alternate");
    assert_eq!(
        during["evidence"]["trial"]["checkpoint_applicability"],
        "applicable"
    );
    assert_eq!(during["evidence"]["trial"]["applicability"], "unresolved");
    assert_eq!(
        during["affected_checks"],
        json!({"delay":["H1"], "whole":["H1"]})
    );
    let repaired = install(&mut project, 1, "2026-12-01T13:00Z", "standard");
    assert_eq!(repaired["evidence"]["trial"]["after_trial"], json!(["H1"]));
    assert_eq!(repaired["applicability"], "unresolved");
}
