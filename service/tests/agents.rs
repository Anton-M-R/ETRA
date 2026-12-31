use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;
use tempfile::{TempDir, tempdir};

struct Store {
    dir: TempDir,
    base: String,
}

fn binary() -> Command {
    Command::new(
        std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
    )
}

fn cli(cwd: &Path, args: &[&str]) -> Value {
    let output = binary().current_dir(cwd).args(args).output().unwrap();
    assert!(output.status.success(), "{args:?} {output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

impl Store {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("tree/private")).unwrap();
        fs::write(dir.path().join("tree/opening.txt"), "width_mm=3.5\n").unwrap();
        fs::write(
            dir.path().join("tree/private/marker.txt"),
            "SYNTHETIC-MARKER",
        )
        .unwrap();
        cli(dir.path(), &["create", "store"]);
        let base = cli(
            dir.path(),
            &[
                "open",
                "store",
                "capture",
                "main",
                "tree",
                "--request-id",
                "base",
            ],
        )["checkpoint"]
            .as_str()
            .unwrap()
            .to_owned();
        let store = Self { dir, base };
        store.decide(json!({"op": "goal", "text": "Keep the upper edge fixed."}));
        store
    }

    fn call(&self, request: &Value) -> Output {
        let mut child = binary()
            .current_dir(self.dir.path())
            .args(["api", "store"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn ok(&self, request: Value) -> Value {
        let output = self.call(&request);
        assert!(output.status.success(), "{request} {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn fail(&self, request: Value, code: &str) {
        let output = self.call(&request);
        assert!(!output.status.success(), "{request} {output:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(code), "expected {code}: {request} {error}");
    }

    fn revision(&self) -> Value {
        self.ok(json!({"op": "status"}))["revision"].clone()
    }

    /// Record an owner decision at the current revision.
    fn decide(&self, mut request: Value) -> Value {
        let revision = self.revision();
        request["request_id"] = json!(format!("owner-{revision}"));
        request["expected_revision"] = revision;
        request["reason"] = json!("test");
        self.ok(request)
    }

    /// A second proposal with different files.
    fn twin(&self, proposal: &str) -> String {
        fs::create_dir(self.dir.path().join(proposal)).unwrap();
        fs::write(self.dir.path().join(proposal).join("opening.txt"), proposal).unwrap();
        text(
            &cli(
                self.dir.path(),
                &[
                    "open",
                    "store",
                    "capture",
                    proposal,
                    proposal,
                    "--request-id",
                    proposal,
                ],
            ),
            "checkpoint",
        )
    }

    /// Add one file on an independent branch of the original draft.
    fn edit(&self, name: &str) -> String {
        self.ok(
            json!({"op": "native.fork", "request_id": name, "proposal": name,
                       "destination": name, "checkpoint": self.base}),
        );
        fs::write(self.dir.path().join(name).join(format!("{name}.txt")), name).unwrap();
        text(
            &self.ok(json!({"op": "native.rescan", "proposal": name})),
            "checkpoint",
        )
    }

    fn combine(&self, name: &str, ours: &str, theirs: &str, expected: Option<&str>) -> Value {
        self.ok(
            json!({"op": "recovery.merge", "proposal": name, "request_id": format!("merge-{name}"),
                      "ours": ours, "theirs": theirs, "expected": expected}),
        )
    }

    fn delegation(&self, id: &str, extra: Value) -> Value {
        let mut request = json!({
            "op": "agent.delegate", "request_id": id, "expected_revision": self.revision(),
            "purpose": "Check the inlet", "mode": "pursue",
            "deliverable": "A supported width", "stop_rule": "Stop at a supported width.",
            "questions": ["Which width fits?"],
            "models": [{"provider": "test", "model": "model-a"},
                       {"provider": "test", "model": "model-b", "reported_as": ["model-b-2026"]}],
            "checkpoints": [self.base], "read_paths": ["opening.txt"],
        });
        merge(&mut request, extra);
        request
    }

    fn delegate(&self, id: &str, extra: Value) -> String {
        text(&self.ok(self.delegation(id, extra)), "delegation")
    }

    fn assignment(&self, id: &str, delegation: &str, extra: Value) -> Value {
        let mut request = json!({
            "op": "agent.assign", "request_id": id, "delegation": delegation,
            "question": "Which width fits?", "approach": "Calculate the clearance",
            "base": self.base, "next_check": "Compare the width with the plug.",
        });
        merge(&mut request, extra);
        request
    }

    fn assign(&self, id: &str, delegation: &str, extra: Value) -> String {
        text(
            &self.ok(self.assignment(id, delegation, extra)),
            "assignment",
        )
    }

    fn start(&self, id: &str, assignment: &str, extra: Value) -> Value {
        let mut request = json!({"op": "agent.start", "request_id": id, "assignment": assignment,
                                 "provider": "test", "model": "model-a"});
        merge(&mut request, extra);
        self.ok(request)
    }

    fn submit(&self, id: &str, grant: &Value, outcome: &str, extra: Value) -> Value {
        let mut request = json!({"op": "agent.submit", "request_id": id, "grant": grant,
                                 "outcome": outcome, "summary": format!("{outcome} text")});
        merge(&mut request, extra);
        self.ok(request)
    }

    fn reserve(&self, id: &str, attempt: &Value, maximum: u64) -> Value {
        json!({"op": "agent.reserve", "request_id": id, "attempt": attempt,
               "destination": "test", "operation": "model call",
               "input_sha256": "0".repeat(64), "maximum": maximum})
    }
}

fn merge(target: &mut Value, extra: Value) {
    for (key, value) in extra.as_object().unwrap() {
        target[key] = value.clone();
    }
}

fn text(value: &Value, key: &str) -> String {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {value}"))
        .to_owned()
}

/// A delegation with one assignment and one live attempt.
fn running(store: &Store, extra: Value) -> (String, String, Value) {
    let delegation = store.delegate("d1", extra);
    let assignment = store.assign("a1", &delegation, json!({}));
    let attempt = store.start("s1", &assignment, json!({}));
    (delegation, assignment, attempt)
}

#[test]
fn a_fresh_worker_gets_an_actionable_brief_within_its_scope() {
    let store = Store::new();
    let empty = store.ok(json!({"op": "agent.status"}));
    assert_eq!(empty["protection"], "advisory");
    assert_eq!(empty["delegations"], json!([]));
    store.decide(json!({"op": "observe", "text": "Plug binds.", "checkpoint": store.base}));
    let (_, _, attempt) = running(&store, json!({}));

    let brief = store.ok(json!({"op": "agent.brief", "grant": attempt["grant"]}))["brief"].clone();
    assert_eq!(brief["owner"]["goal"], "Keep the upper edge fixed.");
    assert_eq!(brief["owner"]["stop_rule"], "Stop at a supported width.");
    assert_eq!(
        brief["assignment"]["next_check"],
        "Compare the width with the plug."
    );
    assert_eq!(brief["basis"]["base"], json!(store.base));
    assert_eq!(brief["basis"]["concerns"][0]["text"], "Plug binds.");
    assert_eq!(brief["allowance"]["attempts_remaining"], 2);
    assert!(brief["authority"]["expires"].is_u64());

    let grant = &attempt["grant"];
    let files = store.ok(json!({"op": "agent.files", "grant": grant, "checkpoint": store.base}));
    assert_eq!(files["entries"].as_array().unwrap().len(), 1);
    assert_eq!(files["withheld"], 2);
    let read = |path: &str| json!({"op": "agent.read", "grant": grant, "checkpoint": store.base, "path": path});
    assert_eq!(store.ok(read("opening.txt"))["text"], "width_mm=3.5\n");
    store.fail(read("private/marker.txt"), "denied");
    store.fail(read("absent.txt"), "denied");
}

#[test]
fn a_worker_cannot_use_owner_operations_or_widen_its_grant() {
    let store = Store::new();
    let (delegation, assignment, attempt) = running(&store, json!({"mode": "assess"}));
    let grant = &attempt["grant"];
    let answer = store.submit("r1", grant, "progress", json!({}));
    for op in [
        "agent.evaluate",
        "agent.start",
        "agent.delegate",
        "agent.status",
        "agent.accept",
    ] {
        store.fail(
            json!({"op": op, "request_id": "x", "grant": grant}),
            "denied",
        );
    }
    store.fail(json!({"op": "agent.brief", "grant": "guess"}), "denied");
    store.fail(json!({"op": "agent.brief"}), "denied");
    // An assessment never turns into a design revision by itself.
    let mut design = json!({"op": "agent.submit", "request_id": "r2", "grant": grant,
        "outcome": "answered", "summary": "s", "files": [{"path": "opening.txt", "text": "w"}]});
    store.fail(design.clone(), "denied");
    design["files"] = json!([]);
    design["approved"] = json!(true);
    store.fail(design, "invalid_request");
    let proposal = store.ok(
        json!({"op": "agent.propose", "request_id": "p1", "grant": grant,
        "question": "Which width fits?", "approach": "Measure", "next_check": "Measure it",
        "reason": "Direct evidence"}),
    );
    assert_eq!(proposal["state"], "proposed");
    store.fail(
        json!({"op": "agent.start", "request_id": "s2",
        "assignment": proposal["assignment"], "provider": "test", "model": "model-a"}),
        "not_ready",
    );
    // Progress is no answer, so there is nothing to accept.
    store.fail(
        json!({"op": "agent.evaluate", "request_id": "e1", "assignment": assignment,
        "result": answer["result"], "disposition": "accepted", "reason": "ok"}),
        "not_ready",
    );
    let next = store.ok(json!({"op": "agent.next", "delegation": delegation}));
    assert_eq!(next["action"], "wait");
}

#[test]
fn assessment_stops_at_an_accepted_answer() {
    let store = Store::new();
    let (delegation, assignment, attempt) = running(&store, json!({"mode": "assess"}));
    let result = store.submit("r1", &attempt["grant"], "answered", json!({}));
    assert_eq!(result["standing"], "current");
    let next = json!({"op": "agent.next", "delegation": delegation});
    assert_eq!(store.ok(next.clone())["reason"], "awaiting_owner");
    let accepted = store.ok(json!({"op": "agent.evaluate", "request_id": "e1",
        "assignment": assignment, "result": result["result"], "disposition": "accepted",
        "reason": "Supported"}));
    assert_eq!(accepted["engineering_credit"], false);
    assert_eq!(accepted["delegation_state"], "completed");
    assert_eq!(store.ok(next)["action"], "stop");
    assert_eq!(store.ok(json!({"op": "status"}))["intent"], Value::Null);
}

#[test]
fn accepted_answers_stop_queued_alternatives_before_another_paid_attempt() {
    for mode in ["assess", "alternatives"] {
        let store = Store::new();
        let (delegation, assignment, attempt) = running(
            &store,
            json!({"mode": mode, "destinations": ["test"],
                   "budget": {"unit": "usd_micros", "limit": 20}}),
        );
        let queued = store.assign(
            "a2",
            &delegation,
            json!({"role": "alternative", "approach": "Measure"}),
        );
        let answer = store.submit("r1", &attempt["grant"], "answered", json!({}));
        let accepted = store.ok(json!({"op": "agent.evaluate", "request_id": "e1",
            "assignment": assignment, "result": answer["result"], "disposition": "accepted",
            "reason": "Supported"}));
        assert_eq!(accepted["delegation_state"], "completed", "{mode}");
        let next = store.ok(json!({"op": "agent.next", "delegation": delegation}));
        assert_eq!(next["action"], "stop");
        assert_eq!(next["reason"], "completed");
        store.fail(
            json!({"op": "agent.start", "request_id": "s2", "assignment": queued,
                   "provider": "test", "model": "model-a"}),
            "revoked",
        );
        assert_eq!(store.ok(json!({"op": "status"}))["intent"], Value::Null);
    }
}

#[test]
fn a_failed_candidate_leaves_other_options_until_none_remain() {
    let store = Store::new();
    let delegation = store.delegate("d1", json!({"worker_may_open": true}));
    let next = || store.ok(json!({"op": "agent.next", "delegation": delegation}));
    assert_eq!(next()["action"], "assign");
    assert_eq!(next()["question"], "Which width fits?");
    let first = store.assign("a1", &delegation, json!({}));
    assert_eq!(next()["assignment"], json!(first));
    let attempt = store.start("s1", &first, json!({}));
    let option = store.ok(json!({"op": "agent.propose", "request_id": "p1",
        "grant": attempt["grant"], "question": "Which width fits?", "approach": "Move the wall",
        "next_check": "Check wall stock", "reason": "Clearance may fail"}));
    assert_eq!(option["state"], "ready");
    store.submit("r1", &attempt["grant"], "failed", json!({}));
    assert_eq!(next()["assignment"], option["assignment"]);
    let second = store.start("s2", option["assignment"].as_str().unwrap(), json!({}));
    let earlier = &second["brief"]["predecessor"]["results"][0];
    assert_eq!(earlier["outcome"], "failed");
    store.submit("r2", &second["grant"], "failed", json!({}));
    assert_eq!(next()["action"], "stop");
    assert_eq!(next()["reason"], "no_viable_option");
}

#[test]
fn claims_reject_duplicates_but_route_alternatives_and_reviews() {
    let store = Store::new();
    let (delegation, assignment, attempt) = running(&store, json!({}));
    let again = store.assignment(
        "a2",
        &delegation,
        json!({"question": " which WIDTH fits? "}),
    );
    store.fail(again, &format!("duplicate_claim: {assignment}"));
    store.fail(
        store.assignment("a3", &delegation, json!({"role": "alternative"})),
        "duplicate_claim",
    );
    store.assign(
        "a4",
        &delegation,
        json!({"role": "alternative", "approach": "Measure"}),
    );
    store.fail(
        json!({"op": "agent.start", "request_id": "s2", "assignment": assignment,
        "provider": "test", "model": "model-a"}),
        "not_ready",
    );
    // The same rule holds in a second delegation under the same authority.
    let other = store.delegate("d2", json!({}));
    store.fail(store.assignment("a5", &other, json!({})), "duplicate_claim");

    let result = store.submit("r1", &attempt["grant"], "answered", json!({}));
    let review = store.assign(
        "a6",
        &delegation,
        json!({"role": "review", "reviews": result["result"], "approach": "Recalculate"}),
    );
    let same = store.start("s3", &review, json!({}));
    assert_eq!(same["independence"], "fresh_session_same_model");
    assert_eq!(same["brief"]["reviewing"]["summary"], "answered text");
}

#[test]
fn pause_then_resume_never_restores_a_grant() {
    let store = Store::new();
    let (delegation, _, attempt) = running(&store, json!({}));
    store.decide(json!({"op": "pause", "paused": true}));
    store.fail(store.delegation("d2", json!({})), "paused");
    store.decide(json!({"op": "pause", "paused": false}));
    // No agent operation ran while the project was paused.
    let grant = &attempt["grant"];
    store.fail(json!({"op": "agent.heartbeat", "grant": grant}), "revoked");
    store.fail(
        json!({"op": "agent.read", "grant": grant, "checkpoint": store.base,
                      "path": "opening.txt"}),
        "revoked",
    );
    let late = store.submit("r1", grant, "answered", json!({}));
    assert_eq!(late["standing"], "late");
    let status = store.ok(json!({"op": "agent.status"}));
    assert_eq!(status["delegations"][0]["state"], "revoked");
    assert_eq!(status["attempts"][0]["state"], "revoked");
    assert_eq!(status["attempts"][0]["process"], "unknown");
    store.fail(
        json!({"op": "agent.evaluate", "request_id": "e1",
        "assignment": status["assignments"][0]["id"], "result": late["result"],
        "disposition": "accepted", "reason": "ok"}),
        "not_ready",
    );
    store.fail(store.assignment("a9", &delegation, json!({})), "revoked");

    // A successor sees the retained work, apart from its own instructions.
    let fresh = store.delegate("d3", json!({}));
    let next = store.assign("a10", &fresh, json!({}));
    let brief = store.start("s9", &next, json!({}))["brief"].clone();
    assert_eq!(brief["predecessor"]["results"][0]["standing"], "late");
    assert!(brief["predecessor"]["notice"].is_string());
}

#[test]
fn selecting_a_design_revokes_and_recovery_ends_restored_grants() {
    let store = Store::new();
    let (_, _, attempt) = running(&store, json!({}));
    let other = store.twin("other");
    for checkpoint in [&store.base, &other, &store.base] {
        store.decide(json!({"op": "select", "checkpoint": checkpoint}));
    }
    store.fail(
        json!({"op": "agent.heartbeat", "grant": attempt["grant"]}),
        "revoked",
    );

    // The selection returns to its old value, but the grant between the two does not survive.
    let delegation = store.delegate("d1b", json!({}));
    let assignment = store.assign("a1b", &delegation, json!({}));
    let attempt = store.start("s1b", &assignment, json!({}));
    store.decide(json!({"op": "select", "checkpoint": other}));
    store.decide(json!({"op": "undo"}));
    assert_eq!(
        store.ok(json!({"op": "status"}))["intent"],
        json!(store.base)
    );
    store.fail(
        json!({"op": "agent.heartbeat", "grant": attempt["grant"]}),
        "revoked",
    );

    let delegation = store.delegate(
        "d2",
        json!({"destinations": ["test"], "budget": {"unit": "usd_micros", "limit": 20}}),
    );
    let assignment = store.assign("a2", &delegation, json!({}));
    let attempt = store.start("s2", &assignment, json!({}));
    let held = store.ok(store.reserve("h1", &attempt["attempt"], 5));
    store.ok(json!({"op": "agent.dispatch", "request_id": "x1", "action": held["action"]}));
    let unsent = store.ok(store.reserve("h2", &attempt["attempt"], 5));
    let recovered = store.ok(json!({"op": "agent.recover", "request_id": "v1",
                                    "reason": "Restored from a backup"}));
    assert_eq!(recovered["revoked"], json!([delegation]));
    assert_eq!(recovered["unknown_effects"][0]["action"], held["action"]);
    // In a copied store, the original can have sent this one later.
    assert_eq!(recovered["unknown_effects"][1]["action"], unsent["action"]);
    store.fail(
        json!({"op": "agent.heartbeat", "grant": attempt["grant"]}),
        "revoked",
    );
    // A later copy of this store must not carry a usable grant.
    let receipt = store.ok(json!({"op": "agent.lookup", "request_id": "s2"}));
    assert_eq!(receipt["attempt"], attempt["attempt"]);
    assert_eq!(receipt["grant"], Value::Null);
}

#[test]
fn recovery_keeps_a_reservation_even_if_its_lease_expired_in_the_copy() {
    let store = Store::new();
    let paid = json!({"destinations": ["test"], "budget": {"unit": "usd_micros", "limit": 20}});
    let delegation = store.delegate("d1", paid.clone());
    let assignment = store.assign("a1", &delegation, json!({}));
    let attempt = store.start("s1", &assignment, json!({"lease_seconds": 2}));
    let held = store.ok(store.reserve("h1", &attempt["attempt"], 5));
    // The first agent call in the copy comes after expiry. The original could have sent it.
    std::thread::sleep(Duration::from_millis(2100));
    let recovered = store.ok(json!({"op": "agent.recover", "request_id": "v1",
                                    "reason": "Recovered a raw copy"}));
    let unknown = &recovered["unknown_effects"][0];
    assert_eq!(unknown["action"], held["action"]);
    assert_eq!(unknown["state"], "unknown");
    assert_eq!(unknown["held"], 5);
    store.fail(store.delegation("d2", paid), "effect_unknown");
    let settled = store.ok(json!({"op": "agent.settle", "request_id": "t1",
        "action": held["action"], "outcome": "settled", "actual": 4, "evidence": "invoice"}));
    assert_eq!(settled["actual"], 4);
    assert_eq!(settled["held"], 0);
}

#[test]
fn a_revised_goal_supersedes_retained_answers() {
    let store = Store::new();
    let (_, assignment, attempt) = running(&store, json!({}));
    let result = store.submit("r1", &attempt["grant"], "answered", json!({}));
    store.decide(json!({"op": "goal", "text": "Keep the lower edge fixed."}));
    let kept = store.ok(json!({"op": "agent.result", "result": result["result"]}));
    assert_eq!(kept["standing"], "superseded");
    assert_eq!(kept["goal"], "Keep the upper edge fixed.");
    store.fail(
        json!({"op": "agent.evaluate", "request_id": "e1", "assignment": assignment,
        "result": result["result"], "disposition": "accepted", "reason": "ok"}),
        "superseded",
    );
}

#[test]
fn both_merge_orders_carry_each_ancestor_concern_once() {
    let store = Store::new();
    let board = store.edit("board");
    let cover = store.edit("cover");
    let other = store.edit("other");
    for (checkpoint, note) in [
        (&store.base, "Shared limit"),
        (&board, "Board clearance"),
        (&cover, "Cover clearance"),
        (&other, "Unrelated change"),
    ] {
        store.decide(json!({"op": "observe", "text": note, "checkpoint": checkpoint}));
    }
    let first = store.combine("board-first", &board, &cover, None);
    let second = store.combine("cover-first", &cover, &board, None);
    assert_eq!(first["manifest"], second["manifest"]);
    let delegation = store.delegate(
        "d1",
        json!({"checkpoints": [store.base, board, cover, other, first["checkpoint"], second["checkpoint"]]}),
    );
    let [a, b] = [first, second].map(|draft| {
        let name = text(&draft, "proposal");
        let assignment = store.assign(
            &format!("assign-{name}"),
            &delegation,
            json!({"base": draft["checkpoint"]}),
        );
        store.start(&format!("start-{name}"), &assignment, json!({}))["brief"]["basis"].take()
    });
    assert_eq!(a["concerns"], b["concerns"]);
    assert_eq!(a["unrelated_concerns"], 1);
    assert_eq!(b["unrelated_concerns"], 1);
    let concerns = a["concerns"].as_array().unwrap();
    assert_eq!(concerns.len(), 3);
    for (concern, note) in
        concerns
            .iter()
            .zip(["Shared limit", "Board clearance", "Cover clearance"])
    {
        assert_eq!(concern["text"], note);
        assert_eq!(concern["relation"], "earlier_draft_of_base");
    }
}

#[test]
fn a_merge_does_not_expose_a_later_working_copy_to_the_other_input() {
    let store = Store::new();
    let board = store.edit("board");
    let cover = store.edit("cover");
    let merged = store.combine("joined", &board, &cover, None);
    store.ok(
        json!({"op": "native.fork", "proposal": "downstream", "request_id": "fork",
                    "destination": "downstream", "checkpoint": merged["checkpoint"]}),
    );
    let synced = store.ok(json!({"op": "native.sync"}));
    let delegation = store.delegate("d1", json!({"checkpoints": [cover]}));
    let assignment = store.assign("a1", &delegation, json!({"base": cover}));
    let attempt = store.start(
        "s1",
        &assignment,
        json!({"workspaces": synced["workspaces"]}),
    );
    let native = &attempt["brief"]["basis"]["native"];
    assert_eq!(native["workspaces"].as_array().unwrap().len(), 1);
    assert_eq!(native["workspaces"][0]["checkpoint"], cover);
    assert_eq!(native["unrelated"], 2);
}

#[test]
fn nested_merges_keep_the_previous_head_and_withhold_restricted_concerns() {
    let store = Store::new();
    let board = store.edit("board");
    let cover = store.edit("cover");
    let frame = store.edit("frame");
    let previous = store.twin("combined");
    let pair = store.combine("pair", &board, &cover, None);
    let merged = store.combine(
        "combined",
        &frame,
        &text(&pair, "checkpoint"),
        Some(&previous),
    );
    let base = &merged["checkpoint"];
    store.decide(json!({"op": "observe", "checkpoint": previous, "text": "Prior head"}));
    store.decide(json!({"op": "observe", "checkpoint": frame, "text": "Frame limit"}));
    store.decide(json!({"op": "observe", "checkpoint": board, "text": "Board limit"}));
    let hidden = store.decide(json!({"op": "observe", "checkpoint": cover, "text": "HIDDEN"}));
    let delegation = store.delegate("d1", json!({"checkpoints": [previous, frame, board, base]}));
    let assignment = store.assign("a1", &delegation, json!({"base": base}));
    let attempt = store.start("s1", &assignment, json!({}));
    let basis = &attempt["brief"]["basis"];
    let concerns = &basis["concerns"];
    assert_eq!(concerns[0]["text"], "Prior head");
    assert_eq!(concerns[1]["text"], "Frame limit");
    assert_eq!(concerns[2]["text"], "Board limit");
    assert_eq!(concerns[3]["id"], hidden["id"]);
    assert_eq!(concerns[3]["withheld"], true);
    assert_eq!(concerns[3]["text"], Value::Null);
    assert_eq!(basis["unrelated_concerns"], 0);
    assert!(!attempt.to_string().contains("HIDDEN"));
    assert!(!attempt.to_string().contains(&cover));

    store
        .decide(json!({"op": "resolve", "observation": hidden["id"], "text": "HIDDEN resolution"}));
    let result = store.submit("r1", &attempt["grant"], "answered", json!({}));
    assert_eq!(result["standing"], "refresh_required");
    assert_eq!(result["new_records"][0]["withheld"], true);
    assert!(!result.to_string().contains("HIDDEN"));
}

#[test]
fn a_relevant_new_observation_requires_a_refresh() {
    let store = Store::new();
    let other = store.twin("other");
    let same = cli(
        store.dir.path(),
        &[
            "open",
            "store",
            "branch",
            "same",
            &store.base,
            "--request-id",
            "same",
        ],
    );
    let (_, assignment, attempt) = running(&store, json!({}));
    store.decide(json!({"op": "observe", "text": "Unrelated", "checkpoint": other}));
    let quiet = store.ok(json!({"op": "agent.heartbeat", "grant": attempt["grant"]}));
    assert_eq!(quiet["new_records"], json!([]));
    let seen = store.decide(json!({"op": "observe", "text": "Binds",
        "checkpoint": same["checkpoint"]}));
    let result = store.submit("r1", &attempt["grant"], "answered", json!({}));
    assert_eq!(result["standing"], "refresh_required");
    assert_eq!(result["new_records"][0]["id"], seen["id"]);
    let mut accept = json!({"op": "agent.evaluate", "request_id": "e1", "assignment": assignment,
        "result": result["result"], "disposition": "accepted", "reason": "ok"});
    store.fail(accept.clone(), "refresh_required");
    accept["acknowledged"] = json!([seen["id"]]);
    assert_eq!(store.ok(accept)["disposition"], "accepted");
}

#[test]
fn a_blocked_question_reopens_once_for_its_trigger() {
    let store = Store::new();
    let (delegation, assignment, attempt) = running(&store, json!({}));
    let trigger = json!({"trigger": {"op": "observe", "checkpoint": store.base}});
    store.submit("r1", &attempt["grant"], "blocked", trigger.clone());
    let next = || store.ok(json!({"op": "agent.next", "delegation": delegation}));
    assert_eq!(next()["reason"], "blocked");
    store.decide(json!({"op": "observe", "text": "Project note"}));
    assert_eq!(next()["reason"], "blocked");
    store.decide(json!({"op": "observe", "text": "Measured", "checkpoint": store.base}));
    assert_eq!(next()["assignment"], json!(assignment));
    let second = store.start("s2", &assignment, json!({}));
    store.submit("r2", &second["grant"], "blocked", trigger);
    assert_eq!(next()["reason"], "blocked");
}

#[test]
fn an_expired_claim_permits_a_bounded_successor() {
    let store = Store::new();
    let delegation = store.delegate("d1", json!({"max_attempts": 2}));
    let assignment = store.assign("a1", &delegation, json!({}));
    let first = store.start("s1", &assignment, json!({"lease_seconds": 1}));
    store.submit(
        "r0",
        &first["grant"],
        "progress",
        json!({"summary": "Partial draft"}),
    );
    std::thread::sleep(Duration::from_millis(2100));
    let second = store.start("s2", &assignment, json!({}));
    assert_eq!(second["generation"], 2);
    assert_ne!(second["grant"], first["grant"]);
    assert_eq!(
        second["brief"]["predecessor"]["results"][0]["summary"],
        "Partial draft"
    );
    assert_eq!(
        store.submit("r1", &first["grant"], "answered", json!({}))["standing"],
        "late"
    );
    // The late answer does not close the successor's claim.
    store.ok(json!({"op": "agent.heartbeat", "grant": second["grant"]}));
    store.ok(
        json!({"op": "agent.report", "request_id": "x1", "attempt": second["attempt"],
                    "process": "exited"}),
    );
    let next = store.ok(json!({"op": "agent.next", "delegation": delegation}));
    assert_eq!(next["reason"], "exhausted");
    store.fail(
        json!({"op": "agent.start", "request_id": "s3", "assignment": assignment,
        "provider": "test", "model": "model-a"}),
        "exhausted",
    );
}

#[test]
fn heartbeats_can_extend_but_never_shorten_a_handoff() {
    let store = Store::new();
    let (_, _, attempt) = running(&store, json!({}));
    let grant = &attempt["grant"];
    let expires = &attempt["brief"]["authority"]["delegation_expires"];
    let extended =
        store.ok(json!({"op": "agent.heartbeat", "grant": grant, "lease_seconds": 86400}));
    assert_eq!(&extended["lease_expires"], expires);
    let default = store.ok(json!({"op": "agent.heartbeat", "grant": grant}));
    assert_eq!(&default["lease_expires"], expires);
    let short = store.ok(json!({"op": "agent.heartbeat", "grant": grant, "lease_seconds": 1}));
    assert_eq!(&short["lease_expires"], expires);
    let refreshed = store.ok(json!({"op": "agent.brief", "grant": grant}));
    assert_eq!(&refreshed["brief"]["authority"]["expires"], expires);
}

#[test]
fn models_are_exact_and_a_mismatch_withholds_the_work() {
    let store = Store::new();
    let delegation = store.delegate("d1", json!({}));
    let assignment = store.assign("a1", &delegation, json!({}));
    store.fail(
        json!({"op": "agent.start", "request_id": "s0", "assignment": assignment,
        "provider": "test", "model": "model-c"}),
        "model_unavailable",
    );
    let first = store.start("s1", &assignment, json!({"model": "model-b"}));
    let report = |id: &str, attempt: &Value, model: &str| {
        store.ok(
            json!({"op": "agent.report", "request_id": id, "attempt": attempt,
                        "process": "running", "reported_model": model}),
        )
    };
    assert_eq!(
        report("m1", &first["attempt"], "model-b-2026")["model_status"],
        "confirmed"
    );
    let result = store.submit("r1", &first["grant"], "progress", json!({}));
    let changed = report("m2", &first["attempt"], "model-a");
    assert_eq!(changed["model_status"], "mismatch");
    assert_eq!(changed["authority"], "revoked");
    let kept = store.ok(json!({"op": "agent.result", "result": result["result"]}));
    assert_eq!(kept["requested_model"], "model-b");
    assert_eq!(kept["reported_model"], "model-a");
    let next = store.ok(json!({"op": "agent.next", "delegation": delegation}));
    assert_eq!(next["reason"], "blocked");
}

#[test]
fn an_uncertain_cost_survives_revocation_and_blocks_more_spending() {
    let store = Store::new();
    let paid = json!({"destinations": ["test"], "budget": {"unit": "usd_micros", "limit": 20}});
    let (delegation, _, attempt) = running(&store, paid.clone());
    let attempt = &attempt["attempt"];
    store.fail(store.reserve("h0", attempt, 21), "budget_exceeded");
    let mut other = store.reserve("h0", attempt, 1);
    other["destination"] = json!("elsewhere");
    store.fail(other, "denied");
    let held = store.ok(store.reserve("h1", attempt, 15));
    store.fail(store.reserve("h2", attempt, 6), "budget_exceeded");
    let send = json!({"op": "agent.dispatch", "request_id": "x1", "action": held["action"]});
    assert_eq!(store.ok(send.clone())["replayed"], Value::Null);
    assert_eq!(store.ok(send)["replayed"], true);
    store.fail(
        json!({"op": "agent.dispatch", "request_id": "x2", "action": held["action"]}),
        "already_dispatched",
    );
    let settle = |id: &str, outcome: &str, extra: Value| {
        let mut request = json!({"op": "agent.settle", "request_id": id, "action": held["action"],
                                 "outcome": outcome, "evidence": "connection lost"});
        merge(&mut request, extra);
        request
    };
    store.ok(settle("t1", "unknown", json!({})));
    store.fail(store.reserve("h3", attempt, 1), "effect_unknown");

    store.decide(json!({"op": "pause", "paused": true}));
    let status = store.ok(json!({"op": "agent.status", "delegation": delegation}));
    assert_eq!(status["delegations"][0]["state"], "revoked");
    assert_eq!(status["effects"][0]["state"], "unknown");
    assert_eq!(status["effects"][0]["held"], 15);
    store.decide(json!({"op": "pause", "paused": false}));
    store.fail(store.delegation("d2", paid.clone()), "effect_unknown");
    store.delegate("d3", json!({})); // Drafting without a budget can continue.
    let mut accepted = paid;
    accepted["acknowledge_unknown"] = json!([held["action"]]);
    store.delegate("d4", accepted);
    let done = store.ok(settle("t2", "settled", json!({"actual": 9})));
    assert_eq!((&done["held"], &done["actual"]), (&json!(0), &json!(9)));
    store.fail(
        settle("t3", "settled", json!({"actual": 1})),
        "already_settled",
    );
}

#[test]
fn a_delegation_can_only_acknowledge_actions_that_are_already_unknown() {
    let store = Store::new();
    let paid = json!({"destinations": ["test"], "budget": {"unit": "usd_micros", "limit": 20}});
    let (_, _, attempt) = running(&store, paid.clone());
    let held = store.ok(store.reserve("h1", &attempt["attempt"], 5));
    let mut request = store.delegation("d2", paid);
    request["acknowledge_unknown"] = json!([held["action"]]);
    store.ok(json!({"op": "agent.dispatch", "request_id": "x1", "action": held["action"]}));
    store.fail(request.clone(), "invalid_request");
    store.ok(
        json!({"op": "agent.settle", "request_id": "t1", "action": held["action"],
                    "outcome": "unknown", "evidence": "Lost reply"}),
    );
    let mut extra = request.clone();
    extra["acknowledge_unknown"] = json!([held["action"], "missing"]);
    store.fail(extra, "invalid_request");
    store.ok(request);
}

#[test]
fn a_dispatch_without_an_outcome_becomes_unknown_when_authority_ends() {
    let store = Store::new();
    let (_, _, attempt) = running(
        &store,
        json!({"destinations": ["test"], "budget": {"unit": "usd_micros", "limit": 20}}),
    );
    let sent = store.ok(store.reserve("h1", &attempt["attempt"], 5));
    let unsent = store.ok(store.reserve("h2", &attempt["attempt"], 5));
    store.ok(json!({"op": "agent.dispatch", "request_id": "x1", "action": sent["action"]}));
    let stopped = store.ok(json!({"op": "agent.stop", "request_id": "q1",
        "attempt": attempt["attempt"], "reason": "Owner intervention"}));
    assert_eq!(stopped["authority"], "revoked");
    assert_eq!(stopped["process"], "unknown");
    assert_eq!(stopped["effects"][0]["state"], "unknown");
    assert_eq!(stopped["effects"][1]["state"], "not_sent");
    store.fail(
        json!({"op": "agent.dispatch", "request_id": "x2", "action": unsent["action"]}),
        "revoked",
    );
}

#[test]
fn retries_return_the_first_receipt() {
    let store = Store::new();
    let (delegation, _, attempt) = running(&store, json!({}));
    let mut again = store.delegation("d1", json!({}));
    let replay = store.ok(again.clone());
    assert_eq!(
        (&replay["delegation"], &replay["replayed"]),
        (&json!(delegation), &json!(true))
    );
    again["purpose"] = json!("Another purpose");
    store.fail(again, "request_mismatch");
    let found = store.ok(json!({"op": "agent.lookup", "request_id": "s1"}));
    assert_eq!(found["grant"], attempt["grant"]);
    let mut stale = store.delegation("d9", json!({}));
    stale["expected_revision"] = json!(0);
    store.fail(stale, "refresh_required");
}

#[test]
fn native_findings_reach_the_brief_within_scope() {
    let store = Store::new();
    fs::write(store.dir.path().join("tree/opening.txt"), "width_mm=3.0\n").unwrap();
    let edited = cli(
        store.dir.path(),
        &[
            "open",
            "store",
            "capture",
            "main",
            "tree",
            "--expected",
            &store.base,
            "--request-id",
            "edit",
        ],
    );
    let delegation = store.delegate("d1", json!({}));
    let assignment = store.assign("a1", &delegation, json!({}));
    let started = store.start("s1", &assignment, json!({"workspaces": [{
        "proposal": "main", "destination": "/Users/owner/secret", "checkpoint": edited["checkpoint"],
        "state": "partial", "unsettled": 1, "saved": true, "gaps": ["private/marker.txt unreadable"],
        "changes": [{"path": "opening.txt", "kind": "modified", "generated": false},
                    {"path": "private/marker.txt", "kind": "modified", "generated": false}]}]}));
    let native = &started["brief"]["basis"]["native"];
    assert_eq!(native["workspaces"][0]["relation"], "later_draft_of_base");
    assert_eq!(
        native["workspaces"][0]["changes"].as_array().unwrap().len(),
        1
    );
    assert_eq!(native["workspaces"][0]["withheld"], 2);
    assert!(!started["brief"].to_string().contains("secret"));
    assert!(!started["brief"].to_string().contains("marker"));
}

#[test]
fn a_narrower_successor_learns_only_that_work_was_withheld() {
    let store = Store::new();
    let (_, _, attempt) = running(&store, json!({"read_paths": [""]}));
    let marker = json!({"summary": "Contains SYNTHETIC-MARKER"});
    store.submit("r1", &attempt["grant"], "failed", marker);
    let narrow = store.delegate("d2", json!({}));
    let next = store.assign("a2", &narrow, json!({}));
    let brief = store.start("s2", &next, json!({}))["brief"].clone();
    assert_eq!(brief["predecessor"]["results"], json!([]));
    assert_eq!(brief["predecessor"]["withheld"], 1);
    assert!(!brief.to_string().contains("MARKER"));
}

#[test]
fn a_withheld_attempt_does_not_reveal_the_stop_reason() {
    let store = Store::new();
    let (delegation, _, _) = running(&store, json!({"read_paths": [""]}));
    store.ok(
        json!({"op": "agent.stop", "request_id": "q1", "delegation": delegation,
                    "reason": "Found SYNTHETIC-MARKER in the private file"}),
    );
    let narrow = store.delegate("d2", json!({}));
    let next = store.assign("a2", &narrow, json!({}));
    let started = store.start("s2", &next, json!({}));
    let earlier = &started["brief"]["predecessor"]["attempts"][0];
    assert_eq!(earlier["withheld"], true);
    assert_eq!(earlier["reason"], Value::Null);
    assert!(!started["brief"].to_string().contains("MARKER"));
}

#[test]
fn dependencies_wait_for_an_accepted_result() {
    let store = Store::new();
    let (delegation, first, attempt) = running(&store, json!({}));
    let second = store.assign(
        "a2",
        &delegation,
        json!({"approach": "Measure", "depends_on": [first]}),
    );
    let start = json!({"op": "agent.start", "request_id": "s2", "assignment": second,
                       "provider": "test", "model": "model-a"});
    store.fail(start.clone(), "not_ready");
    let result = store.submit("r1", &attempt["grant"], "answered", json!({}));
    store.fail(start.clone(), "not_ready");
    store.ok(
        json!({"op": "agent.evaluate", "request_id": "e1", "assignment": first,
                    "result": result["result"], "disposition": "accepted", "reason": "ok"}),
    );
    store.ok(start);
}

#[test]
fn a_different_question_receives_only_the_accepted_dependency_answer() {
    let store = Store::new();
    let (delegation, first, attempt) = running(
        &store,
        json!({"questions": ["Which width fits?", "Which wall holds?"]}),
    );
    store.submit("r0", &attempt["grant"], "progress", json!({}));
    let answer = store.submit(
        "r1",
        &attempt["grant"],
        "answered",
        json!({"summary": "3.5 mm"}),
    );
    store.submit(
        "r2",
        &attempt["grant"],
        "answered",
        json!({"summary": "Late"}),
    );
    store.ok(
        json!({"op": "agent.evaluate", "request_id": "e1", "assignment": first,
                    "result": answer["result"], "disposition": "accepted", "reason": "Measured"}),
    );
    let second = store.assign(
        "a2",
        &delegation,
        json!({"question": "Which wall holds?", "depends_on": [first]}),
    );
    let started = store.start("s2", &second, json!({}));
    let results = &started["brief"]["predecessor"]["results"];
    assert_eq!(results.as_array().unwrap().len(), 1);
    assert_eq!(results[0]["result"], answer["result"]);
    assert_eq!(results[0]["summary"], "3.5 mm");
}

#[test]
fn binary_files_are_read_in_verified_chunks() {
    let store = Store::new();
    fs::write(store.dir.path().join("tree/opening.txt"), [0, 255, 10, 200]).unwrap();
    let binary = cli(
        store.dir.path(),
        &[
            "open",
            "store",
            "capture",
            "bin",
            "tree",
            "--request-id",
            "bin",
        ],
    )["checkpoint"]
        .clone();
    let (_, _, attempt) = running(&store, json!({"checkpoints": [store.base, binary]}));
    let read = |offset: u64| {
        store.ok(
            json!({"op": "agent.read", "grant": attempt["grant"], "checkpoint": binary,
                        "path": "opening.txt", "offset": offset, "limit": 3}),
        )
    };
    assert_eq!(read(0)["base64"], "AP8K");
    assert_eq!(read(0)["next_offset"], 3);
    assert_eq!(read(3)["base64"], "yA==");
    assert_eq!(read(3)["next_offset"], Value::Null);
}

#[test]
fn a_late_submission_reveals_nothing_and_changes_no_earlier_answer() {
    let store = Store::new();
    let (_, _, attempt) = running(&store, json!({}));
    let grant = &attempt["grant"];
    let answer = store.submit("r1", grant, "answered", json!({}));
    let wrong = json!({"reported_model": "model-b"});
    let late = store.submit("r2", grant, "answered", wrong);
    assert_eq!(late["standing"], "late");
    let kept = store.ok(json!({"op": "agent.result", "result": answer["result"]}));
    assert_eq!(kept["model_status"], "unconfirmed");
    assert_eq!(kept["standing"], "current");

    store.decide(json!({"op": "pause", "paused": true}));
    store.decide(json!({"op": "observe", "text": "After the pause", "checkpoint": store.base}));
    let late = store.submit("r3", grant, "progress", json!({}));
    assert_eq!(late["new_records"], Value::Null);
    assert!(!late.to_string().contains("After the pause"));
}

#[test]
fn a_resolution_follows_the_checkpoint_of_its_observation() {
    let store = Store::new();
    let newer = cli(
        store.dir.path(),
        &[
            "open",
            "store",
            "branch",
            "newer",
            &store.base,
            "--request-id",
            "newer",
        ],
    )["checkpoint"]
        .clone();
    // The worker may read only the newer draft. The observation names the older one.
    let hidden = store.decide(json!({"op": "observe", "text": "HIDDEN", "checkpoint": store.base}));
    let shown = store.decide(json!({"op": "observe", "text": "Shown", "checkpoint": newer}));
    let delegation = store.delegate("d1", json!({"checkpoints": [newer]}));
    let assignment = store.assign("a1", &delegation, json!({"base": newer}));
    let first = store.start("s1", &assignment, json!({}));
    let resolve = |observation: &Value, text: &str| {
        let request = json!({"op": "resolve", "observation": observation["id"], "text": text});
        store.decide(request);
    };
    resolve(&hidden, "HIDDEN too");
    let seen = store.ok(json!({"op": "agent.heartbeat", "grant": first["grant"]}));
    assert_eq!(seen["new_records"][0]["withheld"], true);
    assert!(!seen.to_string().contains("HIDDEN"));

    let unknown = json!({"op": "agent.submit", "request_id": "r0", "grant": first["grant"],
        "outcome": "blocked", "summary": "s",
        "trigger": {"op": "resolve", "checkpoint": store.base}});
    store.fail(unknown, "denied");
    let trigger = json!({"trigger": {"op": "resolve", "checkpoint": newer}});
    store.submit("r1", &first["grant"], "blocked", trigger);
    let next = || store.ok(json!({"op": "agent.next", "delegation": delegation}));
    assert_eq!(next()["reason"], "blocked");
    resolve(&shown, "Measured");
    assert_eq!(next()["assignment"], json!(assignment));
}

#[test]
fn dispatch_rechecks_exposure_across_delegations() {
    let store = Store::new();
    let paid = json!({"destinations": ["test"], "budget": {"unit": "usd_micros", "limit": 20}});
    let (_, _, first) = running(&store, paid.clone());
    let mut elsewhere = paid.clone();
    elsewhere["questions"] = json!(["Which material?"]);
    let second = store.delegate("d2", elsewhere);
    let assignment = store.assign("a2", &second, json!({"question": "Which material?"}));
    let second = store.start("s2", &assignment, json!({}));
    let hold = |id: &str, attempt: &Value, maximum: u64| {
        store.ok(store.reserve(id, &attempt["attempt"], maximum))["action"].clone()
    };
    let send = |id: &str, action: &Value| json!({"op": "agent.dispatch", "request_id": id, "action": action});
    let settle = |id: &str, action: &Value, outcome: &str, actual: Value| {
        store.ok(
            json!({"op": "agent.settle", "request_id": id, "action": action,
                        "outcome": outcome, "actual": actual, "evidence": "test"}),
        )
    };
    let lost = hold("h1", &first, 5);
    let held = hold("h2", &first, 5);
    let other = hold("h3", &second, 5);
    store.ok(send("x1", &lost));
    settle("t1", &lost, "unknown", Value::Null);
    store.fail(send("x2", &held), "effect_unknown");
    store.fail(send("x3", &other), "effect_unknown");
    store.fail(store.reserve("h4", &second["attempt"], 1), "effect_unknown");

    // Only a delegation that names the unknown action can spend beside it.
    let mut aware = paid;
    aware["questions"] = json!(["Which finish?"]);
    aware["acknowledge_unknown"] = json!([lost]);
    let third = store.delegate("d3", aware);
    let assignment = store.assign("a3", &third, json!({"question": "Which finish?"}));
    let third = store.start("s3", &assignment, json!({}));
    let (own, spare) = (hold("h5", &third, 5), hold("h6", &third, 5));
    store.ok(send("x5", &own));
    // The provider charged more than the hold, so nothing is left for the next one.
    assert_eq!(
        settle("t5", &own, "settled", json!(16))["cap_exceeded"],
        true
    );
    store.fail(send("x6", &spare), "budget_exceeded");
}

#[test]
fn a_looked_up_receipt_never_permits_a_dispatch() {
    let store = Store::new();
    let (_, _, attempt) = running(
        &store,
        json!({"destinations": ["test"], "budget": {"unit": "usd_micros", "limit": 20}}),
    );
    let held = store.ok(store.reserve("h1", &attempt["attempt"], 5));
    store.ok(json!({"op": "agent.dispatch", "request_id": "x1", "action": held["action"]}));
    let found = store.ok(json!({"op": "agent.lookup", "request_id": "x1"}));
    assert_eq!(found["replayed"], true);
}

#[test]
fn a_disposition_applies_only_to_the_timely_answer() {
    let store = Store::new();
    let (_, assignment, attempt) = running(&store, json!({}));
    let timely = store.submit("r1", &attempt["grant"], "answered", json!({}));
    let late = store.submit(
        "r2",
        &attempt["grant"],
        "answered",
        json!({"summary": "Late"}),
    );
    let evaluate = |id: &str, result: &Value, disposition: &str| {
        json!({"op": "agent.evaluate", "request_id": id, "assignment": assignment,
               "result": result["result"], "disposition": disposition, "reason": "test"})
    };
    store.fail(evaluate("e1", &late, "rejected"), "not_ready");
    store.fail(evaluate("e2", &late, "accepted"), "not_ready");
    store.ok(evaluate("e3", &timely, "accepted"));
}

#[test]
fn a_worker_cannot_contradict_its_own_model_report_unnoticed() {
    let store = Store::new();
    let (_, assignment, attempt) = running(&store, json!({}));
    let grant = &attempt["grant"];
    store.submit(
        "r1",
        grant,
        "progress",
        json!({"reported_model": "model-a"}),
    );
    let changed = store.submit(
        "r2",
        grant,
        "answered",
        json!({"reported_model": "model-b"}),
    );
    store.fail(
        json!({"op": "agent.evaluate", "request_id": "e1", "assignment": assignment,
            "result": changed["result"], "disposition": "accepted", "reason": "ok"}),
        "model_unavailable",
    );
}

#[test]
fn one_answer_does_not_complete_a_two_part_assessment() {
    let store = Store::new();
    let (_, assignment, attempt) = running(
        &store,
        json!({"mode": "assess", "questions": ["Which width fits?", "Which wall holds?"]}),
    );
    let result = store.submit("r1", &attempt["grant"], "answered", json!({}));
    let mut accept = json!({"op": "agent.evaluate", "request_id": "e1", "assignment": assignment,
        "result": result["result"], "disposition": "accepted", "reason": "ok", "goal_met": true});
    store.fail(accept.clone(), "invalid_request");
    accept["goal_met"] = json!(false);
    assert_eq!(store.ok(accept)["delegation_state"], "active");
}

#[test]
fn a_successor_learns_of_interrupted_work_without_a_submission() {
    let store = Store::new();
    running(&store, json!({}));
    store.decide(json!({"op": "goal", "text": "Keep the lower edge fixed."}));
    let delegation = store.delegate("d2", json!({"questions": ["Which wall holds?"]}));
    let next = store.assign("a2", &delegation, json!({"question": "Which wall holds?"}));
    let brief = store.start("s2", &next, json!({}))["brief"].clone();
    assert_eq!(brief["owner"]["goal"], "Keep the lower edge fixed.");
    assert_eq!(
        brief["owner"]["previous_goal"],
        "Keep the upper edge fixed."
    );
    let earlier = &brief["predecessor"]["attempts"][0];
    assert_eq!(earlier["goal"], "Keep the upper edge fixed.");
    assert_eq!(earlier["question"], "Which width fits?");
    assert_eq!(earlier["approach"], "Calculate the clearance");
    assert_eq!(earlier["state"], "revoked");
    assert_eq!(earlier["results"], 0);
}

#[test]
fn a_restored_store_keeps_scope_and_uncertain_costs() {
    let store = Store::new();
    let (_, _, attempt) = running(
        &store,
        json!({"read_paths": [""], "destinations": ["test"],
               "budget": {"unit": "usd_micros", "limit": 20}}),
    );
    let files = json!({"files": [{"path": "private/marker.txt", "text": "SYNTHETIC-MARKER 2"}]});
    store.submit("r1", &attempt["grant"], "progress", files);
    let held = store.ok(store.reserve("h1", &attempt["attempt"], 5));
    store.ok(json!({"op": "recovery.backup", "destination": "backup"}));
    store.ok(json!({"op": "recovery.restore", "backup": "backup", "destination": "restored"}));
    fs::rename(
        store.dir.path().join("store"),
        store.dir.path().join("original"),
    )
    .unwrap();
    fs::rename(
        store.dir.path().join("restored"),
        store.dir.path().join("store"),
    )
    .unwrap();

    let delegation = store.delegate("d2", json!({"read_paths": []}));
    let next = store.assign("a2", &delegation, json!({}));
    let brief = store.start("s2", &next, json!({}))["brief"].clone();
    assert!(!brief.to_string().contains("MARKER"));
    assert_eq!(brief["predecessor"]["withheld"], 1);
    // The original store may have dispatched this action after the backup.
    let settled = store.ok(json!({"op": "agent.settle", "request_id": "t1",
        "action": held["action"], "outcome": "settled", "actual": 4, "evidence": "invoice"}));
    assert_eq!(settled["actual"], 4);
}
