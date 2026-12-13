//! SR-153: reviewed projections of existing owned local tables, never live stock.
//!
//! Integration: `pin` captures a current exact table revision; `review` binds an
//! explicit Spec to it; display `Review::projection`, then take the review from
//! State before `confirm`. Persist the returned Projection through shared wiring.
//! On reopen/display/export call `validate_current`; suppress values on failure.
//! `export` returns exact bounded JSON, not file-writing or destination approval.
//! Confirm and persist within the same shared store transaction. These read-only
//! contracts do not persist a review receipt or authorize a later unvalidated save.
//! Inventory selects the complete table; metrics select their explicit date
//! periods. Existing SR-141 widget filters are not implicitly inherited: shared
//! wiring must label this Spec's scope rather than claim those filtered results.
//! No migrations, monitoring, provider calls, stock mutation or replenishment.
use crate::table_store::{self, Table};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

pub const MAX_EXPORT_BYTES: usize = 256 * 1024;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn label(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= 120 && !s.chars().any(char::is_control)
}
fn date(s: &str) -> bool {
    s.parse::<jiff::civil::Date>()
        .is_ok_and(|d| d.to_string() == s && (1970..=2100).contains(&d.year()))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub table_id: i64,
    pub owner: i64,
    pub revision: i64,
    /// Existing table-history digest includes exact title, data and formulas.
    pub digest: String,
}
fn current(c: &Connection, bot: i64, chat: i64, id: i64) -> rusqlite::Result<(Table, Source)> {
    if crate::dispatch_pause::get(c)?.paused {
        return Err(invalid());
    }
    let t = table_store::list(c, bot)?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(invalid)?;
    let history = table_store::history(c, bot, chat, &t)?;
    let v = history.first().ok_or_else(invalid)?;
    let source = Source {
        table_id: t.id,
        owner: t.bot,
        revision: t.revision,
        digest: v.digest.clone(),
    };
    Ok((t, source))
}
pub fn pin(c: &Connection, bot: i64, chat: i64, table_id: i64) -> rusqlite::Result<Source> {
    Ok(current(c, bot, chat, table_id)?.1)
}
/// Units are exact source labels, never converted. Currency amounts are integers
/// in the explicitly reviewed minor unit (USD + 2 means cents, not dollars).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Unit {
    Count,
    Quantity(String),
    CurrencyMinor { code: String, minor_digits: u8 },
    Unknown,
}
impl Unit {
    fn source_label(&self) -> rusqlite::Result<&str> {
        match self {
            Self::Count => Ok("count"),
            Self::Quantity(s) if label(s) => Ok(s),
            Self::CurrencyMinor { code, minor_digits }
                if code.len() == 3
                    && code.bytes().all(|b| b.is_ascii_uppercase())
                    && *minor_digits <= 6 =>
            {
                Ok(code)
            }
            Self::Unknown => Ok(""),
            _ => Err(invalid()),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measure {
    pub column: String,
    pub unit_column: String,
    pub unit: Unit,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Calculation {
    Sum(Measure),
    Mean(Measure),
    /// Ratio of sums across the same exact selected rows. No implicit percent.
    Ratio {
        numerator: Measure,
        denominator: Measure,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub name: String,
    pub date_column: String,
    /// Inclusive supplied calendar dates, without a timezone/clock inference.
    pub start: String,
    pub end: String,
    pub calculation: Calculation,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub sku: String,
    pub title: String,
    pub quantity: String,
    pub threshold: Option<String>,
    pub unit: Option<String>,
    pub location: Option<String>,
    pub observed: Option<String>,
    pub as_of: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub source: Source,
    pub inventory: Option<Inventory>,
    pub metrics: Vec<Metric>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Value {
    Unknown,
    Integer(i64),
    /// Exact unreduced fraction avoids rounding currency and count arithmetic.
    Fraction {
        numerator: i64,
        denominator: i64,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricValue {
    pub name: String,
    pub value: Value,
    pub selected_rows: Vec<usize>,
    pub missing_numerator: usize,
    pub missing_denominator: usize,
    pub unknown_unit: bool,
    pub numerator_sum: Option<i64>,
    pub denominator_sum: Option<i64>,
    pub observations: Vec<MetricObservation>,
}
/// Exact selected cell text supports independent arithmetic inspection of an
/// export without inventing observations or exporting unrelated table columns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricObservation {
    pub source_row: usize,
    pub supplied_date: String,
    pub numerator_text: String,
    pub denominator_text: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockRow {
    pub source_row: usize,
    pub sku: String,
    pub title: String,
    pub location: Option<String>,
    /// Empty source unit/date stays unknown. No cross-unit totals are produced.
    pub unit: Option<String>,
    pub observed: Option<String>,
    pub quantity: Option<i64>,
    pub threshold: Option<i64>,
    pub below_supplied_threshold: Option<bool>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    pub format: String,
    pub evidence_basis: String,
    pub bot: i64,
    pub chat: i64,
    pub pause_revision: i64,
    pub spec: Spec,
    pub inventory: Vec<StockRow>,
    pub metrics: Vec<MetricValue>,
}
fn column(t: &Table, name: &str) -> rusqlite::Result<usize> {
    let mut found = t
        .data
        .columns
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_str() == name);
    let i = found.next().ok_or_else(invalid)?.0;
    if found.next().is_some() {
        return Err(invalid());
    }
    Ok(i)
}
fn integer(s: &str) -> rusqlite::Result<Option<i64>> {
    if s.is_empty() {
        return Ok(None);
    }
    // Whitespace, decimals, text, nonfinite and overflowing input deny, not zero.
    if s.trim() != s {
        return Err(invalid());
    }
    s.parse().map(Some).map_err(|_| invalid())
}
fn nonnegative(s: &str) -> rusqlite::Result<Option<i64>> {
    let n = integer(s)?;
    if n.is_some_and(|n| n < 0) {
        return Err(invalid());
    }
    Ok(n)
}
fn stock(t: &Table, cfg: &Inventory) -> rusqlite::Result<Vec<StockRow>> {
    if !date(&cfg.as_of) {
        return Err(invalid());
    }
    let names = [&cfg.sku, &cfg.title, &cfg.quantity];
    let mut unique: BTreeSet<&str> = names.iter().map(|s| s.as_str()).collect();
    if unique.len() != names.len() {
        return Err(invalid());
    }
    for name in [&cfg.threshold, &cfg.unit, &cfg.location, &cfg.observed]
        .into_iter()
        .flatten()
    {
        if !unique.insert(name.as_str()) {
            return Err(invalid());
        }
    }
    let [sku, title, quantity]: [usize; 3] = names
        .map(|s| column(t, s))
        .into_iter()
        .collect::<rusqlite::Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| invalid())?;
    let optional = |n: &Option<String>| n.as_ref().map(|n| column(t, n)).transpose();
    let threshold = optional(&cfg.threshold)?;
    let unit = optional(&cfg.unit)?;
    let location = optional(&cfg.location)?;
    let observed = optional(&cfg.observed)?;
    let mut seen = BTreeSet::new();
    t.data
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let supplied = |j: Option<usize>| j.map(|j| r[j].as_str()).filter(|s| !s.is_empty());
            let u = supplied(unit);
            let l = supplied(location);
            let d = supplied(observed);
            if !label(&r[sku])
                || !label(&r[title])
                || u.is_some_and(|s| !label(s))
                || l.is_some_and(|s| !label(s))
                || d.is_some_and(|s| !date(s) || s > cfg.as_of.as_str())
                || !seen.insert((r[sku].as_str(), l, u))
            {
                return Err(invalid());
            }
            let q = nonnegative(&r[quantity])?;
            let k = threshold.map(|j| nonnegative(&r[j])).transpose()?.flatten();
            Ok(StockRow {
                source_row: i + 1,
                sku: r[sku].clone(),
                title: r[title].clone(),
                location: l.map(String::from),
                unit: u.map(String::from),
                observed: d.map(String::from),
                quantity: q,
                threshold: k,
                below_supplied_threshold: u.and(q.zip(k).map(|(q, k)| q < k)),
            })
        })
        .collect()
}

fn measure(
    t: &Table,
    m: &Measure,
    rows: &[usize],
    denominator: bool,
) -> rusqlite::Result<(Option<i64>, usize)> {
    let value = column(t, &m.column)?;
    let unit = column(t, &m.unit_column)?;
    if value == unit {
        return Err(invalid());
    }
    let expected = m.unit.source_label()?;
    let mut sum = 0i64;
    let mut missing = 0;
    for &i in rows {
        let r = &t.data.rows[i - 1];
        if r[unit] != expected {
            return Err(invalid());
        }
        match integer(&r[value])? {
            Some(n) => {
                if denominator && n <= 0 {
                    return Err(invalid());
                }
                sum = sum.checked_add(n).ok_or_else(invalid)?;
            }
            None => missing += 1,
        }
    }
    Ok((
        (!rows.is_empty() && missing == 0 && m.unit != Unit::Unknown).then_some(sum),
        missing,
    ))
}
fn metric(t: &Table, cfg: &Metric) -> rusqlite::Result<MetricValue> {
    if !label(&cfg.name) || !date(&cfg.start) || !date(&cfg.end) || cfg.start > cfg.end {
        return Err(invalid());
    }
    let time = column(t, &cfg.date_column)?;
    let mut rows = vec![];
    for (i, r) in t.data.rows.iter().enumerate() {
        // Undated or invalid rows cannot silently disappear from a period.
        if !date(&r[time]) {
            return Err(invalid());
        }
        if r[time] >= cfg.start && r[time] <= cfg.end {
            rows.push(i + 1);
        }
    }
    let (n, d) = match &cfg.calculation {
        Calculation::Sum(m) | Calculation::Mean(m) => (m, None),
        Calculation::Ratio {
            numerator,
            denominator,
        } => (numerator, Some(denominator)),
    };
    if n.column == cfg.date_column
        || n.unit_column == cfg.date_column
        || d.is_some_and(|m| m.column == cfg.date_column || m.unit_column == cfg.date_column)
    {
        return Err(invalid());
    }
    let (ns, missing_numerator) = measure(t, n, &rows, false)?;
    let (ds, missing_denominator) = match d {
        Some(m) => measure(t, m, &rows, true)?,
        None => (None, 0),
    };
    let numerator_column = column(t, &n.column)?;
    let denominator_column = d.map(|m| column(t, &m.column)).transpose()?;
    let observations = rows
        .iter()
        .map(|&i| {
            let r = &t.data.rows[i - 1];
            MetricObservation {
                source_row: i,
                supplied_date: r[time].clone(),
                numerator_text: r[numerator_column].clone(),
                denominator_text: denominator_column.map(|j| r[j].clone()),
            }
        })
        .collect();
    let value = match &cfg.calculation {
        Calculation::Sum(_) => ns.map(Value::Integer),
        Calculation::Mean(_) => ns.map(|n| Value::Fraction {
            numerator: n,
            denominator: rows.len() as i64,
        }),
        Calculation::Ratio { .. } => ns.zip(ds).map(|(n, d)| Value::Fraction {
            numerator: n,
            denominator: d,
        }),
    }
    .unwrap_or(Value::Unknown);
    Ok(MetricValue {
        name: cfg.name.clone(),
        value,
        selected_rows: rows,
        missing_numerator,
        missing_denominator,
        unknown_unit: n.unit == Unit::Unknown || d.is_some_and(|m| m.unit == Unit::Unknown),
        numerator_sum: ns,
        denominator_sum: ds,
        observations,
    })
}
fn project(c: &Connection, bot: i64, chat: i64, spec: &Spec) -> rusqlite::Result<Projection> {
    if spec.metrics.len() > 16 || (spec.inventory.is_none() && spec.metrics.is_empty()) {
        return Err(invalid());
    }
    let (t, source) = current(c, bot, chat, spec.source.table_id)?;
    if source != spec.source {
        return Err(invalid());
    }
    t.data.validate().map_err(|_| invalid())?;
    let mut names = BTreeSet::new();
    let mut metrics = vec![];
    for m in &spec.metrics {
        if !names.insert(&m.name) {
            return Err(invalid());
        }
        metrics.push(metric(&t, m)?);
    }
    Ok(Projection {
        format: "tara.inventory-business-dashboard.v1".into(),
        evidence_basis: "supplied-local-table-only; not live stock or merchant observations".into(),
        bot,
        chat,
        pause_revision: crate::dispatch_pause::get(c)?.revision,
        spec: spec.clone(),
        inventory: spec
            .inventory
            .as_ref()
            .map(|s| stock(&t, s))
            .transpose()?
            .unwrap_or_default(),
        metrics,
    })
}
/// Noncloneable, expiring exact preview. Taking it consumes every confirmation
/// attempt, including wrong nonce/stale/expired attempts. No durable authority.
pub struct Review {
    projection: Projection,
    nonce: String,
    until: Instant,
}
impl Review {
    pub fn projection(&self) -> &Projection {
        &self.projection
    }
}
pub fn review(
    c: &Connection,
    bot: i64,
    chat: i64,
    spec: &Spec,
    nonce: &str,
) -> rusqlite::Result<Review> {
    if nonce.len() < 16
        || nonce.len() > 128
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(invalid());
    }
    let projection = project(c, bot, chat, spec)?;
    bounded(&projection)?;
    Ok(Review {
        projection,
        nonce: nonce.into(),
        until: Instant::now() + Duration::from_secs(300),
    })
}
pub fn confirm(
    c: &Connection,
    bot: i64,
    chat: i64,
    r: Review,
    nonce: &str,
) -> rusqlite::Result<Projection> {
    if nonce != r.nonce || Instant::now() >= r.until {
        return Err(invalid());
    }
    validate_current(c, bot, chat, &r.projection)?;
    Ok(r.projection)
}
pub fn validate_current(
    c: &Connection,
    bot: i64,
    chat: i64,
    p: &Projection,
) -> rusqlite::Result<()> {
    if p.bot != bot || p.chat != chat || project(c, bot, chat, &p.spec)? != *p {
        return Err(invalid());
    }
    Ok(())
}
fn bounded(p: &Projection) -> rusqlite::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(p).map_err(|_| invalid())?;
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err(invalid());
    }
    Ok(bytes)
}
pub fn export(c: &Connection, bot: i64, chat: i64, p: &Projection) -> rusqlite::Result<Vec<u8>> {
    validate_current(c, bot, chat, p)?;
    bounded(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    const NONCE: &str = "inventory-review-153";
    fn fixture() -> (Connection, Spec) {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1),(12,0);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        let data = crate::artifact_table::ArtifactTable::new(
            [
                "SKU",
                "Title",
                "Quantity",
                "Threshold",
                "Unit",
                "Location",
                "Observed",
                "Sales",
                "Currency",
                "Orders",
                "Order unit",
            ]
            .map(String::from)
            .to_vec(),
            [
                [
                    "A",
                    "Paper",
                    "0",
                    "3",
                    "box",
                    "Shelf",
                    "2026-12-01",
                    "1500",
                    "USD",
                    "3",
                    "count",
                ],
                [
                    "B",
                    "Pens",
                    "",
                    "",
                    "box",
                    "Shelf",
                    "2026-12-02",
                    "-300",
                    "USD",
                    "2",
                    "count",
                ],
            ]
            .map(|r| r.map(String::from).to_vec())
            .to_vec(),
        )
        .unwrap();
        table_store::save(&tx, 0, 10, None, "Supplied local fixture", &data).unwrap();
        tx.commit().unwrap();
        let t = table_store::list(&c, 0).unwrap().remove(0);
        let spec = Spec {
            source: pin(&c, 0, 10, t.id).unwrap(),
            inventory: Some(Inventory {
                sku: "SKU".into(),
                title: "Title".into(),
                quantity: "Quantity".into(),
                threshold: Some("Threshold".into()),
                unit: Some("Unit".into()),
                location: Some("Location".into()),
                observed: Some("Observed".into()),
                as_of: "2026-12-03".into(),
            }),
            metrics: vec![Metric {
                name: "Supplied net sales".into(),
                date_column: "Observed".into(),
                start: "2026-12-01".into(),
                end: "2026-12-02".into(),
                calculation: Calculation::Sum(sales()),
            }],
        };
        (c, spec)
    }
    fn sales() -> Measure {
        Measure {
            column: "Sales".into(),
            unit_column: "Currency".into(),
            unit: Unit::CurrencyMinor {
                code: "USD".into(),
                minor_digits: 2,
            },
        }
    }
    fn orders() -> Measure {
        Measure {
            column: "Orders".into(),
            unit_column: "Order unit".into(),
            unit: Unit::Count,
        }
    }
    fn change(c: &mut Connection, row: usize, col: usize, value: &str) {
        let tx = c.transaction().unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut data = t.data.clone();
        data.rows[row][col] = value.into();
        table_store::save(&tx, 0, 10, Some(&t), &t.title, &data).unwrap();
        tx.commit().unwrap();
    }
    fn repin(c: &Connection, s: &mut Spec) {
        s.source = pin(c, 0, 10, s.source.table_id).unwrap();
    }
    fn accepted(c: &Connection, s: &Spec) -> Projection {
        confirm(c, 0, 10, review(c, 0, 10, s, NONCE).unwrap(), NONCE).unwrap()
    }
    #[test]
    fn reviewed_source_inventory_unknown_zero_and_exact_export() {
        let (c, s) = fixture();
        let p = accepted(&c, &s);
        assert_eq!(p.inventory[0].quantity, Some(0));
        assert_eq!(p.inventory[0].below_supplied_threshold, Some(true));
        assert_eq!(p.inventory[1].quantity, None);
        assert_eq!(p.inventory[1].below_supplied_threshold, None);
        assert_eq!(p.metrics[0].value, Value::Integer(1200));
        let bytes = export(&c, 0, 10, &p).unwrap();
        let decoded: Projection = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded, p);
        assert_eq!(decoded.spec.source.revision, 1);
        assert_eq!(decoded.spec.source.digest.len(), 64);
        assert_eq!(decoded.metrics[0].selected_rows, [1, 2]);
        assert_eq!(
            decoded.spec.metrics[0].calculation,
            Calculation::Sum(sales())
        );
        assert_eq!(decoded.spec.metrics[0].start, "2026-12-01");
    }
    #[test]
    fn exact_mean_and_ratio_do_not_round_minor_currency() {
        let (c, mut s) = fixture();
        s.metrics[0].calculation = Calculation::Mean(sales());
        assert_eq!(
            accepted(&c, &s).metrics[0].value,
            Value::Fraction {
                numerator: 1200,
                denominator: 2
            }
        );
        s.metrics[0].calculation = Calculation::Ratio {
            numerator: sales(),
            denominator: orders(),
        };
        let p = accepted(&c, &s);
        assert_eq!(
            p.metrics[0].value,
            Value::Fraction {
                numerator: 1200,
                denominator: 5
            }
        );
        assert_eq!(p.metrics[0].denominator_sum, Some(5));
    }
    #[test]
    fn incomplete_empty_and_unknown_unit_are_unknown_not_partial_totals() {
        let (mut c, mut s) = fixture();
        change(&mut c, 1, 7, "");
        repin(&c, &mut s);
        let p = accepted(&c, &s);
        assert_eq!(p.metrics[0].value, Value::Unknown);
        assert_eq!(p.metrics[0].missing_numerator, 1);
        assert_eq!(p.metrics[0].numerator_sum, None);
        s.metrics[0].start = "2026-11-01".into();
        s.metrics[0].end = "2026-11-30".into();
        assert_eq!(accepted(&c, &s).metrics[0].value, Value::Unknown);
        change(&mut c, 0, 8, "");
        change(&mut c, 1, 8, "");
        repin(&c, &mut s);
        s.metrics[0].start = "2026-12-01".into();
        s.metrics[0].end = "2026-12-02".into();
        s.metrics[0].calculation = Calculation::Sum(Measure {
            unit: Unit::Unknown,
            ..sales()
        });
        let p = accepted(&c, &s);
        assert!(p.metrics[0].unknown_unit);
        assert_eq!(p.metrics[0].value, Value::Unknown);
    }
    #[test]
    fn zero_negative_text_nonfinite_and_overflow_denominators_deny() {
        for value in [
            "0",
            "-1",
            "NaN",
            "inf",
            "text",
            "1.5",
            "9223372036854775808",
            " 2",
        ] {
            let (mut c, mut s) = fixture();
            change(&mut c, 0, 9, value);
            repin(&c, &mut s);
            s.metrics[0].calculation = Calculation::Ratio {
                numerator: sales(),
                denominator: orders(),
            };
            assert!(review(&c, 0, 10, &s, NONCE).is_err(), "{value}");
        }
        let (mut c, mut s) = fixture();
        change(&mut c, 0, 9, "9223372036854775807");
        repin(&c, &mut s);
        s.metrics[0].calculation = Calculation::Ratio {
            numerator: sales(),
            denominator: orders(),
        };
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
        change(&mut c, 0, 9, "");
        repin(&c, &mut s);
        let p = accepted(&c, &s);
        assert_eq!(p.metrics[0].value, Value::Unknown);
        assert_eq!(p.metrics[0].missing_denominator, 1);
    }
    #[test]
    fn stale_foreign_archived_changed_pause_and_tampered_export_deny() {
        let (mut c, mut s) = fixture();
        let p = accepted(&c, &s);
        for (bot, chat) in [(1, 11), (0, 11), (0, 12)] {
            assert!(export(&c, bot, chat, &p).is_err());
        }
        let mut forged = p.clone();
        forged.metrics[0].value = Value::Integer(999);
        assert!(export(&c, 0, 10, &forged).is_err());
        c.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(export(&c, 0, 10, &p).is_err());
        c.execute("DELETE FROM archived_conversations", []).unwrap();
        let r = review(&c, 0, 10, &s, NONCE).unwrap();
        c.execute(
            "UPDATE workspace_dispatch_pause SET revision=revision+2",
            [],
        )
        .unwrap();
        assert!(confirm(&c, 0, 10, r, NONCE).is_err());
        assert!(export(&c, 0, 10, &p).is_err());
        change(&mut c, 0, 7, "1700");
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
        repin(&c, &mut s);
        assert_eq!(accepted(&c, &s).metrics[0].value, Value::Integer(1400));
        c.execute("UPDATE workspace_dispatch_pause SET paused=1", [])
            .unwrap();
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
    }
    #[test]
    fn nonce_expiry_and_source_change_deny_confirmation() {
        let (mut c, s) = fixture();
        let r = review(&c, 0, 10, &s, NONCE).unwrap();
        assert!(confirm(&c, 0, 10, r, "wrong").is_err());
        let mut r = review(&c, 0, 10, &s, NONCE).unwrap();
        r.until = Instant::now();
        assert!(confirm(&c, 0, 10, r, NONCE).is_err());
        let r = review(&c, 0, 10, &s, NONCE).unwrap();
        change(&mut c, 0, 2, "1");
        assert!(confirm(&c, 0, 10, r, NONCE).is_err());
    }
    #[test]
    fn mismatched_units_currency_time_columns_and_duplicate_stock_deny() {
        for (col, value) in [
            (8, "EUR"),
            (6, ""),
            (6, "2026-02-30"),
            (6, "2026-12-04"),
            (2, "-1"),
            (0, "B"),
        ] {
            let (mut c, mut s) = fixture();
            change(&mut c, 0, col, value);
            repin(&c, &mut s);
            assert!(review(&c, 0, 10, &s, NONCE).is_err(), "{col} {value}");
        }
        let (c, mut s) = fixture();
        s.metrics[0].date_column = "Missing".into();
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
        s.metrics[0].date_column = "Observed".into();
        s.metrics[0].calculation = Calculation::Sum(Measure {
            unit: Unit::CurrencyMinor {
                code: "usd".into(),
                minor_digits: 2,
            },
            ..sales()
        });
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
    }
    #[test]
    fn missing_inventory_unit_date_retains_unknown_and_no_threshold_claim() {
        let (mut c, mut s) = fixture();
        s.metrics.clear();
        change(&mut c, 0, 4, "");
        change(&mut c, 0, 6, "");
        repin(&c, &mut s);
        let p = accepted(&c, &s);
        assert_eq!(p.inventory[0].unit, None);
        assert_eq!(p.inventory[0].observed, None);
        assert_eq!(p.inventory[0].below_supplied_threshold, None);
        assert_eq!(p.inventory[0].quantity, Some(0));
    }
    #[test]
    fn existing_four_column_template_projects_without_inventing_metadata() {
        let (mut c, _) = fixture();
        let data = super::super::build_inventory_table(&[super::super::InventoryItem {
            sku: "OLD",
            title: "Recorded item",
            recorded_quantity: Some(4),
            reorder_threshold: Some(5),
        }])
        .unwrap();
        let tx = c.transaction().unwrap();
        table_store::save(&tx, 0, 10, None, "Legacy inventory", &data).unwrap();
        tx.commit().unwrap();
        let t = table_store::list(&c, 0).unwrap().remove(0);
        let mut s = Spec {
            source: pin(&c, 0, 10, t.id).unwrap(),
            inventory: Some(Inventory {
                sku: "SKU".into(),
                title: "Title".into(),
                quantity: "Recorded quantity".into(),
                threshold: Some("Reorder threshold".into()),
                unit: None,
                location: None,
                observed: None,
                as_of: "2026-12-03".into(),
            }),
            metrics: vec![],
        };
        let p = accepted(&c, &s);
        assert_eq!(p.inventory[0].quantity, Some(4));
        assert_eq!(p.inventory[0].threshold, Some(5));
        assert_eq!(p.inventory[0].location, None);
        assert_eq!(p.inventory[0].unit, None);
        assert_eq!(p.inventory[0].observed, None);
        assert_eq!(p.inventory[0].below_supplied_threshold, None);
        s.inventory.as_mut().unwrap().title = "SKU".into();
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
    }
    #[test]
    fn exact_observation_cells_overflow_source_digest_and_history_integrity() {
        let (mut c, mut s) = fixture();
        let p = accepted(&c, &s);
        assert_eq!(p.metrics[0].observations[0].numerator_text, "1500");
        assert_eq!(p.metrics[0].observations[1].numerator_text, "-300");
        let mut forged = p.clone();
        forged.metrics[0].observations[0].numerator_text = "9000".into();
        assert!(export(&c, 0, 10, &forged).is_err());
        s.source.digest = "0".repeat(64);
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
        change(&mut c, 0, 7, "-9223372036854775808");
        repin(&c, &mut s);
        assert!(review(&c, 0, 10, &s, NONCE).is_err());
        c.execute_batch("DROP TRIGGER table_versions_immutable; UPDATE local_table_versions SET digest=printf('%064d',0);").unwrap();
        assert!(pin(&c, 0, 10, s.source.table_id).is_err());
    }
}
