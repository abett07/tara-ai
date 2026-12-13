//! SR-141: revision-bound local report selections on existing dashboard cards.
//!
//! Lead integration: use `open` for report rows/summary, never the unfiltered source.
//! Keep Option<SelectionReview> in State; clear on scope, editor, source, policy or
//! history changes, take before confirm, and bind the native callback to its nonce.
//! Text, finite inclusive number range, missing and present are explicit controls;
//! filters are ANDed with the existing exact text filter. Empty columns means all.
//! `export` returns bounded JSON bytes only: the shared reviewed create-new writer
//! must still bind source/destination and obtain its ordinary export confirmation.
use super::{Widget, atomic, invalid};
use crate::{grid_range_summary::RangeSummary, table_store::Table};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};

const MAX_CONFIG: usize = 8192;
pub const MAX_EXPORT_BYTES: usize = 256 * 1024;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Predicate {
    TextEquals(String),
    NumberRange {
        minimum: Option<f64>,
        maximum: Option<f64>,
    },
    Missing,
    Present,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnFilter {
    pub column: String,
    pub predicate: Predicate,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub filters: Vec<ColumnFilter>,
    /// Exact unique source names, in export/display order. Empty selects all.
    pub columns: Vec<String>,
}
fn encode(s: &Selection) -> rusqlite::Result<String> {
    if s.filters.len() > 4 || s.columns.len() > 16 {
        return Err(invalid());
    }
    for f in &s.filters {
        if f.column.trim().is_empty()
            || f.column.len() > 1024
            || f.column.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        match &f.predicate {
            Predicate::TextEquals(v)
                if v.len() > 1024
                    || v.chars()
                        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')) =>
            {
                return Err(invalid());
            }
            Predicate::NumberRange { minimum, maximum }
                if (minimum.is_none() && maximum.is_none())
                    || minimum.is_some_and(|v| !v.is_finite())
                    || maximum.is_some_and(|v| !v.is_finite())
                    || minimum.zip(*maximum).is_some_and(|(a, b)| a > b) =>
            {
                return Err(invalid());
            }
            _ => (),
        }
    }
    for (i, c) in s.columns.iter().enumerate() {
        if c.trim().is_empty()
            || c.len() > 1024
            || c.chars().any(char::is_control)
            || s.columns[..i].contains(c)
        {
            return Err(invalid());
        }
    }
    let raw = serde_json::to_string(s).map_err(|_| invalid())?;
    if raw.len() > MAX_CONFIG {
        return Err(invalid());
    }
    Ok(raw)
}
fn column(t: &Table, name: &str) -> rusqlite::Result<usize> {
    let mut indices = t
        .data
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| *c == name);
    let i = indices.next().ok_or_else(invalid)?.0;
    if indices.next().is_some() {
        return Err(invalid());
    }
    Ok(i)
}
pub(crate) fn compatible(s: &Selection, t: &Table) -> rusqlite::Result<()> {
    encode(s)?;
    t.data.validate().map_err(|_| invalid())?;
    for name in s.columns.iter().chain(s.filters.iter().map(|f| &f.column)) {
        column(t, name)?;
    }
    // A refresh cannot advance a typed numeric selection onto NaN/infinity.
    // Missing and ordinary text remain valid nonmatches, never numeric zero.
    for f in &s.filters {
        if matches!(f.predicate, Predicate::NumberRange { .. }) {
            let index = column(t, &f.column)?;
            for row in &t.data.rows {
                if row[index]
                    .trim()
                    .parse::<f64>()
                    .is_ok_and(|v| !v.is_finite())
                {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
}
fn digest(w: &Widget, raw: &str) -> rusqlite::Result<String> {
    Ok(crate::library::digest(
        format!("{}\n{raw}", super::raw(w)?).as_bytes(),
    ))
}
fn insert(tx: &Transaction<'_>, w: &Widget, s: &Selection) -> rusqlite::Result<()> {
    let raw = encode(s)?;
    tx.execute(
        "INSERT INTO local_dashboard_report_selections VALUES(?,?,?,?,?)",
        params![w.id, w.bot, w.revision, raw, digest(w, &raw)?],
    )?;
    Ok(())
}
/// Additive migration: one table, immutable update/delete and widget cleanup triggers.
/// Readiness must include these objects; run via dashboard_store::migrate in upgrade.
/// Legacy versions had only the existing text filter, so their extra selection is All.
pub(super) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='local_dashboard_report_selections')", [], |r| r.get(0))?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_dashboard_report_selections(widget_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),selection TEXT NOT NULL CHECK(length(CAST(selection AS BLOB))<=8192),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(widget_id,revision)) WITHOUT ROWID;
    CREATE TRIGGER IF NOT EXISTS dashboard_report_selection_immutable BEFORE UPDATE ON local_dashboard_report_selections BEGIN SELECT RAISE(ABORT,'immutable report selection'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_report_selection_no_delete BEFORE DELETE ON local_dashboard_report_selections WHEN EXISTS(SELECT 1 FROM local_dashboard_widgets WHERE id=OLD.widget_id) BEGIN SELECT RAISE(ABORT,'immutable report selection'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_report_selection_cleanup AFTER DELETE ON local_dashboard_widgets BEGIN DELETE FROM local_dashboard_report_selections WHERE widget_id=OLD.id; END;")?;
    let mut q = tx.prepare(
        "SELECT snapshot FROM local_dashboard_versions ORDER BY widget_id,revision LIMIT 8193",
    )?;
    let raw = q
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if raw.len() > 8192 {
        return Err(invalid());
    }
    for raw in raw {
        let w: Widget = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if !exists {
            insert(tx, &w, &Selection::default())?;
        }
        selection(tx, &w)?;
    }
    Ok(())
}
/// Exact historical selection; caller must separately establish current owner/chat.
/// Kept private to prevent historical data reads through an unscoped public helper.
pub(crate) fn selection(c: &Connection, w: &Widget) -> rusqlite::Result<Selection> {
    let (bot, raw, hash): (i64,String,String) = c.query_row(
        "SELECT bot_id,selection,digest FROM local_dashboard_report_selections WHERE widget_id=? AND revision=?",
        params![w.id,w.revision], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if raw.len() > MAX_CONFIG || bot != w.bot || digest(w, &raw)? != hash {
        return Err(invalid());
    }
    let s: Selection = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if encode(&s)? != raw {
        return Err(invalid());
    }
    Ok(s)
}
pub(super) fn advance(
    tx: &Transaction<'_>,
    old: Option<&Widget>,
    w: &Widget,
    t: &Table,
    override_selection: Option<&Selection>,
) -> rusqlite::Result<()> {
    let s = match override_selection {
        Some(s) => s.clone(),
        None => old
            .map(|w| selection(tx, w))
            .transpose()?
            .unwrap_or_default(),
    };
    compatible(&s, t)?;
    insert(tx, w, &s)
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReportRow {
    /// One-based source row, unaffected by filtering or column projection.
    pub source_row: usize,
    pub cells: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Projection {
    pub widget: Widget,
    pub selection: Selection,
    pub columns: Vec<String>,
    pub rows: Vec<ReportRow>,
    pub total: usize,
    pub matched: usize,
    pub omitted: usize,
    pub summary: Option<RangeSummary>,
    // Scope and full source are private, including for revalidation at export.
    chat: i64,
    source: Table,
    limit: usize,
    epoch: i64,
}
fn matches(p: &Predicate, value: &str) -> rusqlite::Result<bool> {
    Ok(match p {
        Predicate::TextEquals(v) => value == v,
        Predicate::Missing => value.trim().is_empty(),
        Predicate::Present => !value.trim().is_empty(),
        Predicate::NumberRange { minimum, maximum } => {
            if value.trim().is_empty() {
                return Ok(false);
            }
            let Ok(v) = value.trim().parse::<f64>() else {
                return Ok(false);
            };
            if !v.is_finite() {
                return Err(invalid());
            }
            minimum.is_none_or(|min| v >= min) && maximum.is_none_or(|max| v <= max)
        }
    })
}
fn project(
    w: &Widget,
    t: &Table,
    s: &Selection,
    chat: i64,
    limit: usize,
    epoch: i64,
) -> rusqlite::Result<Projection> {
    if !(1..=200).contains(&limit) {
        return Err(invalid());
    }
    compatible(s, t)?;
    let columns = if s.columns.is_empty() {
        t.data.columns.clone()
    } else {
        s.columns.clone()
    };
    let indices = columns
        .iter()
        .map(|n| column(t, n))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let filters = s
        .filters
        .iter()
        .map(|f| Ok((column(t, &f.column)?, &f.predicate)))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut selected = Vec::new();
    for (i, row) in super::selected_rows(w, t).map_err(|_| invalid())? {
        let mut keep = true;
        for (col, p) in &filters {
            keep &= matches(p, &row[*col])?;
        }
        if keep {
            selected.push((i, row));
        }
    }
    let summary = if matches!(w.config.kind, super::Kind::Metric | super::Kind::Bar) {
        let values = selected
            .iter()
            .map(|(_, r)| vec![r[w.config.column].clone()])
            .collect::<Vec<_>>();
        Some(crate::grid_range_summary::summarize_range(&values).map_err(|_| invalid())?)
    } else {
        None
    };
    let matched = selected.len();
    let rows = selected
        .into_iter()
        .take(limit)
        .map(|(i, r)| ReportRow {
            source_row: i + 1,
            cells: indices.iter().map(|c| r[*c].clone()).collect(),
        })
        .collect();
    Ok(Projection {
        widget: w.clone(),
        selection: s.clone(),
        columns,
        rows,
        total: t.data.rows.len(),
        matched,
        omitted: matched.saturating_sub(limit),
        summary,
        chat,
        source: t.clone(),
        limit,
        epoch,
    })
}
/// Configuration history includes the extra typed selection for every revision.
/// These are configuration snapshots; they do not authorize reading old table rows.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportVersion {
    pub version: super::Version,
    pub selection: Selection,
}
pub fn history(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Widget,
) -> rusqlite::Result<Vec<ReportVersion>> {
    super::history(c, bot, chat, current)?
        .into_iter()
        .map(|version| {
            let selection = selection(c, &version.widget)?;
            Ok(ReportVersion { version, selection })
        })
        .collect()
}
/// Read only the exact saved card/source revisions in an active owned chat.
pub fn open(
    c: &Connection,
    bot: i64,
    chat: i64,
    w: &Widget,
    limit: usize,
) -> rusqlite::Result<Projection> {
    history(c, bot, chat, w)?;
    let tables = crate::table_store::list(c, bot)?;
    let t = super::source(w, &tables).ok_or_else(invalid)?;
    project(
        w,
        t,
        &selection(c, w)?,
        chat,
        limit,
        super::review_epoch(c)?,
    )
}
#[derive(Clone, Debug)]
pub struct SelectionReview {
    before: Projection,
    preview: Projection,
    nonce: String,
    until: std::time::Instant,
    spent: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl SelectionReview {
    pub fn preview(&self) -> &Projection {
        &self.preview
    }
}
/// No changes until explicit confirmation. A nonce belongs to one native callback.
pub fn preview_selection(
    c: &Connection,
    bot: i64,
    chat: i64,
    w: &Widget,
    draft: &Selection,
    limit: usize,
    nonce: &str,
) -> rusqlite::Result<SelectionReview> {
    if !super::valid_nonce(nonce) {
        return Err(invalid());
    }
    let before = open(c, bot, chat, w, limit)?;
    let preview = project(w, &before.source, draft, chat, limit, before.epoch)?;
    Ok(SelectionReview {
        before,
        preview,
        nonce: nonce.into(),
        until: std::time::Instant::now() + std::time::Duration::from_secs(300),
        spent: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    })
}
/// Failed confirmation consumes every clone, including on transaction rollback.
pub fn confirm_selection(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &SelectionReview,
    nonce: &str,
) -> rusqlite::Result<()> {
    if review.spent.swap(true, std::sync::atomic::Ordering::SeqCst)
        || nonce != review.nonce
        || review.before.chat != chat
        || review.before.widget.bot != bot
        || std::time::Instant::now() >= review.until
        || open(tx, bot, chat, &review.before.widget, review.before.limit)? != review.before
    {
        return Err(invalid());
    }
    atomic(tx, "dashboard_report_save", || {
        super::save_with_selection_inner(
            tx,
            bot,
            chat,
            Some(&review.before.widget),
            &review.before.source,
            &review.before.widget.config,
            Some(&review.preview.selection),
        )
    })
}
/// Revalidate exact saved selection, chat, full source, history and refresh epoch.
/// Contains only selected columns/rows, counts, configuration and revision metadata.
/// No filesystem or remote side effect; bytes must use the shared export approval.
pub fn export(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Projection,
) -> rusqlite::Result<Vec<u8>> {
    if expected.chat != chat
        || expected.widget.bot != bot
        || open(c, bot, chat, &expected.widget, expected.limit)? != *expected
    {
        return Err(invalid());
    }
    let summary = expected.summary.as_ref().map(|s| serde_json::json!({"count":s.count,"missing":s.missing,"numeric":s.numeric,"text":s.text,"sum":s.sum,"mean":s.mean,"minimum":s.min,"maximum":s.max,"selected_aggregate":expected.widget.config.aggregate.value(s)}));
    let bytes = serde_json::to_vec(&serde_json::json!({"format":"tara.local-report.v1","owner":bot,"chat":chat,"widget":expected.widget,"selection":expected.selection,"columns":expected.columns,"rows":expected.rows,"total":expected.total,"matched":expected.matched,"omitted":expected.omitted,"summary":summary})).map_err(|_| invalid())?;
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err(invalid());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dashboard_refresh as refresh, dashboard_store as store, table_store};
    const NONCE: &str = "0123456789abcdef0123456789abcdef";
    fn seed(mut c: Connection) -> Connection {
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1),(12,0);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        store::migrate(&tx).unwrap();
        let d = table_store::parse(r#"{"columns":["Value","Group","Private"],"rows":[["-4","A","secret"],["0","A","secret"],["","A","secret"],["text","B","secret"],["8","B","secret"],["  ","B","secret"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Synthetic", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        store::save(
            &tx,
            0,
            10,
            None,
            &t,
            &store::Config {
                title: "Report".into(),
                kind: store::Kind::Metric,
                size: store::Size::M,
                column: 0,
                aggregate: store::Aggregate::Sum,
                label_column: None,
                filter: None,
            },
        )
        .unwrap();
        tx.commit().unwrap();
        c
    }
    fn fixture() -> Connection {
        seed(Connection::open_in_memory().unwrap())
    }
    fn current(c: &Connection) -> Widget {
        store::list(c, 0).unwrap().remove(0)
    }
    fn selected(predicate: Predicate) -> Selection {
        Selection {
            filters: vec![ColumnFilter {
                column: "Value".into(),
                predicate,
            }],
            columns: vec!["Value".into(), "Group".into()],
        }
    }
    fn save(c: &mut Connection, s: &Selection) -> Widget {
        let r = preview_selection(c, 0, 10, &current(c), s, 200, NONCE).unwrap();
        let tx = c.transaction().unwrap();
        confirm_selection(&tx, 0, 10, &r, NONCE).unwrap();
        tx.commit().unwrap();
        current(c)
    }
    fn enable(c: &mut Connection) {
        let w = current(c);
        let old = refresh::list(c, 0)
            .unwrap()
            .into_iter()
            .find(|p| p.widget == w.id);
        let mut r = refresh::review(c, 0, 10, &w, old.as_ref(), false, 100).unwrap();
        refresh::preview(c, &mut r, 60, 100).unwrap();
        let tx = c.transaction().unwrap();
        refresh::confirm(&tx, r.clone(), r.token, 60, 100).unwrap();
        tx.commit().unwrap();
    }
    fn change(c: &mut Connection, value: &str) {
        let tx = c.transaction().unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut d = t.data.clone();
        d.rows[0][0] = value.into();
        table_store::save(&tx, 0, 10, Some(&t), &t.title, &d).unwrap();
        tx.commit().unwrap();
    }
    #[test]
    fn real_filter_changes_exact_rows_and_missing_is_never_zero() {
        let mut c = fixture();
        let before = open(&c, 0, 10, &current(&c), 200).unwrap();
        assert_eq!((before.matched, before.summary.unwrap().sum), (6, Some(4.)));
        let s = selected(Predicate::NumberRange {
            minimum: Some(-4.),
            maximum: Some(0.),
        });
        let w = save(&mut c, &s);
        assert_eq!(w.revision, 2);
        let p = open(&c, 0, 10, &w, 1).unwrap();
        assert_eq!((p.matched, p.omitted, p.rows[0].source_row), (2, 1, 1));
        assert_eq!(p.summary.unwrap().sum, Some(-4.)); // whole selection, not prefix
        let w = save(&mut c, &selected(Predicate::Missing));
        let p = open(&c, 0, 10, &w, 200).unwrap();
        assert_eq!(
            p.rows.iter().map(|r| r.source_row).collect::<Vec<_>>(),
            vec![3, 6]
        );
        assert_eq!(
            (p.summary.unwrap().numeric, p.summary.unwrap().sum),
            (0, None)
        );
        let w = save(
            &mut c,
            &selected(Predicate::NumberRange {
                minimum: Some(0.),
                maximum: Some(0.),
            }),
        );
        let p = open(&c, 0, 10, &w, 200).unwrap();
        assert_eq!((p.matched, p.summary.unwrap().sum), (1, Some(0.)));
        let w = save(&mut c, &selected(Predicate::TextEquals("absent".into())));
        let p = open(&c, 0, 10, &w, 200).unwrap();
        assert!(p.rows.is_empty());
        assert_eq!(p.summary.unwrap(), RangeSummary::default());
        assert_eq!(
            store::Aggregate::NumericCount.value(&p.summary.unwrap()),
            Some(0.)
        );
        assert_eq!(table_store::list(&c, 0).unwrap()[0].data.rows.len(), 6);
    }
    #[test]
    fn filters_compose_with_legacy_filter_and_preserve_original_row_numbers() {
        let mut c = fixture();
        let w = current(&c);
        let t = table_store::list(&c, 0).unwrap().remove(0);
        let mut cfg = w.config.clone();
        cfg.filter = Some(store::Filter {
            column: "Group".into(),
            equals: "B".into(),
        });
        let tx = c.transaction().unwrap();
        store::save(&tx, 0, 10, Some(&w), &t, &cfg).unwrap();
        tx.commit().unwrap();
        let w = save(&mut c, &selected(Predicate::Present));
        let p = open(&c, 0, 10, &w, 200).unwrap();
        assert_eq!(
            p.rows.iter().map(|r| r.source_row).collect::<Vec<_>>(),
            vec![4, 5]
        );
        assert_eq!(p.summary.unwrap().sum, Some(8.));
    }
    #[test]
    fn invalid_ranges_columns_and_nonfinite_data_deny_without_writes() {
        let mut c = fixture();
        let w = current(&c);
        for predicate in [
            Predicate::NumberRange {
                minimum: None,
                maximum: None,
            },
            Predicate::NumberRange {
                minimum: Some(1.),
                maximum: Some(-1.),
            },
            Predicate::NumberRange {
                minimum: Some(f64::NAN),
                maximum: None,
            },
            Predicate::NumberRange {
                minimum: None,
                maximum: Some(f64::INFINITY),
            },
        ] {
            assert!(preview_selection(&c, 0, 10, &w, &selected(predicate), 200, NONCE).is_err());
        }
        for name in ["Missing", "value", ""] {
            let mut s = selected(Predicate::Missing);
            s.filters[0].column = name.into();
            assert!(preview_selection(&c, 0, 10, &w, &s, 200, NONCE).is_err());
        }
        let mut s = Selection::default();
        s.columns = vec!["Value".into(), "Value".into()];
        assert!(preview_selection(&c, 0, 10, &w, &s, 200, NONCE).is_err());
        for limit in [0, 201, usize::MAX] {
            assert!(open(&c, 0, 10, &w, limit).is_err());
        }
        assert_eq!(current(&c), w);
        change(&mut c, "NaN");
        let t = table_store::list(&c, 0).unwrap().remove(0);
        let mut config = w.config.clone();
        config.kind = store::Kind::Table;
        let tx = c.transaction().unwrap();
        store::save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        tx.commit().unwrap();
        assert!(open(&c, 0, 10, &current(&c), 200).is_ok());
        assert!(
            preview_selection(
                &c,
                0,
                10,
                &current(&c),
                &selected(Predicate::NumberRange {
                    minimum: Some(0.),
                    maximum: None
                }),
                200,
                NONCE
            )
            .is_err()
        );
    }
    #[test]
    fn scope_stale_source_config_epoch_and_tampered_preview_deny() {
        let mut c = fixture();
        let w = current(&c);
        let s = selected(Predicate::Missing);
        for (bot, chat) in [(1, 11), (0, 11), (1, 10)] {
            assert!(open(&c, bot, chat, &w, 200).is_err());
        }
        let p = open(&c, 0, 10, &w, 200).unwrap();
        assert!(export(&c, 0, 12, &p).is_err()); // even another owned chat cannot export old review
        let r = preview_selection(&c, 0, 10, &w, &s, 200, NONCE).unwrap();
        c.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(open(&c, 0, 10, &w, 200).is_err());
        c.execute("DELETE FROM archived_conversations", []).unwrap();
        let tx = c.transaction().unwrap();
        assert!(confirm_selection(&tx, 0, 10, &r, NONCE).is_err());
        tx.commit().unwrap();
        assert!(export(&c, 0, 10, &p).is_err());
        let r = preview_selection(&c, 0, 10, &w, &s, 200, NONCE).unwrap();
        let mut forged = open(&c, 0, 10, &w, 200).unwrap();
        forged.rows.clear();
        assert!(export(&c, 0, 10, &forged).is_err());
        change(&mut c, "-9");
        let tx = c.transaction().unwrap();
        assert!(confirm_selection(&tx, 0, 10, &r, NONCE).is_err());
        tx.commit().unwrap();
        assert!(open(&c, 0, 10, &w, 200).is_err());
    }
    #[test]
    fn confirmation_is_one_use_on_wrong_nonce_expiry_rollback_and_stale_edit() {
        let mut c = fixture();
        let s = selected(Predicate::Missing);
        for mode in 0..4 {
            let mut r = preview_selection(&c, 0, 10, &current(&c), &s, 200, NONCE).unwrap();
            let clone = r.clone();
            if mode == 1 {
                r.until = std::time::Instant::now();
            }
            let tx = c.transaction().unwrap();
            if mode == 3 {
                let w = current(&tx);
                let t = table_store::list(&tx, 0).unwrap().remove(0);
                let mut cfg = w.config.clone();
                cfg.title = "Changed".into();
                store::save(&tx, 0, 10, Some(&w), &t, &cfg).unwrap();
            }
            let result = confirm_selection(&tx, 0, 10, &r, if mode == 0 { "bad" } else { NONCE });
            assert_eq!(result.is_ok(), mode == 2);
            drop(tx);
            let tx = c.transaction().unwrap();
            assert!(confirm_selection(&tx, 0, 10, &clone, NONCE).is_err());
            tx.commit().unwrap();
            assert_eq!(current(&c).revision, 1);
        }
    }
    #[test]
    fn export_is_exact_bounded_column_projection_with_omission_and_summary() {
        let mut c = fixture();
        let w = save(&mut c, &selected(Predicate::Present));
        let p = open(&c, 0, 10, &w, 2).unwrap();
        let bytes = export(&c, 0, 10, &p).unwrap();
        assert!(bytes.len() <= MAX_EXPORT_BYTES);
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["matched"], 4);
        assert_eq!(value["omitted"], 2);
        assert_eq!(value["rows"][0]["cells"][0], "-4");
        assert_eq!(value["summary"]["sum"], 4.);
        assert!(!String::from_utf8(bytes).unwrap().contains("secret"));
        let _ = save(&mut c, &selected(Predicate::Missing));
        assert!(export(&c, 0, 10, &p).is_err());
    }
    #[test]
    fn restore_and_duplicate_preserve_selected_configuration_per_revision() {
        let mut c = fixture();
        let s = selected(Predicate::Missing);
        let w2 = save(&mut c, &s);
        let w3 = save(&mut c, &selected(Predicate::Present));
        let report_history = history(&c, 0, 10, &w3).unwrap();
        assert_eq!(report_history[1].selection, s);
        let h = store::history(&c, 0, 10, &w3).unwrap();
        let v = h.iter().find(|v| v.widget == w2).unwrap();
        let r = store::preview_restore(&c, 0, 10, &w3, w2.revision, &v.digest, NONCE).unwrap();
        assert_eq!(r.selected_report(), &s);
        let tx = c.transaction().unwrap();
        store::restore(&tx, 0, 10, &r, NONCE).unwrap();
        tx.commit().unwrap();
        let w4 = current(&c);
        assert_eq!(w4.revision, 4);
        assert_eq!(open(&c, 0, 10, &w4, 200).unwrap().selection, s);
        let tx = c.transaction().unwrap();
        store::duplicate(&tx, 0, 10, &w4).unwrap();
        tx.commit().unwrap();
        let copy = store::list(&c, 0)
            .unwrap()
            .into_iter()
            .find(|w| w.id != w4.id)
            .unwrap();
        assert_eq!(open(&c, 0, 10, &copy, 200).unwrap().selection, s);
        let tx = c.transaction().unwrap();
        store::remove(&tx, 0, 10, &copy).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM local_dashboard_report_selections WHERE widget_id=?",
                [copy.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        assert_eq!(selection(&c, &w2).unwrap(), s);
    }
    #[test]
    fn selection_insert_failure_is_atomic_even_when_caller_commits() {
        let mut c = fixture();
        enable(&mut c);
        let w = current(&c);
        let policy = refresh::list(&c, 0).unwrap();
        let history = store::history(&c, 0, 10, &w).unwrap();
        let r =
            preview_selection(&c, 0, 10, &w, &selected(Predicate::Missing), 200, NONCE).unwrap();
        c.execute_batch("CREATE TRIGGER deny_selection BEFORE INSERT ON local_dashboard_report_selections BEGIN SELECT RAISE(ABORT,'synthetic fault'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(confirm_selection(&tx, 0, 10, &r, NONCE).is_err());
        tx.commit().unwrap();
        assert_eq!(current(&c), w);
        assert_eq!(refresh::list(&c, 0).unwrap(), policy);
        assert_eq!(store::history(&c, 0, 10, &w).unwrap(), history);
        assert_eq!(selection(&c, &w).unwrap(), Selection::default());
        let tx = c.transaction().unwrap();
        assert!(confirm_selection(&tx, 0, 10, &r, NONCE).is_err());
        tx.commit().unwrap();
    }
    #[test]
    fn failed_tick_receipt_rolls_back_even_if_caller_commits() {
        let mut c = fixture();
        save(&mut c, &selected(Predicate::Present));
        enable(&mut c);
        let w = current(&c);
        let policy = refresh::list(&c, 0).unwrap();
        change(&mut c, "-2");
        c.execute_batch("CREATE TRIGGER deny_receipt BEFORE INSERT ON local_dashboard_refresh_history BEGIN SELECT RAISE(ABORT,'synthetic fault'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(refresh::tick(&tx, 0, 160).is_err());
        tx.commit().unwrap();
        assert_eq!(current(&c), w);
        assert_eq!(refresh::list(&c, 0).unwrap(), policy);
        assert_eq!(refresh::history(&c, 0, w.id).unwrap().total, 0);
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM local_dashboard_report_selections WHERE widget_id=?",
                [w.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
    }
    #[test]
    fn refresh_schema_change_stops_without_dropping_selection() {
        for mode in 0..3 {
            let mut c = fixture();
            let mut s = selected(Predicate::Missing);
            if mode == 1 {
                s.filters = vec![ColumnFilter {
                    column: "Group".into(),
                    predicate: Predicate::TextEquals("A".into()),
                }];
                s.columns = vec!["Value".into()];
            }
            if mode == 2 {
                s = selected(Predicate::NumberRange {
                    minimum: Some(-10.),
                    maximum: None,
                });
            }
            let w = save(&mut c, &s);
            enable(&mut c);
            let tx = c.transaction().unwrap();
            let t = table_store::list(&tx, 0).unwrap().remove(0);
            let mut d = t.data.clone();
            if mode == 2 {
                d.rows[0][0] = "NaN".into();
            } else {
                d.columns[1] = "Renamed".into();
            }
            table_store::save(&tx, 0, 10, Some(&t), &t.title, &d).unwrap();
            tx.commit().unwrap();
            let tx = c.transaction().unwrap();
            assert!(refresh::tick(&tx, 0, 160).unwrap());
            tx.commit().unwrap();
            assert_eq!(current(&c), w);
            assert!(!refresh::list(&c, 0).unwrap()[0].active);
            assert_eq!(selection(&c, &w).unwrap(), s);
            assert_eq!(
                refresh::history(&c, 0, w.id).unwrap().receipts[0].outcome,
                "stopped"
            );
        }
    }
    #[test]
    fn actual_restart_preserves_selected_revision_refresh_and_no_replay() {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!(
            "tara-report-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let scratch = Scratch(path);
        let mut c = seed(Connection::open(&scratch.0).unwrap());
        let s = selected(Predicate::NumberRange {
            minimum: Some(-10.),
            maximum: Some(0.),
        });
        save(&mut c, &s);
        enable(&mut c);
        let before = current(&c);
        change(&mut c, "-7");
        let tx = c.transaction().unwrap();
        assert!(refresh::tick(&tx, 0, 160).unwrap());
        tx.commit().unwrap();
        let w = current(&c);
        assert_eq!((w.revision, w.source_revision), (before.revision + 1, 2));
        let p = open(&c, 0, 10, &w, 200).unwrap();
        assert_eq!(p.summary.unwrap().sum, Some(-7.));
        let receipt = refresh::history(&c, 0, w.id).unwrap();
        drop(c);
        let mut c = Connection::open(&scratch.0).unwrap();
        let tx = c.transaction().unwrap();
        store::migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(open(&c, 0, 10, &w, 200).unwrap(), p);
        assert_eq!(refresh::history(&c, 0, w.id).unwrap(), receipt);
        let tx = c.transaction().unwrap();
        assert!(!refresh::tick(&tx, 0, 160).unwrap());
        tx.commit().unwrap();
        let w = save(&mut c, &selected(Predicate::Missing));
        assert!(!refresh::list(&c, 0).unwrap()[0].active);
        assert_eq!(open(&c, 0, 10, &w, 200).unwrap().matched, 2);
    }
    #[test]
    fn legacy_upgrade_is_idempotent_and_corruption_is_not_backfilled() {
        let mut c = fixture();
        let w = current(&c);
        c.execute_batch("DROP TRIGGER dashboard_report_selection_immutable; DROP TRIGGER dashboard_report_selection_no_delete; DROP TRIGGER dashboard_report_selection_cleanup; DROP TABLE local_dashboard_report_selections;").unwrap();
        let tx = c.transaction().unwrap();
        store::migrate(&tx).unwrap();
        store::migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(selection(&c, &w).unwrap(), Selection::default());
        assert!(
            c.execute(
                "UPDATE local_dashboard_report_selections SET selection='{}'",
                []
            )
            .is_err()
        );
        assert!(
            c.execute("DELETE FROM local_dashboard_report_selections", [])
                .is_err()
        );
        c.execute_batch("DROP TRIGGER dashboard_report_selection_immutable; UPDATE local_dashboard_report_selections SET digest=printf('%064d',0);").unwrap();
        assert!(open(&c, 0, 10, &w, 200).is_err());
        let tx = c.transaction().unwrap();
        assert!(store::migrate(&tx).is_err());
        tx.commit().unwrap();
    }
}
