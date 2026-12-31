use etrad::Project;
use serde_json::json;
use std::fs;

#[test]
fn early_step_files_cannot_displace_engineering_sources() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let input = root.join("input");
    let store = root.join("store");
    Project::create(&store)?;
    let mut project = Project::open(&store)?;
    for dir in ["CAD", "engineering/.engtrace", "firmware", "scripts"] {
        fs::create_dir_all(input.join(dir))?;
    }

    // Six STEP files fill the entire allowance. Directory traversal visits CAD/
    // before CAD-export.step, while the sorted manifest visits it afterwards.
    const LIMIT: usize = 16 * 1024 * 1024;
    for name in ["CAD-export", "CAD/a", "CAD/b", "CAD/c", "CAD/d", "CAD/e"] {
        let mut step = format!("ISO-10303-21;FILE_SCHEMA(('AP214'));/*{name}");
        let end = "*/END-ISO-10303-21;";
        step.push_str(&"x".repeat(LIMIT - step.len() - end.len()));
        step.push_str(end);
        fs::write(input.join(format!("{name}.step")), step)?;
    }
    let board = "(kicad_pcb (version 20260206))";
    fs::write(
        input.join("pcb.kicad_pcb"),
        board.to_owned() + &" ".repeat(LIMIT - board.len()),
    )?;
    fs::File::create(input.join("oversize.md"))?.set_len(LIMIT as u64 + 1)?;
    for (name, text) in [
        (
            "engineering/.engtrace/project.json",
            r#"{"format":1,"name":"lab"}"#,
        ),
        ("engineering/README.md", "[Design](design.md)"),
        ("engineering/design.md", "[Layout](../pcb.kicad_pcb)"),
        ("firmware/main.c", "#include \"config.h\""),
        ("firmware/config.h", "#define VALUE 1"),
        ("scripts/export.py", "Path('settings.json')"),
        ("scripts/settings.json", "{}"),
        ("test.cir", ".tran 1u 1m"),
    ] {
        fs::write(input.join(name), text)?;
    }

    let inventory = project.api(&json!({"op":"native.inventory","source":input}))?;
    assert_eq!(
        inventory["gaps"],
        json!([
            "CAD/d.step: text reader limit (96 MiB total)",
            "CAD/e.step: text reader limit (96 MiB total)",
            "oversize.md: text reader limit (16 MiB per file)"
        ])
    );
    assert_eq!(inventory["records"][0]["policy"]["name"], "lab");
    let facts = inventory["facts"].as_array().unwrap();
    for kind in ["board", "simulation-settings", "neutral"] {
        assert!(facts.iter().any(|f| f["kind"] == kind), "{kind}");
    }
    let links = inventory["dependencies"].as_array().unwrap();
    for path in [
        "engineering/README.md",
        "engineering/design.md",
        "firmware/main.c",
        "scripts/export.py",
    ] {
        assert!(links.iter().any(|link| link["to"] == path), "{path}");
    }

    let saved = project.capture("save", "test", &input, None)?;
    let inspect = json!({"op":"native.inspect","checkpoint":saved["checkpoint"]});
    let report = project.api(&inspect)?;
    for field in ["files", "facts", "records", "dependencies", "gaps"] {
        assert_eq!(report[field], inventory[field], "{field}");
    }

    // Corrupt a budget-excluded object without changing its length.
    let skipped = report["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "CAD/d.step")
        .unwrap();
    let object = store
        .join("objects/sha256")
        .join(skipped["sha256"].as_str().unwrap());
    fs::remove_file(&object)?;
    fs::File::create(object)?.set_len(LIMIT as u64)?;
    let err = project.api(&inspect).unwrap_err();
    assert!(err.to_string().contains("object digest"), "{err}");
    Ok(())
}
