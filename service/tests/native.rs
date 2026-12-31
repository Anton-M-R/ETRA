use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::{TempDir, tempdir};

struct Case(TempDir);

impl Case {
    fn new() -> Self {
        let c = Self(tempdir().unwrap());
        fs::create_dir(c.root().join("input")).unwrap();
        assert!(
            c.cmd()
                .args(["create", "store"])
                .status()
                .unwrap()
                .success()
        );
        c
    }
    fn root(&self) -> &Path {
        self.0.path()
    }
    fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        let path = self.root().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
    fn cmd(&self) -> Command {
        let mut cmd = Command::new(
            std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
        );
        cmd.current_dir(self.root());
        cmd
    }
    fn call(&self, req: &Value) -> Output {
        let mut child = self
            .cmd()
            .args(["api", "store"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        write!(child.stdin.take().unwrap(), "{req}").unwrap();
        child.wait_with_output().unwrap()
    }
    fn ok(&self, req: Value) -> Value {
        let out = self.call(&req);
        assert!(
            out.status.success(),
            "{req}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["protocol"], 1);
        v
    }
    fn fail(&self, req: Value, error: &str) {
        let out = self.call(&req);
        assert!(
            !out.status.success() && String::from_utf8_lossy(&out.stderr).contains(error),
            "{req}: {out:?}"
        );
    }
    fn adopt(&self) -> Value {
        self.ok(adoption())
    }
    fn inspect(&self, draft: &Value) -> Value {
        self.ok(json!({"op":"native.inspect","checkpoint":draft["checkpoint"]}))
    }
    fn rescan(&self) -> Value {
        self.ok(json!({"op":"native.rescan","proposal":"one"}))
    }
}
fn adoption() -> Value {
    json!({"op":"native.adopt","proposal":"one","destination":"work","source":"input","include":["."],"request_id":"r1"})
}
fn manual_fork(base: &Value) -> Value {
    json!({"op":"native.fork","proposal":"manual","destination":"manual",
        "request_id":"r2","checkpoint":base["checkpoint"],"auto_sync":false})
}
fn has(v: &Value, key: &str, value: &str) -> bool {
    v.as_array().unwrap().iter().any(|a| a[key] == value)
}

#[test]
fn inventory_reads_git_and_trace_without_invoking_local_config_or_following_links() {
    let c = Case::new();
    let input = c.root().join("input");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(&input)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    c.write("input/item.h", "old");
    c.write("input/gone.txt", "old");
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=A",
        "-c",
        "user.email=a@example.invalid",
        "commit",
        "-qm",
        "init",
    ]);
    let head = git(&["rev-parse", "HEAD"]);
    c.write("input/staged.txt", "staged");
    git(&["add", "staged.txt"]);
    c.write("input/item.h", "new");
    fs::remove_file(input.join("gone.txt")).unwrap();
    c.write("input/.gitattributes", "*.h filter=marker");
    git(&["config", "filter.marker.clean", "touch marker && cat"]);
    git(&["config", "core.fsmonitor", "touch marker"]);
    let index = fs::read(input.join(".git/index")).unwrap();
    c.write("input/probe.xyz", [0, 0xff]);
    c.write("input/.env", "password");
    c.write("input/run.py", "open('marker','w')");
    symlink("../store", input.join("linked")).unwrap();
    fs::hard_link(input.join(".env"), input.join("alias")).unwrap();
    c.write(
        "input/.engtrace/project.json",
        r#"{"name":"lab","format":1}"#,
    );
    c.write("input/.engtrace/records/unit/000000001.json",r#"{"pin":"unit@1","digest":"observed","spec":{"kind":"configuration","id":"unit","roots":["lost@2"]},"state":"accepted","inputs":{"lost@2":"expected"},"hashes":{"missing.sch":"expected"}}"#);
    let inv = c.ok(json!({"op":"native.inventory","source":"input"}));
    assert_eq!(inv["repositories"][0]["commit"], head);
    assert_eq!(inv["repositories"][0]["staged"], true);
    assert!(has(&inv["repositories"][0]["changes"], "kind", "modified"));
    assert!(has(&inv["repositories"][0]["changes"], "kind", "untracked"));
    assert!(has(&inv["repositories"][0]["changes"], "kind", "removed"));
    for name in [".env", "linked", "alias", ".git"] {
        assert!(has(&inv["excluded"], "path", name));
    }
    assert!(
        inv["unknown"]
            .as_array()
            .unwrap()
            .contains(&json!("probe.xyz"))
    );
    assert!(has(&inv["missing"], "target", "lost@2"));
    assert!(has(&inv["missing"], "target", "missing.sch"));
    assert!(has(&inv["records"], "pin", "unit@1"));
    assert_eq!(inv["records"][0]["authority"], "historical");
    let mut req = adoption();
    req["include"] = json!([".engtrace", "item.h"]);
    req["inventory"] = inv["inventory"].clone();
    c.write("input/item.h", "other");
    c.fail(req.clone(), "inventory_changed");
    assert!(!c.root().join("work").exists());
    c.write("input/item.h", "new");
    let base = c.ok(req.clone());
    assert_eq!(base["checkpoint"], c.ok(req.clone())["checkpoint"]);
    assert_eq!(
        c.inspect(&base)["provenance"]["repositories"][0]["commit"],
        head
    );
    for name in ["work/.env", "work/.git", "work/probe.xyz", "input/marker"] {
        assert!(!c.root().join(name).exists());
    }
    assert_eq!(fs::read(input.join(".git/index")).unwrap(), index);
    c.write("work/item.h", "edited");
    assert_eq!(fs::read_to_string(input.join("item.h")).unwrap(), "new");
    req["include"] = json!(["."]);
    c.fail(req, "request_mismatch");
}

#[test]
fn only_new_independent_copies_and_known_selections() {
    let c = Case::new();
    c.write("input/.env", "secret");
    c.write("input/item", "bytes");
    for dest in ["input/copy", "store/copy", "input", "store", "input/../foo"] {
        let mut req = adoption();
        req["destination"] = json!(dest);
        assert!(!c.call(&req).status.success());
    }
    for item in ["../store", "/", "missing", ".env", "item/../item", ""] {
        let mut req = adoption();
        req["include"] = json!([item]);
        assert!(!c.call(&req).status.success());
    }
    let mut typo = adoption();
    typo["excldue"] = json!(["item"]);
    c.fail(typo, "unknown field");
    let base = c.adopt();
    let mut fork = json!({"op":"native.fork","proposal":"two","destination":"input/other","request_id":"r2","checkpoint":base["checkpoint"]});
    assert!(!c.call(&fork).status.success());
    fork["destination"] = json!("work/other");
    assert!(!c.call(&fork).status.success());
    fork["destination"] = json!("other");
    c.ok(fork);
    c.write("work/item", "branch");
    assert_eq!(
        fs::read_to_string(c.root().join("other/item")).unwrap(),
        "bytes"
    );
}

#[test]
fn reconcile_interrupted_save_across_processes_keeps_both_generated_outputs() {
    let c = Case::new();
    c.write("input/board.step", "before");
    c.write(
        "input/case.py",
        r#"from cadquery import importers
part = importers.importStep("board.step")"#,
    );
    c.write("input/delete.h", "old");
    let base = c.adopt();
    c.write("work/board.step", "manual");
    c.write("work/added.h", "new");
    fs::remove_file(c.root().join("work/delete.h")).unwrap();
    let pending = c.ok(json!({"op":"native.status","proposal":"one"}));
    assert_eq!(pending["state"], "editing");
    assert_eq!(pending["unsettled"], 3);
    assert_eq!(pending["checkpoint"], base["checkpoint"]);
    let edit = c.ok(json!({"op":"native.rescan","proposal":"one","interrupted":true}));
    assert_eq!(edit["state"], "partial");
    assert_eq!(edit["saved"], true);
    assert_eq!(edit["unsettled"], 0);
    assert!(
        edit["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["path"] == "board.step" && v["generated"] == true)
    );
    assert_eq!(c.rescan()["state"], "partial");
    assert_eq!(c.rescan()["checkpoint"], edit["checkpoint"]);
    c.write("work/board.step", "regenerated");
    let synced = c.ok(json!({"op":"native.sync"}));
    assert_ne!(synced["workspaces"][0]["checkpoint"], edit["checkpoint"]);
    assert_eq!(synced["workspaces"][0]["saved"], true);
    assert!(
        c.cmd()
            .args([
                "open",
                "store",
                "restore",
                edit["checkpoint"].as_str().unwrap(),
                "prior"
            ])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        fs::read(c.root().join("prior/board.step")).unwrap(),
        b"manual"
    );
    assert!(!c.root().join("prior/delete.h").exists());
    fs::rename(c.root().join("work"), c.root().join("moved")).unwrap();
    c.write("work/new.txt", "other directory");
    let gap = c.rescan();
    assert_eq!(gap["saved"], false);
    assert_eq!(gap["state"], "partial");
    assert_eq!(gap["checkpoint"], synced["workspaces"][0]["checkpoint"]);
}

fn fact<'a>(v: &'a Value, kind: &str) -> &'a Value {
    v["facts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == kind)
        .unwrap_or_else(|| panic!("missing {kind} in {}", v["facts"]))
}

#[test]
fn mounting_pattern_is_order_independent_and_compares_every_placed_stand() {
    let c = Case::new();
    let mut pcb = String::from(
        r#"(kicad_pcb (version 20260206)(general (thickness 1.6))
(gr_rect(start 8 12)(end 88.5 52)(layer "Edge.Cuts"))
(footprint "sensor"(uuid fp)(at 25 26)(property "Reference" "U1")(path "/sym")(sheetfile "unit.kicad_sch")(pad "1" smd rect (at 0 0)(net "GND")))"#,
    );
    let mut holes = Vec::new();
    for (i, (x, y)) in [(4., 4.), (4., 36.), (76.5, 4.), (76.5, 36.)]
        .into_iter()
        .enumerate()
    {
        pcb.push_str(&format!(r#"(footprint "MountingHole"(at {} {})(uuid h{})(property "Reference" "H{}")(pad "" np_thru_hole circle(at 0 0)(drill 2.1)))"#,x+8.,y+12.,i+1,i+1));
        holes.push(json!({"x_mm":x,"y_mm":y,"diameter_mm":2.1}));
    }
    pcb.push(')');
    c.write("input/module.kicad_pcb", &pcb);
    c.write("input/unit.kicad_sch",r#"(kicad_sch(version 20260306)(symbol(lib_id "kit:sensor")(uuid sym)(property "Reference" "U1")))"#);
    let envelope = |holes: &[Value]| {
        json!({"units":"mm","coordinates":"board origin at the top left corner of the outline, x to the right, y down","boards":{"module":{"outline":{"height_y_mm":40,"width_x_mm":80.5},"mounting_holes":holes}}}).to_string()
    };
    c.write("input/envelope.json", envelope(&holes));
    c.write(
        "input/stand.py",
        r#"cw_holes = [(CW_LX - by, bx, d) for bx, by, d in board_holes("module")]
for i, bx in enumerate(sorted({h[0] for h in cw_holes})):
    stand -= [cyl_y(2, 0, 5, x, CW_Z0 + hby) for hbx, hby, _ in cw_holes if abs(hbx - bx) < 1e-3]
    parts.append(Part(f"stand_{i + 1}", stand, "stock", "test", "cw_board_stand"))"#,
    );
    c.write(
        "input/export.py",
        r#"if part.pid in manifest["parts"] or part.kind not in CUSTOM_KINDS:
    continue
export_step(labelled(part, part.pid), PARTS / f"{part.pid}.step")"#,
    );
    let base = c.adopt();
    let initial = c.inspect(&base);
    let pattern = fact(&initial, "mounting-pattern");
    assert_eq!(pattern["comparison"], "equal");
    assert_eq!(pattern["stands"]["comparison"], "equal");
    assert_eq!(
        fact(&initial, "board")["occurrences"][0]["pads"][0]["net"],
        "GND"
    );
    assert_eq!(fact(&initial, "schematic")["occurrences"][0]["uuid"], "sym");
    assert_eq!(pattern["holes"][2]["local_mm"], json!([76.5, 4.0]));
    assert_eq!(
        fact(&initial, "board")["occurrences"][0]["symbol"]["uuid"],
        "sym"
    );
    holes.reverse();
    c.write("work/envelope.json", envelope(&holes));
    assert_eq!(
        fact(&c.inspect(&c.rescan()), "mounting-pattern")["comparison"],
        "equal"
    );
    c.write("work/module.kicad_pcb", pcb.replace("84.5 16", "82.5 16"));
    let changed = c.rescan();
    let stale=c.ok(json!({"op":"native.inspect","checkpoint":changed["checkpoint"],"previous":base["checkpoint"]}));
    let pattern = fact(&stale, "mounting-pattern");
    assert_eq!(pattern["comparison"], "different");
    assert_eq!(pattern["holes"][2]["local_mm"], json!([74.5, 4.0]));
    assert_eq!(pattern["stands"]["comparison"], "different");
    assert!(has(&stale["impact"], "path", "stand.py"));
    assert!(has(&stale["interface_changes"], "uuid", "h3"));
    holes[1]["x_mm"] = json!(74.5);
    c.write("work/envelope.json", envelope(&holes));
    let revised = c.inspect(&c.rescan());
    let pattern = fact(&revised, "mounting-pattern");
    assert_eq!(pattern["comparison"], "equal");
    assert_eq!(pattern["stands"]["comparison"], "different");
    assert_eq!(
        pattern["stands"]["occurrences"].as_array().unwrap().len(),
        2
    );
    c.write("work/module.kicad_pcb", "(kicad_pcb (version 20990101))");
    assert_eq!(
        fact(&c.inspect(&c.rescan()), "mounting-pattern")["comparison"],
        "unknown"
    );
    assert_eq!(initial["physical_credit"], false);
}

#[test]
fn hood_profile_and_unchanged_step_after_board_move() {
    let c = Case::new();
    let profile = |w: &str, y: &str| {
        format!(
            r#"def hood():
    part = plate(FACE, FACE+GAP+SKIN)
    part = part.cut(block(18, 20, FACE-1, FACE+GAP, y=7))
    part = part.cut(block(18, 8, FACE-1, FACE+GAP, y=-14))
    return part.cut(block(18, {w}, FACE-1, FACE+GAP+SKIN+1, y={y}))

def build():
    board = cq.importers.importStep(str(HERE / "board.step"))
"#
        )
    };
    c.write("input/case.py", profile("4", "-5"));
    c.write(
        "input/README.md",
        "kicad-cli pcb export step --force --user-origin 40x20mm -o board.step unit.kicad_pcb",
    );
    c.write(
        "input/DESIGN.md",
        "The startup rule checks whether air has exchanged.",
    );
    c.write("input/board.step","ISO-10303-21;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n#1=SI_UNIT(.MILLI.,.METRE.);\nEND-ISO-10303-21;");
    let board = r#"(kicad_pcb(version 20260206)(footprint "sensor"(uuid abc)(at 7 8)(property "Reference" "U1")))"#;
    c.write("input/unit.kicad_pcb", board);
    let base = c.adopt();
    let initial = c.inspect(&base);
    assert_eq!(fact(&initial, "hood-profile")["wall_mm"], 0.0);
    assert_eq!(fact(&initial, "neutral")["parametric"], false);
    c.write("work/case.py", profile("2", "-5"));
    c.write("work/unit.kicad_pcb", board.replace("7 8", "5 8"));
    let edited = c.rescan();
    let report=c.ok(json!({"op":"native.inspect","checkpoint":edited["checkpoint"],"previous":base["checkpoint"]}));
    assert_eq!(fact(&report, "hood-profile")["wall_mm"], 1.0);
    assert_eq!(
        fact(&report, "board-export")["origin_mm"],
        json!([40.0, 20.0])
    );
    assert!(has(
        &report["impact"],
        "reason",
        "source changed without a new export"
    ));
    assert!(has(&report["impact"], "path", "DESIGN.md"));
    c.write("work/case.py", profile("2", "-4"));
    fs::remove_file(c.root().join("work/board.step")).unwrap();
    let revised = c.rescan();
    assert_eq!(revised["state"], "partial");
    let report = c.inspect(&revised);
    assert_eq!(fact(&report, "hood-profile")["wall_mm"], 0.0);
    assert!(has(&report["missing"], "target", "board.step"));
}

#[test]
fn source_changes_propagate_to_images_and_runs_without_deployment_credit() {
    let c = Case::new();
    c.write("input/main.cpp", "#include \"generated.h\"\n");
    c.write("input/generated.h", "#define N 1");
    c.write(
        "input/platformio.ini",
        "[env:demo]\nplatform = espressif32\nboard = demo\nbuild_flags = -DTEST\nlib_deps = local",
    );
    c.write("input/image.bin", [1, 2, 3]);
    c.write("input/model.cir", ".include missing.lib\n.tran 1n 10n");
    c.write("input/data.csv", "sample,heartbeat\n123,500");
    c.write("input/trace.json",json!({"schema":"etra.native/1","records":[
        {"kind":"deployment","image":"image.bin","image_sha256":"other","unit":"D1","status":"attempted"},
        {"kind":"simulation","inputs":{"model.cir":"old"},"raw":{"data.csv":"old"},"status":"unconverged","tool":"solver v2"},
        {"kind":"assembly","document":"D","configuration":"C","version":"v2","occurrences":[{"part":"p","version":"v1","path":"missing.fcstd","placement":[1,2,3]}]}
    ]}).to_string());
    let base = c.adopt();
    let report = c.inspect(&base);
    assert_eq!(fact(&report, "build-settings")["settings"]["board"], "demo");
    assert_eq!(fact(&report, "deployment")["image_match"], false);
    assert_eq!(fact(&report, "deployment")["executing"], "unknown");
    assert_eq!(fact(&report, "simulation")["status"], "unconverged");
    assert_eq!(
        fact(&report, "assembly")["resolution"],
        "mixed or incomplete"
    );
    assert!(has(&report["missing"], "target", "missing.lib"));
    assert!(has(&report["missing"], "target", "missing.fcstd"));
    c.write("work/generated.h", "#define N 2");
    let edited = c.rescan();
    let impact=c.ok(json!({"op":"native.inspect","checkpoint":edited["checkpoint"],"previous":base["checkpoint"]}));
    assert!(has(&impact["impact"], "path", "image.bin"));
    assert!(!has(&impact["impact"], "path", "model.cir"));
    assert_eq!(impact["physical_credit"], false);
}

#[test]
fn legacy_pin_collisions_and_unknown_readers_remain_visible() {
    let c = Case::new();
    c.write(
        "input/.engtrace/project.json",
        r#"{"name":"lab","format":1}"#,
    );
    let design = |text: &str| {
        json!({"pin":"a@1","digest":"old","spec":{"id":"a","kind":"decision","choice":"missing@1","title":text}}).to_string()
    };
    c.write("input/.engtrace/records/a/000000001.json", design("first"));
    let base = c.adopt();
    assert!(has(&c.inspect(&base)["missing"], "target", "missing@1"));
    c.write("input/.engtrace/records/a/000000001.json", design("second"));
    let inv = c.ok(json!({"op":"native.inventory","source":"input"}));
    assert!(has(&inv["collisions"], "pin", "a@1"));
    c.write("work/partial.kicad_pcb", "(kicad_pcb");
    c.write(
        "work/part.FCStd",
        "version https://git-lfs.github.com/spec/v1\noid sha256:unknown",
    );
    let partial = c.rescan();
    assert_eq!(partial["saved"], true);
    assert_eq!(partial["state"], "partial");
    let report = c.inspect(&partial);
    assert!(
        report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g.as_str().unwrap().contains("LFS"))
    );
    assert!(
        report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g.as_str().unwrap().contains("partial.kicad_pcb"))
    );
}

#[test]
fn historical_lineage_survives_branch_and_repeated_occurrences_keep_their_placements() {
    let c = Case::new();
    let step = "ISO-10303-21;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n#1=SI_UNIT(.MILLI.,.METRE.);\n#10 = AXIS2_PLACEMENT_3D('',#11,#12,#13);\n#11 = CARTESIAN_POINT('',(1.,2.,3.));\n#12 = DIRECTION('',(0.,0.,1.));\n#13 = DIRECTION('',(1.,0.,0.));\nEND-ISO-10303-21;";
    c.write("input/part.step", step);
    let base = c.adopt();
    let out = c
        .cmd()
        .args([
            "open",
            "store",
            "branch",
            "other",
            base["checkpoint"].as_str().unwrap(),
            "--request-id",
            "sibling",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
    let report = c.inspect(&receipt);
    assert_eq!(report["provenance"]["adopted_at"], base["checkpoint"]);
    assert_eq!(
        fact(&report, "neutral")["placements"][0]["origin"],
        json!([1., 2., 3.])
    );
    let assembly = |y: i32| {
        json!({"schema":"etra.native/1","records":[{
        "kind":"assembly","document":"D","version":"v2","element":"E","configuration":"C","units":"mm","frame":"bench",
        "occurrences":[
            {"id":"left","path":"part.step","version":"v1","sha256":report["files"][0]["sha256"],"placement":[0,0,0]},
            {"id":"right","path":"part.step","version":"v1","sha256":report["files"][0]["sha256"],"placement":[0,y,0]}
        ]}]}).to_string()
    };
    c.write("work/assembly.json", assembly(1));
    let before = c.rescan();
    c.write("work/assembly.json", assembly(4));
    let moved = c.rescan();
    let impact=c.ok(json!({"op":"native.inspect","checkpoint":moved["checkpoint"],"previous":before["checkpoint"]}));
    assert_eq!(impact["interface_changes"].as_array().unwrap().len(), 1);
    assert_eq!(impact["interface_changes"][0]["occurrence"], "right");
    assert_eq!(impact["interface_changes"][0]["kind"], "placement");
    let mut unlinked: Value = serde_json::from_str(&assembly(4)).unwrap();
    unlinked["records"][0]["occurrences"] = json!([]);
    c.write("work/assembly.json", unlinked.to_string());
    let partial = c.inspect(&c.rescan());
    assert_eq!(
        fact(&partial, "assembly")["resolution"],
        "mixed or incomplete"
    );
}

#[test]
fn managed_list_reports_each_workspace_without_capturing_while_paused() {
    let c = Case::new();
    assert_eq!(c.ok(json!({"op":"native.list"}))["workspaces"], json!([]));
    c.write("input/item.scad", "one");
    let base = c.adopt();
    let fork=c.ok(json!({"op":"native.fork","proposal":"two","destination":"other","request_id":"r2","checkpoint":base["checkpoint"]}));
    let v = c.ok(json!({"op":"status"}));
    c.ok(json!({"op":"pause","paused":true,"request_id":"stop","reason":"Review edits","expected_revision":v["revision"]}));
    let prior = c.ok(json!({"op":"status"}));
    c.write("work/item.scad", "edit");
    c.write("other/.DS_Store", "Finder");
    let view = c.ok(json!({"op":"native.list"}));
    let copies = view["workspaces"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    for (w, original) in copies.iter().zip([base, fork]) {
        assert_eq!(w["checkpoint"], original["checkpoint"]);
        assert_eq!(w["request_id"], original["request_id"]);
        assert_eq!(w["published"], true);
        assert_eq!(w["saved"], false);
    }
    assert_eq!(copies[0]["state"], "editing");
    assert_eq!(copies[0]["unsettled"], 1);
    assert_eq!(copies[0]["changes"][0]["path"], "item.scad");
    assert_eq!(copies[1]["state"], "captured");
    assert_eq!(copies[1]["gaps"], json!([]));
    assert_eq!(c.ok(json!({"op":"status"})), prior);
    c.fail(json!({"op":"native.list","save":true}), "unknown field");
}

#[test]
fn managed_sync_leaves_manual_forks_for_explicit_rescan() {
    let c = Case::new();
    c.write("input/item", "original");
    let base = c.adopt();
    let mut fork = manual_fork(&base);
    let first = c.ok(fork.clone());
    assert_eq!(c.ok(fork.clone()), first);
    fork["auto_sync"] = json!(true);
    c.fail(fork.clone(), "request_mismatch");
    fork["auto_sync"] = json!("false");
    c.fail(fork, "expected boolean auto_sync");

    c.ok(
        json!({"op":"native.fork","proposal":"t3-default","destination":"automatic",
        "request_id":"r3","checkpoint":first["checkpoint"]}),
    );
    c.write("manual/item", "unfinished");
    c.write("automatic/item", "complete");
    let sync = c.ok(json!({"op":"native.sync"}));
    let manual = &sync["workspaces"][0];
    assert_eq!(manual["proposal"], "manual");
    assert_eq!(manual["auto_sync"], false);
    assert_eq!(manual["checkpoint"], first["checkpoint"]);
    assert_eq!(manual["state"], "editing");
    assert_eq!(manual["unsettled"], 1);
    assert_eq!(manual["saved"], false);
    assert_eq!(sync["workspaces"][2]["auto_sync"], true);
    assert_eq!(sync["workspaces"][2]["saved"], true);

    let saved = c.ok(json!({"op":"native.rescan","proposal":"manual","interrupted":true}));
    assert_eq!(saved["parent"], first["checkpoint"]);
    assert_eq!(c.inspect(&saved)["interrupted"], true);
    fs::remove_file(c.root().join("manual/item")).unwrap();
    let sync = c.ok(json!({"op":"native.sync"}));
    let empty = &sync["workspaces"][0];
    assert_eq!(empty["checkpoint"], saved["checkpoint"]);
    assert_eq!(empty["saved"], false);
    assert!(has(&empty["changes"], "kind", "removed"));
    let detach = json!({"op":"native.detach","proposal":"manual",
        "request_id":"detach","expected":saved["checkpoint"]});
    c.fail(detach.clone(), "unsaved");
    fs::remove_dir(c.root().join("manual")).unwrap();
    c.ok(detach);
    assert_eq!(
        c.ok(json!({"op":"native.list"}))["workspaces"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn manual_rescan_refuses_loss_of_every_saved_file_even_after_a_clean_status() {
    let c = Case::new();
    c.write("input/item", "original");
    let first = c.ok(manual_fork(&c.adopt()));
    assert_eq!(
        c.ok(json!({"op":"native.status","proposal":"manual"}))["unsettled"],
        0
    );
    fs::remove_file(c.root().join("manual/item")).unwrap();
    for replacement in [false, true] {
        if replacement {
            c.write("manual/item/new", "other file at a different path");
        }
        let blocked = c.ok(json!({"op":"native.rescan","proposal":"manual","interrupted":true}));
        assert_eq!(blocked["unsettled"], Value::Null);
        assert_eq!(blocked["checkpoint"], first["checkpoint"]);
        assert_eq!(blocked["saved"], false);
        assert!(
            blocked["gaps"]
                .to_string()
                .contains("every saved file is gone")
        );
    }
    assert_eq!(c.inspect(&first)["interrupted"], false);
    fs::remove_file(c.root().join("work/item")).unwrap();
    assert_eq!(c.rescan()["saved"], true);
}

#[test]
fn manual_rescan_without_edits_keeps_the_previous_checkpoint_complete() {
    let c = Case::new();
    c.write("input/item", "original");
    let base = c.adopt();
    let first = c.ok(manual_fork(&base));
    let unchanged = c.ok(json!({"op":"native.rescan","proposal":"manual","interrupted":true}));
    assert_eq!(unchanged["checkpoint"], first["checkpoint"]);
    assert_eq!(unchanged["saved"], false);
    assert_eq!(c.inspect(&first)["interrupted"], false);
    c.ok(json!({"op":"native.rescan","proposal":"one","interrupted":true}));
    assert_eq!(c.inspect(&base)["interrupted"], true);
}

#[test]
fn managed_check_path_protects_inherited_sources_without_creating_the_target() {
    let c = Case::new();
    let root = c.root().canonicalize().unwrap();
    let check = |path: &str| json!({"op":"native.check_path","path":root.join(path)});
    assert_eq!(c.ok(check("writers"))["allowed"], true);
    assert!(!root.join("writers").exists());
    c.fail(
        json!({"op":"native.check_path","path":"writers"}),
        "absolute",
    );
    c.fail(check("missing/file"), "cannot inspect");
    assert!(!root.join("missing").exists());
    c.write("input/design/item", "original");
    let base = c.adopt();
    fs::create_dir(root.join("writers")).unwrap();
    let fork = c.ok(
        json!({"op":"native.fork","proposal":"two","destination":"writers/two",
        "request_id":"r2","checkpoint":base["checkpoint"]}),
    );
    c.ok(json!({"op":"native.detach","proposal":"one","expected":base["checkpoint"],"request_id":"detach"}));
    assert_eq!(
        c.inspect(&fork)["provenance"]["adopted_at"],
        base["checkpoint"]
    );
    fs::rename(root.join("input"), root.join("renamed")).unwrap();
    for path in [
        "input",
        "renamed",
        "renamed/design/registry.sqlite",
        "renamed/workspaces",
    ] {
        c.fail(check(path), "overlapping original source");
    }
    for path in [
        "store",
        "store/registry.sqlite",
        "writers/two",
        "writers/two/design/new",
    ] {
        assert!(!c.call(&check(path)).status.success(), "{path}");
    }
    symlink("renamed/design/item", root.join("alias")).unwrap();
    c.fail(check("alias"), "symlink");
    assert_eq!(c.ok(check("writers"))["allowed"], true);
    assert_eq!(c.ok(check("registry.sqlite"))["allowed"], true);
    assert!(!root.join("registry.sqlite").exists());
    c.write("registry.sqlite", "existing");
    assert_eq!(c.ok(check("registry.sqlite"))["allowed"], true);
    assert_eq!(fs::read(root.join("registry.sqlite")).unwrap(), b"existing");
    assert!(!root.join("renamed/design/registry.sqlite").exists());
    assert!(!root.join("renamed/workspaces").exists());
}

#[test]
fn managed_restore_must_stay_outside_working_copies_and_source() {
    let c = Case::new();
    c.write("input/nested/item", "bytes");
    let base = c.adopt();
    let restore = |dest: &Path| {
        c.cmd()
            .args([
                "open",
                "store",
                "restore",
                base["checkpoint"].as_str().unwrap(),
            ])
            .arg(dest)
            .output()
            .unwrap()
    };
    let absolute = c.root().canonicalize().unwrap().join("work/nested/out");
    for dest in [Path::new("input/nested/out"), absolute.as_path()] {
        let result = restore(dest);
        assert!(!result.status.success(), "{result:?}");
        assert!(!c.root().join(dest).exists());
    }
    assert!(restore(Path::new("work-copy")).status.success());
}

#[test]
fn managed_exclusions_never_become_removals() {
    let c = Case::new();
    c.write("input/design/plate.scad", "old");
    let base = c.adopt();
    let part = c.root().join("work/design/plate.scad");
    let link = c.root().join("work/backup");
    fs::hard_link(&part, &link).unwrap();
    c.write("work/added.txt", "keep this edit");
    let gap = c.rescan();
    assert_eq!(gap["saved"], false);
    assert_eq!(gap["state"], "partial");
    assert_eq!(gap["checkpoint"], base["checkpoint"]);
    assert!(gap["gaps"].to_string().contains("design/plate.scad"));
    assert!(!has(&gap["changes"], "kind", "removed"));
    fs::remove_file(link).unwrap();
    fs::rename(c.root().join("work/design"), c.root().join("moved")).unwrap();
    symlink("../moved", c.root().join("work/design")).unwrap();
    let sync = c.ok(json!({"op":"native.sync"}));
    let blocked = &sync["workspaces"][0];
    assert_eq!(blocked["saved"], false);
    assert_eq!(blocked["checkpoint"], base["checkpoint"]);
    assert!(blocked["gaps"].to_string().contains("design"));
    fs::remove_file(c.root().join("work/design")).unwrap();
    fs::rename(c.root().join("moved"), c.root().join("work/design")).unwrap();
    assert_eq!(c.rescan()["saved"], true);
}

#[test]
fn managed_fork_retains_explicitly_captured_names_and_excludes_new_sensitive_names() {
    let c = Case::new();
    c.write("input/target/plate.scad", "part");
    c.write("input/talk.key", "slides");
    let out = c
        .cmd()
        .args([
            "open",
            "store",
            "capture",
            "raw",
            "input",
            "--request-id",
            "raw-1",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
    let fork=c.ok(json!({"op":"native.fork","checkpoint":receipt["checkpoint"],"destination":"work","proposal":"one","request_id":"r1"}));
    let same = c.rescan();
    assert_eq!(same["checkpoint"], fork["checkpoint"]);
    assert_eq!(same["state"], "captured");
    c.write("work/.DS_Store", "finder");
    c.write("work/target/plate.scad", "new");
    c.write("work/talk.key", "updated");
    let edit = c.rescan();
    assert_eq!(edit["state"], "captured");
    assert_eq!(edit["changes"].as_array().unwrap().len(), 2);
    assert_eq!(edit["saved"], true);
    c.write("work/new.key", "private");
    let gap = c.rescan();
    assert_eq!(gap["checkpoint"], edit["checkpoint"]);
    assert!(has(&gap["excluded"], "path", "new.key"));
    assert_eq!(gap["state"], "partial");
}

#[test]
fn managed_head_cannot_advance_outside_reconciliation() {
    let c = Case::new();
    c.write("input/a", "old");
    let base = c.adopt();
    c.write("work/a", "changed");
    let output = c
        .cmd()
        .args([
            "open",
            "store",
            "capture",
            "one",
            "work",
            "--request-id",
            "direct",
            "--expected",
            base["checkpoint"].as_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("native.rescan"));
    let saved = c.rescan();
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["parent"], base["checkpoint"]);
    assert_eq!(c.adopt()["checkpoint"], base["checkpoint"]);
}

#[test]
fn managed_detach_checks_predecessor_and_keeps_source_protected() {
    let c = Case::new();
    c.write("input/a", "old");
    let base = c.adopt();
    let detach = |basis: &Value| json!({"op":"native.detach","proposal":"one","expected":basis["checkpoint"],"request_id":"retire"});
    c.write("work/a", "new");
    c.fail(detach(&base), "unsaved");
    assert_eq!(fs::read(c.root().join("work/a")).unwrap(), b"new");
    let saved = c.rescan();
    c.fail(detach(&base), "head_changed");
    let retired = c.ok(detach(&saved));
    assert_eq!(retired["checkpoint"], saved["checkpoint"]);
    assert_eq!(retired["detached"], true);
    assert_eq!(c.ok(detach(&saved)), retired);
    assert_eq!(fs::read(c.root().join("work/a")).unwrap(), b"new");
    assert_eq!(c.ok(json!({"op":"native.list"}))["workspaces"], json!([]));
    assert_eq!(
        c.inspect(&saved)["provenance"]["adopted_at"],
        base["checkpoint"]
    );
    fs::rename(c.root().join("input"), c.root().join("moved")).unwrap();
    fs::create_dir(c.root().join("input")).unwrap();
    for dest in ["input/restore", "moved/restore"] {
        let out = c
            .cmd()
            .args([
                "open",
                "store",
                "restore",
                saved["checkpoint"].as_str().unwrap(),
                dest,
            ])
            .output()
            .unwrap();
        assert!(!out.status.success(), "{dest}");
        assert!(!c.root().join(dest).exists());
    }
}

#[test]
fn managed_missing_folder_requires_detach_before_reuse() {
    let c = Case::new();
    c.write("input/a", "old");
    let base = c.adopt();
    fs::remove_dir_all(c.root().join("work")).unwrap();
    let fork = json!({"op":"native.fork","proposal":"two","destination":"work","checkpoint":base["checkpoint"],"request_id":"r2"});
    c.fail(fork.clone(), "native.detach");
    let detach = json!({"op":"native.detach","proposal":"one","expected":base["checkpoint"],"request_id":"detach"});
    c.ok(detach.clone());
    let fresh = c.ok(fork);
    c.ok(detach);
    assert_eq!(
        c.ok(json!({"op":"native.list"}))["workspaces"][0]["checkpoint"],
        fresh["checkpoint"]
    );
    assert_eq!(fs::read(c.root().join("work/a")).unwrap(), b"old");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "mounts a disposable APFS disk image"]
fn managed_apfs_remount_keeps_working_directory_identity() {
    use std::os::unix::fs::MetadataExt;
    let c = Case::new();
    let mount = c.root().canonicalize().unwrap().join("volume");
    let image = c.root().join("local.sparseimage");
    let run = |cmd: &mut Command| {
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    let other_image = c.root().join("other.sparseimage");
    let other_mount = mount.with_file_name("other");
    for disk in [&image, &other_image] {
        run(Command::new("hdiutil")
            .args([
                "create",
                "-size",
                "128m",
                "-type",
                "SPARSE",
                "-fs",
                "APFS",
                "-volname",
                "ETRA test",
            ])
            .arg(disk));
    }
    let mounted = |disk: &Path, point: &Path, test: &dyn Fn() -> Value| {
        run(Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-mountpoint"])
            .arg(point)
            .arg(disk));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test));
        run(Command::new("hdiutil").arg("detach").arg(point));
        result.unwrap()
    };
    c.write("input/item", "before");
    let base = mounted(&image, &mount, &|| {
        let mut req = adoption();
        req["destination"] = json!(mount.join("work"));
        let mut base = c.ok(req);
        base["dev"] = json!(fs::metadata(&mount).unwrap().dev());
        base
    });
    // Occupy the prior device number to reproduce an external volume remount.
    let edit = mounted(&other_image, &other_mount, &|| {
        mounted(&image, &mount, &|| {
            assert_ne!(base["dev"], fs::metadata(&mount).unwrap().dev());
            fs::write(mount.join("work/item"), "after").unwrap();
            c.rescan()
        })
    });
    assert_eq!(edit["saved"], true, "{edit}");
    assert_eq!(edit["parent"], base["checkpoint"]);
}

#[path = "native/readers.rs"]
mod readers;

#[test]
fn effective_state_applies_only_valid_reviews_of_the_exact_record() {
    let c = Case::new();
    let record = |root: &str, id: &str, kind: &str, state: Value, reviewer: Value| {
        c.write(
            &format!("input/{root}.engtrace/records/{id}/000000001.json"),
            json!({"pin":format!("{id}@1"),"digest":format!("d-{id}"),"state":state,
                "reviewer":reviewer,"inputs":{},"hashes":{},"spec":{"id":id,"kind":kind}})
            .to_string(),
        );
    };
    let review = |file: &str, body: Value| {
        c.write(
            &format!("input/.engtrace/reviews/{file}.json"),
            body.to_string(),
        );
    };
    c.write(
        "input/.engtrace/project.json",
        r#"{"name":"lab","format":1}"#,
    );
    for id in [
        "plain", "good", "gone", "both", "renamed", "blank", "edited",
    ] {
        record("", id, "decision", json!("draft"), Value::Null);
    }
    record("", "need", "need", json!("draft"), Value::Null);
    record("", "sealed", "evidence", json!("reviewed"), json!("A"));
    record("", "unsigned", "evidence", json!("reviewed"), Value::Null);
    record("", "odd", "evidence", json!("accepted"), json!("A"));
    // The same pin and digest in another register is a separate record.
    record("other/", "good", "decision", json!("draft"), Value::Null);
    // The withdrawal sorts before the approval.
    review(
        "a",
        json!({"digest":"a","retire":"Replaced","records":{"gone@1":"d-gone","both@1":"d-both","need@1":"d-need"}}),
    );
    review(
        "b",
        json!({"digest":"b","reviewer":"A","records":{"good@1":"d-good","both@1":"d-both","need@1":"d-need"}}),
    );
    review(
        "c",
        json!({"digest":"wrong","reviewer":"A","records":{"renamed@1":"d-renamed"}}),
    );
    review(
        "d",
        json!({"digest":"d","reviewer":" ","records":{"blank@1":"d-blank"}}),
    );
    review(
        "e",
        json!({"digest":"e","reviewer":"A","records":{"edited@1":"d-before"}}),
    );

    let report = c.inspect(&c.adopt());
    let records = report["records"].as_array().unwrap();
    let find = |root: &str, pin: &str| {
        records
            .iter()
            .find(|r| r["root"] == root && r["pin"] == pin)
            .unwrap()
    };
    for (pin, raw, effective) in [
        ("plain@1", "draft", json!("draft")),
        ("good@1", "draft", json!("reviewed")),
        ("gone@1", "draft", json!("retired")),
        ("both@1", "draft", json!("retired")),
        // A reviewed requirement cannot be withdrawn.
        ("need@1", "draft", json!("reviewed")),
        ("renamed@1", "draft", json!("draft")),
        ("blank@1", "draft", json!("draft")),
        ("edited@1", "draft", json!("draft")),
        ("sealed@1", "reviewed", json!("reviewed")),
        ("unsigned@1", "reviewed", Value::Null),
        ("odd@1", "accepted", Value::Null),
    ] {
        let found = find("", pin);
        assert_eq!(found["state"], raw, "{pin}");
        assert_eq!(found.get("effective_state"), Some(&effective), "{pin}");
    }
    assert_eq!(find("other/", "good@1")["effective_state"], "draft");
    assert!(
        records
            .iter()
            .filter(|r| r["pin"].is_null())
            .all(|r| r.get("effective_state").is_none())
    );
    let invalid: Vec<_> = report["gaps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| g.as_str()?.split_once(": invalid review state: "))
        .map(|(path, _)| path.rsplit('/').next().unwrap())
        .collect();
    for name in ["a.json", "c.json", "d.json", "e.json"] {
        assert!(invalid.contains(&name), "{name} {invalid:?}");
    }
    assert_eq!(invalid.len(), 6, "{invalid:?}");
}
