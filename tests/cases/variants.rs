//! Two implementations of the same host interface, each with its own release.
use crate::support::*;

fn alternatives() -> Project {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.save("display","need","Map inputs to eight levels",json!({"origin":"Fixture exercise",
        "conditions":"Host","criterion":"Every 12-bit input maps to its bucket","verification":"native"}));
    p.save(
        "shift",
        "proposal",
        "Shift by nine bits",
        json!({"uses":["display@1"]}),
    );
    p.save(
        "divide",
        "proposal",
        "Use integer division",
        json!({"uses":["display@1"]}),
    );
    p.write(
        "design/levels.h",
        include_str!("../../examples/firmware/firmware/levels.h"),
    );
    p.write(
        "design/host.c",
        include_str!("../../examples/firmware/checks/host.c"),
    );
    p.write(
        "design/check.sh",
        r#"set -eu
out=$(mktemp -d)
trap 'rm -f "$out/host" && rmdir "$out"' EXIT
cc -std=c17 -Wall -Werror "design/$1.c" design/host.c -o "$out/host"
"$out/host"
"#,
    );
    p.save("host","test","Check all inputs",json!({"mode":"native","conditions":"Host",
        "method":"Exercise every 12-bit input","uses":["display@1"],"sources":["design/host.c","design/check.sh"]}));
    for (name, expr, reason) in [
        ("shift", "code >> 9u", "Compare generated instructions"),
        ("divide", "code / 512u", "Keep the formula visible"),
    ] {
        let path = format!("design/{name}.c");
        p.write(
            &path,
            format!(
                "#include \"levels.h\"\nuint8_t level_for_adc(uint16_t code) {{return {expr};}}\n"
            ),
        );
        let key = format!("{name}-fw");
        let subject = format!("{key}@1");
        let proposal = format!("{name}@1");
        p.save(
            &key,
            "software",
            &format!("Display using {name}"),
            json!({"uses":[proposal],"sources":["design/levels.h",path]}),
        );
        p.save(&format!("{name}-choice"),"decision",&format!("Select {name}"),json!({
            "choice":proposal,"options":["shift@1","divide@1"],"reason":reason,
            "assessment":{"without":"No mapping","existing":"Only the input exists","simpler":"A constant loses information"}
        }));
        p.ok(&[
            "run",
            "--test",
            "host@1",
            "--subject",
            &subject,
            "--id",
            &format!("{name}-trial"),
            "--tool",
            "Host cc",
            "--reviewed-by",
            "tester",
            "--",
            "sh",
            "design/check.sh",
            name,
        ]);
        p.save(&format!("{name}-kit"),"configuration",&format!("Bench variant {name}"),json!({
            "variant":name,"roots":[subject],"decisions":[format!("{name}-choice@1")],"evidence":[format!("{name}-trial@1")]
        }));
    }
    p
}

#[test]
fn release_both_and_keep_the_unselected_design_out_of_each_result() {
    let p = alternatives();
    p.commit("Qualify both implementations");
    let mut releases = BTreeMap::new();
    for (name, other) in [("shift", "divide"), ("divide", "shift")] {
        let released = p.ok(&["release", name, &format!("{name}-kit@1")]);
        assert!(released["records"].get(format!("{name}@1")).is_some());
        assert!(released["records"].get(format!("{other}@1")).is_none());
        assert!(
            released["native"]
                .get(format!("design/{other}.c"))
                .is_none()
        );
        releases.insert(name, released);
    }
    p.commit("Store both manifests");
    p.write("design/divide.c", "/* proposed change */");
    assert!(codes(&p.fail(&["check", "--config", "divide-kit"], 1)).contains("stale"));
    p.ok(&["check", "--config", "shift-kit"]);
    for (name, release) in releases {
        assert_eq!(p.ok(&["verify", name]), release);
    }
}

#[test]
fn impact_rejects_an_explicit_pin_outside_the_selected_design() {
    let p = alternatives();
    let result = p.fail(&["impact", "divide-fw@1", "--config", "shift-kit"], 2);
    assert!(codes(&result).contains("unknown"));
    p.fail(&["impact", "divide-fw", "--config", "shift-kit"], 2);
}

#[test]
fn a_result_for_another_design_cannot_clear_a_failed_trial() {
    let p = alternatives();
    p.write("design/bench.log", "Unexpected level for input 256");
    p.save("bench","evidence","On target",json!({"test":"host@1","subjects":["divide-fw@1"],
        "observed":"Unexpected level","conditions":"Host","outcome":"fail","sources":["design/bench.log"]}));
    let divide = &["check", "--config", "divide-kit"];
    let shift = &["check", "--config", "shift-kit"];
    assert!(codes(&p.fail(divide, 1)).contains("conflicting-evidence"));
    p.ok(shift);
    p.write("design/bench.log", "The shift returned level 0");
    p.revise(
        "bench",
        json!({"subjects":["shift-fw@1"],"observed":"0","outcome":"pass"}),
    );
    p.ok(shift);
    assert!(codes(&p.fail(divide, 1)).contains("conflicting-evidence"));
}
