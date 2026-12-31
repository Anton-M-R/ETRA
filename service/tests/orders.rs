//! Owner records of orders that exist elsewhere, and their effect on the current bill.
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::{TempDir, tempdir};

const WORKSHOP: &[u8] = include_bytes!("../examples/engineering/workshop/etra.json");

fn ago(seconds: u64) -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_secs() - seconds
}

fn fresh() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("request-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn etrad(cwd: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(
        std::env::var_os("ETRAD_BIN").unwrap_or_else(|| env!("CARGO_BIN_EXE_etrad").into()),
    )
    .current_dir(cwd)
    .args(args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn parsed(out: Output) -> Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A project with the workshop plan, and a stock store that counted studs 1000 s ago.
/// job-A needs 4 studs and job-B needs 8. A pack holds 4.
struct Shop {
    dir: TempDir,
    project: String,
    checkpoint: String,
    lot: Value,
}

impl Shop {
    fn new(studs: u64) -> Self {
        let dir = tempdir().unwrap();
        let cwd = dir.path();
        let project = parsed(etrad(cwd, &["create", "project"], ""))["project"]
            .as_str()
            .unwrap()
            .to_owned();
        fs::create_dir(cwd.join("tree")).unwrap();
        fs::write(cwd.join("tree/etra.json"), WORKSHOP).unwrap();
        let capture = ["open", "project", "capture", "plan", "tree"];
        let args = [&capture[..], &["--request-id", "capture"]].concat();
        let checkpoint = parsed(etrad(cwd, &args, ""))["checkpoint"]
            .as_str()
            .unwrap()
            .to_owned();
        parsed(etrad(cwd, &["create", "stock"], ""));
        let mut shop = Shop {
            dir,
            project,
            checkpoint,
            lot: Value::Null,
        };
        shop.write(json!({"op":"library.stock.open"}));
        shop.lot = shop.write(
            json!({"op":"library.stock.observe", "item":"stud", "location":"bin-4",
            "unit":"each", "usable":studs, "observed_at":ago(1000)}),
        )["lot"]
            .clone();
        shop
    }

    fn send(&self, store: &str, mut request: Value) -> Output {
        if request["op"] != "library.stock.status" {
            if request["request_id"].is_null() {
                request["request_id"] = json!(fresh());
            }
            request["reason"] = json!("trial");
        }
        etrad(self.dir.path(), &["api", store], &request.to_string())
    }

    fn write(&self, request: Value) -> Value {
        parsed(self.send("stock", request))
    }

    fn refuse(&self, request: Value, reason: &str) {
        let before = self.status();
        let out = self.send("stock", request);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "wanted {reason}: {out:?}");
        assert!(stderr.contains(reason), "wanted {reason}: {stderr}");
        assert_eq!(self.status(), before);
    }

    fn status(&self) -> Value {
        self.write(json!({"op":"library.stock.status"}))
    }

    fn order(&self, source: &str, job: &str, quantity: u64) -> Value {
        json!({"op":"library.stock.order", "source":source, "holder":self.project, "job":job,
            "item":"stud", "location":"bin-4", "unit":"each", "quantity":quantity})
    }

    fn record(&self, source: &str, job: &str, quantity: u64) -> Value {
        self.write(self.order(source, job, quantity))["order"]["order"].clone()
    }

    fn count(&self, usable: u64, at: u64) {
        self.write(
            json!({"op":"library.stock.observe", "lot":self.lot, "usable":usable,
            "observed_at":at}),
        );
    }

    fn bill_from(&self, stock: &str) -> Value {
        let args = ["open", "project", "bill", &self.checkpoint, "--stock"];
        let args = [&args[..], &[stock]].concat();
        parsed(etrad(self.dir.path(), &args, ""))
    }

    fn stud(&self) -> Value {
        self.bill_from("stock")["current"]["lines"]["stud"].clone()
    }
}

fn confirmed(order: &Value, source: &str, quantity: u64, at: u64) -> Value {
    json!({"op":"library.stock.receive", "order":order, "source":source, "state":"confirmed",
        "quantity":quantity, "at":at, "item":"stud", "location":"bin-4", "unit":"each"})
}

fn noted(state: &str, order: &Value, source: &str, quantity: u64, at: u64) -> Value {
    json!({"op":"library.stock.receive", "order":order, "source":source, "state":state,
        "quantity":quantity, "at":at})
}

fn cancel(order: &Value, source: &str, quantity: u64) -> Value {
    json!({"op":"library.stock.cancel", "order":order, "source":source, "quantity":quantity})
}

#[track_caller]
fn amounts(line: &Value, free: u64, missing: u64, pending: u64, buy: u64) {
    let found = [
        &line["free"],
        &line["missing"],
        &line["pending"],
        &line["buy"],
    ];
    assert_eq!(found, [free, missing, pending, buy], "{line}");
}

#[test]
fn an_open_order_prevents_a_second_purchase_until_it_arrives_or_is_refunded() {
    let shop = Shop::new(0);
    let before = shop.bill_from("stock");
    let line = &before["current"]["lines"]["stud"];
    assert_eq!((&line["missing"], &line["buy"]), (&json!(12), &json!(12)));
    // Without a record, orders are unknown. That is not the same as none.
    assert!(line.get("orders").is_none() && line.get("pending").is_none());
    assert_eq!(before["current"]["pending_receipts"], json!([]));

    let order = shop.record("ACME 7 line 1", "job-B", 8);
    let after = shop.bill_from("stock");
    assert_eq!(after["snapshot"], before["snapshot"]);
    assert_eq!(after["current"]["orders_checked"], false);
    assert_eq!(after["current"]["pending_receipts"], json!(["stud"]));
    let line = &after["current"]["lines"]["stud"];
    amounts(line, 0, 12, 8, 4);
    assert_eq!(line["cost"], "1.65");
    assert_eq!(line["orders"][0]["source"], "ACME 7 line 1");

    // A delivery notice is no stock. It changes neither the balance nor the purchase.
    shop.write(noted("reported", &order, "parcel 1", 5, ago(900)));
    let line = shop.stud();
    amounts(&line, 0, 12, 8, 4);
    assert_eq!(line["orders"][0]["reported"], 5);
    assert_eq!(shop.status()["lots"][0]["available"], 0);
    shop.refuse(
        json!({"op":"library.stock.reserve", "holder":shop.project, "purpose":"etra:job:job-B",
            "lines":[{"lot":shop.lot, "quantity":1}]}),
        "insufficient_stock",
    );

    // The check finds four of the five reported parts.
    shop.write(confirmed(&order, "parcel 1", 4, ago(800)));
    let line = shop.stud();
    amounts(&line, 4, 8, 4, 4);
    assert_eq!(line["orders"][0]["reported"], 0);

    shop.write(cancel(&order, "refund 3", 4));
    let bill = shop.bill_from("stock")["current"].clone();
    amounts(&bill["lines"]["stud"], 4, 8, 0, 8);
    assert_eq!(bill["pending_receipts"], json!([]));
    shop.refuse(confirmed(&order, "parcel 2", 1, ago(700)), "exceeds_order");
}

#[test]
fn a_repeated_record_changes_nothing_with_the_same_or_another_request_id() {
    let shop = Shop::new(0);
    let mut first = shop.order("ACME 7 line 1", "job-A", 4);
    first["request_id"] = json!("order-1");
    first["ordered"] = json!(12);
    let recorded = shop.write(first.clone());
    assert_eq!(shop.write(first.clone()), recorded);
    first["request_id"] = Value::Null;
    shop.refuse(first.clone(), "order_exists");
    first["source"] = json!(" ACME 7 line 1");
    shop.refuse(first, "surrounding space");

    // One supplier line can serve two jobs, but not more units than were ordered.
    let mut second = shop.order("ACME 7 line 1", "job-B", 9);
    shop.refuse(second.clone(), "identity_mismatch");
    second["ordered"] = json!(12);
    shop.refuse(second.clone(), "exceeds_order");
    second["quantity"] = json!(8);
    shop.write(second);
    amounts(&shop.stud(), 0, 12, 12, 0);

    let order = &recorded["order"]["order"];
    let mut receipt = confirmed(order, "parcel 1", 2, ago(500));
    receipt["request_id"] = json!("receipt-1");
    let received = shop.write(receipt.clone());
    assert_eq!(shop.write(receipt.clone()), received);
    receipt["request_id"] = Value::Null;
    shop.refuse(receipt, "source_exists");
    shop.refuse(
        noted("reported", order, "parcel 1", 2, ago(400)),
        "source_exists",
    );
    shop.refuse(confirmed(order, "parcel 2", 3, ago(400)), "exceeds_order");
    shop.write(cancel(order, "refund 1", 1));
    shop.refuse(cancel(order, "refund 1", 1), "source_exists");
    shop.refuse(cancel(order, "refund 2", 2), "exceeds_order");
    amounts(&shop.stud(), 2, 10, 9, 4);
}

#[test]
fn a_different_identity_stays_unresolved_and_adds_no_stock() {
    let shop = Shop::new(0);
    let order = shop.record("ACME 7 line 1", "job-B", 8);
    let mut other = shop.order("ACME 7 line 1", "job-A", 4);
    other["item"] = json!("bolt");
    shop.refuse(other, "identity_mismatch");
    let mut other = shop.order("ACME 8 line 1", "job-A", 4);
    other["unit"] = json!("pack");
    shop.refuse(other, "identity_mismatch");

    for (field, value) in [("item", "bolt"), ("location", "bin-5"), ("unit", "pack")] {
        let mut receipt = confirmed(&order, "parcel 1", 8, ago(500));
        receipt[field] = json!(value);
        shop.refuse(receipt, "identity_mismatch");
    }
    shop.refuse(
        noted("confirmed", &order, "parcel 1", 8, ago(500)),
        "identity_mismatch",
    );
    shop.write(noted("reported", &order, "parcel 1", 8, ago(500)));
    amounts(&shop.stud(), 0, 12, 8, 4);
    // The owner sends the wrong parts back. The order still waits for the right ones.
    shop.write(noted("rejected", &order, "parcel 1", 8, ago(400)));
    shop.refuse(confirmed(&order, "parcel 1", 8, ago(300)), "source_exists");
    let line = shop.stud();
    amounts(&line, 0, 12, 8, 4);
    assert_eq!(line["orders"][0]["reported"], 0);
    shop.write(confirmed(&order, "parcel 2", 8, ago(300)));
    amounts(&shop.stud(), 8, 4, 0, 4);

    // An order for the same part at another location could cover the demand. Do not guess.
    let mut elsewhere = shop.order("ACME 9 line 1", "job-A", 4);
    elsewhere["location"] = json!("bin-5");
    shop.write(elsewhere);
    let line = shop.stud();
    assert_eq!(line["stock_issue"], "order_mismatch");
    assert!(line["buy"].is_null() && line["missing"].is_null());
}

#[test]
fn a_recount_never_counts_a_delivery_twice() {
    let shop = Shop::new(1);
    let order = shop.record("ACME 7 line 1", "job-B", 8);
    shop.write(noted("reported", &order, "parcel 1", 4, ago(800)));
    // This count could contain the reported parts.
    shop.count(5, ago(600));
    let line = shop.stud();
    assert_eq!(line["stock_issue"], "receipt_unresolved");
    assert!(line["buy"].is_null() && line["missing"].is_null());
    assert_eq!(line["pending"], 8);

    shop.refuse(confirmed(&order, "parcel 1", 4, ago(0) + 1000), "future");
    // The parts reached the bin before the count, so the count already has them.
    shop.write(confirmed(&order, "parcel 1", 4, ago(700)));
    amounts(&shop.stud(), 5, 7, 4, 4);
    // The next delivery follows the count and adds to it, until a later count replaces both.
    shop.write(confirmed(&order, "parcel 2", 4, ago(500)));
    amounts(&shop.stud(), 9, 3, 0, 4);
    let recount = ago(300);
    shop.count(8, recount);
    amounts(&shop.stud(), 8, 4, 0, 4);

    let next = shop.record("ACME 8 line 1", "job-A", 4);
    shop.refuse(confirmed(&next, "parcel 3", 4, recount), "ambiguous_time");
}

#[test]
fn a_receipt_needs_a_counted_lot() {
    let shop = Shop::new(0);
    let mut pad = shop.order("ACME 7 line 2", "job-B", 2);
    pad["item"] = json!("pad");
    pad["location"] = json!("bin-2");
    let order = shop.write(pad)["order"]["order"].clone();
    let line = shop.bill_from("stock")["current"]["lines"]["pad"].clone();
    assert_eq!(line["stock_issue"], "no_matching_lot");
    assert_eq!(line["pending"], 2);
    let mut receipt = confirmed(&order, "parcel 1", 2, ago(100));
    receipt["item"] = json!("pad");
    receipt["location"] = json!("bin-2");
    shop.refuse(receipt.clone(), "count_required");
    shop.write(
        json!({"op":"library.stock.observe", "item":"pad", "location":"bin-2", "unit":"each",
        "usable":0, "observed_at":ago(200)}),
    );
    shop.write(receipt);
    let line = shop.bill_from("stock")["current"]["lines"]["pad"].clone();
    assert_eq!((&line["free"], &line["missing"]), (&json!(2), &json!(0)));
}

#[test]
fn an_order_covers_only_its_own_job_and_project() {
    let shop = Shop::new(0);
    let mut foreign = shop.order("ACME 1 line 1", "job-A", 4);
    foreign["holder"] = json!("11111111-1111-4111-8111-111111111111");
    shop.write(foreign);
    assert!(shop.stud().get("orders").is_none());
    // Job A needs four. The surplus is visible, but covers nothing else.
    shop.record("ACME 2 line 1", "job-A", 6);
    let line = shop.stud();
    amounts(&line, 0, 12, 6, 8);
    assert_eq!(line["covered_by_orders"], 4);
    // Free stock can serve job B, because the order already covers job A.
    shop.count(8, ago(500));
    amounts(&shop.stud(), 8, 4, 6, 0);
}

#[test]
fn a_restored_order_covers_nothing_until_the_owner_confirms_it() {
    let shop = Shop::new(0);
    let request = shop.order("ACME 7 line 1", "job-B", 8);
    let order = shop.write(request.clone())["order"]["order"].clone();
    let copied = Command::new("cp")
        .args(["-R", "stock", "copy"])
        .current_dir(shop.dir.path())
        .status();
    assert!(copied.unwrap().success());
    // The source records a refund that the copy never sees.
    shop.write(cancel(&order, "refund 1", 8));

    let write = |request: Value| parsed(shop.send("copy", request));
    let out = shop.send("copy", cancel(&order, "refund 1", 8));
    assert!(String::from_utf8_lossy(&out.stderr).contains("stock_uncertain"));
    write(json!({"op":"library.stock.recover", "former_writer_retired":true}));
    write(json!({"op":"library.stock.reconcile", "all_receipts_supplied":true, "holders":{}}));
    write(json!({"op":"library.stock.observe", "lot":shop.lot, "usable":0, "observed_at":ago(0)}));
    let stud = || shop.bill_from("copy")["current"]["lines"]["stud"].clone();
    let line = stud();
    assert_eq!(line["stock_issue"], "order_uncertain");
    assert!(line["buy"].is_null());
    // The owner confirms the line with the same record. This adds no second order.
    let mut changed = request.clone();
    changed["quantity"] = json!(9);
    let out = shop.send("copy", changed);
    assert!(String::from_utf8_lossy(&out.stderr).contains("order_exists"));
    assert_eq!(write(request)["order"]["order"], order);
    amounts(&stud(), 0, 12, 8, 4);
    write(cancel(&order, "refund 1", 8));
    amounts(&stud(), 0, 12, 0, 12);
}

#[test]
fn a_restored_order_blocks_new_reservations_of_its_lot_until_it_is_checked() {
    let shop = Shop::new(6);
    let pad = shop.write(
        json!({"op":"library.stock.observe", "item":"pad", "location":"bin-2", "unit":"each",
        "usable":2, "observed_at":ago(900)}),
    )["lot"]
        .clone();
    // The order belongs to another project. Its receipt could still change this lot.
    let mut request = shop.order("ACME 7 line 1", "job-B", 8);
    request["holder"] = json!("11111111-1111-4111-8111-111111111111");
    shop.write(request.clone());
    let refunded = shop.record("ACME 8 line 1", "job-A", 4);
    let copied = Command::new("cp")
        .args(["-R", "stock", "copy"])
        .current_dir(shop.dir.path())
        .status();
    assert!(copied.unwrap().success());
    let write = |request: Value| parsed(shop.send("copy", request));
    let reserve = |lot: &Value| {
        json!({"op":"library.stock.reserve", "holder":shop.project, "purpose":"etra:job:job-A",
            "lines":[{"lot":lot, "quantity":1}]})
    };
    let refuse = |lot: &Value, reason: &str| {
        let out = shop.send("copy", reserve(lot));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "wanted {reason}: {out:?}");
        assert!(stderr.contains(reason), "wanted {reason}: {stderr}");
    };
    refuse(&shop.lot, "stock_uncertain");
    write(json!({"op":"library.stock.recover", "former_writer_retired":true}));
    refuse(&shop.lot, "reconciliation_required");
    write(json!({"op":"library.stock.reconcile", "all_receipts_supplied":true, "holders":{}}));
    refuse(&shop.lot, "count_required");
    for (lot, usable) in [(&shop.lot, 6), (&pad, 2)] {
        write(
            json!({"op":"library.stock.observe", "lot":lot, "usable":usable,
            "observed_at":ago(0)}),
        );
    }
    refuse(&shop.lot, "order_uncertain");
    let checks = || {
        let lots = write(json!({"op":"library.stock.status"}))["lots"].clone();
        [&lots[0], &lots[1]].map(|l| l["order_check_required"].clone())
    };
    assert_eq!(checks(), [false, true]);
    // An order for one lot does not block another.
    write(reserve(&pad));
    // A refund closes one order. The same record confirms the other.
    write(cancel(&refunded, "refund 1", 4));
    refuse(&shop.lot, "order_uncertain");
    write(request);
    assert_eq!(checks(), [false, false]);
    write(reserve(&shop.lot));
}

#[test]
fn a_restored_order_outside_the_bill_withholds_the_purchase_until_it_is_checked() {
    for other_project in [false, true] {
        let shop = Shop::new(0);
        let mut request = shop.order("ACME 7 line 1", "job-B", 8);
        if other_project {
            request["holder"] = json!("11111111-1111-4111-8111-111111111111");
        }
        shop.write(request.clone());
        let copied = Command::new("cp")
            .args(["-R", "stock", "copy"])
            .current_dir(shop.dir.path())
            .status();
        assert!(copied.unwrap().success());
        let write = |request: Value| parsed(shop.send("copy", request));
        write(json!({"op":"library.stock.recover", "former_writer_retired":true}));
        write(json!({"op":"library.stock.reconcile", "all_receipts_supplied":true, "holders":{}}));
        write(
            json!({"op":"library.stock.observe", "lot":shop.lot, "usable":2,
            "observed_at":ago(0)}),
        );

        let read = |store: &str, request: Value| {
            parsed(etrad(
                shop.dir.path(),
                &["api", store],
                &request.to_string(),
            ))
        };
        let demand = read(
            "project",
            json!({"op":"library.stock.demand", "checkpoint":shop.checkpoint}),
        )["demand"]
            .clone();
        let bill = || {
            read(
                "copy",
                json!({"op":"library.stock.bill",
                    "plans":[{"demand":demand, "jobs":["job-A"]}]}),
            )
        };
        let single = || shop.bill_from("copy")["current"]["lines"]["stud"].clone();
        let unchecked = bill();
        assert_eq!(unchecked["incomplete"], true);
        for line in [&unchecked["lines"]["stud"], &single()] {
            assert_eq!(line["stock_issue"], "order_uncertain", "{line}");
            assert!(line["buy"].is_null() && line["missing"].is_null());
        }
        write(request);
        let checked = bill()["lines"]["stud"].clone();
        assert_eq!(
            [&checked["free"], &checked["missing"], &checked["buy"]],
            [2, 2, 4]
        );
        assert!(single()["stock_issue"].is_null());
    }
}

#[test]
fn a_count_at_the_time_of_a_notice_leaves_the_purchase_open() {
    let shop = Shop::new(0);
    let order = shop.record("ACME 7 line 1", "job-B", 8);
    let at = ago(500);
    shop.write(noted("reported", &order, "parcel 1", 5, at));
    shop.count(0, at - 1);
    amounts(&shop.stud(), 0, 12, 8, 4);
    shop.count(5, at);
    let line = shop.stud();
    assert_eq!(line["stock_issue"], "receipt_unresolved");
    assert_eq!(line["pending"], 8);
    assert!(line["buy"].is_null() && line["missing"].is_null());
}

#[test]
fn a_store_from_before_order_records_keeps_working() {
    let shop = Shop::new(3);
    // Reads and stock writes leave the store as an earlier version made it.
    let has_orders = || {
        let bytes = fs::read_dir(shop.dir.path().join("stock"))
            .unwrap()
            .filter_map(|f| fs::read(f.unwrap().path()).ok())
            .flatten()
            .collect::<Vec<_>>();
        bytes.windows(13).any(|w| w == b"library_order")
    };
    assert_eq!(shop.status()["orders"], json!([]));
    let line = shop.stud();
    assert_eq!((&line["missing"], &line["buy"]), (&json!(9), &json!(12)));
    assert!(!has_orders());
    shop.record("ACME 7 line 1", "job-B", 8);
    amounts(&shop.stud(), 3, 9, 8, 4);
    assert_eq!(shop.status()["orders"][0]["pending"], 8);
}

#[test]
fn one_parcel_or_refund_counts_once_across_the_shares_of_a_line() {
    let shop = Shop::new(0);
    let share = |project: &str, job: &str| {
        let mut order = shop.order("ACME 7 line 1", job, 4);
        order["ordered"] = json!(8);
        order["holder"] = json!(project);
        shop.write(order)["order"]["order"].clone()
    };
    let a = share(&shop.project, "job-A");
    let b = share("11111111-1111-4111-8111-111111111111", "job-A");
    let of = |total: u64, mut request: Value| {
        request["total"] = json!(total);
        request
    };
    shop.write(confirmed(&a, "parcel 1", 2, ago(900)));
    shop.refuse(confirmed(&b, "parcel 1", 2, ago(900)), "exceeds_source");
    shop.refuse(
        of(4, confirmed(&b, "parcel 1", 2, ago(900))),
        "source_conflict",
    );
    shop.refuse(cancel(&b, "parcel 1", 2), "source_conflict");
    assert_eq!(shop.status()["lots"][0]["available"], 2);

    // A notice promises four units. The check finds three, which serve both projects.
    shop.write(of(4, noted("reported", &a, "parcel 2", 2, ago(800))));
    shop.refuse(
        of(4, noted("reported", &b, "parcel 2", 3, ago(800))),
        "exceeds_source",
    );
    shop.write(of(4, noted("reported", &b, "parcel 2", 2, ago(800))));
    shop.write(of(3, confirmed(&a, "parcel 2", 1, ago(700))));
    shop.refuse(
        of(4, confirmed(&b, "parcel 2", 2, ago(700))),
        "source_conflict",
    );
    shop.refuse(
        of(3, confirmed(&b, "parcel 2", 3, ago(700))),
        "exceeds_source",
    );
    shop.write(of(3, confirmed(&b, "parcel 2", 2, ago(700))));
    assert_eq!(shop.status()["lots"][0]["available"], 5);

    shop.refuse(of(9, cancel(&a, "refund 1", 1)), "invalid total");
    shop.write(of(2, cancel(&a, "refund 1", 1)));
    shop.refuse(of(2, cancel(&b, "refund 1", 2)), "exceeds_source");
    shop.write(of(2, cancel(&b, "refund 1", 1)));
    // Another supplier line can arrive in the same parcel.
    let other = shop.record("ACME 7 line 2", "job-B", 8);
    shop.write(confirmed(&other, "parcel 2", 8, ago(600)));
    assert_eq!(shop.status()["lots"][0]["available"], 13);
}

#[test]
fn a_wrong_job_blocks_the_purchase_until_it_is_corrected_without_a_refund() {
    let shop = Shop::new(0);
    for job in ["$bill", "file:job-A", " "] {
        shop.refuse(shop.order("ACME 7 line 1", job, 8), "job");
    }
    let order = shop.record("ACME 7 line 1", "job-b", 8);
    shop.write(noted("reported", &order, "parcel 1", 8, ago(900)));
    let bill = shop.bill_from("stock")["current"].clone();
    let line = &bill["lines"]["stud"];
    assert_eq!(line["stock_issue"], "order_unmatched");
    assert_eq!(line["pending"], 8);
    assert!(line["buy"].is_null() && line["missing"].is_null());
    assert_eq!(bill["incomplete"], true);

    let correct = |mut change: Value| {
        change["op"] = json!("library.stock.correct");
        change["order"] = order.clone();
        change
    };
    shop.refuse(correct(json!({"job":"$bill"})), "job");
    shop.refuse(correct(json!({"job":"job-b"})), "changes nothing");
    let mut fix = correct(json!({"job":"job-B"}));
    fix["request_id"] = json!("fix-1");
    let fixed = shop.write(fix.clone());
    assert_eq!(shop.write(fix), fixed);
    assert_eq!(
        fixed["previous"],
        json!({"holder":shop.project, "job":"job-b", "quantity":8})
    );
    let line = shop.stud();
    amounts(&line, 0, 12, 8, 4);
    // The delivery notice stays with the order, and no refund appears.
    assert_eq!(line["orders"][0]["reported"], 8);
    assert_eq!(line["orders"][0]["cancelled"], 0);
    // The original record cannot come back under the wrong job.
    shop.refuse(shop.order("ACME 7 line 1", "job-b", 8), "exceeds_order");

    // The line also serves job A. Correct the share, then record the rest of the line.
    shop.write(confirmed(&order, "parcel 1", 3, ago(800)));
    shop.refuse(correct(json!({"quantity":2})), "invalid quantity");
    shop.refuse(correct(json!({"quantity":9})), "exceeds_order");
    shop.write(correct(json!({"quantity":4})));
    let mut rest = shop.order("ACME 7 line 1", "job-A", 4);
    rest["ordered"] = json!(8);
    shop.write(rest);
    shop.refuse(correct(json!({"job":"job-A"})), "order_exists");
    let line = shop.stud();
    assert_eq!(
        (&line["pending"], &line["covered_by_orders"]),
        (&json!(5), &json!(5))
    );
    shop.write(correct(
        json!({"holder":"11111111-1111-4111-8111-111111111111"}),
    ));
    assert_eq!(shop.stud()["pending"], 4);
}

#[test]
fn a_pending_order_for_an_item_outside_the_bill_stays_visible() {
    let shop = Shop::new(0);
    let mut order = shop.order("ACME 7 line 1", "job-A", 4);
    order["item"] = json!("Stud");
    let order = shop.write(order)["order"]["order"].clone();
    let unmatched = || shop.bill_from("stock")["current"]["unmatched_orders"].clone();
    assert_eq!(unmatched()[0]["order"], order);
    shop.write(cancel(&order, "refund 1", 4));
    assert_eq!(unmatched(), json!([]));
}

#[test]
fn a_count_cannot_share_the_time_of_a_receipt() {
    let shop = Shop::new(0);
    let order = shop.record("ACME 7 line 1", "job-B", 8);
    let at = ago(500);
    shop.write(confirmed(&order, "parcel 1", 8, at));
    let count = |usable: u64, at: u64| json!({"op":"library.stock.observe", "lot":shop.lot, "usable":usable, "observed_at":at});
    shop.refuse(count(0, at), "ambiguous_time");
    amounts(&shop.stud(), 8, 4, 0, 4);
    shop.write(count(8, at + 1));
    amounts(&shop.stud(), 8, 4, 0, 4);
}

#[test]
fn a_receipt_cannot_raise_the_balance_above_the_count_limit() {
    const MAX: u64 = 1_000_000_000_000;
    let shop = Shop::new(1);
    let order = shop.record("ACME 7 line 1", "job-B", MAX);
    shop.refuse(confirmed(&order, "parcel 1", MAX, ago(500)), "count limit");
    shop.write(confirmed(&order, "parcel 1", MAX - 1, ago(500)));
    assert_eq!(shop.status()["lots"][0]["usable"], MAX);
    // This count precedes the receipt, which adds to it.
    let early = json!({"op":"library.stock.observe", "lot":shop.lot, "usable":2,
        "observed_at":ago(600)});
    shop.refuse(early, "count limit");
}

#[test]
fn a_recovered_reservation_needs_a_count_and_keeps_its_request_id() {
    let shop = Shop::new(0);
    let mut pad = shop.order("ACME 7 line 2", "job-B", 2);
    pad["item"] = json!("pad");
    pad["location"] = json!("bin-2");
    let order = shop.write(pad)["order"]["order"].clone();
    let copied = Command::new("cp")
        .args(["-R", "stock", "copy"])
        .current_dir(shop.dir.path())
        .status();
    assert!(copied.unwrap().success());
    // The source counts and reserves pads after the copy.
    let lot = shop.write(
        json!({"op":"library.stock.observe", "item":"pad", "location":"bin-2", "unit":"each",
        "usable":2, "observed_at":ago(900)}),
    )["lot"]
        .clone();
    let held = shop.write(
        json!({"op":"library.stock.reserve", "request_id":"R", "holder":shop.project,
        "purpose":"etra:job:job-B", "lines":[{"lot":lot, "quantity":2}]}),
    )["receipt"]
        .clone();

    let write = |request: Value| parsed(shop.send("copy", request));
    let refuse = |request: Value, reason: &str| {
        let out = shop.send("copy", request);
        assert!(!out.status.success(), "wanted {reason}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(reason), "wanted {reason}: {stderr}");
    };
    write(json!({"op":"library.stock.recover", "former_writer_retired":true}));
    let mut reconcile = json!({"op":"library.stock.reconcile", "all_receipts_supplied":true,
        "holders":{&shop.project:[held]}});
    reconcile["request_id"] = json!("R");
    refuse(reconcile.clone(), "action_exists");
    reconcile["request_id"] = Value::Null;
    write(reconcile);

    let mut receipt = confirmed(&order, "parcel 1", 2, ago(500));
    receipt["item"] = json!("pad");
    receipt["location"] = json!("bin-2");
    refuse(receipt.clone(), "count_required");
    let now = ago(0);
    write(json!({"op":"library.stock.observe", "lot":lot, "usable":2, "observed_at":now}));
    write(receipt);

    let next = write(shop.order("ACME 8 line 1", "job-A", 4))["order"]["order"].clone();
    let mut refund = cancel(&next, "refund 1", 4);
    refund["request_id"] = json!("R");
    refuse(refund, "action_exists");
    let lookup = json!({"op":"library.receipt", "request_id":"R"}).to_string();
    let found = parsed(etrad(shop.dir.path(), &["api", "copy"], &lookup));
    assert_eq!(found["op"], "library.stock.reserve");
    assert_eq!(found["receipt"]["receipt"]["action"], "R");
}

#[test]
fn a_short_parcel_lets_another_share_reject_its_notice() {
    let shop = Shop::new(0);
    let share = |job: &str| {
        let mut order = shop.order("ACME 7 line 1", job, 4);
        order["ordered"] = json!(8);
        shop.write(order)["order"]["order"].clone()
    };
    let (a, b) = (share("job-A"), share("job-B"));
    for order in [&a, &b] {
        let mut notice = noted("reported", order, "parcel 1", 4, ago(900));
        notice["total"] = json!(8);
        shop.write(notice);
    }
    // Only four units arrive. They all serve job A, and a recount finds them.
    shop.write(confirmed(&a, "parcel 1", 4, ago(800)));
    shop.count(4, ago(700));
    assert_eq!(shop.stud()["stock_issue"], "receipt_unresolved");
    shop.refuse(confirmed(&b, "parcel 1", 4, ago(800)), "exceeds_source");
    shop.write(noted("rejected", &b, "parcel 1", 4, ago(600)));
    // Job B still waits for its four units.
    amounts(&shop.stud(), 4, 8, 4, 4);
    // The rejection frees none of the parcel for a second receipt.
    shop.refuse(confirmed(&b, "parcel 1", 4, ago(500)), "source_exists");
    shop.write(confirmed(&b, "parcel 2", 4, ago(500)));
    amounts(&shop.stud(), 8, 4, 0, 4);
}

#[test]
fn a_restored_reservation_cannot_take_the_id_of_another_request() {
    let shop = Shop::new(4);
    let order = shop.record("ACME 7 line 1", "job-B", 8);
    let copied = Command::new("cp")
        .args(["-R", "stock", "copy"])
        .current_dir(shop.dir.path())
        .status();
    assert!(copied.unwrap().success());
    let hold = |id: &str| {
        shop.write(
            json!({"op":"library.stock.reserve", "request_id":id, "holder":shop.project,
            "purpose":"etra:job:job-B", "lines":[{"lot":shop.lot, "quantity":2}]}),
        )["receipt"]
            .clone()
    };
    let (taken, free) = (hold("R"), hold("S"));

    let write = |request: Value| parsed(shop.send("copy", request));
    let status = || write(json!({"op":"library.stock.status"}));
    let refuse = |request: Value| {
        let before = status();
        let out = shop.send("copy", request);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{out:?}");
        assert!(stderr.contains("request_exists: R"), "{stderr}");
        assert_eq!(status(), before);
    };
    write(json!({"op":"library.stock.recover", "former_writer_retired":true}));
    let mut refund = cancel(&order, "refund 1", 8);
    refund["request_id"] = json!("R");
    write(refund);
    let reconcile = |receipts: Value| {
        json!({"op":"library.stock.reconcile", "all_receipts_supplied":true,
            "holders":{&shop.project:receipts}})
    };
    refuse(reconcile(json!([taken, free])));
    write(reconcile(json!([free])));
    refuse(json!({"op":"library.stock.reinstate", "receipt":taken}));
    let actions = status()["actions"].clone();
    assert_eq!(actions.as_array().unwrap().len(), 1);
    assert_eq!(actions[0]["action"], "S");
    let lookup = json!({"op":"library.receipt", "request_id":"R"}).to_string();
    let found = parsed(etrad(shop.dir.path(), &["api", "copy"], &lookup));
    assert_eq!(found["op"], "library.stock.cancel");
}
