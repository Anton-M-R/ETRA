use etrad::Project;
use serde_json::{Value, json};
use std::fs;

fn inspect(records: &[Value]) -> anyhow::Result<Value> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let source = root.join("source");
    let trace = source.join(".engtrace");
    fs::create_dir_all(&trace)?;
    fs::write(trace.join("project.json"), r#"{"format":1,"name":"lab"}"#)?;
    for record in records {
        let id = record["spec"]["id"].as_str().unwrap();
        let dir = trace.join("records").join(id);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("000000001.json"), record.to_string())?;
    }
    fs::write(source.join("limits.json"), r#"{"criterion":"50 W"}"#)?;

    let store = root.join("store");
    Project::create(&store)?;
    let mut project = Project::open(&store)?;
    let inventory = project.api(&json!({"op":"native.inventory","source":source}))?;
    let save = project.capture("save", "draft", &source, None)?;
    let report = project.api(&json!({"op":"native.inspect","checkpoint":save["checkpoint"]}))?;
    for field in ["records", "dependencies", "missing", "gaps"] {
        assert_eq!(report[field], inventory[field], "{field}");
    }
    Ok(report)
}

fn record<'a>(report: &'a Value, pin: &str) -> &'a Value {
    report["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["pin"] == pin)
        .unwrap()
}

#[test]
fn decisions_select_only_the_choice_and_keep_both_input_digests() -> anyhow::Result<()> {
    let report = inspect(&[
        json!({"pin":"small@1","digest":"s","spec":{"kind":"proposal","id":"small",
            "investigator":"Pat","changes":["large@1"]},"inputs":{"large@1":"l"}}),
        json!({"pin":"large@1","digest":"l","spec":{"kind":"proposal","id":"large"},"inputs":{}}),
        json!({"pin":"pick@1","digest":"p","spec":{"kind":"decision","id":"pick",
            "options":["large@1","small@1"],"choice":"small@1"},
            "inputs":{"small@1":"s","large@1":"l"}}),
        json!({"pin":"unit@1","spec":{"kind":"configuration","id":"unit",
            "roots":["drive@1"],"decisions":["pick@1"],"exclude":{"power@1":"Deferred"}},
            "inputs":{"pick@1":"p","drive@1":"d","power@1":"w"}}),
    ])?;
    assert_eq!(
        record(&report, "unit@1")["selected_inputs"],
        json!(["drive@1", "pick@1"])
    );
    let pick = record(&report, "pick@1");
    assert_eq!(pick["selected_inputs"], json!(["small@1"]));
    assert_eq!(record(&report, "small@1")["selected_inputs"], json!([]));
    assert_eq!(pick["inputs"], json!({"large@1":"l","small@1":"s"}));
    assert!(report["dependencies"].as_array().unwrap().iter().any(|d| {
        d["from"] == record(&report, "large@1")["path"]
            && d["to"] == pick["path"]
            && d["expected"] == "l"
    }));
    Ok(())
}

#[test]
fn read_uses_the_retained_snapshot_and_reports_a_changed_source() -> anyhow::Result<()> {
    let need = json!({"pin":"power@1","spec":{"kind":"need","id":"power","title":"Limit power",
        "read":{"path":"limits.json"}},"hashes":{"limits.json":"original"},
        "snapshot":{"criterion":"10 W","open":["Which motor?"],"uses":["load@1"]}});
    let report = inspect(std::slice::from_ref(&need))?;
    let power = record(&report, "power@1");
    assert_eq!(power["spec"]["criterion"], "10 W");
    assert_eq!(power["spec"]["open"], json!(["Which motor?"]));
    assert_eq!(power["spec"]["read"], need["spec"]["read"]);
    assert_eq!(power["selected_inputs"], json!(["load@1"]));
    assert_eq!(power["hashes"], need["hashes"]);
    assert!(
        report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| { gap.as_str().unwrap().contains("changed limits.json") })
    );
    Ok(())
}

#[test]
fn a_conflicting_snapshot_cannot_override_the_record() -> anyhow::Result<()> {
    let report = inspect(&[json!({"pin":"power@1","spec":{"kind":"need","id":"power",
        "read":{"path":"limits.json"},"criterion":"10 W"},
        "snapshot":{"criterion":"50 W","open":["Untrusted"]}})])?;
    let power = record(&report, "power@1");
    assert_eq!(power["spec"]["criterion"], "10 W");
    assert!(power["spec"].get("open").is_none());
    assert!(
        report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| { gap.as_str().unwrap().contains("snapshot") })
    );
    Ok(())
}

#[test]
fn material_links_keep_installed_pins_and_flag_configuration_limits() -> anyhow::Result<()> {
    let report = inspect(&[
        json!({"pin":"bill@1","spec":{"kind":"bom","id":"bill","uses":["board@1"],
            "lines":[{"item":"motor@1","alternatives":["spare@1"],"positions":["sheet@1:M1","sheet@1:M2"]}],
            "omit":[{"design":"case@1"}]}}),
        json!({"pin":"unit@1","spec":{"kind":"configuration","id":"unit",
            "roots":["bill@1"],"variant":"small","compatibility":["reuse@1"]}}),
        json!({"pin":"reuse@1","spec":{"kind":"compatibility","id":"reuse",
            "board":"board@1","previous":"sheet@1","replacement":"sheet@2"}}),
    ])?;
    assert_eq!(
        record(&report, "bill@1")["selected_inputs"],
        json!(["board@1", "case@1", "motor@1", "sheet@1"])
    );
    assert_eq!(
        record(&report, "reuse@1")["selected_inputs"],
        json!(["board@1", "sheet@2"])
    );
    assert_eq!(
        record(&report, "unit@1")["selected_inputs"],
        json!(["bill@1", "reuse@1"])
    );
    assert!(report["gaps"].as_array().unwrap().iter().any(|gap| {
        let message = gap.as_str().unwrap();
        message.contains("variant") && message.contains("compatibility")
    }));
    Ok(())
}
