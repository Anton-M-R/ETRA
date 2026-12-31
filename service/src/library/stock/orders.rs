//! Records of orders that exist elsewhere. Only a confirmed receipt becomes stock.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    /// The exact supplier order and line.
    source: String,
    holder: String,
    job: String,
    item: String,
    location: String,
    unit: String,
    quantity: i64,
    /// Units on the whole supplier line, if it serves several jobs.
    ordered: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receive {
    order: String,
    source: String,
    state: Delivery,
    quantity: i64,
    /// Units of the whole supplier line in the parcel, if it serves several shares.
    total: Option<i64>,
    at: i64,
    item: Option<String>,
    location: Option<String>,
    unit: Option<String>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Delivery {
    Reported,
    Confirmed,
    Rejected,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cancel {
    order: String,
    source: String,
    quantity: i64,
    total: Option<i64>,
}

/// Repair a mistaken record. This is no statement by the supplier.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Correct {
    order: String,
    holder: Option<String>,
    job: Option<String>,
    quantity: Option<i64>,
}

#[derive(Serialize)]
pub struct Tracked {
    order: String,
    source: String,
    #[serde(skip)]
    holder: String,
    job: String,
    item: String,
    location: String,
    unit: String,
    ordered: i64,
    quantity: i64,
    received: i64,
    cancelled: i64,
    /// Neither confirmed nor cancelled. This includes reported units.
    pending: i64,
    reported: i64,
    /// False if a recovery could have lost a later receipt or refund.
    certain: bool,
    events: Vec<Event>,
}

#[derive(Serialize)]
struct Event {
    source: String,
    state: String,
    quantity: i64,
    total: i64,
    at: i64,
    reason: String,
}

/// The engineering manifest refuses the same occurrence IDs.
fn job_id(job: &str) -> Result<()> {
    nonempty(job, "job")?;
    ensure!(
        !job.starts_with('$') && !job.starts_with("file:"),
        "invalid job: {job:?} cannot be an occurrence"
    );
    Ok(())
}

fn reference(source: &str) -> Result<()> {
    nonempty(source, "source")?;
    ensure!(source.trim() == source, "surrounding space in source");
    Ok(())
}

impl Library<'_> {
    fn has_orders(&self) -> Result<bool> {
        Ok(self.tx.table_exists(None, "library_order")?)
    }

    pub fn order_record(&self, o: &Order) -> Result<Value> {
        let authority = self.reconciled()?;
        reference(&o.source)?;
        uuid(&o.holder)?;
        job_id(&o.job)?;
        for (text, name) in [
            (&o.item, "item"),
            (&o.location, "location"),
            (&o.unit, "unit"),
        ] {
            nonempty(text, name)?;
        }
        let ordered = o.ordered.unwrap_or(o.quantity);
        ensure!(
            (1..=MAX).contains(&ordered) && o.quantity >= 1,
            "invalid quantity"
        );
        if let Some(lot) = self.lot_id(&o.item, &o.location)? {
            ensure!(
                self.line(&lot)?.unit == o.unit,
                "identity_mismatch: lot {lot} uses another unit"
            );
        }
        self.tx.execute_batch(include_str!("orders.sql"))?;

        let mut shared = 0;
        for same in &self.orders("source=?", [&o.source])? {
            let id = &same.order;
            let identical = (&same.item, &same.location, &same.unit, same.ordered)
                == (&o.item, &o.location, &o.unit, ordered);
            if (&same.holder, &same.job) == (&o.holder, &o.job) {
                // After a recovery, the same record confirms the order.
                ensure!(
                    !same.certain && identical && same.quantity == o.quantity,
                    "order_exists: {id}"
                );
                self.tx.execute(
                    "UPDATE library_order SET generation=? WHERE id=?",
                    params![authority.generation, id],
                )?;
                return self.order_receipt(id);
            }
            ensure!(
                identical,
                "identity_mismatch: {id} gives this source another item, location, unit or total"
            );
            shared += same.quantity;
        }
        ensure!(
            o.quantity <= ordered - shared,
            "exceeds_order: {shared} of {ordered} already serve other jobs"
        );
        let id = Uuid::new_v4().to_string();
        self.tx.execute(
            "INSERT INTO library_order VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                o.source,
                o.holder,
                o.job,
                o.item,
                o.location,
                o.unit,
                ordered,
                o.quantity,
                authority.generation,
                self.reason,
                self.now
            ],
        )?;
        self.order_receipt(&id)
    }

    pub fn order_correct(&self, c: &Correct) -> Result<Value> {
        self.current()?;
        let order = self.order(&c.order)?;
        let holder = c.holder.as_ref().unwrap_or(&order.holder);
        let job = c.job.as_ref().unwrap_or(&order.job);
        let quantity = c.quantity.unwrap_or(order.quantity);
        uuid(holder)?;
        job_id(job)?;
        ensure!(
            (holder, job, quantity) != (&order.holder, &order.job, order.quantity),
            "the correction changes nothing"
        );
        ensure!(
            quantity >= 1 && quantity >= order.received + order.cancelled,
            "invalid quantity: {} are already received or cancelled",
            order.received + order.cancelled
        );
        let mut shared = quantity;
        for other in &self.orders("source=?", [&order.source])? {
            if other.order != order.order {
                ensure!(
                    (&other.holder, &other.job) != (holder, job),
                    "order_exists: {}",
                    other.order
                );
                shared += other.quantity;
            }
        }
        ensure!(
            shared <= order.ordered,
            "exceeds_order: the shares would hold {shared} of {}",
            order.ordered
        );
        self.tx.execute(
            "UPDATE library_order SET holder=?, job=?, quantity=? WHERE id=?",
            params![holder, job, quantity, order.order],
        )?;
        let mut result = self.order_receipt(&order.order)?;
        result["previous"] =
            json!({"holder":order.holder, "job":order.job, "quantity":order.quantity});
        Ok(result)
    }

    pub fn order_receive(&self, r: &Receive) -> Result<Value> {
        let authority = self.current()?;
        ensure!(r.at <= self.now, "the delivery is in the future");
        let order = self.order(&r.order)?;
        let state = match r.state {
            Delivery::Reported => "reported",
            Delivery::Confirmed => "confirmed",
            Delivery::Rejected => "rejected",
        };
        if let Some(prior) = order.events.iter().find(|e| e.source == r.source) {
            ensure!(
                prior.state == "reported" && r.state != Delivery::Reported,
                "source_exists: it is {}",
                prior.state
            );
        }
        let identity = [&r.item, &r.location, &r.unit].map(Option::as_deref);
        if r.state == Delivery::Confirmed {
            ensure!(
                identity == [&order.item, &order.location, &order.unit].map(|s| Some(s.as_str())),
                "identity_mismatch: the order is for {} at {} in {}. Report the delivery instead",
                order.item,
                order.location,
                order.unit
            );
            let lot = self
                .lot_id(&order.item, &order.location)?
                .with_context(|| {
                    format!(
                        "count_required: count {} at {} first",
                        order.item, order.location
                    )
                })?;
            ensure!(
                self.line(&lot)?.unit == order.unit,
                "identity_mismatch: lot {lot} uses another unit"
            );
            let balance = self.balance(&lot)?;
            ensure!(
                balance.generation == Some(authority.generation),
                "count_required: count lot {lot} first"
            );
            ensure!(
                balance.observed_at != Some(r.at),
                "ambiguous_time: the last count has the same time. Say which came first"
            );
        } else {
            ensure!(
                identity == [None; 3],
                "only a confirmed receipt takes an item, location and unit"
            );
        }
        self.order_event(&order, &r.source, state, (r.quantity, r.total), r.at)
    }

    /// End the wait for units that will not arrive. Returned stock needs a new count.
    pub fn order_cancel(&self, c: &Cancel) -> Result<Value> {
        self.current()?;
        let order = self.order(&c.order)?;
        ensure!(
            order.events.iter().all(|e| e.source != c.source),
            "source_exists: {}",
            c.source
        );
        let amount = (c.quantity, c.total);
        self.order_event(&order, &c.source, "cancelled", amount, self.now)
    }

    fn order_event(
        &self,
        order: &Tracked,
        source: &str,
        state: &str,
        (quantity, total): (i64, Option<i64>),
        at: i64,
    ) -> Result<Value> {
        reference(source)?;
        ensure!(quantity >= 1, "invalid quantity");
        ensure!(
            quantity <= order.pending,
            "exceeds_order: {} pending, {quantity} given",
            order.pending
        );
        let total = total.unwrap_or(quantity);
        ensure!(
            (quantity..=order.ordered).contains(&total),
            "invalid total: it covers this share and at most the supplier line"
        );
        self.check_source(order, source, state, quantity, total)?;
        self.tx.execute(
            "INSERT INTO library_order_event
                (id, source, state, quantity, total, at, reason, recorded_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                order.order,
                source,
                state,
                quantity,
                total,
                at,
                self.reason,
                self.now
            ],
        )?;
        if let Some(lot) = self.lot_id(&order.item, &order.location)? {
            self.check_limit(&lot)?;
        }
        self.order_receipt(&order.order)
    }

    /// One parcel or refund can serve several shares of a line, up to its own total.
    fn check_source(
        &self,
        order: &Tracked,
        source: &str,
        state: &str,
        quantity: i64,
        total: i64,
    ) -> Result<()> {
        // A rejection takes nothing from the parcel. It only closes the notice of its share.
        if state == "rejected" {
            return Ok(());
        }
        let mut used = quantity;
        for other in &self.orders("source=?", [&order.source])? {
            let mut events = other.events.iter();
            let Some(event) = events.find(|e| e.source == source) else {
                continue;
            };
            // A check outranks a notice, which can state another total.
            let outranked = event.state == "reported" && state != "reported";
            if other.order == order.order || event.state == "rejected" || outranked {
                continue;
            }
            ensure!(
                event.total == total && (event.state == "cancelled") == (state == "cancelled"),
                "source_conflict: share {} records {source:?} as {} with a total of {}",
                other.order,
                event.state,
                event.total
            );
            used += event.quantity;
        }
        ensure!(
            used <= total,
            "exceeds_source: the shares would take {used} of {total} in {source:?}"
        );
        Ok(())
    }

    fn order_receipt(&self, id: &str) -> Result<Value> {
        let order = self.order(id)?;
        let mut result = json!({"holder":order.holder, "lot":null});
        if let Some(lot) = self.lot_id(&order.item, &order.location)? {
            result["lot"] = self.lot(&lot, self.authority()?.as_ref())?;
        }
        result["order"] = json!(order);
        Ok(result)
    }

    fn order(&self, id: &str) -> Result<Tracked> {
        let mut found = self.orders("id=?", [id])?;
        found.pop().with_context(|| format!("unknown_order: {id}"))
    }

    /// Load the orders that match one indexed condition.
    fn orders(&self, filter: &str, params: impl Params) -> Result<Vec<Tracked>> {
        if !self.has_orders()? {
            return Ok(vec![]);
        }
        let current = self.authority()?.map_or(0, |a| a.generation);
        let mut stmt = self.tx.prepare(&format!(
            "SELECT id, source, holder, job, item, location, unit, ordered, quantity, generation
             FROM library_order WHERE {filter} ORDER BY rowid"
        ))?;
        let rows = stmt.query_map(params, |r| {
            Ok(Tracked {
                order: r.get(0)?,
                source: r.get(1)?,
                holder: r.get(2)?,
                job: r.get(3)?,
                item: r.get(4)?,
                location: r.get(5)?,
                unit: r.get(6)?,
                ordered: r.get(7)?,
                quantity: r.get(8)?,
                received: 0,
                cancelled: 0,
                pending: 0,
                reported: 0,
                certain: r.get::<_, i64>(9)? == current,
                events: vec![],
            })
        })?;
        let mut orders = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = self.tx.prepare(
            "SELECT source, state, quantity, total, at, reason FROM library_order_event WHERE seq IN
                (SELECT max(seq) FROM library_order_event WHERE id=? GROUP BY source)
             ORDER BY seq",
        )?;
        for o in &mut orders {
            let events = stmt.query_map([&o.order], |r| {
                Ok(Event {
                    source: r.get(0)?,
                    state: r.get(1)?,
                    quantity: r.get(2)?,
                    total: r.get(3)?,
                    at: r.get(4)?,
                    reason: r.get(5)?,
                })
            })?;
            o.events = events.collect::<rusqlite::Result<_>>()?;
            let sum = |state: &str| -> i64 {
                let same = o.events.iter().filter(|e| e.state == state);
                same.map(|e| e.quantity).sum()
            };
            (o.received, o.cancelled) = (sum("confirmed"), sum("cancelled"));
            o.pending = o.quantity - o.received - o.cancelled;
            // Two notices can name the same units.
            o.reported = sum("reported").min(o.pending);
        }
        Ok(orders)
    }

    pub(super) fn order_status(&self) -> Result<Vec<Value>> {
        let with_holder = |o: Tracked| {
            let mut value = json!(o);
            value["holder"] = json!(o.holder);
            value
        };
        let orders = self.orders("true", [])?;
        Ok(orders.into_iter().map(with_holder).collect())
    }

    /// This project's orders by item, at any location. Other projects stay hidden.
    pub(super) fn project_orders(&self, holder: &str) -> Result<BTreeMap<String, Vec<Value>>> {
        let mut items = BTreeMap::<_, Vec<_>>::new();
        for order in self.orders("holder=?", [holder])? {
            let order_json = json!(order);
            items.entry(order.item).or_default().push(order_json);
        }
        Ok(items)
    }

    /// Pending orders of any project for this lot that nobody confirmed since a recovery.
    pub(super) fn unchecked_orders(&self, line: &Line) -> Result<Vec<String>> {
        let mut orders = self.orders("item=? AND location=?", [&line.item, &line.location])?;
        orders.retain(|o| o.pending > 0 && !o.certain);
        Ok(orders.into_iter().map(|o| o.order).collect())
    }

    pub(super) fn received_at(&self, line: &Line, at: i64) -> Result<bool> {
        if !self.has_orders()? {
            return Ok(false);
        }
        let found: Option<i64> = self.one(
            "SELECT 1 FROM library_order_event AS e JOIN library_order AS o USING (id)
             WHERE e.state='confirmed' AND o.item=? AND o.location=? AND e.at=? LIMIT 1",
            params![line.item, line.location, at],
        )?;
        Ok(found.is_some())
    }

    /// Receipts before the count are already in it. Equal times are refused on entry.
    pub(super) fn received_since(&self, line: &Line, counted: i64) -> Result<i64> {
        if !self.has_orders()? {
            return Ok(0);
        }
        let sum: Option<i64> = self.one(
            "SELECT sum(e.quantity) FROM library_order_event AS e JOIN library_order AS o USING (id)
             WHERE e.state='confirmed' AND o.item=? AND o.location=? AND e.at>?",
            params![line.item, line.location, counted],
        )?;
        Ok(sum.unwrap_or(0))
    }
}
