//! Small, interpreter-free fixtures for the release regressions. The optional
//! integration tests apply the same assertions to the public example generator.
use super::*;

pub fn host() -> Project {
    let p = Project::new();
    p.ok(&[
        "init",
        "--name",
        "Host",
        "--control",
        "firmware/**",
        "--control",
        "checks/**",
    ]);
    p.write(
        "firmware/levels.c",
        include_str!("../../examples/firmware/firmware/levels.c"),
    );
    p.write(
        "firmware/levels.h",
        include_str!("../../examples/firmware/firmware/levels.h"),
    );
    p.write(
        "checks/host.c",
        include_str!("../../examples/firmware/checks/host.c"),
    );
    p.write(
        "checks/run.sh",
        r#"set -eu
out=$(mktemp -d)
trap 'rm -f "$out/host" && rmdir "$out"' EXIT
cc -std=c17 -Wall -Wextra -Werror -Ifirmware firmware/levels.c checks/host.c -o "$out/host"
"$out/host"
"#,
    );
    p.save(
        "display",
        "need",
        "Map all input codes",
        json!({"origin":"Exercise","criterion":"Eight equal levels",
        "conditions":"Host","verification":"native"}),
    );
    p.save(
        "levels",
        "software",
        "Select the level",
        json!({"uses":["display@1"],"sources":["firmware/levels.c","firmware/levels.h"]}),
    );
    p.save("host","test","Exercise every code",json!({"uses":["display@1"],"mode":"native",
        "conditions":"Host","method":"Compare with integer division","sources":["checks/host.c","checks/run.sh"]}));
    let mut run = p.command();
    run.args([
        "run",
        "--id",
        "host-run",
        "--test",
        "host@1",
        "--subject",
        "levels@1",
        "--tool",
        "Host cc",
        "--reviewed-by",
        "tester",
        "--capture-stdout",
        "--",
        "sh",
        "checks/run.sh",
    ]);
    // The host compile and run exceeded 30 seconds on an Intel Mac runner.
    // Give this step the same allowance as the generated firmware example.
    reply_with_timeout(&mut run, None, 0, 90);
    p.save(
        "kit",
        "configuration",
        "Host",
        json!({"variant":"host","roots":["levels@1"],"evidence":["host-run@1"]}),
    );
    baseline(p)
}

pub fn bench() -> Project {
    let p = Project::new();
    p.ok(&[
        "init",
        "--name",
        "Bench",
        "--control",
        "checks/**",
        "--control",
        "electrical/**",
        "--control",
        "mechanical/**",
        "--ignore",
        "**/__pycache__/**",
        "--ignore",
        "**/*.kicad_prl",
    ]);
    p.write(
        "electrical/input.xml",
        include_str!("../../examples/kicad/sense_divider.xml"),
    );
    p.write(
        "electrical/input.kicad_sch",
        include_bytes!("../../examples/kicad/sense_divider.kicad_sch"),
    );
    p.write("electrical/layout.txt", "Annotated layout A");
    p.write(
        "mechanical/interface.json",
        include_str!("../../examples/reader/mechanical/interface.json"),
    );
    for (id, criterion) in [
        ("sample", "Scale by one half"),
        ("seat", "Leave a radial gap"),
    ] {
        p.save(
            id,
            "need",
            criterion,
            json!({"origin":"Bench exercise","criterion":criterion,
            "conditions":"Worst limits","verification":"calculation"}),
        );
    }
    p.save(
        "divider",
        "proposal",
        "Passive divider",
        json!({"uses":["sample@1"]}),
    );
    p.draft(
        "buffer",
        "proposal",
        "Buffered divider",
        json!({"uses":["sample@1"]}),
    );
    p.save("architecture","decision","Select passive divider",json!({"choice":"divider@1",
        "options":["divider@1","buffer@1"],"reason":"Use two components",
        "assessment":{"without":"Full input appears","existing":"No other stage","simpler":"A wire does not divide"}}));
    p.save("circuit","schematic","Divider",json!({"uses":["divider@1"],
        "sources":["electrical/input.kicad_sch"],"read":{"path":"electrical/input.xml","format":"kicad"},
        "roles":[{"refs":["J1"],"title":"Supply"},{"refs":["TP1"],"title":"Probe"},{"refs":["H1"],"title":"Mount"}]}));
    p.save(
        "board",
        "pcb",
        "Route divider",
        json!({"uses":["circuit@1"],"goal":"Short traces",
        "constraints":["Probe access"],"sources":["electrical/layout.txt"]}),
    );
    p.save(
        "mount",
        "interface",
        "Two posts",
        json!({"uses":["seat@1"],"read":{"path":"mechanical/interface.json"},
        "verification":"calculation"}),
    );
    for name in ["carrier", "cover"] {
        let path = format!("mechanical/{name}.txt");
        p.write(&path, format!("Drawing for {name}"));
        p.save(
            name,
            "mechanical",
            name,
            json!({"uses":["mount@1"],"sources":[path]}),
        );
    }
    // Supplied reports exercise trace validity. Native tests run the calculators.
    for (id, uses, subjects, report) in [
        (
            "ratio",
            json!(["sample@1"]),
            json!(["board@1", "circuit@1"]),
            "Unloaded ratio 0.495 to 0.505",
        ),
        (
            "fit",
            json!(["seat@1", "mount@1"]),
            json!(["carrier@1", "cover@1"]),
            "Radial clearance 0.1700 mm",
        ),
    ] {
        let path = format!("checks/{id}.txt");
        p.write(&path, report);
        p.save(id,"test",id,json!({"mode":"calculation","method":"Evaluate endpoints","conditions":"Worst limits","uses":uses}));
        p.save(
            &format!("{id}-run"),
            "evidence",
            "Analytical report",
            json!({"test":format!("{id}@1"),"subjects":subjects,
            "conditions":"Worst limits","outcome":"pass","observed":report,"sources":[path]}),
        );
    }
    p.save(
        "device",
        "assembly",
        "Complete reader",
        json!({"uses":["board@1","carrier@1","cover@1"]}),
    );
    for id in ["film", "filter", "header", "blank", "body", "lid"] {
        p.save(
            id,
            "part",
            id,
            json!({"sku":id,"origin":"Fixture estimate","currency":"EUR","unit_cost":"1"}),
        );
    }
    let mut lines:Vec<_>=[("R1","film"),("R2","film"),("C1","filter"),("J1","header")].into_iter()
        .map(|(slot,id)|json!({"slot":slot,"item":format!("{id}@1"),"position":format!("circuit@1:{slot}")})).collect();
    lines.push(json!({"slot":"pcb","item":"blank@1","design":"board@1","role":"Carry circuit"}));
    p.save("populated","bom","Populated board",json!({"uses":["board@1"],"lines":lines,
        "omit":[{"position":"circuit@1:H1","reason":"Hole"},{"position":"circuit@1:TP1","reason":"Copper"}]}));
    p.save(
        "materials",
        "bom",
        "Reader kit",
        json!({"uses":["device@1"],"lines":[
            {"slot":"reader","item":"populated@1"},
            {"slot":"carrier","item":"body@1","design":"carrier@1","role":"Hold board"},
            {"slot":"cover","item":"lid@1","design":"cover@1","role":"Close case"}
        ]}),
    );
    p.save(
        "kit",
        "configuration",
        "Bench assembly",
        json!({"roots":["materials@1"],"variant":"bench",
        "decisions":["architecture@1"],"evidence":["ratio-run@1","fit-run@1"]}),
    );
    baseline(p)
}

fn baseline(p: Project) -> Project {
    p.git(&["init", "-q"]);
    p.commit("Save example inputs");
    p.ok(&["release", "baseline", "kit@1"]);
    p
}

pub fn generated(profile: &str, native: bool) -> Project {
    let mut p = Project::new();
    let mut cmd = std::process::Command::new("python3");
    p.isolate(&mut cmd);
    cmd.env("ENGTRACE_BIN", binary()).current_dir(&p.root);
    p.root = p.root.join(profile);
    cmd.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/create.py"))
        .arg(profile)
        .arg(&p.root);
    if native {
        cmd.arg("--native");
    }
    let output = run_with_timeout(&mut cmd, None, 90);
    assert!(
        output.status.success(),
        "{cmd:?}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    baseline(p)
}
