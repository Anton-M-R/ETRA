use super::{Report, Scan, cad, format, kicad};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

impl Report {
    pub(super) fn resolve(&mut self, scan: &Scan, path: &str, target: &str) -> String {
        let mut base = Path::new(path).parent().unwrap_or(Path::new("")).to_owned();
        for part in Path::new(target).components() {
            match part {
                std::path::Component::Normal(c) => base.push(c),
                std::path::Component::CurDir => (),
                std::path::Component::ParentDir if base.pop() => (),
                _ => {
                    base = target.into();
                    break;
                }
            }
        }
        let candidate = base.to_string_lossy().to_string();
        if scan.entries.contains_key(&candidate) {
            return candidate;
        }
        if scan.entries.contains_key(target) {
            return target.into();
        }
        self.missing
            .push(json!({"path":path,"target":target,"candidate":candidate}));
        candidate
    }
    pub(super) fn edge(&mut self, scan: &Scan, from: &str, to: &str, basis: &str) {
        self.dependencies.push(json!({"from":from,"to":to,"basis":basis,"confidence":"candidate",
            "source_sha256":scan.entries.get(from).map(|v|&v["sha256"]),"target_sha256":scan.entries.get(to).map(|v|&v["sha256"])}));
    }
    pub(super) fn link(&mut self, scan: &Scan, path: &str, target: &str, basis: &str) {
        let resolved = self.resolve(scan, path, target);
        self.edge(scan, &resolved, path, basis);
    }
}

fn declarations(scan: &Scan, report: &mut Report, path: &str, doc: &Value) {
    for item in doc["records"].as_array().into_iter().flatten() {
        let Some(kind) = item["kind"].as_str() else {
            report.gaps.push(format!("{path}: missing record kind"));
            continue;
        };
        let required: &[&str] = match kind {
            "assembly" => &[
                "document",
                "version",
                "element",
                "configuration",
                "occurrences",
                "units",
                "frame",
            ],
            "build" => &[
                "target",
                "toolchain",
                "settings",
                "dependencies",
                "inputs",
                "outputs",
                "status",
            ],
            "deployment" => &["image", "image_sha256", "unit", "status", "observation"],
            "simulation" => &[
                "inputs",
                "raw",
                "method",
                "tool",
                "settings",
                "environment",
                "status",
                "limits",
                "defaults",
            ],
            "observation" => &[
                "raw",
                "inputs",
                "method",
                "instrument",
                "calibration",
                "uncertainty",
                "clock",
                "controls",
                "status",
                "limits",
            ],
            "export" => &[
                "inputs", "outputs", "tool", "units", "frame", "settings", "status",
            ],
            _ => {
                report
                    .gaps
                    .push(format!("{path}: unrecognized record {kind}"));
                continue;
            }
        };
        let mut fact = json!({"path":path,"kind":kind,"declaration":item,"status":item["status"],"basis":"reported, unverified","observed_inputs":"unknown"});
        let mut missing = required
            .iter()
            .filter(|k| item[**k].is_null())
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let mut bindings = Vec::new();
        for key in ["inputs", "outputs", "raw"] {
            for (file, pin) in item[key].as_object().into_iter().flatten() {
                let resolved = report.resolve(scan, path, file);
                let actual = scan.entries.get(&resolved).map(|v| &v["sha256"]);
                let matches = actual.is_some_and(|v| v.is_string() && v == pin);
                bindings.push(json!({"role":key,"path":resolved,"expected":pin,"actual":actual,"matches":matches}));
                if !matches {
                    missing.push(format!("{key} {file} does not match"));
                }
                // A simulation produces its raw trace. An observation consumes one.
                if key == "outputs" || (key == "raw" && kind == "simulation") {
                    report.edge(scan, path, &resolved, kind);
                } else {
                    report.edge(scan, &resolved, path, kind);
                }
            }
        }
        if kind == "deployment" {
            fact["executing"] = json!("unknown");
            if let Some(image) = item["image"].as_str() {
                let resolved = report.resolve(scan, path, image);
                report.edge(scan, &resolved, path, "reported installation");
                if let Some(actual) = scan.entries.get(&resolved) {
                    let matches =
                        actual["sha256"].is_string() && actual["sha256"] == item["image_sha256"];
                    fact["image_match"] = json!(matches);
                    if !matches {
                        missing.push("disputed image".into());
                    }
                }
            }
        }
        if kind == "assembly" {
            let mut ids = std::collections::BTreeSet::new();
            if item["occurrences"].as_array().is_none_or(Vec::is_empty) {
                missing.push("no linked occurrences".into());
            }
            for occurrence in item["occurrences"].as_array().into_iter().flatten() {
                if !occurrence["id"]
                    .as_str()
                    .is_some_and(|id| !id.trim().is_empty() && ids.insert(id))
                {
                    missing.push("missing or duplicate occurrence ID".into());
                }
                let Some(file) = occurrence["path"].as_str() else {
                    missing.push("unavailable link".into());
                    continue;
                };
                let resolved = report.resolve(scan, path, file);
                report.edge(scan, &resolved, path, "placed part");
                if occurrence["version"].is_null()
                    || occurrence["placement"].is_null()
                    || !occurrence["sha256"].is_string()
                    || scan
                        .entries
                        .get(&resolved)
                        .is_none_or(|v| v["sha256"] != occurrence["sha256"])
                {
                    missing.push(format!("unresolved occurrence {file}"));
                }
            }
            fact["resolution"] = json!(if missing.is_empty() {
                "reported pins match retained files"
            } else {
                "mixed or incomplete"
            });
        }
        if !missing.is_empty() {
            report
                .gaps
                .push(format!("{path}: {kind}: {}", missing.join(", ")));
        }
        fact["bindings"] = json!(bindings);
        fact["gaps"] = json!(missing);
        report.facts.push(fact);
    }
}

fn build(scan: &Scan, report: &mut Report, path: &str, text: &str) {
    let mut section = "default";
    let mut settings = BTreeMap::<&str, BTreeMap<&str, String>>::new();
    let mut lines = text
        .lines()
        .map(|s| (s.len() - s.trim_start().len(), s.trim()))
        .filter(|(_, s)| !s.is_empty() && !s.starts_with(['#', ';']))
        .peekable();
    while let Some((indent, line)) = lines.next() {
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name;
        } else if let Some((name, value)) = line.split_once('=') {
            let key = name.trim();
            if matches!(
                key,
                "platform"
                    | "board"
                    | "framework"
                    | "build_flags"
                    | "lib_deps"
                    | "platform_packages"
                    | "extra_scripts"
                    | "board_build.mcu"
                    | "build_type"
            ) {
                let mut value = value.trim().to_owned();
                while let Some((_, next)) = lines.next_if(|(level, _)| *level > indent) {
                    if !value.is_empty() {
                        value.push('\n');
                    }
                    value.push_str(next);
                }
                settings.entry(section).or_default().insert(key, value);
            }
        }
    }
    for (name, settings) in settings {
        report.facts.push(json!({"path":path,"kind":"build-settings","environment":name,"settings":settings,"toolchain":"not observed"}));
    }
    let base = Path::new(path).parent().unwrap();
    let mut sources = Vec::new();
    let mut outputs = Vec::new();
    for file in scan
        .entries
        .keys()
        .filter(|s| Path::new(s).starts_with(base))
    {
        match format(file) {
            "firmware" | "build" if file != path => sources.push(file),
            "firmware-image" => outputs.push(file),
            _ => (),
        }
    }
    for file in sources {
        report.edge(scan, file, path, "possible build input");
    }
    for file in outputs {
        report.edge(scan, path, file, "possible image");
    }
}

fn local_include(scan: &Scan, report: &mut Report, path: &str, name: &str) {
    let dir = Path::new(path).parent().unwrap();
    let retained = |p: &Path| {
        scan.entries
            .get(p.to_str().unwrap())
            .is_some_and(|entry| entry["kind"] == "file")
    };
    if !retained(&dir.join(name)) {
        let project = dir
            .ancestors()
            .find(|root| retained(&root.join("platformio.ini")))
            .unwrap_or(Path::new(""));
        let mut headers = ["include", "src", "lib"]
            .into_iter()
            .map(|dir| project.join(dir).join(name))
            .filter(|p| retained(p));
        if let Some(header) = headers.next() {
            if headers.next().is_some() {
                report
                    .gaps
                    .push(format!("{path}: ambiguous local include {name}"));
            } else {
                report.edge(scan, header.to_str().unwrap(), path, "local include");
            }
            return;
        }
    }
    report.link(scan, path, name, "local include");
}

fn code(scan: &Scan, report: &mut Report, path: &str, text: &str) {
    let mut commands = Vec::new();
    for (i, line) in text.lines().map(str::trim).enumerate() {
        if let Some(name) = line
            .strip_prefix("#include")
            .map(str::trim)
            .and_then(|s| s.strip_prefix('"'))
            .and_then(|s| s.split_once('"'))
        {
            local_include(scan, report, path, name.0);
        }
        if let Some((command, args)) = line.split_once(char::is_whitespace) {
            match command.to_ascii_lowercase().as_str() {
                ".include" | ".lib" => {
                    if let Some(file) = args.split_whitespace().next() {
                        report.link(
                            scan,
                            path,
                            file.trim_matches(['\'', '"']),
                            "simulation include",
                        );
                    }
                }
                ".tran" | ".ac" | ".dc" | ".param" | ".options" | ".temp" | ".model" => {
                    commands.push(json!({"line":i+1,"setting":line}))
                }
                _ => (),
            }
        }
        if line.contains("importStep(")
            || line.contains("import_step(")
            || line.contains("read_text(")
            || line.contains("Path(")
            || line.starts_with("ENV_PATH")
        {
            for (n, item) in line.split(['\'', '"']).enumerate() {
                if n % 2 == 1
                    && matches!(
                        format(item),
                        "neutral" | "json" | "native-cad" | "mesh" | "observations"
                    )
                {
                    report.link(scan, path, item, "script input");
                }
            }
        }
        if let Some(name) = line
            .strip_prefix("from .")
            .and_then(|s| s.split_whitespace().next())
            .filter(|n| !n.is_empty() && *n != "import")
        {
            report.link(
                scan,
                path,
                &format!("{}.py", name.replace('.', "/")),
                "relative import",
            );
        }
    }
    if !commands.is_empty() {
        report.facts.push(json!({"path":path,"kind":"simulation-settings","settings":commands,"status":"not observed","defaults":"unknown"}));
    }
    if text.contains("def hood():") {
        if let Some(mut profile) = cad::hood(text) {
            profile["path"] = json!(path);
            report.facts.push(profile);
            for (design, body) in scan.texts.iter().filter(|(p, _)| p.ends_with("DESIGN.md")) {
                if body.contains("startup rule") && body.contains("air has exchanged") {
                    report.edge(scan, path, design, "hood air exchange and startup rule");
                }
            }
        } else {
            report
                .gaps
                .push(format!("{path}: hood geometry requires CAD inspection"));
        }
    }
}

pub(super) fn read(scan: &Scan, report: &mut Report) {
    for (path, text) in &scan.texts {
        let kind = format(path);
        if matches!(kind, "text" | "script" | "build") {
            cad::exports(scan, report, path, text);
        }
        let fact = match kind {
            "board" | "schematic" => kicad::read(scan, report, path, text),
            "neutral" => cad::neutral(text),
            "build" => {
                build(scan, report, path, text);
                continue;
            }
            "script" | "firmware" | "simulation" => {
                code(scan, report, path, text);
                continue;
            }
            "observations" => Some(
                json!({"kind":"raw-header","fields":text.lines().next().unwrap_or("").chars().take(512).collect::<String>(),"status":"unverified"}),
            ),
            "text" => {
                for line in text.lines() {
                    if path.ends_with(".md") {
                        for link in line
                            .split("](")
                            .skip(1)
                            .filter_map(|s| s.split_once(')'))
                            .map(|(s, _)| s.split('#').next().unwrap())
                        {
                            if !link.is_empty()
                                && !link.contains("://")
                                && !link.starts_with("mailto:")
                            {
                                report.link(scan, path, link, "document link");
                            }
                        }
                    }
                }
                continue;
            }
            _ => continue,
        };
        if let Some(mut fact) = fact {
            fact["path"] = json!(path);
            report.facts.push(fact);
        } else {
            report
                .gaps
                .push(format!("{path}: incomplete or unsupported native format"));
        }
    }
    for (path, text) in scan.texts.iter().filter(|(p, _)| format(p) == "json") {
        match serde_json::from_str::<Value>(text) {
            Ok(doc) if doc["schema"] == "etra.native/1" => declarations(scan, report, path, &doc),
            Ok(doc) if doc["boards"].is_object() => cad::envelope(scan, report, path, &doc),
            Ok(_) => (),
            Err(_) => report.gaps.push(format!("{path}: incomplete JSON")),
        }
    }
    for fact in &mut report.facts {
        if let Some(file) = fact["path"]
            .as_str()
            .and_then(|path| scan.entries.get(path))
        {
            fact["sha256"] = file["sha256"].clone();
        }
    }
}
