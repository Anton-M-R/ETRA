//! Linear interval arithmetic. One tick is 10^-9 of a base unit. Conversion
//! and equality are exact. Decline values outside this representation.
use super::{BTreeMap, Result, bail, ensure};
use anyhow::Context;

const SCALE: i128 = 1_000_000_000;

#[derive(Clone, Copy)]
pub(super) struct Unit<'a> {
    dimension: &'a str,
    scale: i128,
}

impl<'a> Unit<'a> {
    pub fn parse(name: &'a str) -> Result<Self> {
        let (dimension, scale) = match name {
            "ns" => ("s", 1),
            "us" => ("s", 1_000),
            "ms" => ("s", 1_000_000),
            "um" => ("m", 1_000),
            "mm" => ("m", 1_000_000),
            "cm" => ("m", 10_000_000),
            "mg" => ("kg", 1_000),
            "g" => ("kg", 1_000_000),
            "mW" => ("W", 1_000_000),
            "mV" => ("V", 1_000_000),
            "mA" => ("A", 1_000_000),
            "uA" => ("A", 1_000),
            "kW" => ("W", SCALE * 1000),
            "kHz" => ("Hz", SCALE * 1000),
            "kPa" => ("Pa", SCALE * 1000),
            "1" | "W" | "V" | "A" | "s" | "kg" | "m" | "ppm" | "Hz" | "Pa" | "N" | "N.s"
            | "degC" | "K" | "ohm" | "J" | "rad" | "count" => (name, SCALE),
            _ if name.starts_with("local:") && name.len() > 6 => (name, SCALE),
            _ => bail!("unsupported unit {name:?}"),
        };
        Ok(Self { dimension, scale })
    }

    pub fn compatible(self, name: &str) -> Result<()> {
        ensure!(
            self.dimension == Unit::parse(name)?.dimension,
            "incompatible unit {name} for {}",
            self.dimension
        );
        Ok(())
    }

    pub fn ticks(self, raw: &str) -> Result<i128> {
        let magnitude = raw.strip_prefix('-').unwrap_or(raw);
        let (whole, fraction) = magnitude.split_once('.').unwrap_or((magnitude, ""));
        ensure!(
            !whole.is_empty()
                && whole
                    .bytes()
                    .chain(fraction.bytes())
                    .all(|b| b.is_ascii_digit())
                && !magnitude.ends_with('.')
                && fraction.len() <= 12,
            "invalid decimal {raw:?}"
        );
        let places = 10i128.pow(fraction.len() as u32);
        let scaled = format!("{whole}{fraction}")
            .parse::<i128>()?
            .checked_mul(self.scale)
            .context("decimal overflow")?;
        ensure!(
            scaled % places == 0,
            "insufficient precision for {raw} in {}",
            self.dimension
        );
        let n = scaled / places;
        // Bound each term so summing even usize::MAX terms fits i128.
        ensure!(n <= i64::MAX as i128, "quantity out of range {raw}");
        Ok(if raw.starts_with('-') { -n } else { n })
    }

    pub fn display(self, n: i128) -> String {
        let sign = if n < 0 { "-" } else { "" };
        let magnitude = n.unsigned_abs();
        let scale = self.scale as u128;
        let whole = magnitude / scale;
        let remainder = magnitude % scale;
        if remainder == 0 {
            return format!("{sign}{whole}");
        }
        let digits = format!("{:0width$}", remainder, width = scale.ilog10() as usize);
        format!("{sign}{whole}.{}", digits.trim_end_matches('0'))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Interval {
    pub min: Option<i128>,
    pub max: Option<i128>,
    errors: BTreeMap<String, i128>,
}

impl Interval {
    pub fn bounds(min: Option<i128>, max: Option<i128>) -> Self {
        Self {
            min,
            max,
            errors: BTreeMap::new(),
        }
    }

    pub fn point(n: i128) -> Self {
        Self::bounds(Some(n), Some(n))
    }

    pub fn error(&mut self, origin: &str, coefficient: i128) -> Result<()> {
        ensure!(!origin.trim().is_empty(), "missing uncertainty origin");
        self.errors.insert(origin.into(), coefficient);
        Ok(())
    }

    pub fn add(&mut self, other: Self, subtract: bool) {
        let sign = if subtract { -1 } else { 1 };
        let (min, max) = if subtract {
            (other.max, other.min)
        } else {
            (other.min, other.max)
        };
        self.min = self.min.zip(min).map(|(a, b)| a + sign * b);
        self.max = self.max.zip(max).map(|(a, b)| a + sign * b);
        for (origin, coeff) in other.errors {
            *self.errors.entry(origin).or_default() += sign * coeff;
        }
    }

    pub fn resolve(&mut self) {
        let width: i128 = self.errors.values().map(|n| n.abs()).sum();
        self.min = self.min.map(|n| n - width);
        self.max = self.max.map(|n| n + width);
        self.errors.clear();
    }

    pub fn compare(&self, lower: Option<i128>, upper: Option<i128>) -> &'static str {
        if self.max.zip(lower).is_some_and(|(x, l)| x < l)
            || self.min.zip(upper).is_some_and(|(x, u)| x > u)
        {
            "violated"
        } else if lower.is_none_or(|l| self.min.is_some_and(|x| x >= l))
            && upper.is_none_or(|u| self.max.is_some_and(|x| x <= u))
        {
            "met"
        } else {
            "unresolved"
        }
    }
}

// Solve x = a - b/x exactly in fixed point. Do not select a root by testing
// compliance. Inputs are signed i64 ticks so the discriminant fits in i128.
pub(super) fn reciprocal(offset: &str, product: &str, domain: &[String; 2]) -> Result<Vec<i128>> {
    let unit = Unit::parse("1")?;
    let a = unit.ticks(offset)?;
    let b = unit.ticks(product)?;
    let (low, high) = (unit.ticks(&domain[0])?, unit.ticks(&domain[1])?);
    ensure!(low <= high, "reversed model domain");
    let disc = a * a - 4 * b * SCALE;
    ensure!(disc >= 0, "no real solution");
    let root = disc.isqrt();
    ensure!(
        root * root == disc && (a - root) % 2 == 0,
        "insufficient precision for exact roots"
    );
    let mut roots: Vec<_> = [(a - root) / 2, (a + root) / 2]
        .into_iter()
        .filter(|&x| x != 0 && (low..=high).contains(&x))
        .collect();
    roots.dedup();
    ensure!(!roots.is_empty(), "no admissible solution in domain");
    Ok(roots)
}
