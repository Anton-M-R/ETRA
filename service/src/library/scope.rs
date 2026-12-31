//! Exact comparison of a scope with recorded facts. Missing knowledge stays unknown.
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Scope {
    pub roles: BTreeSet<String>,
    pub conditions: BTreeMap<String, Condition>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Condition {
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    above: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    below: Option<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    any_of: BTreeSet<String>,
}

/// One recorded property of a local subject. Numbers need a unit. Text has none.
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    basis: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<String>,
}

#[derive(Default, Clone)]
pub struct Subject {
    pub roles: BTreeSet<String>,
    pub roles_complete: bool,
    pub conditions: BTreeMap<String, Fact>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    Inside,
    Outside,
    Unknown,
}

/// Compare plain decimals of any length without rounding.
fn compare(a: &str, b: &str) -> Ordering {
    fn split(s: &str) -> (bool, &str, &str) {
        let (negative, digits) = s.strip_prefix('-').map_or((false, s), |d| (true, d));
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let whole = whole.trim_start_matches('0');
        let fraction = fraction.trim_end_matches('0');
        let zero = whole.is_empty() && fraction.is_empty();
        (negative && !zero, whole, fraction)
    }
    let ((na, wa, fa), (nb, wb, fb)) = (split(a), split(b));
    let size = (wa.len(), wa, fa).cmp(&(wb.len(), wb, fb));
    match (na, nb) {
        (false, true) => Ordering::Greater,
        (true, false) => Ordering::Less,
        (true, true) => size.reverse(),
        (false, false) => size,
    }
}

fn decimal(s: &Option<String>) -> Result<()> {
    if let Some(s) = s {
        let digits = s.strip_prefix('-').unwrap_or(s);
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
        let plain = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
        ensure!(
            plain(whole) && plain(fraction),
            "expected a plain decimal string: {s:?}"
        );
    }
    Ok(())
}

fn named(s: &str) -> Result<()> {
    ensure!(!s.trim().is_empty(), "empty name in scope");
    Ok(())
}

impl Scope {
    pub fn is_unbounded(&self) -> bool {
        self.roles.is_empty() && self.conditions.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        self.roles.iter().try_for_each(|r| named(r))?;
        for (name, c) in &self.conditions {
            named(name)?;
            c.validate()
                .with_context(|| format!("invalid condition {name}"))?;
        }
        Ok(())
    }

    /// Return the reasons for any answer other than inside. A known consumer
    /// passes linked, because its recorded use replaces a match on roles.
    pub fn check(&self, subject: &Subject, linked: bool) -> (Match, Vec<String>) {
        let mut outside = Vec::new();
        let mut unknown = Vec::new();
        if self.is_unbounded() && !linked {
            unknown.push("unbounded scope".to_owned());
        }
        for role in self.roles.difference(&subject.roles) {
            if linked {
                continue;
            }
            if subject.roles_complete {
                outside.push(format!("lacks role {role}"));
            } else {
                unknown.push(format!("role {role} not established"));
            }
        }
        for (name, condition) in &self.conditions {
            match subject.conditions.get(name).map(|f| condition.check(f)) {
                Some((Match::Inside, _)) => (),
                Some((Match::Outside, _)) => outside.push(format!("{name} outside scope")),
                Some((Match::Unknown, why)) => unknown.push(format!("{name} {why}")),
                None => unknown.push(format!("{name} not recorded")),
            }
        }
        if !outside.is_empty() {
            (Match::Outside, outside)
        } else if !unknown.is_empty() {
            (Match::Unknown, unknown)
        } else {
            (Match::Inside, vec![])
        }
    }
}

impl Condition {
    fn validate(&self) -> Result<()> {
        let limits = [&self.min, &self.above, &self.max, &self.below];
        limits.into_iter().try_for_each(decimal)?;
        let bounded = limits.iter().any(|l| l.is_some());
        if self.any_of.is_empty() {
            named(
                self.unit
                    .as_deref()
                    .context("a numeric limit needs a unit")?,
            )?;
            ensure!(bounded, "no limit or any_of");
            ensure!(
                self.min.is_none() || self.above.is_none(),
                "use min or above"
            );
            ensure!(
                self.max.is_none() || self.below.is_none(),
                "use max or below"
            );
            let low = self.min.as_ref().or(self.above.as_ref());
            let high = self.max.as_ref().or(self.below.as_ref());
            if let (Some(low), Some(high)) = (low, high) {
                let order = compare(low, high);
                let closed = self.min.is_some() && self.max.is_some();
                ensure!(
                    order == Ordering::Less || order == Ordering::Equal && closed,
                    "empty range"
                );
            }
        } else {
            ensure!(!bounded && self.unit.is_none(), "any_of takes no range");
            self.any_of.iter().try_for_each(|v| named(v))?;
        }
        Ok(())
    }

    fn check(&self, fact: &Fact) -> (Match, &'static str) {
        if fact.unit != self.unit {
            return (Match::Unknown, "has a different unit or kind");
        }
        if let Some(text) = fact.value.as_ref().filter(|_| fact.unit.is_none()) {
            let found = self.any_of.contains(text);
            return (if found { Match::Inside } else { Match::Outside }, "");
        }
        let low = fact.value.as_ref().or(fact.min.as_ref());
        let high = fact.value.as_ref().or(fact.max.as_ref());
        // Whether one end of the fact satisfies one limit. None means unbounded.
        let end = |end: Option<&String>, closed: &Option<String>, open: &Option<String>, sign| {
            let inner = |limit: &String, equal: bool| {
                end.is_some_and(|e| {
                    let order = compare(e, limit);
                    order == sign || equal && order == Ordering::Equal
                })
            };
            closed.as_ref().is_none_or(|l| inner(l, true))
                && open.as_ref().is_none_or(|l| inner(l, false))
        };
        let lower = |e| end(e, &self.min, &self.above, Ordering::Greater);
        let upper = |e| end(e, &self.max, &self.below, Ordering::Less);
        if lower(low) && upper(high) {
            (Match::Inside, "")
        } else if high.is_some() && !lower(high) || low.is_some() && !upper(low) {
            (Match::Outside, "")
        } else {
            (Match::Unknown, "straddles the scope")
        }
    }
}

impl Fact {
    pub fn validate(&self) -> Result<()> {
        named(&self.basis).context("a fact needs a basis")?;
        let Some(unit) = &self.unit else {
            ensure!(
                self.min.is_none() && self.max.is_none(),
                "a range needs a unit"
            );
            return named(self.value.as_deref().context("a fact needs a value")?);
        };
        named(unit)?;
        [&self.value, &self.min, &self.max]
            .into_iter()
            .try_for_each(decimal)?;
        let range = self.min.is_some() || self.max.is_some();
        ensure!(self.value.is_some() != range, "use a value or a range");
        if let (Some(min), Some(max)) = (&self.min, &self.max) {
            ensure!(compare(min, max) != Ordering::Greater, "empty range");
        }
        Ok(())
    }
}
