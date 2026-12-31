use super::{Report, Scan};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn literal(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() < 1e6)
}

// Only compare literal, centred rectangular cuts in the hood profile.
// Neither a Python expression evaluator nor a CAD solver.
pub(super) fn hood(text: &str) -> Option<Value> {
    let body = text.split_once("def hood():")?.1;
    let lines = body
        .lines()
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .collect::<Vec<_>>();
    if lines.len() != 4 || lines[0] != "part = plate(FACE, FACE+GAP+SKIN)" {
        return None;
    }
    let cut = |line: &str, prefix: &str, z: &str| -> Option<[f64; 2]> {
        let args = line
            .strip_prefix(prefix)?
            .strip_suffix("))")?
            .split(',')
            .map(str::trim)
            .collect::<Vec<_>>();
        if args.len() != 5 || args[2] != "FACE-1" || args[3] != z || literal(args[0])? <= 0. {
            return None;
        }
        let width = literal(args[1])?;
        let y = literal(args[4].strip_prefix("y=")?)?;
        (width > 0.).then_some([y - width / 2., y + width / 2.])
    };
    let air = cut(lines[1], "part = part.cut(block(", "FACE+GAP")?;
    let lower = cut(lines[2], "part = part.cut(block(", "FACE+GAP")?;
    let vent = cut(lines[3], "return part.cut(block(", "FACE+GAP+SKIN+1")?;
    if lower[1] >= air[0] {
        return None;
    }
    let wall = (air[0] - vent[1]).max(vent[0] - air[1]).max(0.);
    Some(
        json!({"kind":"hood-profile","frame":"block centre Y","units":"assumed mm","cavity_mm":air,
        "opening_mm":vent,"wall_mm":wall,"nominal_contact":wall==0.,
        "limits":"Only the direct Y passage. Check air exchange before setting the host startup rule. Test the actual hood with a wet control. A solid plate cannot substitute."}),
    )
}

// Read literal command arguments only. Do not expand shell or Make variables.
fn word<'a>(args: &mut &'a str) -> Option<&'a str> {
    let text = args.trim_start();
    let first = text.chars().next()?;
    if matches!(first, '"' | '\'') {
        let (value, rest) = text[1..].split_once(first)?;
        *args = rest;
        return Some(value);
    }
    let end = text
        .find(|c: char| {
            c.is_whitespace()
                || matches!(c, '`' | ';' | '#' | '|' | '&' | '"' | '\'')
                || c == '=' && text.starts_with("--")
        })
        .unwrap_or(text.len());
    if end == 0 {
        return None;
    }
    let (value, rest) = text.split_at(end);
    *args = rest.strip_prefix('=').unwrap_or(rest);
    Some(value.trim_end_matches(['.', ',', ':', ')', ']']))
}

pub(super) fn exports(scan: &Scan, report: &mut Report, path: &str, text: &str) {
    if !text.contains("kicad-cli") {
        return;
    }
    let joined = text.replace("\\\r\n", "").replace("\\\n", "");
    for line in joined.lines() {
        for mut args in line.split("kicad-cli").skip(1) {
            if ["pcb", "export", "step"]
                .into_iter()
                .all(|s| word(&mut args) == Some(s))
            {
                export(scan, report, path, args);
            }
        }
    }
}

fn export(scan: &Scan, report: &mut Report, path: &str, mut args: &str) {
    let mut board = None;
    let mut output = None;
    let mut origin = None;
    let mut ambiguous = false;
    while let Some(arg) = word(&mut args) {
        match arg {
            "-o" | "--output" => {
                ambiguous |= output.is_some();
                output = word(&mut args);
            }
            "--user-origin" => {
                origin = word(&mut args).and_then(|s| {
                    let (x, y) = s.strip_suffix("mm")?.split_once('x')?;
                    Some([literal(x)?, literal(y)?])
                });
            }
            name if name.ends_with(".kicad_pcb") => ambiguous |= board.replace(name).is_some(),
            _ => (),
        }
    }
    let fixed =
        |name: &&str| !ambiguous && !name.is_empty() && !name.contains(['$', '*', '?', '\\', '`']);
    let (Some(board), Some(output)) = (board.filter(fixed), output.filter(fixed)) else {
        report
            .gaps
            .push(format!("{path}: unresolved KiCad STEP export command"));
        return;
    };
    let from = report.resolve(scan, path, board);
    let to = report.resolve(scan, path, output);
    report.edge(scan, &from, &to, "board export");
    report.facts.push(
        json!({"kind":"board-export","path":path,"source":from,"output":to,"origin_mm":origin,
        "basis":"documented command","correspondence":"unverified"}),
    );
}

// These are local STEP axis declarations. Their entity numbers have file scope.
// Assembly constraints and the global placement hierarchy require a CAD reader.
fn axes(text: &str) -> Vec<Value> {
    let mut vectors = BTreeMap::new();
    let mut axes = Vec::new();
    for record in text
        .split(';')
        .map(str::trim)
        .filter(|s| s.starts_with('#'))
    {
        let Some((id, body)) = record.split_once('=') else {
            continue;
        };
        let body = body.trim();
        if body.starts_with("CARTESIAN_POINT(") || body.starts_with("DIRECTION(") {
            if let Some((_, numbers)) = body.rsplit_once('(')
                && let Some(data) = numbers.strip_suffix("))")
                && let Some(values) = data.split(',').map(literal).collect::<Option<Vec<_>>>()
                && values.len() == 3
            {
                vectors.insert(id.trim(), values);
            }
        } else if body.starts_with("AXIS2_PLACEMENT_3D(") && axes.len() < 512 {
            let parts = body
                .trim_end_matches(')')
                .split(',')
                .map(str::trim)
                .collect::<Vec<_>>();
            if let [_, origin, z, x] = parts.as_slice() {
                axes.push((id.trim(), *origin, *z, *x));
            }
        }
    }
    axes.into_iter().map(|(id,p,z,x)|json!({"entity":id,"origin":vectors.get(p),"z":vectors.get(z),"x":vectors.get(x)})).collect()
}

pub(super) fn neutral(text: &str) -> Option<Value> {
    if !text.trim_start().starts_with("ISO-10303-21;")
        || !text.trim_end().ends_with("END-ISO-10303-21;")
    {
        return None;
    }
    let header = text.split_once("FILE_SCHEMA(")?.1.split_once(';')?.0;
    // A millimetre declaration can be the base of a converted length.
    // Angular conversions do not affect the length declaration.
    let converted = text.split(';').any(|entity| {
        entity.contains("CONVERSION_BASED_UNIT")
            && !entity.contains("PLANE_ANGLE_UNIT")
            && !entity.contains("SOLID_ANGLE_UNIT")
    });
    let units = if !converted && text.contains("SI_UNIT(.MILLI.,.METRE.)") {
        "mm declaration"
    } else {
        "unknown"
    };
    let products: Vec<_> = text
        .lines()
        .filter_map(|s| {
            s.split_once("= PRODUCT('")
                .and_then(|(_, v)| v.split_once('\''))
                .map(|(name, _)| name)
        })
        .take(256)
        .collect();
    Some(
        json!({"kind":"neutral","schema":header,"units":units,"products":products,"placements":axes(text),"placement_count":text.matches("AXIS2_PLACEMENT_3D(").count(),
        "parametric":false,"regeneration":"unknown","correspondence":"unverified","scope":"STEP declarations only"}),
    )
}

// The envelope uses decimal millimetres. Round both representations to a nanometre
// before sorting the complete multiset. List order is never feature identity.
fn nm(n: &Value) -> Option<i64> {
    let v = n.as_f64()?;
    (v.abs() < 1e6).then_some((v * 1e6).round() as i64)
}
type Pattern = Vec<[i64; 3]>;
fn pattern(holes: &Value, local: bool) -> Option<Pattern> {
    let mut list = Vec::new();
    for h in holes.as_array()? {
        let (x, y) = if local {
            (&h["local_mm"][0], &h["local_mm"][1])
        } else {
            (&h["x_mm"], &h["y_mm"])
        };
        let d = nm(&h["diameter_mm"])?;
        if d <= 0 {
            return None;
        }
        list.push([nm(x)?, nm(y)?, d]);
    }
    list.sort();
    (!list.is_empty()).then_some(list)
}

fn stands(
    scan: &Scan,
    report: &mut Report,
    path: &str,
    name: &str,
    height: i64,
    native: &Pattern,
    reported: &Pattern,
) -> Option<Value> {
    // Recognize this placement rule only when its input, grouping and cut are present.
    let (part, _) = scan.texts.iter().find(|(p, s)| {
        p.ends_with(".py")
            && s.contains(&format!(
                "cw_holes = [(CW_LX - by, bx, d) for bx, by, d in board_holes(\"{name}\")]"
            ))
            && s.contains("enumerate(sorted({h[0] for h in cw_holes}))")
            && s.contains("CW_Z0 + hby)")
            && s.contains("if abs(hbx - bx) < 1e-3")
            && s.contains("\"cw_board_stand\"")
    })?;
    report.edge(scan, path, part, "stand placement");
    let (export, _) = scan.texts.iter().find(|(p, s)| {
        p.ends_with(".py")
            && s.contains("if part.pid in manifest[\"parts\"]")
            && s.contains("export_step(labelled(part, part.pid)")
    })?;
    report.edge(scan, part, export, "one shape per part ID");
    let group = |holes: &Pattern| {
        let mut groups = BTreeMap::<i64, Vec<i64>>::new();
        for [x, y, _] in holes {
            groups.entry(height - y).or_default().push(*x);
        }
        groups
    };
    let drawing = group(reported);
    let instances = group(native);
    if drawing
        .keys()
        .zip(drawing.keys().skip(1))
        .any(|(a, b)| b - a < 1000)
    {
        return None;
    }
    let first = drawing.first_key_value()?.1;
    let mm = |v: &Vec<i64>| v.iter().map(|n| *n as f64 / 1e6).collect::<Vec<_>>();
    let occurrences=instances.iter().map(|(x,heights)|json!({"x_from_board_left_mm":*x as f64/1e6,"local_z_mm":mm(heights),"matches_first":heights==first})).collect::<Vec<_>>();
    let equal = drawing == instances && instances.values().all(|v| v == first);
    Some(
        json!({"path":part,"exporter":export,"frame":"X = board height - y, Z = x relative to board base",
        "first_local_z_mm":mm(first),"occurrences":occurrences,"comparison":if equal{"equal"}else{"different"},
        "scope":"Nominal drill centre heights from the source rule. No solid or released shape verified."}),
    )
}

pub(super) fn envelope(scan: &Scan, report: &mut Report, path: &str, doc: &Value) {
    for (name, data) in doc["boards"].as_object().into_iter().flatten() {
        if data.get("mounting_holes").is_none() {
            continue;
        }
        let mut candidates = scan.entries.keys().filter(|p| {
            p.ends_with(".kicad_pcb")
                && Path::new(p).file_stem().is_some_and(|s| s == name.as_str())
        });
        let mut fact = json!({"kind":"mounting-pattern","path":path,"board":name,"units":doc["units"],"frame":doc["coordinates"],"revision":doc["revision"],
            "comparison":"unknown","identity":"no identity from list order","reported":data["mounting_holes"]});
        let compare = |report: &mut Report, fact: &mut Value| -> Option<()> {
            let board = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            report.edge(scan, board, path, "mounting envelope");
            let read = report
                .facts
                .iter()
                .find(|f| f["path"] == *board && f["kind"] == "board")?;
            fact["source"] = json!(board);
            fact["origin_mm"] = read["origin_mm"].clone();
            fact["holes"] = read["holes"].clone();
            if read["pattern_known"] != true
                || !doc["units"].as_str()?.split(',').any(|s| s.trim() == "mm")
                || !doc["coordinates"].as_str()?.starts_with(
                    "board origin at the top left corner of the outline, x to the right, y down",
                )
            {
                return None;
            }
            let height = nm(&data["outline"]["height_y_mm"])?;
            if nm(&read["outline_mm"][1])? != height
                || nm(&read["outline_mm"][0])? != nm(&data["outline"]["width_x_mm"])?
            {
                return None;
            }
            let actual = pattern(&read["holes"], true)?;
            let expected = pattern(&data["mounting_holes"], false)?;
            fact["comparison"] = json!(if actual == expected {
                "equal"
            } else {
                "different"
            });
            fact["stands"] = stands(scan, report, path, name, height, &actual, &expected)
                .unwrap_or_else(|| json!({"comparison":"unknown"}));
            Some(())
        };
        let mut compare = compare;
        if compare(report, &mut fact).is_none() {
            report.gaps.push(format!(
                "{path}: {name} needs a unique readable board and compatible frame"
            ));
        } else if fact["comparison"] == "different" {
            report.gaps.push(format!(
                "{path}: stale or mismatched mounting pattern for {name}"
            ));
        }
        if fact["stands"]["comparison"] == "different" {
            report.gaps.push(format!(
                "{name}: compare every stand before reusing one drawing"
            ));
        }
        report.facts.push(fact);
    }
}
