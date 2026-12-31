use crate::support::*;

#[test]
fn version_identifies_the_writer_and_uses_only_the_build_time_label() {
    let p = Project::new();
    let command = |label: &str| {
        p.command()
            .env("ETRA_BUILD_COMMIT", label)
            .arg("--version")
            .output()
            .unwrap()
    };
    let version = command(&"a".repeat(40));
    assert!(version.status.success());
    assert_eq!(version.stdout, command(&"b".repeat(40)).stdout);
    let output = String::from_utf8(version.stdout).unwrap();
    assert_eq!(
        output.lines().next(),
        Some(concat!("etra ", env!("CARGO_PKG_VERSION")))
    );
    assert!(
        output.contains(&format!("\nRelease format {RELEASE_FORMAT}\n")),
        "{output}"
    );
    let stamp = output
        .lines()
        .find_map(|s| s.strip_prefix("Build commit "))
        .unwrap();
    assert!(
        stamp == "unrecorded"
            || (matches!(stamp.len(), 40 | 64) && stamp.bytes().all(|c| c.is_ascii_hexdigit()))
    );
}

#[test]
fn help_names_the_product_and_executable() {
    let p = Project::new();
    let output = p.command().arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(
        help.contains("ETRA") && help.contains("Usage: etra "),
        "{help}"
    );
}

#[test]
fn usage_errors_are_machine_readable() {
    let p = Project::new();
    for args in [&[][..], &["unknown"], &["save"], &["release", "v1"]] {
        assert!(codes(&p.fail(args, 2)).contains("usage"));
    }
}

#[test]
fn dot_escapes_native_text_and_preserves_input_direction() {
    let p = Project::new();
    p.init();
    p.save("move", "need", "Raise \"plate\"\nwithout impact", json!({}));
    p.save("lift", "function", "Lift plate", json!({"uses":["move@1"]}));
    let result = p
        .command()
        .args(["graph", "lift", "--dot"])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains(r#""lift@1" -> "move@1""#));
    assert!(text.contains(r#"Raise \"plate\"\nwithout impact"#));
}

#[test]
fn schema_distinguishes_operating_pins_and_history_before_initialization() {
    let p = Project::new();
    let schema = p.ok(&["schema"]);
    let kinds = &schema["kinds"];
    assert!(strings(&kinds["mechanical"]["relations"]["uses"]).contains("interface"));
    assert!(!strings(&kinds["software"]["relations"]["uses"]).contains("evidence"));
    assert_eq!(
        kinds["decision"]["references"]["options"],
        json!(["proposal"])
    );
    assert_eq!(
        kinds["compatibility"]["references"]["previous"],
        json!(["schematic"])
    );
    assert!(strings(&kinds["configuration"]["references"]["exclude"]).contains("constraint"));
    assert_eq!(
        kinds["configuration"]["relations"]["decisions"],
        json!(["decision"])
    );
    assert_eq!(
        kinds["schematic"]["relations"]["roles[].basis"],
        json!(["calculation"])
    );
    assert!(strings(&kinds["bom"]["relations"]["lines[].item"]).contains("bom"));
    assert!(strings(&kinds["bom"]["nested"]["lines"]["optional"]).contains("positions"));
}

#[test]
fn record_discovery_includes_relevant_nested_types() {
    let p = Project::new();
    let schema = p.ok(&["schema", "schematic"]);
    assert!(strings(&schema["nested"]["roles"]["required"]).contains("refs"));
    assert!(strings(&schema["nested"]["roles"]["optional"]).contains("limits"));
    assert!(strings(&schema["nested"]["read"]["required"]).contains("path"));
    assert_eq!(schema["types"]["roles"], "array");
    assert_eq!(schema["types"]["read"], "object");
    assert!(strings(&p.ok(&["schema", "test"])["relations"]["uses"]).contains("quality"));
}

#[test]
fn an_agent_can_distinguish_draft_fields_and_allowed_choices_before_saving() {
    let p = Project::new();
    let need = p.ok(&["schema", "need"]);
    assert!(!strings(&need["required"]).contains("origin"));
    assert_eq!(
        strings(&need["selection_fields"]),
        BTreeSet::from(["conditions", "criterion", "origin", "verification"])
    );
    let test = p.ok(&["schema", "test"]);
    assert_eq!(test["values"]["mode"], need["values"]["verification"]);
    assert!(strings(&test["values"]["mode"]).contains("measurement"));
    assert_eq!(
        strings(&test["run_modes"]),
        BTreeSet::from(["native", "calculation", "simulation"])
    );
    let evidence = p.ok(&["schema", "evidence"]);
    assert_eq!(
        strings(&evidence["values"]["outcome"]),
        BTreeSet::from(["pass", "fail", "inconclusive"])
    );
    let circuit = p.ok(&["schema", "schematic"]);
    assert!(strings(&circuit["values"]["read.format"]).contains("kicad"));
    assert!(strings(&circuit["selection_fields"]).contains("read"));
    assert_eq!(
        p.ok(&["schema", "pcb"])["selection_fields"],
        json!(["goal", "constraints"])
    );
    assert_eq!(
        p.ok(&["schema", "mechanical"])["selection_fields"],
        json!([])
    );
    let decision = p.ok(&["schema", "decision"]);
    for kind in [
        "software",
        "mechanical",
        "schematic",
        "pcb",
        "calculation",
        "evidence",
    ] {
        let schema = p.ok(&["schema", kind]);
        let condition = &schema["when_selected"]["source"];
        assert!(
            condition.as_str().is_some_and(|s| s.contains("sources")),
            "{kind}: {condition}"
        );
        assert_eq!(
            condition.as_str().unwrap().contains("run"),
            kind == "evidence"
        );
    }
    assert_eq!(
        strings(&decision["selection_fields"]),
        BTreeSet::from([
            "assessment.existing",
            "assessment.without",
            "assessment.simpler"
        ])
    );
}

#[test]
fn compact_json_keeps_successes_and_findings_on_one_line_each() {
    let p = Project::new();
    p.init();
    for (args, status) in [
        (&["schema", "test"][..], 0),
        (&["check"][..], 1),
        (&["show", "missing"][..], 2),
        (&["fit"][..], 2),
    ] {
        let full = p.cli(args, None, status);
        let result = p.command().arg("--compact").args(args).output().unwrap();
        assert_eq!(result.status.code(), Some(status));
        assert_eq!(result.stdout.iter().filter(|b| **b == b'\n').count(), 1);
        assert_eq!(
            serde_json::from_slice::<Value>(&result.stdout).unwrap(),
            full
        );
        assert!(result.stderr.is_empty());
    }
}
