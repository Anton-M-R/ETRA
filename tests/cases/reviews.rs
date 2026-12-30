use crate::support::*;

const PINS: [&str; 5] = ["read@1", "channel@1", "inspect@1", "trial@1", "unit@1"];
const APPROVE: &[&str] = &["approve", "--reviewed-by", "Reviewer"];

fn drafts() -> (Project, Value, String) {
    let p = Project::new();
    p.git(&["init", "-q"]);
    p.init();
    p.write("design/channel.txt", "3\n");
    p.write(
        "design/check.sh",
        "test \"$(cat design/channel.txt)\" = 3\n",
    );
    p.draft(
        "read",
        "need",
        "Use the third input",
        json!({"origin":"Bench","conditions":"Host",
        "criterion":"Select input 3","verification":"native"}),
    );
    p.draft(
        "channel",
        "software",
        "Select the input",
        json!({"uses":["read@1"],"sources":["design/channel.txt"]}),
    );
    p.draft(
        "inspect",
        "test",
        "Check the selected input",
        json!({"mode":"native","uses":["read@1"],
        "method":"Compare channel to 3","conditions":"Host","sources":["design/check.sh"]}),
    );
    let trial = p.ok(&[
        "run",
        "--id",
        "trial",
        "--test",
        "inspect@1",
        "--subject",
        "channel@1",
        "--tool",
        "POSIX sh",
        "--",
        "sh",
        "design/check.sh",
    ]);
    p.draft(
        "unit",
        "configuration",
        "Fixture",
        json!({"variant":"one","roots":["channel@1"],"evidence":["trial@1"]}),
    );
    let base = p.commit("Capture the drafts");
    (p, trial, base)
}

fn review_file(p: &Project) -> PathBuf {
    fs::read_dir(p.root.join(".engtrace/reviews"))
        .unwrap()
        .map(|file| file.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "json"))
        .unwrap()
}

#[test]
fn one_review_of_five_exact_drafts_preserves_the_run_and_releases() {
    let (p, trial, base) = drafts();
    let before = p.fail(&["check", "--config", "unit"], 1);
    assert_eq!(strings(&before["data"]["drafts"]), BTreeSet::from(PINS));
    assert_eq!(
        before["data"]["drafts"].as_array().unwrap().len(),
        PINS.len()
    );
    let approve = [APPROVE, &PINS].concat();
    let planned = p.ok(&[&approve[..], &["--dry-run"]].concat());
    assert_eq!(p.git(&["status", "--porcelain"]), "");
    assert_eq!(p.ok(&approve), planned);
    assert_eq!(p.git(&["ls-files", "--others"]).lines().count(), 1);
    assert_eq!(p.git(&["diff"]), "");
    assert_eq!(planned["records"]["trial@1"], trial["digest"]);
    let after = p.ok(&["show", "trial"]);
    assert_eq!(after["state"], "reviewed");
    assert_eq!(after["digest"], trial["digest"]);
    assert_eq!(after["execution"], trial["execution"]);
    assert_eq!(
        after["approvals"][planned["digest"].as_str().unwrap()],
        "Reviewer"
    );
    assert_eq!(p.ok(&["history", "trial"]), json!([after]));
    p.ok(&["check", "--config", "unit", "--base", &base]);
    let release_args = ["release", "first", "unit@1"];
    assert!(codes(&p.fail(&release_args, 1)).contains("uncommitted"));
    let accepted = p.commit("Approve the drafts");
    let release = p.ok(&release_args);
    assert_eq!(release["records"], planned["records"]);
    assert_eq!(release["reviews"]["trial@1"], "Reviewer");
    assert_eq!(p.ok(&["verify", "first"]), release);
    fs::remove_file(review_file(&p)).unwrap();
    assert!(codes(&p.fail(&["check", "--base", &accepted], 1)).contains("history"));
    assert!(codes(&p.fail(&["check", "--config", "unit"], 1)).contains("draft"));
    assert_eq!(p.ok(&["verify", "first"]), release);
}

#[test]
fn no_partial_approval_or_silent_loss_of_process_results() {
    let (p, trial, _) = drafts();
    for other in ["channel", "read@1", "missing@1"] {
        p.fail(&[APPROVE, &["read@1", other]].concat(), 2);
    }
    let wrong = p.cli(
        &["save", "-", "--reviewed-by", "Reviewer"],
        Some(p.edit("trial")),
        2,
    );
    assert!(
        wrong["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("approve")
    );
    p.write("design/channel.txt", "4\n");
    let rejected = p.fail(&[APPROVE, &["read@1", "trial@1"]].concat(), 2);
    assert!(codes(&rejected).contains("stale"));
    assert_eq!(p.ok(&["show", "read"])["state"], "draft");
    assert_eq!(p.ok(&["show", "trial"]), trial);
}

#[test]
fn review_checks_the_actual_record_after_a_merge() {
    let (p, _, _) = drafts();
    p.draft(
        "idea",
        "proposal",
        "Use a switch",
        json!({"uses":["read@1"]}),
    );
    p.ok(&[APPROVE, &["idea@1"]].concat());
    let path = review_file(&p);
    let review = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    fs::remove_file(p.root.join(".engtrace/records/idea/000000001.json")).unwrap();
    p.draft("idea", "proposal", "Use a dial", json!({"uses":["read@1"]}));
    fs::write(&path, review).unwrap();
    let rejected = p.fail(&["check"], 2);
    assert!(codes(&rejected).contains("pin-content"));
    assert!(
        rejected["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("idea@1")
    );
}

#[test]
fn a_review_cannot_accept_a_run_after_a_requirement_change() {
    let (p, _, _) = drafts();
    p.revise("read", json!({"criterion":"Use input 2"}));
    let r = p.fail(&[APPROVE, &["trial@1"]].concat(), 2);
    assert!(codes(&r).contains("stale"));
    assert!(
        r["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("read@1")
    );
}

#[test]
fn retirement_keeps_history_and_cannot_excuse_an_active_input() {
    let (p, _, _) = drafts();
    p.ok(&[APPROVE, &PINS].concat());
    p.commit("Approve fixture");
    let release = p.ok(&["release", "first", "unit@1"]);
    p.fail(&["retire", "read@1", "--reason", "Ignore the need"], 2);
    let reason = "Use the new channel selector";
    p.ok(&["retire", "channel@1", "--reason", reason]);
    for args in [&["check"][..], &["check", "--config", "unit"]] {
        assert!(codes(&p.fail(args, 1)).contains("retired"));
    }
    p.fail(&["release", "invalid", "unit@1"], 1);
    assert_eq!(p.ok(&["verify", "first"]), release);
    p.ok(&[
        "retire",
        "unit@1",
        "trial@1",
        "--reason",
        "Remove the old fixture",
    ]);
    assert!(codes(&p.fail(&["check"], 1)).contains("uncovered"));
    fs::remove_file(p.root.join("design/channel.txt")).unwrap();
    assert!(!strings(&p.ok(&["check"])["pins"]).contains("channel@1"));
    assert_eq!(p.ok(&["show", "channel@1"])["retirement"]["reason"], reason);
    assert_eq!(p.ok(&["verify", "first"]), release);
}

#[test]
fn unused_alternative_can_leave_the_working_set_without_losing_its_reason() {
    let (p, _, _) = drafts();
    p.draft(
        "experimental",
        "proposal",
        "Use a jumper",
        json!({"uses":["read@1"]}),
    );
    p.ok(&[
        "retire",
        "experimental@1",
        "--reason",
        "Requires a service visit",
    ]);
    p.fail(&[APPROVE, &["experimental@1"]].concat(), 2);
    p.ok(&["check"]);
    let edit = merge(
        p.edit("experimental"),
        json!({"title":"Use a removable jumper"}),
    );
    let changed = p.cli(&["save", "-"], Some(edit), 0);
    let delta = p.ok(&["diff", "experimental@1", "experimental@2"]);
    assert_eq!(
        delta["retirement"]["before"]["reason"],
        "Requires a service visit"
    );
    assert_eq!(delta["retirement"]["after"], Value::Null);
    assert!(strings(&p.ok(&["check"])["pins"]).contains(changed["data"]["pin"].as_str().unwrap()));
    assert!(
        p.ok(&["history", "experimental"])[0]
            .get("retirement")
            .is_some()
    );
}

#[test]
fn withdrawing_a_requirement_draft_keeps_the_reviewed_selection_and_evidence() {
    let (p, _, _) = drafts();
    p.ok(&[APPROVE, &PINS].concat());
    p.commit("Approve the original design");
    let before = p.ok(&["check", "--config", "unit"]);
    let change = merge(p.edit("read"), json!({"open":["Is input 4 free?"]}));
    p.cli(&["save", "-"], Some(change), 0);
    assert_eq!(
        p.ok(&["review", "unit"])["pending_questions"][0]["pin"],
        "read@2"
    );
    let reason = "The new channel is reserved";
    p.ok(&["retire", "read@2", "--reason", reason]);
    assert_eq!(p.ok(&["check", "--config", "unit"]), before);
    assert_eq!(p.ok(&["show", "read@2"])["retirement"]["reason"], reason);
    assert_eq!(
        p.ok(&["context", "read@1", "--config", "unit"])["outside"]["current_drafts"],
        json!([])
    );
    p.fail(&["approve", "read@2", "--reviewed-by", "Reviewer"], 2);
    p.fail(&["retire", "read@1", "--reason", reason], 2);
    p.commit("Withdraw the proposed change");
    let release = p.ok(&["release", "same", "unit@1"]);
    assert_eq!(p.ok(&["verify", "same"]), release);
}

#[test]
fn an_approval_and_a_withdrawal_of_the_same_requirement_must_be_reconciled() {
    let (p, _, base) = drafts();
    p.git(&["switch", "-c", "drop"]);
    let withdrawal = p.ok(&["retire", "read@1", "--reason", "Use another input"]);
    p.commit("Withdraw the proposal");
    p.git(&["switch", "-c", "accept", &base]);
    let approval = p.ok(&["approve", "read@1", "--reviewed-by", "Bench"]);
    p.commit("Approve the proposal");
    let plan = p.ok(&["work", "--with", "drop"]);
    p.git(&["merge", "--no-edit", "drop"]);
    let blocked = p.fail(&["check"], 2);
    assert!(codes(&blocked).contains("invalid"));
    let message = blocked["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("read@1"), "{message}");
    assert!(message.contains("accepted base"), "{message}");
    for event in [approval, withdrawal] {
        let file = format!(
            ".engtrace/reviews/{}.json",
            event["digest"].as_str().unwrap()
        );
        assert!(message.contains(&file), "{message}");
    }
    assert_eq!(
        plan["comparisons"][0]["review_conflicts"],
        json!(["read@1"])
    );
}
