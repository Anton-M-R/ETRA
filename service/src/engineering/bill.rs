use super::*;
use math::Unit;
use serde::Serialize;

#[derive(Default, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Usage {
    #[default]
    Fitted,
    Spare,
    Tooling,
    Alternative,
    Proxy,
    Option,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    unit: String,
    location: String,
    variant: Option<String>,
    substitution_class: Option<String>,
    offer: Option<Offer>,
}

#[derive(Deserialize, Serialize)]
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
}

fn increase(n: &mut u64, by: u64) -> Result<()> {
    *n = n.checked_add(by).context("bill quantity overflow")?;
    Ok(())
}

pub(super) fn calculate(d: &Document, a: &mut Analysis) -> Result<Value> {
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
            incomplete = true;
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
            incomplete = true;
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
        } else if let Some(line) = demand.get_mut(&lot.item) {
            increase(&mut line.free, lot.usable - held)?;
            for (job, n) in jobs {
                increase(line.reserved.entry(job).or_default(), n)?;
            }
        }
    }

    let money = Unit::parse("1")?;
    let mut totals = Table::<Table<i128>>::new();
    let mut lines = Table::new();
    let mut unpriced = vec![];
    for (id, line) in demand {
        a.edge(&id, "$bill");
        let mut fitted = 0;
        let mut held = 0;
        for (job, n) in &line.jobs {
            increase(&mut fitted, *n)?;
            increase(
                &mut held,
                (*n).min(line.reserved.get(job).copied().unwrap_or_default()),
            )?;
        }
        let missing = (fitted - held).saturating_sub(line.free);
        let item = d.items.get(&id);
        let mut row = json!({"item":item,"paths":line.paths,"fitted":fitted,"free":line.free,"held_for_jobs":held,"missing":missing});
        if let Some(item) = item {
            ensure!(
                !item.unit.trim().is_empty() && !item.location.trim().is_empty(),
                "missing unit or location on {id}"
            );
        }
        if let Some(offer) = item.and_then(|i| i.offer.as_ref()) {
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
            let packs = missing.div_ceil(offer.pack);
            let buy = packs.checked_mul(offer.pack).context("purchase overflow")?;
            let cost = price * i128::from(packs) + if packs == 0 { 0 } else { fee };
            let subtotal = totals
                .entry(offer.currency.clone())
                .or_default()
                .entry(offer.tax.clone())
                .or_default();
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
        let scopes: Table<_> = amounts
            .into_iter()
            .map(|(tax, cost)| (tax, money.display(cost)))
            .collect();
        if scopes.len() == 1 {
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
        json!({"lines":lines,"lots":lots,"reservations":d.reservations,"excluded":excluded,"unpriced":unpriced,
        "subtotal":subtotal,"subtotal_by_tax":subtotal_by_tax,"incomplete":incomplete||!unpriced.is_empty(),"stock_confirmed":false}),
    )
}
