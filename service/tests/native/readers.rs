use super::{Case, fact, has};
use serde_json::{Value, json};

fn compare(c: &Case, before: &Value) -> Value {
    c.ok(
        json!({"op":"native.inspect","checkpoint":c.rescan()["checkpoint"],
        "previous":before["checkpoint"]}),
    )
}

#[test]
fn a_solver_change_reaches_consumers_of_its_raw_results_only() {
    let c = Case::new();
    c.write("input/solver.py", "raise RuntimeError('do not run')");
    c.write("input/out/value.csv", "limit\n12");
    c.write("input/panel.step", "old panel");
    c.write("input/fit.md", "[Shape](panel.step)");
    c.write("input/noise.csv", "noise\n7");
    let base = c.adopt();
    let files = c.inspect(&base);
    let pin = |name| {
        files["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == name)
            .unwrap()["sha256"]
            .clone()
    };
    c.write(
        "work/out/run.json",
        json!({"schema":"etra.native/1","records":[{
            "kind":"simulation","tool":"Python","method":"sizing","environment":"fixture",
            "settings":{"tolerance":"0.001"},"defaults":"none","status":"exited","limits":"nominal",
            "inputs":{"../solver.py":pin("solver.py")},"raw":{"value.csv":pin("out/value.csv")}
        }]})
        .to_string(),
    );
    c.write("work/cad.json", json!({"schema":"etra.native/1","records":[{
        "kind":"export","tool":"CAD","settings":{},"units":"mm","frame":"part","status":"exited",
        "inputs":{"out/value.csv":pin("out/value.csv")},"outputs":{"panel.step":pin("panel.step")}
    }]}).to_string());
    c.write("work/observation.json", json!({"schema":"etra.native/1","records":[{
        "kind":"observation","inputs":{"solver.py":pin("solver.py")},"raw":{"noise.csv":pin("noise.csv")}
    }]}).to_string());
    let saved = c.rescan();
    c.write("work/solver.py", "raise RuntimeError('changed')");
    let report = compare(&c, &saved);
    assert!(
        !fact(&report, "simulation")["gaps"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for path in [
        "out/run.json",
        "out/value.csv",
        "cad.json",
        "panel.step",
        "fit.md",
    ] {
        assert!(
            has(&report["impact"], "path", path),
            "{path}: {}",
            report["impact"]
        );
    }
    // Raw instrument readings still stand on their own when a prediction changes.
    assert!(!has(&report["impact"], "path", "noise.csv"));
    assert_eq!(report["physical_credit"], false);
}

#[test]
fn step_length_conversion_makes_the_mm_base_ambiguous() {
    let c = Case::new();
    let step = |unit: &str| {
        format!(
            "ISO-10303-21;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n\
            #1=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));\n\
            {unit}\nEND-ISO-10303-21;"
        )
    };
    c.write(
        "input/units.step",
        step("#2=(CONVERSION_BASED_UNIT('DEGREE',#3) NAMED_UNIT(#4) PLANE_ANGLE_UNIT());"),
    );
    let base = c.adopt();
    assert_eq!(
        fact(&c.inspect(&base), "neutral")["units"],
        "mm declaration"
    );
    c.write(
        "work/units.step",
        step(
            "#2=(CONVERSION_BASED_UNIT('INCH',#3)
                LENGTH_UNIT() NAMED_UNIT(#4));
             #3=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#1);",
        ),
    );
    assert_eq!(fact(&c.inspect(&c.rescan()), "neutral")["units"], "unknown");
}

#[test]
fn unchanged_step_exports_remain_visible_across_command_formats() {
    let c = Case::new();
    let board = "(kicad_pcb(version 20260206)(general(thickness 1.6)))";
    c.write("input/my board.kicad_pcb", board);
    c.write(
        "input/README.md",
        r#"Run `kicad-cli pcb export step -o "my board.step" 'my board.kicad_pcb'`, then check the fit.
Also run kicad-cli pcb export step "my board.kicad_pcb" --output=manual.step."#,
    );
    c.write(
        "input/export.sh",
        "kicad-cli pcb export step \\\n  --output=shell.stp --user-origin 4x5mm \\\n  \"my board.kicad_pcb\" # export",
    );
    c.write(
        "input/Makefile",
        "board:\n\t@kicad-cli pcb export step 'my board.kicad_pcb' --output make.step\n",
    );
    let outputs = ["my board.step", "manual.step", "shell.stp", "make.step"];
    for output in outputs {
        c.write(
            &format!("input/{output}"),
            "ISO-10303-21;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nEND-ISO-10303-21;",
        );
    }
    let base = c.adopt();
    c.write("work/my board.kicad_pcb", board.replace("1.6", "1.2"));
    let report = compare(&c, &base);
    for output in outputs {
        assert!(
            report["impact"]
                .as_array()
                .unwrap()
                .iter()
                .any(|change| change["from"] == "my board.kicad_pcb"
                    && change["path"] == output
                    && change["reason"] == "source changed without a new export"),
            "{output}: {}",
            report["impact"]
        );
    }
    assert_eq!(report["missing"], json!([]));
    let shell = report["facts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "board-export" && f["path"] == "export.sh")
        .unwrap();
    assert_eq!(shell["origin_mm"], json!([4.0, 5.0]));
}

#[test]
fn dynamic_export_arguments_leave_a_gap_without_inventing_paths() {
    let c = Case::new();
    c.write(
        "input/Makefile",
        "board.step: board.kicad_pcb\n\tkicad-cli pcb export step -o $(OUT)/board.step board.kicad_pcb\n",
    );
    let report = c.inspect(&c.adopt());
    assert!(
        report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap.as_str().unwrap().contains("Makefile"))
    );
    assert!(!has(&report["dependencies"], "basis", "board export"));
    assert_eq!(report["missing"], json!([]));
}

#[test]
fn platformio_retains_indented_settings_and_stops_at_the_next_key() {
    let c = Case::new();
    c.write(
        "input/app/platformio.ini",
        "[env:test]
lib_deps =
  vendor/One@1.2
  ; a comment
  vendor/Two
build_flags = -DTEST
  -DLEVEL=2
  -Wall
board = test",
    );
    let report = c.inspect(&c.adopt());
    let settings = &fact(&report, "build-settings")["settings"];
    assert_eq!(settings["lib_deps"], "vendor/One@1.2\nvendor/Two");
    assert_eq!(settings["build_flags"], "-DTEST\n-DLEVEL=2\n-Wall");
    assert_eq!(settings["board"], "test");
}

#[test]
fn quoted_includes_search_the_local_directory_and_the_containing_project() {
    let c = Case::new();
    c.write("input/app/platformio.ini", "[env:test]\nboard = test\n");
    c.write(
        "input/app/src/sub/main.cpp",
        r#"#include "config.h"
#include "core.h"
#include "driver/io.h"
#include "local.h"
#include "conflict.h"
#include "absent.h""#,
    );
    let headers = [
        "include/config.h",
        "src/core.h",
        "lib/driver/io.h",
        "src/sub/local.h",
    ];
    for header in headers {
        c.write(&format!("input/app/{header}"), "#pragma once");
    }
    c.write("input/app/include/local.h", "#pragma once");
    c.write("input/app/include/conflict.h", "#pragma once");
    c.write("input/app/lib/conflict.h", "#pragma once");
    let report = c.inspect(&c.adopt());
    assert!(
        report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap.as_str().unwrap().contains("conflict.h"))
    );
    assert_eq!(
        report["missing"].as_array().unwrap().len(),
        1,
        "{}",
        report["missing"]
    );
    assert_eq!(report["missing"][0]["target"], "absent.h");
    let edges: Vec<_> = report["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["to"] == "app/src/sub/main.cpp" && e["basis"] == "local include")
        .collect();
    for header in headers {
        assert!(
            edges.iter().any(|e| e["from"] == format!("app/{header}")),
            "{header}: {edges:?}"
        );
    }
    assert!(!edges.iter().any(|e| e["from"] == "app/include/local.h"));
    assert!(
        !edges
            .iter()
            .any(|e| e["from"].as_str().unwrap().ends_with("conflict.h"))
    );
}

#[test]
fn schematic_notes_do_not_change_associated_footprint_interfaces() {
    let c = Case::new();
    let sheet = r#"(kicad_sch(version 20260306)(text "Note")(symbol(uuid sym)(property "Reference" "R1")))"#;
    c.write("input/unit.kicad_sch", sheet);
    c.write(
        "input/unit.kicad_pcb",
        r#"(kicad_pcb(version 20260206)(footprint "resistor"(uuid fp)(at 8 9)(path "/sym")))"#,
    );
    let base = c.adopt();
    c.write("work/unit.kicad_sch", sheet.replace("Note", "Updated"));
    let report = compare(&c, &base);
    assert_eq!(report["interface_changes"], json!([]));
    assert!(has(&report["impact"], "path", "unit.kicad_pcb"));
    c.write("work/unit.kicad_sch", sheet.replace("R1", "R2"));
    let changed = compare(&c, &base);
    assert!(has(&changed["interface_changes"], "uuid", "sym"));
    assert!(has(&changed["interface_changes"], "uuid", "fp"));
}

#[test]
fn arc_extrema_cannot_be_inferred_from_the_endpoints() {
    let c = Case::new();
    c.write(
        "input/unit.kicad_pcb",
        r#"(kicad_pcb(version 20260206)
        (gr_arc(start 10 5)(mid 5 10)(end 10 15)(layer "Edge.Cuts"))
        (gr_line(start 10 15)(end 20 15)(layer "Edge.Cuts"))
        (gr_line(start 20 15)(end 20 5)(layer "Edge.Cuts"))
        (gr_line(start 20 5)(end 10 5)(layer "Edge.Cuts"))
        (footprint "hole"(uuid hole)(at 12 7)(pad "" np_thru_hole circle(at 0 0)(drill 1))))"#,
    );
    let report = c.inspect(&c.adopt());
    let board = fact(&report, "board");
    assert_eq!(board["pattern_known"], false);
    assert!(board["origin_mm"].is_null() && board["outline_mm"].is_null());
    assert_eq!(board["holes"], json!([]));
}
