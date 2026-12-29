//! Build a disposable, synthetic register to time the installed CLI independently.
use clap::Parser;
use engtrace::{
    sources,
    store::{Store, init},
};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

/// Generate synthetic records with two offers per part and two of each card.
#[derive(Parser)]
struct Scale {
    /// New directory for this experiment.
    root: PathBuf,
    sheets: usize,
    per_sheet: usize,
    /// Number of assemblies above the card bank.
    depth: usize,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Scale {
        root,
        sheets,
        per_sheet,
        depth,
    } = Scale::parse();
    if sheets == 0 || per_sheet == 0 || depth == 0 {
        return Err("Supply positive dimensions".into());
    }
    fs::create_dir(&root)?;
    let root = root.canonicalize()?;
    fs::create_dir(root.join("native"))?;
    init(&root, "Scanner", &["native/**".into()], &[])?;
    let mut store = Store::load(&root)?;
    // Reuse a single index for setup. Timed CLI reads must reload the files.
    let mut insert = |data: Value| -> engtrace::error::Result<String> {
        let rec = store.save(data, Some("Synthetic fixture"), None, None, false)?;
        let pin = rec["pin"].as_str().unwrap().to_owned();
        let spec = sources::effective(&rec)?;
        store
            .heads
            .insert(spec["id"].as_str().unwrap().to_owned(), pin.clone());
        store.specs.insert(pin.clone(), spec);
        store.records.insert(pin.clone(), rec);
        Ok(pin)
    };
    insert(json!({
        "id":"read","kind":"need","title":"Read the sensor bank","origin":"Synthetic scale exercise",
        "criterion":"Assign every channel","conditions":"All banks","verification":"inspection"
    }))?;
    for (id, title) in [
        ("matrix", "Use a matrix of cards"),
        ("point", "Wire each input separately"),
    ] {
        insert(json!({"id":id,"kind":"proposal","title":title,"uses":["read@1"]}))?;
    }
    insert(json!({
        "id":"choice","kind":"decision","title":"Share each scan group",
        "options":["matrix@1","point@1"],"choice":"matrix@1","reason":"Reduce harness length",
        "assessment":{
            "without":"Cannot read a channel","existing":"No free points",
            "simpler":"Separate wiring exceeds the harness limit"
        }
    }))?;
    let (mut boards, mut cards, mut stock) = (vec![], vec![], vec![]);
    for sheet in 0..sheets {
        let mut components = json!({});
        let mut lines = vec![];
        for j in 0..per_sheet {
            let number = sheet * per_sheet + j;
            let mut part = json!({
                "id":format!("part-{number}"),"kind":"part","sku":format!("S{number}"),
                "title":format!("Sensor {number}"),"currency":"EUR","unit_cost":"0.12",
                "origin":"Initial estimate"
            });
            let previous = insert(part.clone())?;
            part["base"] = json!(previous);
            part["unit_cost"] = json!("0.10");
            part["origin"] = json!("Synthetic quote");
            let current = insert(part)?;
            let r = format!("U{j}");
            components[&r] = json!({
                "value":format!("S{number}"),"fields":{"Role":format!("Read channel {number}")},
                "pins":{"1":"COM","2":format!("DATA-{number}")}
            });
            lines.push(json!({"slot":r,"position":format!("sensor-{sheet}@1:{r}"),"item":current}));
            stock.push(json!({"item":previous,"qty":1}));
        }
        let path = format!("native/bank-{sheet}.json");
        fs::write(
            root.join(&path),
            json!({"components":components}).to_string(),
        )?;
        let board = insert(json!({
            "kind":"schematic","id":format!("sensor-{sheet}"),"title":format!("Bank {sheet}"),
            "uses":["matrix@1"],"read":{"path":path}
        }))?;
        let card = insert(json!({
            "kind":"bom","id":format!("card-{sheet}"),"title":format!("Card {sheet}"),
            "uses":[board],"lines":lines
        }))?;
        boards.push(board);
        cards.push(json!({"slot":format!("card-{sheet}"),"item":card,"qty":2}));
    }
    let mut top =
        insert(json!({"kind":"assembly","id":"bank","title":"Sensor bank","uses":boards}))?;
    for level in 0..depth {
        top = insert(json!({
            "kind":"assembly","id":format!("level-{level}"),
            "title":format!("Assembly level {level}"),"uses":[top]
        }))?;
    }
    insert(json!({
        "kind":"test","id":"readout","title":"Check the channel table","uses":["read@1"],
        "mode":"inspection","method":"Inspect connections","conditions":"All banks"
    }))?;
    fs::write(
        root.join("native/report.txt"),
        "Synthetic report for scale exercise",
    )?;
    insert(json!({
        "kind":"evidence","id":"report","title":"Readout report","test":"readout@1",
        "subjects":[top],"outcome":"pass","conditions":"All banks","observed":"All channels present",
        "sources":["native/report.txt"]
    }))?;
    insert(
        json!({"kind":"bom","id":"scanner","title":"All materials","uses":[top],"lines":cards}),
    )?;
    insert(
        json!({"kind":"stock","id":"shelf","title":"Stock","origin":"Synthetic count","items":stock}),
    )?;
    insert(json!({
        "kind":"configuration","id":"kit","title":"Scanner","variant":"array",
        "decisions":["choice@1"],"evidence":["report@1"],"roots":["scanner@1"]
    }))?;
    println!(
        "{} records, {} positions, {} levels",
        store.records.len(),
        sheets * per_sheet,
        depth
    );
    Ok(())
}
