//! Project libraries, permitted reuse and shared stock. See docs/library.md.
//!
//! A request touches one store. Projects exchange packages by value, so no
//! operation opens or locks a second project.
mod entries;
mod review;
mod scope;
mod share;
mod stock;

use crate::{DB, Project, digest};
use anyhow::{Context, Result, ensure};
use rusqlite::types::FromSql;
use rusqlite::{OptionalExtension, Params, Transaction, TransactionBehavior, params};
use scope::{Fact, Scope};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const VERSION: i64 = 2;

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Op {
    #[serde(rename = "library.status")]
    Status {},
    #[serde(rename = "library.show")]
    Show { revision: String },
    #[serde(rename = "library.history")]
    History { entry: String },
    #[serde(rename = "library.compare")]
    Compare { left: String, right: String },
    #[serde(rename = "library.artifact")]
    Artifact { revision: String, name: String },
    #[serde(rename = "library.receipt")]
    Receipt {
        #[serde(rename = "request_id")]
        request: String,
    },
    #[serde(rename = "library.review")]
    Review { checkpoint: Option<String> },
    #[serde(rename = "library.discover")]
    Discover(share::Discover),
    #[serde(rename = "library.pending")]
    Pending {},
    #[serde(rename = "library.stock.status")]
    StockStatus {},
    #[serde(rename = "library.stock.demand")]
    StockDemand { checkpoint: String },
    #[serde(rename = "library.stock.bill")]
    StockBill {
        plans: Vec<crate::engineering::Selection>,
    },

    #[serde(rename = "library.save")]
    Save(Box<entries::Save>),
    #[serde(rename = "library.fork")]
    Fork { from: String },
    #[serde(rename = "library.adopt")]
    Adopt {
        entry: String,
        revision: Option<String>,
        expected: Option<String>,
    },
    #[serde(rename = "library.bind")]
    Bind(review::Bind),
    #[serde(rename = "library.dispose")]
    Dispose(review::Dispose),
    #[serde(rename = "library.grant")]
    Grant(share::Grant),
    #[serde(rename = "library.export")]
    Export {
        destination: String,
        revision: String,
    },
    #[serde(rename = "library.acknowledge")]
    Acknowledge {
        destination: String,
        package: String,
    },
    #[serde(rename = "library.import")]
    Import { package: Value },
    #[serde(rename = "library.stock.open")]
    StockOpen {},
    #[serde(rename = "library.stock.observe")]
    StockObserve(stock::Observe),
    #[serde(rename = "library.stock.reserve")]
    StockReserve(stock::Reserve),
    #[serde(rename = "library.stock.settle")]
    StockSettle(stock::Settle),
    #[serde(rename = "library.stock.order")]
    StockOrder(stock::Order),
    #[serde(rename = "library.stock.receive")]
    StockReceive(stock::Receive),
    #[serde(rename = "library.stock.cancel")]
    StockCancel(stock::Cancel),
    #[serde(rename = "library.stock.correct")]
    StockCorrect(stock::Correct),
    #[serde(rename = "library.stock.recover")]
    StockRecover { former_writer_retired: bool },
    #[serde(rename = "library.stock.reconcile")]
    StockReconcile {
        holders: BTreeMap<String, Vec<stock::Receipt>>,
        all_receipts_supplied: bool,
    },
    #[serde(rename = "library.stock.reinstate")]
    StockReinstate { receipt: stock::Receipt },
    #[serde(rename = "library.stock.retain")]
    StockRetain { receipt: stock::Receipt },
}

impl Op {
    fn is_read(&self) -> bool {
        matches!(
            self,
            Op::Status {}
                | Op::Show { .. }
                | Op::History { .. }
                | Op::Compare { .. }
                | Op::Artifact { .. }
                | Op::Receipt { .. }
                | Op::Review { .. }
                | Op::Discover(_)
                | Op::Pending {}
                | Op::StockStatus {}
                | Op::StockDemand { .. }
                | Op::StockBill { .. }
        )
    }

    /// Changes that can put a local conclusion in question.
    fn affects_decisions(&self) -> bool {
        match self {
            Op::Save(save) => save.correction.is_some(),
            Op::Adopt { .. } | Op::Bind(_) | Op::Dispose(_) | Op::Import { .. } => true,
            _ => false,
        }
    }
}

/// One operation inside one transaction of the locked project.
struct Library<'a> {
    project: &'a Project,
    tx: &'a Transaction<'a>,
    now: i64,
    reason: &'a str,
    request_id: &'a str,
}

fn now() -> Result<i64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH)?;
    Ok(elapsed.as_secs().try_into()?)
}

fn uuid(s: &str) -> Result<()> {
    let canonical = Uuid::parse_str(s).is_ok_and(|id| id.to_string() == s);
    ensure!(canonical, "expected a lowercase hyphenated UUID: {s:?}");
    Ok(())
}

fn nonempty(s: &str, name: &str) -> Result<()> {
    ensure!(!s.trim().is_empty(), "empty {name}");
    Ok(())
}

/// A copied or restored store gets other files. A move on one volume keeps them.
/// Some filesystems reuse an inode at once, so include the birth time where there is one.
fn location(project: &Project) -> Result<String> {
    let mark = |path: &Path| -> Result<String> {
        let meta = fs::metadata(path)?;
        let born = meta.created().ok();
        let born = born.and_then(|t| Some(t.duration_since(UNIX_EPOCH).ok()?.as_nanos()));
        Ok(format!("{}@{}", meta.ino(), born.unwrap_or(0)))
    };
    let root = &project.root;
    Ok(format!("{} {}", mark(root)?, mark(&root.join(DB))?))
}

impl Project {
    /// Run one owner request. Never expose this to a worker.
    pub(crate) fn library_api(&mut self, request: &Value) -> Result<Value> {
        let mut body = request
            .as_object()
            .context("expected request object")?
            .clone();
        if let Some(version) = body.remove("protocol") {
            ensure!(version == 1, "unsupported protocol");
        }
        if let Some(project) = body.remove("project") {
            ensure!(project == self.id.as_str(), "project mismatch");
        }
        let name = body
            .get("op")
            .and_then(Value::as_str)
            .context("missing op")?
            .to_owned();
        // library.receipt names the request it looks up. Every other request_id identifies a write.
        let lookup = name == "library.receipt";
        let request_id = body.get("request_id").cloned();
        let hash = digest(&serde_json::to_vec(&body)?);
        if !lookup {
            body.remove("request_id");
        }
        let reason = body.remove("reason");
        let op: Op = serde_json::from_value(Value::Object(body))
            .with_context(|| format!("invalid {name} request"))?;

        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        if !tx.table_exists(None, "library_meta")? {
            tx.execute_batch(include_str!("library/schema.sql"))?;
            // Without this mark, a restore from before the first library use looks original.
            let restored = tx.table_exists(None, "recovery_retired_authority")?
                && tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM recovery_retired_authority)",
                    [],
                    |r| r.get(0),
                )?;
            let location = if restored {
                String::new()
            } else {
                location(self)?
            };
            tx.execute(
                "INSERT INTO library_meta VALUES (1, ?, ?)",
                params![VERSION, location],
            )?;
        }
        let mut library = Library::new(self, &tx)?;
        if op.is_read() {
            ensure!(
                reason.is_none() && (lookup || request_id.is_none()),
                "a read takes no request_id or reason"
            );
            let result = library.run(op)?;
            tx.commit()?;
            return Ok(result);
        }

        let text = |v: &Option<Value>, name| -> Result<String> {
            let v = v.as_ref().and_then(Value::as_str).unwrap_or_default();
            nonempty(v, name).with_context(|| format!("a write needs a {name}"))?;
            Ok(v.to_owned())
        };
        let (request_id, reason) = (text(&request_id, "request_id")?, text(&reason, "reason")?);
        library.reason = &reason;
        library.request_id = &request_id;
        let prior: Option<(String, String)> = tx
            .query_row(
                "SELECT request_hash, receipt FROM library_request WHERE request_id=?",
                [&request_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((prior, receipt)) = prior {
            ensure!(prior == hash, "request_mismatch");
            return library.deliver(&op, serde_json::from_str(&receipt)?);
        }
        let affects_decisions = op.affects_decisions();
        // Keep a package's file bytes out of its receipt. They stay in the object store.
        let deliver = match &op {
            Op::Export {
                destination,
                revision,
            } => Some(Op::Export {
                destination: destination.clone(),
                revision: revision.clone(),
            }),
            _ => None,
        };
        let reserves = matches!(op, Op::StockReserve(_));
        let receipt = library.run(op)?;
        // Recovery can bring back an action without its request, also in this very write.
        ensure!(
            reserves || library.known_action(&request_id)?.is_none(),
            "action_exists: {request_id} identifies a reservation"
        );
        tx.execute(
            "INSERT INTO library_request VALUES (?, ?, ?, ?, ?, ?)",
            params![
                request_id,
                hash,
                name,
                reason,
                library.now,
                receipt.to_string()
            ],
        )?;
        let result = match deliver {
            Some(op) => library.deliver(&op, receipt)?,
            None => receipt,
        };
        if affects_decisions {
            self.bump_revision()?;
        }
        tx.commit()?;
        Ok(result)
    }
}

impl<'a> Library<'a> {
    fn new(project: &'a Project, tx: &'a Transaction<'a>) -> Result<Self> {
        let version: i64 = tx.query_row("SELECT version FROM library_meta", [], |r| r.get(0))?;
        ensure!(version == VERSION, "unsupported library schema");
        Ok(Self {
            project,
            tx,
            now: now()?,
            reason: "",
            request_id: "",
        })
    }

    fn run(&self, op: Op) -> Result<Value> {
        match op {
            Op::Status {} => self.status(),
            Op::Show { revision } => self.show(&revision),
            Op::History { entry } => self.history(&entry),
            Op::Compare { left, right } => self.compare(&left, &right),
            Op::Artifact { revision, name } => self.artifact(&revision, &name),
            Op::Receipt { request } => self.receipt(&request),
            Op::Review { checkpoint } => self.review(checkpoint.as_deref()),
            Op::Discover(query) => self.discover(&query),
            Op::Pending {} => self.pending(),
            Op::StockStatus {} => self.stock_status(),
            Op::StockDemand { checkpoint } => self.stock_demand(&checkpoint),
            Op::StockBill { plans } => self.stock_bill(&plans),
            Op::Save(save) => self.save(*save),
            Op::Fork { from } => self.fork(&from),
            Op::Adopt {
                entry,
                revision,
                expected,
            } => self.adopt(&entry, revision.as_deref(), expected.as_deref()),
            Op::Bind(bind) => self.bind(bind),
            Op::Dispose(dispose) => self.dispose(&dispose),
            Op::Grant(grant) => self.grant(&grant),
            Op::Export {
                destination,
                revision,
            } => self.export(&destination, &revision),
            Op::Acknowledge {
                destination,
                package,
            } => self.acknowledge(&destination, &package),
            Op::Import { package } => self.import(package),
            Op::StockOpen {} => self.stock_open(),
            Op::StockObserve(observe) => self.stock_observe(observe),
            Op::StockReserve(reserve) => self.stock_reserve(&reserve),
            Op::StockSettle(settle) => self.stock_settle(&settle),
            Op::StockOrder(order) => self.order_record(&order),
            Op::StockReceive(receive) => self.order_receive(&receive),
            Op::StockCancel(cancel) => self.order_cancel(&cancel),
            Op::StockCorrect(correct) => self.order_correct(&correct),
            Op::StockRecover {
                former_writer_retired,
            } => self.stock_recover(former_writer_retired),
            Op::StockReconcile {
                holders,
                all_receipts_supplied,
            } => self.stock_reconcile(holders, all_receipts_supplied),
            Op::StockReinstate { receipt } => self.stock_reinstate(&receipt),
            Op::StockRetain { receipt } => self.stock_retain(&receipt),
        }
    }

    /// A repeated export still needs current permission.
    fn deliver(&self, op: &Op, receipt: Value) -> Result<Value> {
        match op {
            Op::Export {
                destination,
                revision,
            } => self.deliver_package(destination, revision, receipt),
            _ => Ok(receipt),
        }
    }

    fn id(&self) -> &str {
        &self.project.id
    }

    fn location(&self) -> Result<String> {
        location(self.project)
    }

    /// Whether this store is a copy of the one that first used its library.
    fn copied(&self) -> Result<bool> {
        let original: Option<String> = self.one("SELECT location FROM library_meta", [])?;
        Ok(original != Some(self.location()?))
    }

    fn one<T: FromSql>(&self, sql: &str, params: impl Params) -> Result<Option<T>> {
        Ok(self
            .tx
            .query_row(sql, params, |r| r.get(0))
            .optional()?
            .flatten())
    }

    fn column<T: FromSql>(&self, sql: &str, params: impl Params) -> Result<Vec<T>> {
        let mut stmt = self.tx.prepare(sql)?;
        let rows = stmt.query_map(params, |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Read a single JSON text column.
    fn values(&self, sql: &str, params: impl Params) -> Result<Vec<Value>> {
        let rows = self.column::<String>(sql, params)?;
        rows.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
    }

    fn receipt(&self, request: &str) -> Result<Value> {
        let row = self.values(
            "SELECT json_object('op', op, 'reason', reason, 'recorded_at', recorded_at,
                'receipt', json(receipt)) FROM library_request WHERE request_id=?",
            [request],
        )?;
        let mut result = json!({"recorded": !row.is_empty(), "conclusive": self.stock_complete()?});
        if let Some(Value::Object(row)) = row.into_iter().next() {
            result["conclusive"] = json!(true);
            result.as_object_mut().context("receipt")?.extend(row);
        } else if let Some(receipt) = self.known_action(request)? {
            // Recovery brought the reservation back without its original request.
            result = json!({"recorded":true, "conclusive":true, "reinstated":true,
                "op":"library.stock.reserve", "receipt":receipt});
        }
        Ok(result)
    }
}

type Facts = BTreeMap<String, Fact>;
type Names = BTreeSet<String>;
