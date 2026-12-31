//! A bounded S-expression reader. Only direct children are occurrences.
//! Library definitions nested under lib_symbols must not become installed parts.
use super::{Report, Scan};
use serde_json::{Value, json};
use std::collections::BTreeSet;

struct Node<'a> {
    tag: &'a str,
    atoms: Vec<&'a str>,
    children: Vec<Node<'a>>,
}

fn atom<'a>(s: &mut &'a str) -> Option<&'a str> {
    if let Some(t) = s.strip_prefix('"') {
        let mut escape = false;
        for (i, c) in t.char_indices() {
            if !escape && c == '"' {
                *s = &t[i + 1..];
                return Some(&t[..i]);
            }
            escape = !escape && c == '\\';
        }
        None
    } else {
        let i = s.find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"'))?;
        if i == 0 {
            return None;
        }
        let (word, rest) = s.split_at(i);
        *s = rest;
        Some(word)
    }
}

impl<'a> Node<'a> {
    fn parse(s: &mut &'a str, depth: u8, limit: &mut usize) -> Option<Self> {
        if depth == 0 || *limit == 0 {
            return None;
        }
        *limit -= 1;
        *s = s.strip_prefix('(')?.trim_start();
        let mut node = Self {
            tag: atom(s)?,
            atoms: Vec::new(),
            children: Vec::new(),
        };
        loop {
            *s = s.trim_start();
            match s.as_bytes().first()? {
                b')' => {
                    *s = &s[1..];
                    return Some(node);
                }
                b'(' => node.children.push(Self::parse(s, depth - 1, limit)?),
                _ => node.atoms.push(atom(s)?),
            }
        }
    }
    fn all(&self, name: &str) -> impl Iterator<Item = &Self> {
        self.children.iter().filter(move |n| n.tag == name)
    }
    fn child(&self, name: &str) -> Option<&Self> {
        self.all(name).next()
    }
    fn val(&self, name: &str) -> Option<&'a str> {
        self.child(name)?.atoms.first().copied()
    }
    fn property(&self, name: &str) -> Option<&'a str> {
        self.all("property")
            .find(|p| p.atoms.first() == Some(&name))?
            .atoms
            .get(1)
            .copied()
    }
    fn number(&self, index: usize) -> Option<f64> {
        self.atoms
            .get(index)?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && v.abs() < 1e6)
    }
    fn point(&self, name: &str) -> Option<[f64; 2]> {
        let at = self.child(name)?;
        Some([at.number(0)?, at.number(1)?])
    }
}

fn outline(root: &Node<'_>) -> Option<([f64; 2], [f64; 2])> {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for edge in root
        .children
        .iter()
        .filter(|c| c.val("layer") == Some("Edge.Cuts"))
    {
        // An arc can extend beyond both endpoints.
        if !matches!(edge.tag, "gr_rect" | "gr_line") {
            return None;
        }
        for p in [edge.point("start")?, edge.point("end")?] {
            for i in 0..2 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
    }
    (max[0] > min[0] && max[1] > min[1]).then_some((min, [max[0] - min[0], max[1] - min[1]]))
}

pub(super) fn read(scan: &Scan, report: &mut Report, path: &str, mut text: &str) -> Option<Value> {
    let root = Node::parse(&mut text, 96, &mut 350_000)?;
    if !text.trim().is_empty() {
        return None;
    }
    let board = path.ends_with(".kicad_pcb");
    let (tag, kind) = if board {
        ("footprint", "board")
    } else {
        ("symbol", "schematic")
    };
    let version = root.val("version")?;
    if !matches!(
        (root.tag, board, version),
        ("kicad_pcb", true, "20260206" | "20241229" | "20240108")
            | ("kicad_sch", false, "20260306" | "20250114" | "20231120")
    ) {
        return None;
    }
    let bounds = outline(&root);
    let mut occurrences = Vec::new();
    let mut holes = Vec::new();
    let mut ids = BTreeSet::new();
    let mut pattern_known = bounds.is_some();
    for component in root.all(tag) {
        let reference = component.property("Reference");
        let uuid = component.val("uuid");
        if uuid.is_none() || !ids.insert(uuid) {
            report.gaps.push(format!(
                "{path}: absent or ambiguous occurrence UUID for {reference:?}"
            ));
        }
        let at = component.point("at");
        let mut pads = Vec::new();
        for pad in component.all("pad") {
            let offset = pad.point("at");
            let drill = pad.child("drill").and_then(|d| d.number(0));
            pads.push(json!({"number":pad.atoms.first(),"type":pad.atoms.get(1),"uuid":pad.val("uuid"),"net":pad.val("net"),"offset_mm":offset,"drill_mm":drill,"size_mm":pad.point("size")}));
            if pad.atoms.get(1) == Some(&"np_thru_hole") {
                if let (Some(at), Some(([x, y], _)), Some(d), Some([0., 0.])) =
                    (at, bounds, drill, offset)
                    && d > 0.
                    && pad
                        .child("drill")
                        .is_some_and(|drill| drill.child("offset").is_none())
                {
                    holes.push(json!({"reference":reference,"uuid":uuid,"pad_uuid":pad.val("uuid"),"board_mm":at,"local_mm":[at[0]-x,at[1]-y],"diameter_mm":d}));
                } else {
                    pattern_known = false;
                }
            }
        }
        let models: Vec<_> = component
            .all("model")
            .filter_map(|m| m.atoms.first().copied())
            .collect();
        for model in &models {
            report.link(
                scan,
                path,
                model.trim_start_matches("${KIPRJMOD}/"),
                "footprint model",
            );
        }
        if let Some(sheet) = component.val("sheetfile") {
            report.link(scan, path, sheet, "schematic sheet");
        }
        let paths=component.child("instances").into_iter().flat_map(|i|i.all("project")).flat_map(|p|p.all("path"))
            .map(|p|json!({"path":p.atoms.first(),"reference":p.val("reference"),"unit":p.val("unit")})).collect::<Vec<_>>();
        occurrences.push(
            json!({"reference":reference,"uuid":uuid,"path":component.val("path"),"instances":paths,
            "library":if board{component.atoms.first().copied()}else{component.val("lib_id")},
            "value":component.property("Value"),"sheet":component.val("sheetfile"),"at_mm":at,
            "angle_deg":component.child("at").and_then(|n|n.number(2)).unwrap_or(0.0),
            "layer":component.val("layer"),"dnp":component.val("dnp"),"pads":pads,"models":models}),
        );
    }
    for sheet in root.all("sheet") {
        if let Some(name) = sheet
            .property("Sheetfile")
            .or_else(|| sheet.property("Sheet file"))
        {
            report.link(scan, path, name, "hierarchical sheet");
        }
    }
    let stack=root.child("setup").and_then(|s|s.child("stackup")).into_iter().flat_map(|s|s.all("layer"))
        .map(|l|json!({"layer":l.atoms.first(),"type":l.val("type"),"thickness_mm":l.child("thickness").and_then(|n|n.number(0))})).collect::<Vec<_>>();
    Some(
        json!({"path":path,"kind":kind,"version":version,"generator":root.val("generator"),
        "generator_version":root.val("generator_version"),"uuid":root.val("uuid"),"units":"mm",
        "frame":if board{"KiCad top view, x right, y down"}else{"sheet"},
        "origin_mm":bounds.map(|b|b.0),"outline_mm":bounds.map(|b|b.1),"thickness_mm":root.child("general").and_then(|n|n.child("thickness")).and_then(|n|n.number(0)),
        "stack":stack,"occurrences":occurrences,"holes":holes,"pattern_known":pattern_known}),
    )
}

pub(super) fn associate(scan: &Scan, report: &mut Report) {
    let mut symbols = std::collections::BTreeMap::<String, Vec<Value>>::new();
    for sheet in report.facts.iter().filter(|f| f["kind"] == "schematic") {
        for symbol in sheet["occurrences"].as_array().into_iter().flatten() {
            if let Some(uuid) = symbol["uuid"].as_str() {
                symbols.entry(uuid.into()).or_default().push(json!({"path":sheet["path"],"sha256":sheet["sha256"],"reference":symbol["reference"],"uuid":uuid}));
            }
        }
    }
    let mut edges = BTreeSet::new();
    for board in report.facts.iter_mut().filter(|f| f["kind"] == "board") {
        let path = board["path"].as_str().unwrap().to_owned();
        for occurrence in board["occurrences"].as_array_mut().into_iter().flatten() {
            let Some(uuid) = occurrence["path"]
                .as_str()
                .and_then(|p| p.rsplit('/').next())
            else {
                continue;
            };
            let candidates = symbols.get(uuid).map(Vec::as_slice).unwrap_or(&[]);
            let [symbol] = candidates else {
                report
                    .gaps
                    .push(format!("{path}: symbol {uuid} missing or ambiguous"));
                continue;
            };
            edges.insert((symbol["path"].as_str().unwrap().to_owned(), path.clone()));
            occurrence["symbol"] = symbol.clone();
        }
    }
    for (from, to) in edges {
        report.edge(scan, &from, &to, "symbol UUID");
    }
}
