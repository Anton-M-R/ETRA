use crate::support::*;

fn lamp() -> Project {
    let p = Project::new();
    p.init();
    p.save(
        "alarm",
        "need",
        "Signal a jam",
        json!({"origin":"Operator"}),
    );
    p.save(
        "indicate",
        "function",
        "Drive a visible indicator",
        json!({"uses":["alarm@1"],"origin":"Operator trial"}),
    );
    p.save(
        "lamp",
        "proposal",
        "Use a lamp",
        json!({"uses":["indicate@1"]}),
    );
    p.draft(
        "flag",
        "proposal",
        "Use a flag",
        json!({"uses":["indicate@1"]}),
    );
    p.save("decide","decision","Select the lamp",json!({
        "options":["lamp@1","flag@1"],"choice":"lamp@1","reason":"The flag is hidden by the guard.",
        "assessment":{"without":"A jam could go unnoticed.","existing":"No indicator is visible.",
                      "simpler":"A passive flag is hidden by the guard."}
    }));
    p.save(
        "input",
        "constraint",
        "Define reset at startup",
        json!({"origin":"Lamp driver interface","uses":["lamp@1"]}),
    );
    let net = json!({"components":{
        "R1":{"value":"10k","pins":{"1":"RESET","2":"VCC"},
              "fields":{"Role":"Hold reset high","Tolerance":"5%"}},
        "H1":{"value":"M3","pins":{}},"H2":{"value":"M3","pins":{}}
    }});
    p.write("design/net.json", net.to_string());
    p.write("design/circuit.plan", "Synthetic lamp");
    p.save(
        "lamp-sch",
        "schematic",
        "Lamp circuit",
        json!({"uses":["lamp@1","input@1"],
        "sources":["design/circuit.plan"],"read":{"path":"design/net.json"},
        "roles":[{"refs":["H1","H2"],"title":"Locate the board at the window"}]}),
    );
    p.save(
        "unit",
        "configuration",
        "Lamp",
        json!({"roots":["lamp-sch@1"],"variant":"red","decisions":["decide@1"]}),
    );
    p
}

#[test]
fn native_role_and_repeated_features_share_the_circuit_justification() {
    let p = lamp();
    p.ok(&["check"]);
    let why = p.ok(&["why", "lamp-sch:R1", "--config", "unit"]);
    assert_eq!(why["position"]["title"], "Hold reset high");
    assert_eq!(why["position"]["pins"]["1"], "RESET");
    assert_eq!(why["position"]["tolerance"], "5%");
    assert!(
        BTreeSet::from(["indicate@1", "input@1", "alarm@1", "decide@1"]).is_subset(&nodes(&why))
    );
    for reference in ["H1", "H2"] {
        let hole = p.ok(&["why", &format!("lamp-sch:{reference}")]);
        assert_eq!(hole["position"]["title"], "Locate the board at the window");
        assert_eq!(hole["position"]["ref"], reference);
    }
    assert_eq!(p.ok(&["list"]).as_array().unwrap().len(), 8);
}

#[test]
fn review_asks_about_removal_existing_work_and_a_simpler_option() {
    let p = lamp();
    let review = p.ok(&["review", "unit"]);
    let questions: BTreeSet<_> = review["questions"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        questions,
        BTreeSet::from(["without", "existing", "simpler"])
    );
    assert_eq!(
        review["decisions"][0]["assessment"]["existing"],
        "No indicator is visible."
    );
    assert_eq!(
        review["decisions"][0]["options"],
        json!(["lamp@1", "flag@1"])
    );
    assert_eq!(review["necessity_verified"], false);
}

#[test]
fn preference_alone_does_not_justify_a_design() {
    let p = lamp();
    p.save(
        "finish",
        "preference",
        "Use green",
        json!({"uses":["alarm@1"]}),
    );
    p.write("design/bracket.py", "# Feature");
    p.save(
        "extra",
        "mechanical",
        "Add trim",
        json!({"uses":["finish@1"],"sources":["design/bracket.py"],
        "goal":"Use green paint","constraints":["Light"]}),
    );
    assert!(codes(&p.fail(&["check"], 1)).contains("no-purpose"));
}
