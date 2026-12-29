//! A reviewed light sensor board with a divider, a board reuse claim and a placed BOM.

use super::*;

/// Build the reader project. Return the configuration fields and the BOM lines.
pub fn reader(p: &Project) -> (Value, Value) {
    p.init();
    p.save(
        "read",
        "need",
        "Sense light",
        json!({
            "origin": "Operator",
            "criterion": "Eight levels",
            "verification": "simulation",
            "conditions": "Model at room temperature",
        }),
    );
    p.save(
        "divider",
        "proposal",
        "Use a ratio",
        json!({"uses": ["read@1"]}),
    );
    p.draft(
        "adc",
        "proposal",
        "Use an external converter",
        json!({"uses": ["read@1"]}),
    );
    p.save(
        "select",
        "decision",
        "Use the divider",
        json!({
            "choice": "divider@1",
            "options": ["divider@1", "adc@1"],
            "reason": "No extra control bus",
            "assessment": {
                "without": "The input is out of scale.",
                "existing": "Only a raw input exists.",
                "simpler": "A wire does not divide the voltage.",
            },
        }),
    );
    p.save(
        "channels",
        "interface",
        "ADC channel map",
        json!({"uses": ["read@1"]}),
    );
    p.write("design/source.txt", "netlist generator");
    let positions = json!({
        "components": {
            "R1": {
                "value": "10k",
                "pins": {"1": "high", "2": "out"},
                "fields": {"Role": "Bias high"},
            },
            "R2": {
                "value": "10k",
                "pins": {"1": "out", "2": "low"},
                "fields": {"Role": "Bias low"},
            },
        },
    });
    p.write("design/positions.json", positions.to_string());
    p.save(
        "circuit",
        "schematic",
        "Reader circuit",
        json!({
            "uses": ["divider@1", "channels@1"],
            "sources": ["design/source.txt"],
            "read": {"path": "design/positions.json"},
        }),
    );
    p.write("design/board.txt", "board A");
    p.save(
        "board",
        "pcb",
        "Reader",
        json!({
            "uses": ["circuit@1"],
            "sources": ["design/board.txt"],
            "goal": "Minimize routing length",
            "constraints": ["Keep sensor access"],
        }),
    );
    p.write("design/source.txt", "netlist generator with a comment");
    p.review(p.edit("circuit"));
    p.save(
        "reuse",
        "compatibility",
        "Keep board",
        json!({
            "board": "board@1",
            "previous": "circuit@1",
            "replacement": "circuit@2",
            "reason": "No net or footprint changed",
            "conditions": "Board A",
        }),
    );
    p.save(
        "res",
        "part",
        "Thin film",
        json!({
            "sku": "R10",
            "unit_cost": "0.07",
            "currency": "EUR",
            "origin": "Lot quote",
        }),
    );
    let lines = json!([
        {"item": "res@1", "slot": "R1", "position": "circuit@2:R1"},
        {"item": "res@1", "slot": "R2", "position": "circuit@2:R2"},
    ]);
    p.save(
        "parts",
        "bom",
        "Reader parts",
        json!({
            "uses": ["board@1"],
            "lines": lines,
            "omit": [{"design": "board@1", "reason": "The fixture supplies the bare board."}],
        }),
    );
    p.save(
        "sweep",
        "test",
        "Sweep",
        json!({
            "mode": "simulation",
            "uses": ["read@1"],
            "method": "Evaluate ratio",
            "conditions": "Room temperature",
        }),
    );
    p.write("design/sweep.txt", "8 levels at room temperature");
    p.save(
        "result",
        "evidence",
        "Sweep result",
        json!({
            "test": "sweep@1",
            "subjects": ["board@1", "circuit@2"],
            "sources": ["design/sweep.txt"],
            "observed": "Eight levels",
            "conditions": "Room temperature",
            "outcome": "pass",
        }),
    );
    let config = json!({
        "variant": "normal",
        "roots": ["parts@1"],
        "evidence": ["result@1"],
        "compatibility": ["reuse@1"],
        "decisions": ["select@1"],
    });
    p.save("reader", "configuration", "Reader", config.clone());
    (config, lines)
}
