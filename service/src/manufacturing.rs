//! Owner observations of a build. The checkpoint remains the only plan.
use crate::api::{fields, text};
use crate::{Project, engineering};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod comparison;

// Store one immutable request per version. A bulk confirmation refers to the
// checkpoint, so it never needs a second stored copy of the bill.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS manufacturing_event (
        body TEXT NOT NULL,
        version INTEGER NOT NULL,
        batch TEXT AS (json_extract(body, '$.batch')) NOT NULL,
        request_id TEXT AS (json_extract(body, '$.request_id')) UNIQUE NOT NULL,
        checkpoint TEXT AS (json_extract(body, '$.checkpoint')) REFERENCES draft(checkpoint),
        UNIQUE (batch, version)
    ) STRICT;";

struct Batch {
    checkpoint: String,
    manifest: Value,
    version: i64,
    report: Value,
    items: Value,
    units: BTreeMap<String, Unit>,
}

struct Unit {
    root: String,
    positions: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Observation {
    Installed {
        item: String,
        #[serde(default)]
        lot: Lot,
    },
    Unlisted {
        description: String,
        lot: Option<String>,
    },
    Empty {},
    Unobserved {},
}

// Omission inherits the item's lot. An explicit null means unknown.
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum Lot {
    #[default]
    #[serde(skip)]
    Inherit,
    Explicit(Option<String>),
}

impl Project {
    pub(crate) fn manufacturing_api(&mut self, request: &Value) -> Result<Value> {
        let op = text(request, "op")?;
        if op == "manufacturing.list" {
            fields(request, &[])?;
            return self.list_batches();
        }
        let batch = text(request, "batch")?;
        if op == "manufacturing.inspect" {
            fields(request, &["batch", "version"])?;
            let version = request
                .get("version")
                .map(|v| v.as_i64().context("expected integer version"))
                .transpose()?;
            return Ok(self.build_history(batch, version)?.compare(batch));
        }
        let create = match op {
            "manufacturing.create" => true,
            "manufacturing.record" => false,
            _ => bail!("unsupported operation: {op}"),
        };
        let request_id = text(request, "request_id")?;
        let mut body = request.as_object().unwrap().clone();
        body.remove("project");
        body.remove("protocol");
        let body = serde_json::to_string(&body)?;
        let receipt = |version: i64| json!({"batch":batch,"request_id":request_id,"version":version,"physical_credit":false});
        if self.db.table_exists(None, "manufacturing_event")? {
            let previous: Option<(String, i64)> = self
                .db
                .query_row(
                    "SELECT body, version FROM manufacturing_event WHERE request_id=?",
                    [request_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((saved, version)) = previous {
                ensure!(saved == body, "request_mismatch");
                return Ok(receipt(version));
            }
        }

        // The project lock covers verification and publication. Keep the
        // potentially slow read of retained objects outside the transaction.
        let version = if create {
            self.start_build(request)?;
            0
        } else {
            let mut build = self.build_history(batch, None)?;
            build.record(request)?;
            build.version
        };
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA)?;
        if create {
            let conflict: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM manufacturing_event e WHERE e.batch=?)
                    OR EXISTS(SELECT 1 FROM manufacturing_event e, json_each(e.body,'$.units') old
                              JOIN json_each(?,'$.units') new ON old.key=new.key WHERE e.version=0)",
                params![batch, body],
                |row| row.get(0),
            )?;
            ensure!(!conflict, "batch or serial already registered");
        }
        tx.execute(
            "INSERT INTO manufacturing_event(body,version) VALUES (?,?)",
            params![body, version],
        )?;
        tx.commit()?;
        Ok(receipt(version))
    }

    fn list_batches(&self) -> Result<Value> {
        let mut batches: Vec<Value> = Vec::new();
        if self.db.table_exists(None, "manufacturing_event")? {
            let mut stmt = self.db.prepare(
                "SELECT batch, checkpoint, (SELECT max(version) FROM manufacturing_event
                    WHERE batch=e.batch) FROM manufacturing_event e WHERE version=0 ORDER BY rowid",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(json!({"batch":row.get::<_, String>(0)?,
                    "checkpoint":row.get::<_, String>(1)?, "version":row.get::<_, i64>(2)?}))
            })?;
            batches = rows.collect::<rusqlite::Result<_>>()?;
        }
        Ok(json!({"batches":batches}))
    }

    fn start_build(&self, request: &Value) -> Result<Batch> {
        fields(request, &["request_id", "batch", "checkpoint", "units"])?;
        let checkpoint = text(request, "checkpoint")?;
        let selection = self.show(checkpoint)?;
        let mut input = self
            .engineering_input(&selection)?
            .context("missing etra.json")?;
        let mut report = engineering::evaluate(&input)?;
        for (id, trial) in report["assessments"].as_object_mut().unwrap() {
            trial["captured_at"] = input["document"]["observations"][id]["captured_at"].take();
        }
        let roots = request["units"]
            .as_object()
            .context("expected serial to occurrence map")?;
        ensure!(!roots.is_empty(), "missing units");
        let mut units = BTreeMap::new();
        for serial in roots.keys() {
            ensure!(!serial.trim().is_empty(), "empty serial");
            let root = text(&request["units"], serial)?;
            units.insert(serial.clone(), Unit::from_plan(&report, root, serial)?);
        }
        Ok(Batch {
            checkpoint: checkpoint.to_owned(),
            manifest: selection["manifest"].clone(),
            version: 0,
            report,
            items: input["document"]["items"].take(),
            units,
        })
    }

    fn build_history(&self, batch: &str, version: Option<i64>) -> Result<Batch> {
        ensure!(
            self.db.table_exists(None, "manufacturing_event")?,
            "unknown batch"
        );
        let mut stmt = self.db.prepare(
            "SELECT body FROM manufacturing_event WHERE batch=? AND (?2 IS NULL OR version<=?2) ORDER BY version")?;
        let mut events = stmt.query_map(params![batch, version], |row| row.get::<_, String>(0))?;
        let first = events.next().context("unknown batch or version")??;
        let mut build = self.start_build(&serde_json::from_str(&first)?)?;
        for event in events {
            build.record(&serde_json::from_str(&event?)?)?;
        }
        ensure!(
            version.is_none_or(|v| v == build.version),
            "unknown version"
        );
        Ok(build)
    }
}

impl Batch {
    fn record(&mut self, request: &Value) -> Result<()> {
        fields(
            request,
            &[
                "request_id",
                "batch",
                "expected_version",
                "at",
                "source",
                "confirm_plan",
                "lots",
                "observations",
            ],
        )?;
        ensure!(
            request["expected_version"].as_i64() == Some(self.version),
            "batch_version_changed"
        );
        let at = text(request, "at")?;
        let time = engineering::timestamp(at)?;
        let source = text(request, "source")?;
        let confirm = request.get("confirm_plan").map_or(Ok(false), |v| {
            v.as_bool().context("expected boolean confirm_plan")
        })?;
        ensure!(
            !confirm || self.version == 0,
            "bulk confirmation requires a new batch"
        );
        let mut observations: BTreeMap<String, BTreeMap<String, Observation>> = request
            .get("observations")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?
            .unwrap_or_default();
        ensure!(confirm || !observations.is_empty(), "no observations");
        ensure!(
            observations.values().all(|rows| !rows.is_empty()),
            "empty unit observations"
        );
        let lots: BTreeMap<String, String> = request
            .get("lots")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?
            .unwrap_or_default();
        let mut unused: BTreeSet<_> = lots.keys().map(String::as_str).collect();

        for (serial, unit) in &mut self.units {
            let mut changes = observations.remove(serial).unwrap_or_default();
            if !confirm && changes.is_empty() {
                continue;
            }
            for (position, row) in &mut unit.positions {
                let planned = text(row, "planned")?;
                let observed = match changes.remove(position) {
                    None if !confirm => continue,
                    None => Observation::Installed {
                        item: planned.to_owned(),
                        lot: Lot::Inherit,
                    },
                    Some(observation) => observation,
                };
                let (state, actual, lot, description) = match observed {
                    Observation::Installed { item, lot } => {
                        let part = &self.items[&item];
                        ensure!(
                            text(part, "unit").is_ok() && text(part, "location").is_ok(),
                            "unknown or incomplete item {item}"
                        );
                        let state = if item == planned {
                            "matched"
                        } else {
                            "substituted"
                        };
                        let lot = match lot {
                            Lot::Explicit(lot) => lot,
                            Lot::Inherit => {
                                unused.remove(item.as_str());
                                lots.get(&item).cloned()
                            }
                        };
                        (state, Some(item), lot, None)
                    }
                    Observation::Unlisted { description, lot } => {
                        ensure!(!description.trim().is_empty(), "missing part description");
                        ("unlisted", None, lot, Some(description))
                    }
                    Observation::Empty {} => ("empty", None, None, None),
                    Observation::Unobserved {} => ("unobserved", None, None, None),
                };
                ensure!(
                    lot.as_ref().is_none_or(|s| !s.trim().is_empty()),
                    "empty lot"
                );
                if let Some(prior) = row["at"].as_str() {
                    ensure!(
                        time >= engineering::timestamp(prior)?,
                        "observation predates prior record at {serial}/{position}"
                    );
                }
                *row = json!({"planned":planned,"state":state,"actual":actual,"lot":lot,
                    "at":at,"source":source,"request_id":request["request_id"]});
                if let Some(description) = description {
                    row["description"] = json!(description);
                }
            }
            ensure!(changes.is_empty(), "unknown position for {serial}");
        }
        ensure!(observations.is_empty(), "unknown serial");
        ensure!(unused.is_empty(), "unused lot");
        self.version += 1;
        Ok(())
    }
}
