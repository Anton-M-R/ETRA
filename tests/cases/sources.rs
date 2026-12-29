use crate::support::*;

fn layout() -> (Project, Value) {
    let p = Project::new();
    p.init();
    p.save("align", "need", "Locate tooling", json!({}));
    let table = json!({
        "joint":{"datum":"base corner","parameters":{"pitch":{"value":20,"unit":"mm"}}},
        "other":{"datum":"top edge","parameters":{"pitch":{"value":18,"unit":"mm"}}}
    });
    p.write("design/layout.json", table.to_string());
    (p, table)
}

#[test]
fn import_only_recorded_slice_without_copying_into_edit() {
    let (p, mut table) = layout();
    for key in ["joint", "other"] {
        p.save(
            key,
            "interface",
            "Hole locations",
            json!({"uses":["align@1"],
            "read":{"path":"design/layout.json","pointer":format!("/{key}")}}),
        );
    }
    assert_eq!(p.ok(&["show", "joint"])["snapshot"], table["joint"]);
    assert!(p.edit("joint").get("parameters").is_none());
    table["other"]["parameters"]["pitch"]["value"] = json!(19);
    p.write("design/layout.json", table.to_string());
    let report = p.fail(&["check"], 1);
    assert_eq!(report["data"]["needs_review"], json!(["other@1"]));
    assert_eq!(
        report["data"]["other_edits"],
        json!([{"pin":"joint@1","path":"design/layout.json"}])
    );
    assert_eq!(
        p.ok(&["show", "other"])["snapshot"]["parameters"]["pitch"]["value"],
        18
    );
    p.write("design/layout.json", "not-json");
    assert!(codes(&p.fail(&["check"], 1)).contains("changed"));
}

#[test]
fn no_overrides_or_missing_pointer() {
    let (p, _) = layout();
    let mut spec = json!({"id":"joint","kind":"interface","title":"Hole locations","uses":["align@1"],
                      "read":{"path":"design/layout.json","pointer":"/joint"}});
    p.cli(
        &["save", "-"],
        Some(merge(spec.clone(), json!({"datum":"overwrite"}))),
        2,
    );
    spec["read"]["pointer"] = json!("/missing");
    p.cli(&["save", "-"], Some(spec), 2);
}

#[test]
fn generator_and_output_are_both_controlled() {
    let (p, _) = layout();
    p.write("design/model.py", "# generator");
    let output = p.write("design/shape.step", "solid");
    p.save(
        "plate",
        "mechanical",
        "Tooling plate",
        json!({"uses":["align@1"],"goal":"Use less stock",
        "constraints":["Keep hole spacing"],"sources":["design/model.py","design/layout.json"],
        "outputs":["design/shape.step"]}),
    );
    p.ok(&["check"]);
    fs::write(output, "changed").unwrap();
    assert_eq!(
        p.fail(&["check"], 1)["data"]["needs_review"],
        json!(["plate@1"])
    );
}

#[test]
fn diff_follows_a_value_when_the_generator_takes_over() {
    let (p, table) = layout();
    p.save(
        "joint",
        "interface",
        "Hole locations",
        json!({
            "uses":["align@1"],"datum":"base corner",
            "parameters":{"pitch":{"value":19,"unit":"mm"}}
        }),
    );
    p.save(
        "joint",
        "interface",
        "Hole locations",
        json!({
            "base":"joint@1","uses":["align@1"],
            "read":{"path":"design/layout.json","pointer":"/joint"}
        }),
    );
    let change = p.ok(&["diff", "joint@1", "joint@2"]);
    assert_eq!(change["parameters"]["before"]["pitch"]["value"], 19);
    assert_eq!(change["parameters"]["after"], table["joint"]["parameters"]);
    assert!(change.get("datum").is_none());
    assert_eq!(change["read"]["after"]["pointer"], "/joint");
    assert_eq!(
        change["source:design/layout.json"]["after"],
        p.ok(&["show", "joint"])["hashes"]["design/layout.json"]
    );
}
