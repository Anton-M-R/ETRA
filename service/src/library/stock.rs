//! One personal store owns each count and every promise against it.
mod orders;

use super::*;
use crate::engineering::Selection;
use anyhow::bail;
pub use orders::{Cancel, Correct, Order, Receive};
use serde::Serialize;

// Far below the range in which SQLite could overflow a sum.
const MAX: i64 = 1_000_000_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observe {
    lot: Option<String>,
    item: Option<String>,
    location: Option<String>,
    unit: Option<String>,
    usable: i64,
    observed_at: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reserve {
    holder: String,
    purpose: String,
    lines: Vec<Amount>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Amount {
    lot: String,
    quantity: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settle {
    action: String,
    expected: Status,
    outcome: Status,
    consumed_at: Option<i64>,
    #[serde(default)]
    used: Vec<Amount>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Held,
    Uncertain,
    Released,
    Consumed,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Status::Held => "held",
            Status::Uncertain => "uncertain",
            Status::Released => "released",
            Status::Consumed => "consumed",
        }
    }
}

/// The holder can keep this. It names no other project's use of the lot.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    authority: String,
    generation: i64,
    action: String,
    version: i64,
    holder: String,
    purpose: String,
    status: Status,
    reserved_at: i64,
    consumed_at: Option<i64>,
    recorded_at: i64,
    lines: Vec<Line>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    lot: String,
    item: String,
    location: String,
    unit: String,
    quantity: i64,
    used: i64,
}

struct Authority {
    generation: i64,
    certain: bool,
    /// Zero for the original authority.
    recovered_at: i64,
    reconciled: bool,
}

struct Balance {
    usable: Option<i64>,
    observed_at: Option<i64>,
    generation: Option<i64>,
    committed: i64,
}

fn lines(amounts: &[Amount]) -> Result<()> {
    let mut lots = Names::new();
    ensure!(!amounts.is_empty(), "no stock lines");
    for a in amounts {
        ensure!(lots.insert(a.lot.clone()), "duplicate lot: {}", a.lot);
        ensure!((1..=MAX).contains(&a.quantity), "invalid quantity");
    }
    Ok(())
}

impl Project {
    pub(crate) fn reconcile_bill(&self, holder: &str, input: &Value) -> Result<Value> {
        let tx = self.db.unchecked_transaction()?;
        ensure!(
            tx.table_exists(None, "library_meta")?,
            "stock_authority_required"
        );
        let library = Library::new(self, &tx)?;
        let authority = library.reconciled()?;
        let mut orders = library.project_orders(holder)?;
        let mut result = crate::engineering::bills(input, |item, location| {
            let orders = orders.remove(item).unwrap_or_default();
            let Some((mut lot, id)) = library.bill_lot(&authority, item, location)? else {
                return Ok((None, orders));
            };
            lot["project_holds"] = json!(library.open_holds(&id, holder)?);
            Ok((Some(lot), orders))
        })?;
        // The lookup took the orders of every item in the bill.
        library.finish_bill(&mut result["current"], orders, &authority);
        Ok(result)
    }
}

impl Library<'_> {
    fn bill_lot(
        &self,
        authority: &Authority,
        item: &str,
        location: &str,
    ) -> Result<Option<(Value, String)>> {
        let Some(id) = self.lot_id(item, location)? else {
            return Ok(None);
        };
        Ok(Some((self.lot(&id, Some(authority))?, id)))
    }

    fn open_holds(&self, lot: &str, holder: &str) -> Result<Vec<Value>> {
        self.values(
            "SELECT json_object('action', action, 'status', status, 'purpose', purpose,
                    'quantity', quantity) FROM library_hold JOIN library_action USING (action)
             WHERE lot=? AND holder=? AND status IN ('held', 'uncertain') ORDER BY action",
            [lot, holder],
        )
    }

    /// The lines already show the orders of their own items.
    fn finish_bill(
        &self,
        bill: &mut Value,
        orders: BTreeMap<String, Vec<Value>>,
        authority: &Authority,
    ) {
        let mut unmatched: Vec<Value> = orders.into_values().flatten().collect();
        unmatched.retain(|o| o["pending"] != 0);
        bill["unmatched_orders"] = json!(unmatched);
        bill["authority"] = json!(self.id());
        bill["generation"] = json!(authority.generation);
        bill["as_of"] = json!(self.now);
    }

    /// The demand of one checkpoint here, for a combined bill in the stock store.
    pub fn stock_demand(&self, checkpoint: &str) -> Result<Value> {
        let selection = self.project.show(checkpoint)?;
        let input = self.project.engineering_input(&selection)?;
        crate::engineering::demand(self.id(), &selection, &input.context("missing etra.json")?)
    }

    /// Combine jobs of several projects against this authority. This reserves nothing.
    pub fn stock_bill(&self, plans: &[Selection]) -> Result<Value> {
        let authority = self.reconciled()?;
        let named = |mut row: Value, holder: &str| {
            row["holder"] = json!(holder);
            row
        };
        let mut orders = BTreeMap::<String, Vec<Value>>::new();
        for plan in plans {
            let holder = &plan.demand.project;
            uuid(holder)?;
            for (item, mut rows) in self.project_orders(holder)? {
                rows.retain(|o| {
                    !o["job"]
                        .as_str()
                        .is_some_and(|job| plan.leaves_out(&item, job))
                });
                let rows = rows.into_iter().map(|o| named(o, holder));
                orders.entry(item).or_default().extend(rows);
            }
        }
        let mut bill = crate::engineering::combine(plans, |item, location| {
            let orders = orders.remove(item).unwrap_or_default();
            let Some((mut lot, id)) = self.bill_lot(&authority, item, location)? else {
                return Ok((None, orders));
            };
            let mut holds = vec![];
            for plan in plans {
                let holder = &plan.demand.project;
                let open = self.open_holds(&id, holder)?;
                holds.extend(open.into_iter().map(|h| named(h, holder)));
            }
            lot["project_holds"] = json!(holds);
            Ok((Some(lot), orders))
        })?;
        self.finish_bill(&mut bill, orders, &authority);
        Ok(bill)
    }

    fn authority(&self) -> Result<Option<Authority>> {
        let here = self.location()?;
        Ok(self
            .tx
            .query_row(
                "SELECT generation, location, recovered_at, reconciled FROM library_stock",
                [],
                |r| {
                    Ok(Authority {
                        generation: r.get(0)?,
                        certain: r.get::<_, String>(1)? == here,
                        recovered_at: r.get(2)?,
                        reconciled: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    /// Whether an absent reservation was never made here, as far as the owner attests.
    pub fn stock_complete(&self) -> Result<bool> {
        Ok(match self.authority()? {
            Some(authority) => authority.certain && authority.reconciled,
            None => !self.copied()?,
        })
    }

    fn current(&self) -> Result<Authority> {
        let authority = self.authority()?;
        let copied = match &authority {
            Some(authority) => !authority.certain,
            None => self.copied()?,
        };
        ensure!(
            !copied,
            "stock_uncertain: this store was copied or restored. Recover it first"
        );
        authority.context("stock_authority_required: this store does not own shared stock")
    }

    pub fn stock_open(&self) -> Result<Value> {
        if self.copied()? {
            // The source of this copy could have opened its authority later.
            bail!("stock_uncertain: this store was copied or restored. Recover it first");
        }
        ensure!(self.authority()?.is_none(), "stock_authority_exists");
        self.tx.execute(
            "INSERT INTO library_stock VALUES (1, 1, ?, 0, 1)",
            [self.location()?],
        )?;
        Ok(json!({"authority":self.id(), "generation":1}))
    }

    pub fn stock_observe(&self, o: Observe) -> Result<Value> {
        let authority = self.current()?;
        ensure!((0..=MAX).contains(&o.usable), "invalid count");
        ensure!(
            o.observed_at <= self.now,
            "the observation is in the future"
        );
        let lot = match (o.lot, o.item, o.location, o.unit) {
            (Some(lot), None, None, None) => {
                self.line(&lot)?;
                lot
            }
            (None, Some(item), Some(location), Some(unit)) => {
                nonempty(&item, "item")?;
                nonempty(&location, "location")?;
                nonempty(&unit, "unit")?;
                // Two lots for the same shelf would let one part be promised twice.
                if let Some(same) = self.lot_id(&item, &location)? {
                    bail!("lot_exists: {same}");
                }
                let lot = Uuid::new_v4().to_string();
                self.tx.execute(
                    "INSERT INTO library_lot VALUES (?, ?, ?, ?)",
                    [&lot, &item, &location, &unit],
                )?;
                lot
            }
            _ => bail!("give a known lot, or an item, location and unit for a new one"),
        };
        let last = self.balance(&lot)?.observed_at;
        ensure!(
            last.is_none_or(|last| last <= o.observed_at)
                && authority.recovered_at <= o.observed_at,
            "stale_observation"
        );
        ensure!(
            !self.received_at(&self.line(&lot)?, o.observed_at)?,
            "ambiguous_time: a confirmed receipt has the same time. Say which came first"
        );
        self.tx.execute(
            "INSERT INTO library_count (lot, usable, observed_at, generation, reason, recorded_at)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![
                lot,
                o.usable,
                o.observed_at,
                authority.generation,
                self.reason,
                self.now
            ],
        )?;
        self.check_limit(&lot)?;
        self.lot(&lot, Some(&authority))
    }

    /// The owner must be able to record the balance as a count.
    fn check_limit(&self, lot: &str) -> Result<()> {
        ensure!(
            self.balance(lot)?.usable.unwrap_or(0) <= MAX,
            "the balance would exceed the count limit of {MAX}"
        );
        Ok(())
    }

    fn lot_id(&self, item: &str, location: &str) -> Result<Option<String>> {
        self.one(
            "SELECT lot FROM library_lot WHERE item=? AND location=?",
            [item, location],
        )
    }

    fn line(&self, lot: &str) -> Result<Line> {
        self.tx
            .query_row(
                "SELECT item, location, unit FROM library_lot WHERE lot=?",
                [lot],
                |r| {
                    Ok(Line {
                        lot: lot.into(),
                        item: r.get(0)?,
                        location: r.get(1)?,
                        unit: r.get(2)?,
                        quantity: 0,
                        used: 0,
                    })
                },
            )
            .optional()?
            .with_context(|| format!("unknown_lot: {lot}"))
    }

    /// Consumption before the latest count is already missing from that count.
    fn balance(&self, lot: &str) -> Result<Balance> {
        let count: Option<(i64, i64, i64)> = self
            .tx
            .query_row(
                "SELECT usable, observed_at, generation FROM library_count
                 WHERE lot=? ORDER BY seq DESC LIMIT 1",
                [lot],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let committed = self.one(
            "SELECT sum(quantity) FROM library_hold JOIN library_action USING (action)
             WHERE lot=? AND status IN ('held', 'uncertain')",
            [lot],
        )?;
        let usable = match count {
            Some((usable, at, _)) => {
                let used: Option<i64> = self.one(
                    "SELECT sum(used) FROM library_hold JOIN library_action USING (action)
                     WHERE lot=? AND status='consumed' AND consumed_at>=?",
                    params![lot, at],
                )?;
                let received = self.received_since(&self.line(lot)?, at)?;
                Some(usable + received - used.unwrap_or(0))
            }
            None => None,
        };
        Ok(Balance {
            usable,
            observed_at: count.map(|c| c.1),
            generation: count.map(|c| c.2),
            committed: committed.unwrap_or(0),
        })
    }

    fn lot(&self, lot: &str, authority: Option<&Authority>) -> Result<Value> {
        let line = self.line(lot)?;
        let b = self.balance(lot)?;
        let authority = authority.filter(|a| a.certain);
        let counted = authority.is_some_and(|a| b.generation == Some(a.generation));
        let usable = b.usable.unwrap_or(0);
        let available = if counted && authority.is_some_and(|a| a.reconciled) {
            (usable - b.committed).max(0)
        } else {
            0
        };
        Ok(
            json!({"lot":lot, "item":line.item, "location":line.location, "unit":line.unit,
            "usable":b.usable, "observed_at":b.observed_at, "committed":b.committed,
            "available":available, "shortage":(b.committed - usable).max(0),
            "count_required":!counted,
            "order_check_required":!self.unchecked_orders(&line)?.is_empty()}),
        )
    }

    fn reconciled(&self) -> Result<Authority> {
        let authority = self.current()?;
        ensure!(
            authority.reconciled,
            "reconciliation_required: supply the receipts of every holder first"
        );
        Ok(authority)
    }

    pub fn stock_reserve(&self, r: &Reserve) -> Result<Value> {
        let authority = self.reconciled()?;
        uuid(&r.holder)?;
        nonempty(&r.purpose, "purpose")?;
        lines(&r.lines)?;
        ensure!(
            !self.knows(self.request_id)?,
            "action_exists: {}",
            self.request_id
        );
        for line in &r.lines {
            let lot = self.lot(&line.lot, Some(&authority))?;
            ensure!(
                lot["count_required"] == false,
                "count_required: {}",
                line.lot
            );
            // A receipt or refund after the backup could still change this lot.
            let unchecked = self.unchecked_orders(&self.line(&line.lot)?)?;
            ensure!(
                unchecked.is_empty(),
                "order_uncertain: confirm or close {} first",
                unchecked.join(", ")
            );
            let available = lot["available"].as_i64().context("available")?;
            ensure!(
                line.quantity <= available,
                "insufficient_stock: lot {} has {available} available, {} requested",
                line.lot,
                line.quantity
            );
        }
        self.tx.execute(
            "INSERT INTO library_action VALUES (?, 1, ?, ?, 'held', ?, ?, NULL)",
            params![self.request_id, r.holder, r.purpose, self.now, self.now],
        )?;
        for line in &r.lines {
            self.hold(self.request_id, &line.lot, line.quantity, 0)?;
        }
        self.stock_receipt(self.request_id)
    }

    fn hold(&self, action: &str, lot: &str, quantity: i64, used: i64) -> Result<()> {
        self.tx.execute(
            "INSERT INTO library_hold VALUES (?, ?, ?, ?)",
            params![action, lot, quantity, used],
        )?;
        Ok(())
    }

    fn knows(&self, action: &str) -> Result<bool> {
        let known: Option<i64> =
            self.one("SELECT 1 FROM library_action WHERE action=?", [action])?;
        Ok(known.is_some())
    }

    /// The current state of a reservation, in the form of its original receipt.
    pub fn known_action(&self, action: &str) -> Result<Option<Value>> {
        self.knows(action)?
            .then(|| self.stock_receipt(action))
            .transpose()
    }

    fn load(&self, action: &str) -> Result<Receipt> {
        let generation = self.authority()?.map_or(0, |a| a.generation);
        let mut receipt = self
            .tx
            .query_row(
                "SELECT version, holder, purpose, status, reserved_at, consumed_at, recorded_at
                 FROM library_action WHERE action=?",
                [action],
                |r| {
                    Ok(Receipt {
                        authority: self.id().into(),
                        generation,
                        action: action.into(),
                        version: r.get(0)?,
                        holder: r.get(1)?,
                        purpose: r.get(2)?,
                        status: match r.get::<_, String>(3)?.as_str() {
                            "held" => Status::Held,
                            "released" => Status::Released,
                            "consumed" => Status::Consumed,
                            _ => Status::Uncertain,
                        },
                        reserved_at: r.get(4)?,
                        consumed_at: r.get(5)?,
                        recorded_at: r.get(6)?,
                        lines: vec![],
                    })
                },
            )
            .optional()?
            .with_context(|| format!("unknown_action: {action}"))?;
        let mut stmt = self.tx.prepare(
            "SELECT lot, quantity, used FROM library_hold WHERE action=? ORDER BY rowid",
        )?;
        let rows = stmt.query_map([action], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        for row in rows {
            let (lot, quantity, used): (String, i64, i64) = row?;
            receipt.lines.push(Line {
                quantity,
                used,
                ..self.line(&lot)?
            });
        }
        Ok(receipt)
    }

    fn stock_receipt(&self, action: &str) -> Result<Value> {
        Ok(json!({"receipt":self.load(action)?}))
    }

    pub fn stock_settle(&self, s: &Settle) -> Result<Value> {
        self.current()?;
        let current = self.load(&s.action)?;
        ensure!(
            current.status == s.expected,
            "action_changed: it is {}",
            current.status.name()
        );
        ensure!(
            matches!(s.expected, Status::Held | Status::Uncertain),
            "action_closed"
        );
        ensure!(s.outcome != s.expected, "the outcome changes nothing");
        if s.outcome == Status::Consumed {
            lines(&s.used)?;
            let at = s.consumed_at.context("consumption needs consumed_at")?;
            ensure!(
                (current.reserved_at..=self.now).contains(&at),
                "consumed_at must follow the reservation and precede now"
            );
            for used in &s.used {
                let line = current.lines.iter().find(|l| l.lot == used.lot);
                let line = line.context("this action does not hold that lot")?;
                ensure!(
                    used.quantity <= line.quantity,
                    "consumption exceeds the hold"
                );
                let b = self.balance(&used.lot)?;
                let left = b.usable.unwrap_or(0) - used.quantity;
                ensure!(
                    b.observed_at.is_some_and(|counted| at < counted) || left >= 0,
                    "consumption exceeds the last count. Record a new observation first"
                );
                self.tx.execute(
                    "UPDATE library_hold SET used=? WHERE action=? AND lot=?",
                    params![used.quantity, s.action, used.lot],
                )?;
            }
        } else {
            ensure!(
                s.used.is_empty() && s.consumed_at.is_none(),
                "only consumption takes used and consumed_at"
            );
        }
        self.tx.execute(
            "UPDATE library_action SET status=?, consumed_at=?, recorded_at=?, version=version+1
             WHERE action=?",
            params![s.outcome.name(), s.consumed_at, self.now, s.action],
        )?;
        self.stock_receipt(&s.action)
    }

    /// Take over from the source of this copy. Nothing is promised before reconciliation.
    pub fn stock_recover(&self, retired: bool) -> Result<Value> {
        let authority = self.authority()?;
        let copied = match &authority {
            Some(authority) => !authority.certain,
            None => self.copied()?,
        };
        ensure!(copied, "this store needs no stock recovery");
        ensure!(retired, "retire or isolate the former writer first");
        // The source could have opened its authority after the copy.
        let generation = authority.map_or(1, |a| a.generation) + 1;
        self.tx.execute(
            "INSERT INTO library_stock VALUES (1, ?, ?, ?, 0) ON CONFLICT DO UPDATE SET
                generation=excluded.generation, location=excluded.location,
                recovered_at=excluded.recovered_at, reconciled=0",
            params![generation, self.location()?, self.now],
        )?;
        let uncertain = self.tx.execute(
            "UPDATE library_action SET status='uncertain', recorded_at=?, version=version+1
             WHERE status='held'",
            [self.now],
        )?;
        Ok(json!({"authority":self.id(), "generation":generation, "uncertain":uncertain}))
    }

    /// Compare this copy with every receipt that the holders kept, and add what it lacks.
    pub fn stock_reconcile(
        &self,
        holders: BTreeMap<String, Vec<Receipt>>,
        complete: bool,
    ) -> Result<Value> {
        let authority = self.current()?;
        ensure!(!authority.reconciled, "already reconciled");
        ensure!(complete, "supply all receipts of every holder first");
        let known: Vec<String> = self.column(
            "SELECT DISTINCT holder FROM library_action ORDER BY holder",
            [],
        )?;
        for holder in known {
            ensure!(holders.contains_key(&holder), "holder_missing: {holder}");
        }
        let mut receipts = Vec::new();
        for (holder, kept) in holders {
            uuid(&holder)?;
            for receipt in kept {
                self.check_own_receipt(&receipt)?;
                ensure!(receipt.holder == holder, "wrong_holder: {holder}");
                receipts.push(receipt);
            }
        }
        // An older snapshot can replace a store that had itself recovered. Pass its
        // generation, which also withdraws the counts made here so far.
        let newest = receipts.iter().map(|r| r.generation).max().unwrap_or(0);
        let generation = authority.generation.max(newest + 1);
        // A holder can keep several receipts for one action. The newest one counts.
        receipts.sort_by_key(|r| std::cmp::Reverse((r.generation, r.version)));
        let mut added = Vec::new();
        for receipt in &receipts {
            if !self.knows(&receipt.action)? {
                self.restore_action(receipt)?;
                added.push(&receipt.action);
            }
        }
        self.tx.execute(
            "UPDATE library_stock SET generation=?, reconciled=1",
            [generation],
        )?;
        let uncertain: Vec<String> = self.column(
            "SELECT action FROM library_action WHERE status='uncertain' ORDER BY reserved_at, rowid",
            [],
        )?;
        Ok(json!({"generation":generation, "added":added, "uncertain":uncertain}))
    }

    /// Bring back one action from a receipt that surfaced on its own.
    pub fn stock_reinstate(&self, r: &Receipt) -> Result<Value> {
        let authority = self.current()?;
        self.check_own_receipt(r)?;
        ensure!(
            r.generation < authority.generation,
            "the receipt does not predate a recovery of this authority"
        );
        ensure!(!self.knows(&r.action)?, "action_exists: {}", r.action);
        self.restore_action(r)?;
        self.stock_receipt(&r.action)
    }

    /// An open action returns as uncertain. A closed one returns as history.
    fn restore_action(&self, r: &Receipt) -> Result<()> {
        // An unknown action with a recorded request belongs to another write.
        let taken: Option<String> = self.one(
            "SELECT op FROM library_request WHERE request_id=?",
            [&r.action],
        )?;
        if let Some(op) = taken {
            bail!("request_exists: {} already identifies {op}", r.action);
        }
        let open = matches!(r.status, Status::Held | Status::Uncertain);
        let (status, version) = if open {
            (Status::Uncertain, r.version + 1)
        } else {
            (r.status, r.version)
        };
        self.tx.execute(
            "INSERT INTO library_action VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                r.action,
                version,
                r.holder,
                r.purpose,
                status.name(),
                r.reserved_at,
                if open { self.now } else { r.recorded_at },
                r.consumed_at
            ],
        )?;
        let mut lots = Names::new();
        for line in &r.lines {
            let lot = self.matching_lot(line)?;
            ensure!(
                lots.insert(lot.clone()),
                "lot_conflict: two lines name one location"
            );
            self.hold(&r.action, &lot, line.quantity, line.used)?;
        }
        Ok(())
    }

    /// The item at a location is one lot, also if a recount gave it a new ID.
    fn matching_lot(&self, line: &Line) -> Result<String> {
        if let Some(lot) = self.lot_id(&line.item, &line.location)? {
            ensure!(
                self.line(&lot)?.unit == line.unit,
                "lot_conflict: {lot} uses another unit"
            );
            return Ok(lot);
        }
        let taken: Option<i64> = self.one("SELECT 1 FROM library_lot WHERE lot=?", [&line.lot])?;
        ensure!(
            taken.is_none(),
            "lot_conflict: {} is another item or location",
            line.lot
        );
        self.tx.execute(
            "INSERT INTO library_lot VALUES (?, ?, ?, ?)",
            [&line.lot, &line.item, &line.location, &line.unit],
        )?;
        Ok(line.lot.clone())
    }

    fn check_own_receipt(&self, r: &Receipt) -> Result<()> {
        self.check_receipt(r)?;
        ensure!(
            r.authority == self.id(),
            "the receipt names another authority"
        );
        Ok(())
    }

    fn check_receipt(&self, r: &Receipt) -> Result<()> {
        uuid(&r.authority)?;
        uuid(&r.holder)?;
        nonempty(&r.action, "action")?;
        nonempty(&r.purpose, "purpose")?;
        ensure!(
            (1..=MAX).contains(&r.version) && (1..=MAX).contains(&r.generation),
            "invalid receipt version"
        );
        ensure!(
            (r.status == Status::Consumed) == r.consumed_at.is_some(),
            "invalid consumption"
        );
        let mut lots = Names::new();
        ensure!(!r.lines.is_empty(), "no stock lines");
        for line in &r.lines {
            uuid(&line.lot)?;
            ensure!(lots.insert(line.lot.clone()), "duplicate lot: {}", line.lot);
            ensure!(
                (1..=MAX).contains(&line.quantity) && (0..=line.quantity).contains(&line.used),
                "invalid quantity"
            );
            ensure!(
                line.used == 0 || r.status == Status::Consumed,
                "invalid consumption"
            );
            for text in [&line.item, &line.location, &line.unit] {
                nonempty(text, "lot description")?;
            }
        }
        Ok(())
    }

    pub fn stock_retain(&self, r: &Receipt) -> Result<Value> {
        self.check_receipt(r)?;
        ensure!(r.holder == self.id(), "wrong_holder");
        let text = serde_json::to_string(r)?;
        let key = params![r.authority, r.action, r.generation, r.version];
        let prior: Option<String> = self.one(
            "SELECT receipt FROM library_stock_receipt
             WHERE authority=? AND action=? AND generation=? AND version=?",
            key,
        )?;
        match prior {
            Some(prior) => ensure!(prior == text, "receipt_conflict"),
            None => {
                self.tx.execute(
                    "INSERT INTO library_stock_receipt VALUES (?, ?, ?, ?, ?)",
                    params![r.authority, r.action, r.generation, r.version, text],
                )?;
            }
        }
        Ok(json!({"authority":r.authority, "action":r.action, "version":r.version}))
    }

    pub fn stock_status(&self) -> Result<Value> {
        let authority = self.authority()?;
        let lots: Vec<String> =
            self.column("SELECT lot FROM library_lot ORDER BY item, location", [])?;
        let actions: Vec<String> = self.column(
            "SELECT action FROM library_action ORDER BY reserved_at, rowid",
            [],
        )?;
        // SQLite sorts the row value by generation first. Recovery outranks an older version.
        let received = self.values(
            "SELECT receipt FROM library_stock_receipt AS a WHERE NOT EXISTS
                (SELECT 1 FROM library_stock_receipt AS b WHERE a.authority=b.authority
                 AND a.action=b.action AND (b.generation, b.version) > (a.generation, a.version))
             ORDER BY rowid",
            [],
        )?;
        Ok(json!({
            "authority": authority.is_some(),
            "certain": match &authority { Some(a) => a.certain, None => !self.copied()? },
            "reconciled": self.stock_complete()?,
            "generation": authority.as_ref().map_or(0, |a| a.generation),
            "lots": lots.iter().map(|l| self.lot(l, authority.as_ref())).collect::<Result<Vec<_>>>()?,
            "actions": actions.iter().map(|a| self.load(a)).collect::<Result<Vec<_>>>()?,
            "received": received,
            "orders": self.order_status()?,
        }))
    }
}
