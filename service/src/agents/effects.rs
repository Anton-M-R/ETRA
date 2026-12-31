//! External costs. A hold is released only by a known outcome, never by a pause or a timeout.
use super::{Agents, Request, new_id, number, string};
use anyhow::{Result, ensure};
use rusqlite::params;
use serde_json::{Value, json};

fn view(row: &Value) -> Value {
    let open = matches!(
        string(&row["state"]),
        "reserved" | "dispatching" | "unknown"
    );
    json!({"action": row["id"], "attempt": row["attempt"], "state": row["state"],
        "maximum": row["maximum"], "held": if open { number(&row["maximum"]) } else { 0 },
        "actual": row["actual"], "provider_reference": row["provider_reference"],
        "evidence": row["evidence"], "destination": row["body"]["destination"],
        "operation": row["body"]["operation"], "input_sha256": row["body"]["input_sha256"]})
}

impl Agents<'_> {
    /// `owner` is a fixed column name, either attempt or delegation.
    pub(super) fn effects(&self, owner: &str, id: &str) -> Result<Vec<Value>> {
        let sql = format!("SELECT * FROM agent_effect WHERE {owner}=? ORDER BY seq");
        Ok(self.rows(&sql, [id])?.iter().map(view).collect())
    }

    pub(super) fn all_effects(&self) -> Result<Vec<Value>> {
        let rows = self.rows("SELECT * FROM agent_effect ORDER BY seq", [])?;
        Ok(rows.iter().map(view).collect())
    }

    /// Settled cost plus the full maximum of everything that might still be charged.
    pub(super) fn budget_left(&self, delegation: &Value) -> Result<i64> {
        let used = self.count(
            "SELECT coalesce(sum(CASE state WHEN 'settled' THEN actual
                                            WHEN 'not_sent' THEN 0 ELSE maximum END), 0)
             FROM agent_effect WHERE delegation=?",
            [string(&delegation["id"])],
        )?;
        Ok(number(&delegation["body"]["budget"]["limit"]) - used)
    }

    /// Uncertain costs anywhere in the project that this delegation did not accept.
    pub(super) fn unacknowledged(&self, delegation: &Value) -> Result<Vec<String>> {
        let unknown = self.rows(
            "SELECT id FROM agent_effect WHERE state='unknown' ORDER BY seq",
            [],
        )?;
        Ok(unknown
            .iter()
            .map(|e| string(&e["id"]))
            .filter(|id| !super::has(&delegation["body"]["acknowledge_unknown"], id))
            .map(str::to_owned)
            .collect())
    }

    /// Check a new amount, or 0 for an amount that is already held.
    fn may_spend(&self, delegation: &Value, amount: i64) -> Result<()> {
        if let Some(id) = self.unacknowledged(delegation)?.first() {
            anyhow::bail!("effect_unknown: settle {id} first");
        }
        let left = self.budget_left(delegation)?;
        ensure!(amount <= left, "budget_exceeded: {left} available");
        Ok(())
    }

    pub(super) fn reserve(&self, req: &Request) -> Result<Value> {
        let attempt = self.agent_record("attempt", req.text("attempt")?)?;
        Self::live(&attempt)?;
        let delegation = self.active_delegation(string(&attempt["delegation"]))?;
        let destination = req.text("destination")?;
        ensure!(
            super::has(&delegation["body"]["destinations"], destination),
            "denied: {destination} is not a delegated destination"
        );
        let maximum = req.int("maximum", None, 1, i64::MAX)?;
        self.may_spend(&delegation, maximum)?;
        let input = req.text("input_sha256")?;
        ensure!(
            input.len() == 64 && input.bytes().all(|c| c.is_ascii_hexdigit()),
            "invalid_request: input_sha256"
        );
        let body = json!({"destination": destination, "operation": req.text("operation")?,
                          "input_sha256": input});
        let id = new_id();
        self.db.execute(
            "INSERT INTO agent_effect (id, attempt, delegation, maximum, body)
             VALUES (?, ?, ?, ?, ?)",
            params![
                id,
                string(&attempt["id"]),
                string(&delegation["id"]),
                maximum,
                body.to_string()
            ],
        )?;
        Ok(view(&self.agent_record("effect", &id)?))
    }

    pub(super) fn dispatch(&self, req: &Request) -> Result<Value> {
        let effect = self.agent_record("effect", req.text("action")?)?;
        Self::live(&self.agent_record("attempt", string(&effect["attempt"]))?)?;
        ensure!(
            effect["state"] == "reserved",
            "already_dispatched: action is {}",
            string(&effect["state"])
        );
        // Another action can have become uncertain or overspent since this one was reserved.
        let delegation = self.active_delegation(string(&effect["delegation"]))?;
        self.may_spend(&delegation, 0)?;
        let id = string(&effect["id"]);
        self.db.execute(
            "UPDATE agent_effect SET state='dispatching' WHERE id=?",
            [id],
        )?;
        Ok(view(&self.agent_record("effect", id)?))
    }

    /// Settlement needs no live grant. It records what already happened.
    pub(super) fn settle(&self, req: &Request) -> Result<Value> {
        let effect = self.agent_record("effect", req.text("action")?)?;
        let (id, state) = (string(&effect["id"]), string(&effect["state"]));
        let outcome = req.choice("outcome", &["settled", "not_sent", "unknown"])?;
        ensure!(
            !matches!(state, "settled" | "not_sent"),
            "already_settled: action is {state}"
        );
        ensure!(
            state != "reserved" || outcome == "not_sent",
            "not_ready: the action was not dispatched"
        );
        let actual = match outcome {
            "settled" => Some(req.int("actual", None, 0, i64::MAX)?),
            _ => {
                ensure!(
                    req.get("actual").is_none(),
                    "invalid_request: only a settled action has an actual cost"
                );
                None
            }
        };
        self.db.execute(
            "UPDATE agent_effect SET state=?, actual=?, evidence=?,
                 provider_reference=coalesce(?, provider_reference) WHERE id=?",
            params![
                outcome,
                actual,
                req.text("evidence")?,
                req.opt_text("provider_reference")?,
                id
            ],
        )?;
        if let Some(model) = req.opt_text("reported_model")? {
            self.observe_model(string(&effect["attempt"]), model, true)?;
        }
        let mut result = view(&self.agent_record("effect", id)?);
        let attempt = self.agent_record("attempt", string(&effect["attempt"]))?;
        result["model_status"] = attempt["model_status"].clone();
        result["authority"] = json!(if attempt["state"] == "live" {
            "live"
        } else {
            "revoked"
        });
        result["cap_exceeded"] = json!(actual.is_some_and(|n| n > number(&effect["maximum"])));
        Ok(result)
    }
}
