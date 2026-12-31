use super::*;
use math::Unit;
use serde::Serialize;

#[derive(Default, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Usage {
    #[default]
    Fitted,
    Spare,
    Tooling,
    Alternative,
    Proxy,
    Option,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Item {
    unit: String,
    location: String,
    variant: Option<String>,
    substitution_class: Option<String>,
    offer: Option<Offer>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Offer {
    date: String,
    pack: u64,
    price: String,
    fee: Option<String>,
    currency: String,
    tax: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lot {
    item: String,
    location: String,
    usable: u64,
    observed_at: String,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum State {
    Held,
    Allocated,
    Released,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reservation {
    lot: String,
    job: String,
    quantity: u64,
    state: State,
}

#[derive(Default)]
struct Demand {
    paths: Vec<Value>,
    jobs: Table<u64>,
    free: u64,
    reserved: Table<u64>,
    stock_issue: Option<&'static str>,
    /// Recorded orders of this project. Empty means unknown, not none.
    orders: Vec<Value>,
    pending: u64,
    pending_jobs: Table<u64>,
}

fn increase(n: &mut u64, by: u64) -> Result<()> {
    *n = n.checked_add(by).context("bill quantity overflow")?;
    Ok(())
}

/// The fitted demand of one checkpoint, for a bill in the stock store.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Demanded {
    pub project: String,
    checkpoint: String,
    manifest: Value,
    items: Table<Item>,
    lines: Table<Vec<Place>>,
    excluded: Vec<Excluded>,
    incomplete: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    path: Vec<String>,
    quantity: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Excluded {
    path: Vec<String>,
    usage: Usage,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    pub demand: Demanded,
    /// All fitted jobs if omitted.
    jobs: Option<Ids>,
}

impl Selection {
    fn selects(&self, job: &str) -> bool {
        self.jobs.as_ref().is_none_or(|jobs| jobs.contains(job))
    }

    /// Whether an order serves a known job that this bill leaves out.
    pub fn leaves_out(&self, item: &str, job: &str) -> bool {
        let mut places = self.demand.lines.get(item).into_iter().flatten();
        !self.selects(job) && places.any(|p| p.path.first().is_some_and(|root| root == job))
    }

    fn jobs(&self) -> Result<Ids> {
        let mut known = Ids::new();
        for place in self.demand.lines.values().flatten() {
            ensure!(place.quantity > 0, "zero demand");
            known.insert(place.path.first().context("empty path")?.clone());
        }
        let Some(jobs) = &self.jobs else {
            return Ok(known);
        };
        ensure!(!jobs.is_empty(), "no jobs selected");
        if let Some(job) = jobs.difference(&known).next() {
            bail!(
                "unknown_job: {job} has no fitted demand in project {}",
                self.demand.project
            );
        }
        Ok(jobs.clone())
    }
}

/// Two projects can use the same job ID. Only a combined bill names the holder.
fn job_key(holder: &Value, job: &str) -> String {
    match holder.as_str() {
        Some(holder) => format!("{holder}/{job}"),
        None => job.to_owned(),
    }
}

#[derive(Default)]
struct Plan {
    demand: Table<Demand>,
    excluded: Vec<Value>,
    incomplete: bool,
}

fn collect(d: &Document, a: &mut Analysis) -> Result<Plan> {
    let mut demand = Table::<Demand>::new();
    let mut excluded = vec![];
    let mut incomplete = false;
    a.nodes.insert("$bill".into(), Value::Null);
    for (id, o) in &d.occurrences {
        let path = &a.paths[id];
        let usage = path
            .iter()
            .map(|p| d.occurrences[p].usage)
            .find(|u| *u != Usage::Fitted);
        if let Some(usage) = usage {
            excluded.push(json!({"path":path,"usage":usage}));
            continue;
        }
        let Some(def) = d.definitions.get(&o.definition) else {
            incomplete = true;
            continue;
        };
        if a.invalid.contains_key(id) {
            incomplete = true
        }
        for (item, &qty) in &def.parts {
            ensure!(qty > 0, "{id}: zero demand for {item}");
            let line = demand.entry(item.clone()).or_default();
            line.paths.push(json!({"path":path,"quantity":qty}));
            increase(line.jobs.entry(path[0].clone()).or_default(), qty)?;
        }
        if !def.parts.is_empty() {
            a.edge(id, "$bill");
        }
    }

    Ok(Plan {
        demand,
        excluded,
        incomplete,
    })
}

pub(super) fn calculate(d: &Document, a: &mut Analysis) -> Result<Value> {
    let mut plan = collect(d, a)?;
    // One ledger per lot. Cap credit at the reserved job's own demand.
    // A hold by another job is unavailable even if its receipt is old.
    let mut holds = Table::<Table<u64>>::new();
    for (id, r) in &d.reservations {
        ensure!(
            !r.job.is_empty() && r.quantity > 0,
            "invalid reservation {id}"
        );
        if r.state == State::Released {
            continue;
        }
        a.edge(id, "$bill");
        if !d.lots.contains_key(&r.lot) {
            a.finding(
                "warning",
                id,
                "unmatched reservation",
                &format!("missing lot {}", r.lot),
            );
            plan.incomplete = true;
            continue;
        }
        increase(
            holds
                .entry(r.lot.clone())
                .or_default()
                .entry(r.job.clone())
                .or_default(),
            r.quantity,
        )?;
    }
    let mut lots = Table::new();
    for (id, lot) in &d.lots {
        a.edge(id, "$bill");
        let jobs = holds.remove(id).unwrap_or_default();
        let held = jobs
            .values()
            .try_fold(0u64, |sum, n| sum.checked_add(*n))
            .context("lot commitments overflow")?;
        let shortage = held.saturating_sub(lot.usable);
        let matches = d
            .items
            .get(&lot.item)
            .is_some_and(|item| item.location == lot.location)
            && !lot.observed_at.trim().is_empty();
        lots.insert(
            id.clone(),
            json!({"observation":lot,"commitments":jobs,"shortage":shortage,"matches":matches}),
        );
        if shortage > 0 {
            plan.incomplete = true;
            a.finding(
                "error",
                id,
                "overcommitted lot",
                &format!(
                    "{held} committed, {} usable. Reconcile before allocating.",
                    lot.usable
                ),
            );
        } else if !matches {
            a.finding(
                "warning",
                id,
                "stock excluded",
                "missing item, observation date or matching location",
            );
        } else if let Some(line) = plan.demand.get_mut(&lot.item) {
            increase(&mut line.free, lot.usable - held)?;
            for (job, n) in jobs {
                increase(line.reserved.entry(job).or_default(), n)?;
            }
        }
    }

    let mut bill = price(&d.items, a, plan)?;
    bill["lots"] = json!(lots);
    bill["reservations"] = json!(d.reservations);
    bill["stock_confirmed"] = json!(false);
    Ok(bill)
}

// The authority's available quantity already excludes every hold. Only add
// credit for this project's confirmed jobs, capped in price() as for a snapshot.
fn apply_balance(line: &mut Demand, item: &Item, lot: &Value) -> Result<()> {
    if lot["unit"] != item.unit {
        line.stock_issue = Some("unit_mismatch");
    } else if lot["count_required"] != false {
        line.stock_issue = Some("count_required");
    } else if lot["shortage"] != 0 {
        line.stock_issue = Some("shortage");
    } else {
        line.free = lot["available"]
            .as_u64()
            .context("missing available count")?;
        for hold in lot["project_holds"].as_array().context("missing holds")? {
            if hold["status"] != "held" {
                line.stock_issue = Some("uncertain_hold");
                continue;
            }
            let job = hold["purpose"]
                .as_str()
                .and_then(|s| s.strip_prefix("etra:job:"));
            if let Some(job) = job.filter(|s| !s.trim().is_empty()) {
                increase(
                    line.reserved
                        .entry(job_key(&hold["holder"], job))
                        .or_default(),
                    hold["quantity"].as_u64().context("missing held quantity")?,
                )?;
            } else {
                line.stock_issue.get_or_insert("unassigned_hold");
            }
        }
        // The count is open to a missing receipt or refund, whichever job the order serves.
        if lot["order_check_required"] != false {
            line.stock_issue.get_or_insert("order_uncertain");
        }
    }
    Ok(())
}

/// Pending units prevent a purchase for their own job. They never become free stock.
fn apply_orders(line: &mut Demand, item: &Item, lot: Option<&Value>) -> Result<()> {
    let counted = lot.and_then(|l| l["observed_at"].as_i64());
    for order in &line.orders {
        let pending = order["pending"].as_u64().context("missing pending units")?;
        if pending == 0 {
            continue;
        }
        increase(&mut line.pending, pending)?;
        let job = order["job"].as_str().context("missing order job")?;
        let job = job_key(&order["holder"], job);
        increase(line.pending_jobs.entry(job.clone()).or_default(), pending)?;
        // A count at or after a delivery notice could already contain the pending units.
        let recounted = order["events"]
            .as_array()
            .context("missing order events")?
            .iter()
            .any(|e| e["state"] == "reported" && e["at"].as_i64() <= counted);
        if order["location"] != item.location || order["unit"] != item.unit {
            line.stock_issue.get_or_insert("order_mismatch");
        } else if order["certain"] != true {
            line.stock_issue.get_or_insert("order_uncertain");
        } else if !line.jobs.contains_key(&job) {
            line.stock_issue.get_or_insert("order_unmatched");
        } else if recounted {
            line.stock_issue.get_or_insert("receipt_unresolved");
        }
    }
    Ok(())
}

/// The lookup gives the balance of an item at a location, and this project's orders for it.
pub(crate) fn bills(
    input: &Value,
    lookup: impl FnMut(&str, &str) -> Result<(Option<Value>, Vec<Value>)>,
) -> Result<Value> {
    let (mut a, mut report, d) = analyze(input)?;
    let plan = collect(&d, &mut a)?;
    let current = reconcile(&d.items, &mut a, plan, lookup)?;
    Ok(json!({"snapshot":report["bill"].take(), "current":current}))
}

pub(crate) fn demand(project: &str, selection: &Value, input: &Value) -> Result<Value> {
    let (mut a, _, d) = analyze(input)?;
    let plan = collect(&d, &mut a)?;
    let jobs: BTreeSet<_> = plan.demand.values().flat_map(|l| l.jobs.keys()).collect();
    let lines: Table<_> = plan
        .demand
        .iter()
        .map(|(id, l)| (id.clone(), &l.paths))
        .collect();
    let items: BTreeMap<_, _> = d
        .items
        .iter()
        .filter(|(id, _)| lines.contains_key(*id))
        .collect();
    Ok(json!({"jobs":jobs, "demand":{
        "project":project, "checkpoint":selection["checkpoint"], "manifest":selection["manifest"],
        "items":items, "lines":lines, "excluded":plan.excluded, "incomplete":plan.incomplete}}))
}

/// Add the demand of several projects before any credit for stock or rounding to packs.
pub(crate) fn combine(
    selections: &[Selection],
    lookup: impl FnMut(&str, &str) -> Result<(Option<Value>, Vec<Value>)>,
) -> Result<Value> {
    ensure!(!selections.is_empty(), "no plans");
    let mut plan = Plan::default();
    let mut plans = vec![];
    let mut projects = BTreeSet::new();
    let mut sources = Table::<Vec<(&str, Option<&Item>)>>::new();
    for selection in selections {
        let d = &selection.demand;
        let project = json!(d.project);
        ensure!(
            projects.insert(&d.project),
            "duplicate_project: {} needs one checkpoint",
            d.project
        );
        plans.push(
            json!({"project":project, "checkpoint":d.checkpoint, "manifest":d.manifest,
            "jobs":selection.jobs()?}),
        );
        plan.incomplete |= d.incomplete;
        for row in &d.excluded {
            plan.excluded
                .push(json!({"project":project, "path":row.path, "usage":row.usage}));
        }
        for (id, places) in &d.lines {
            let mut places = places
                .iter()
                .filter(|p| selection.selects(&p.path[0]))
                .peekable();
            if places.peek().is_none() {
                continue;
            }
            sources
                .entry(id.clone())
                .or_default()
                .push((&d.project, d.items.get(id)));
            let line = plan.demand.entry(id.clone()).or_default();
            for place in places {
                line.paths
                    .push(json!({"project":project, "path":place.path, "quantity":place.quantity}));
                let job = job_key(&project, &place.path[0]);
                increase(line.jobs.entry(job).or_default(), place.quantity)?;
            }
        }
    }

    let mut items = Table::new();
    let mut conflicts = Table::new();
    for (id, sources) in sources {
        let identity = |item: &Item| Item {
            offer: None,
            ..item.clone()
        };
        let first = sources[0].1.map(identity);
        let same = sources.len() == 1
            || first.is_some() && sources.iter().all(|s| s.1.map(identity) == first);
        let mut offers = sources.iter().filter_map(|s| s.1?.offer.as_ref());
        let offer = offers.next();
        let priced = offers.all(|o| Some(o) == offer);
        if !same || !priced {
            let rows: Vec<_> = sources
                .iter()
                .map(|(project, item)| json!({"project":project, "item":item}))
                .collect();
            conflicts.insert(id.clone(), rows);
        }
        if !same {
            plan.demand.get_mut(&id).expect("line").stock_issue = Some("item_conflict");
            continue;
        }
        let Some(mut item) = first else { continue };
        if priced {
            item.offer = offer.cloned();
        }
        items.insert(id, item);
    }
    let mut bill = reconcile(&items, &mut Analysis::default(), plan, lookup)?;
    bill["plans"] = json!(plans);
    bill["conflicts"] = json!(conflicts);
    Ok(bill)
}

/// Compare demand with the stock authority. One lookup serves the whole line.
fn reconcile(
    items: &Table<Item>,
    a: &mut Analysis,
    mut plan: Plan,
    mut lookup: impl FnMut(&str, &str) -> Result<(Option<Value>, Vec<Value>)>,
) -> Result<Value> {
    let mut lots = Table::new();
    let mut pending_receipts = vec![];
    for (id, line) in &mut plan.demand {
        let Some(item) = items.get(id) else {
            line.stock_issue.get_or_insert("missing_item");
            continue;
        };
        let (lot, orders) = lookup(id, &item.location)?;
        line.orders = orders;
        match &lot {
            Some(lot) => apply_balance(line, item, lot)?,
            None => line.stock_issue = Some("no_matching_lot"),
        }
        apply_orders(line, item, lot.as_ref())?;
        if line.pending > 0 {
            pending_receipts.push(id.clone());
        }
        let Some(lot) = lot else { continue };
        lots.insert(lot["lot"].as_str().context("missing lot")?.to_owned(), lot);
    }
    let mut current = price(items, a, plan)?;
    current["lots"] = json!(lots);
    current["planning_only"] = json!(true);
    // Records cannot show an order that nobody recorded.
    current["orders_checked"] = json!(false);
    current["pending_receipts"] = json!(pending_receipts);
    Ok(current)
}

fn price(items: &Table<Item>, a: &mut Analysis, plan: Plan) -> Result<Value> {
    let Plan {
        demand,
        excluded,
        mut incomplete,
    } = plan;
    let money = Unit::parse("1")?;
    let mut totals = Table::<Table<Option<i128>>>::new();
    let mut lines = Table::new();
    let mut unpriced = vec![];
    for (id, line) in demand {
        a.edge(&id, "$bill");
        let mut fitted = 0;
        let mut held = 0;
        let mut covered = 0;
        for (job, n) in &line.jobs {
            increase(&mut fitted, *n)?;
            let own = (*n).min(line.reserved.get(job).copied().unwrap_or_default());
            increase(&mut held, own)?;
            let pending = line.pending_jobs.get(job).copied().unwrap_or_default();
            increase(&mut covered, (*n - own).min(pending))?;
        }
        let missing = (fitted - held).saturating_sub(line.free);
        let uncovered = (fitted - held - covered).saturating_sub(line.free);
        let item = items.get(&id);
        let mut row = json!({"item":item,"paths":line.paths});
        // Different units or variants have no common total. The paths keep each quantity.
        if line.stock_issue != Some("item_conflict") {
            row["fitted"] = json!(fitted);
            row["held_for_jobs"] = json!(held);
        }
        if !line.orders.is_empty() {
            row["orders"] = json!(line.orders);
            row["pending"] = json!(line.pending);
        }
        if let Some(issue) = line.stock_issue {
            incomplete = true;
            row["stock_issue"] = json!(issue);
        } else {
            row["free"] = json!(line.free);
            row["missing"] = json!(missing);
            row["uncovered"] = json!(uncovered);
            if !line.orders.is_empty() {
                row["covered_by_orders"] = json!(covered);
            }
        }
        if let Some(item) = item {
            ensure!(
                !item.unit.trim().is_empty() && !item.location.trim().is_empty(),
                "missing unit or location on {id}"
            );
        }
        if let Some(offer) = item.and_then(|i| i.offer.as_ref()) {
            // Count each tax scope even when stock leaves the amount unknown.
            let scope = totals
                .entry(offer.currency.clone())
                .or_default()
                .entry(offer.tax.clone())
                .or_default();
            if line.stock_issue.is_some() {
                lines.insert(id, row);
                continue;
            }
            ensure!(
                offer.pack > 0
                    && !offer.date.trim().is_empty()
                    && !offer.tax.trim().is_empty()
                    && offer.currency.len() == 3
                    && offer.currency.bytes().all(|b| b.is_ascii_uppercase()),
                "invalid offer for {id}"
            );
            let price = money.ticks(&offer.price)?;
            let fee = money.ticks(offer.fee.as_deref().unwrap_or("0"))?;
            ensure!(price >= 0 && fee >= 0, "negative cost for {id}");
            let packs = uncovered.div_ceil(offer.pack);
            let buy = packs.checked_mul(offer.pack).context("purchase overflow")?;
            let cost = price * i128::from(packs) + if packs == 0 { 0 } else { fee };
            let subtotal = scope.get_or_insert(0);
            *subtotal = subtotal.checked_add(cost).context("cost overflow")?;
            row["packs"] = json!(packs);
            row["buy"] = json!(buy);
            row["cost"] = json!(money.display(cost));
            let amount = price * i128::from(fitted);
            if amount % i128::from(offer.pack) == 0 {
                row["installed_value"] = json!(money.display(amount / i128::from(offer.pack)));
            }
        } else {
            unpriced.push(id.clone());
            a.finding(
                "warning",
                &id,
                "unpriced item",
                "missing item or dated pack offer",
            );
        }
        lines.insert(id, row);
    }
    let mut subtotal = Table::new();
    let mut subtotal_by_tax = Table::new();
    for (currency, amounts) in totals {
        let mixed = amounts.len() > 1;
        let scopes: Table<_> = amounts
            .into_iter()
            .filter_map(|(tax, cost)| Some((tax, money.display(cost?))))
            .collect();
        if scopes.is_empty() {
            continue;
        }
        if !mixed {
            subtotal.insert(currency.clone(), scopes.values().next().unwrap().clone());
        } else {
            incomplete = true;
            a.finding(
                "warning",
                "$bill",
                "mixed tax scopes",
                &format!("{currency} prices have incompatible tax scopes"),
            );
        }
        subtotal_by_tax.insert(currency, scopes);
    }
    Ok(
        json!({"lines":lines,"excluded":excluded,"unpriced":unpriced,
        "subtotal":subtotal,"subtotal_by_tax":subtotal_by_tax,"incomplete":incomplete||!unpriced.is_empty()}),
    )
}
