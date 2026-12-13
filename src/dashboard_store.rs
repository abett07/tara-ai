//! Agent-scoped local dashboard cards; a changed table needs explicit refresh.
use crate::{
    dashboard_widget_meta as meta,
    table_store::{self, Table},
};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};

#[path = "dashboard_interactive_report.rs"]
pub mod interactive_report;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Table,
    Metric,
    Bar,
    Tracker,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    S,
    M,
    L,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aggregate {
    #[default]
    Sum,
    Mean,
    Minimum,
    Maximum,
    NumericCount,
}
impl Aggregate {
    pub const ALL: [Self; 5] = [
        Self::Sum,
        Self::Mean,
        Self::Minimum,
        Self::Maximum,
        Self::NumericCount,
    ];
    fn is_default(&self) -> bool {
        *self == Self::Sum
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Mean => "Mean",
            Self::Minimum => "Minimum",
            Self::Maximum => "Maximum",
            Self::NumericCount => "Numeric count",
        }
    }
    pub fn value(self, s: &crate::grid_range_summary::RangeSummary) -> Option<f64> {
        match self {
            Self::Sum => s.sum,
            Self::Mean => s.mean,
            Self::Minimum => s.min,
            Self::Maximum => s.max,
            Self::NumericCount => Some(s.numeric as f64),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub column: String,
    pub equals: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub title: String,
    pub kind: Kind,
    pub size: Size,
    pub column: usize,
    #[serde(default, skip_serializing_if = "Aggregate::is_default")]
    pub aggregate: Aggregate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Widget {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub source: i64,
    pub source_revision: i64,
    pub config: Config,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    atomic(tx, "dashboard_migrate", || {
        crate::dashboard_history::migrate(tx)?;
        crate::dashboard_refresh::migrate(tx)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS local_dashboard_widgets(
    id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>0),source_id INTEGER NOT NULL REFERENCES local_table_artifacts(id),
    source_revision INTEGER NOT NULL CHECK(source_revision>0),config TEXT NOT NULL CHECK(length(config)<=2048));")?;
        migrate_versions(tx)?;
        interactive_report::migrate(tx)
    })
}
// Lead integration: readiness must include these three tables and seven triggers.
// Run migrate in the workspace upgrade transaction (not merely CREATE TABLE checks).
// State holds Option<RestoreReview>, clears it on scope/editor/history changes and
// takes it before confirmation. Supply a fresh random 32-character lowercase hex
// nonce for each preview; bind that nonce into the native confirm callback. Disable
// restore while an unsaved editor draft is open. Render Version.widget verbatim, including source
// id/revision, filter, aggregation, title/size and restored_from; layout is separate.
pub const HISTORY_LIMIT: usize = 32;
const HISTORY_COUNT: i64 = 8192;
const HISTORY_BYTES: i64 = 32 * 1024 * 1024;
fn atomic(
    tx: &Transaction<'_>,
    name: &str,
    f: impl FnOnce() -> rusqlite::Result<()>,
) -> rusqlite::Result<()> {
    tx.execute_batch(&format!("SAVEPOINT {name}"))?;
    match f() {
        Ok(()) => tx.execute_batch(&format!("RELEASE {name}")),
        Err(e) => {
            tx.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}"))?;
            Err(e)
        }
    }
}
fn raw(w: &Widget) -> rusqlite::Result<String> {
    validate(w)?;
    let raw = serde_json::to_string(w).map_err(|_| invalid())?;
    if raw.len() > 4096 || w.source_revision <= 0 {
        return Err(invalid());
    }
    Ok(raw)
}
fn migrate_versions(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_dashboard_version_state(widget_id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,first_revision INTEGER NOT NULL CHECK(first_revision>0),legacy INTEGER NOT NULL CHECK(legacy IN(0,1)));
    CREATE TABLE IF NOT EXISTS local_dashboard_versions(widget_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),snapshot TEXT NOT NULL CHECK(length(CAST(snapshot AS BLOB))<=4096),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(widget_id,revision)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS local_dashboard_restores(widget_id INTEGER NOT NULL,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,revision INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_digest TEXT NOT NULL,nonce TEXT NOT NULL UNIQUE,PRIMARY KEY(widget_id,revision));
    CREATE TRIGGER IF NOT EXISTS dashboard_versions_immutable BEFORE UPDATE ON local_dashboard_versions BEGIN SELECT RAISE(ABORT,'immutable widget revision'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_versions_no_delete BEFORE DELETE ON local_dashboard_versions WHEN EXISTS(SELECT 1 FROM local_dashboard_widgets WHERE id=OLD.widget_id) BEGIN SELECT RAISE(ABORT,'immutable widget revision'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_restores_immutable BEFORE UPDATE ON local_dashboard_restores BEGIN SELECT RAISE(ABORT,'immutable widget restore'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_restores_no_delete BEFORE DELETE ON local_dashboard_restores WHEN EXISTS(SELECT 1 FROM local_dashboard_widgets WHERE id=OLD.widget_id) BEGIN SELECT RAISE(ABORT,'immutable widget restore'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_version_state_immutable BEFORE UPDATE ON local_dashboard_version_state BEGIN SELECT RAISE(ABORT,'immutable widget baseline'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_version_state_no_delete BEFORE DELETE ON local_dashboard_version_state WHEN EXISTS(SELECT 1 FROM local_dashboard_widgets WHERE id=OLD.widget_id) BEGIN SELECT RAISE(ABORT,'immutable widget baseline'); END;
    CREATE TRIGGER IF NOT EXISTS dashboard_versions_cleanup AFTER DELETE ON local_dashboard_widgets BEGIN DELETE FROM local_dashboard_versions WHERE widget_id=OLD.id; DELETE FROM local_dashboard_restores WHERE widget_id=OLD.id; DELETE FROM local_dashboard_version_state WHERE widget_id=OLD.id; END;")?;
    let mut q = tx.prepare("SELECT DISTINCT bot_id FROM local_dashboard_widgets LIMIT 8193")?;
    let bots = q
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if bots.len() > HISTORY_COUNT as usize {
        return Err(invalid());
    }
    for bot in bots {
        for w in list(tx, bot)? {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM local_dashboard_version_state WHERE widget_id=?)",
                [w.id],
                |r| r.get(0),
            )?;
            if !exists {
                capture(tx, &w, true, true)?;
            }
            versions(tx, &w)?;
        }
    }
    Ok(())
}
fn capture(tx: &Transaction<'_>, w: &Widget, first: bool, legacy: bool) -> rusqlite::Result<()> {
    let raw = raw(w)?;
    let (count, bytes, local): (i64,i64,i64) = tx.query_row("SELECT count(*),coalesce(sum(length(CAST(snapshot AS BLOB))+64),0),coalesce(sum(widget_id=?),0) FROM local_dashboard_versions", [w.id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if count >= HISTORY_COUNT
        || local >= HISTORY_LIMIT as i64
        || (first && local != 0)
        || bytes
            .checked_add(raw.len() as i64 + 64)
            .is_none_or(|n| n > HISTORY_BYTES)
    {
        return Err(invalid());
    }
    if first {
        tx.execute(
            "INSERT INTO local_dashboard_version_state VALUES(?,?,?,?)",
            params![w.id, w.bot, w.revision, legacy],
        )?;
    }
    tx.execute(
        "INSERT INTO local_dashboard_versions VALUES(?,?,?,?,?)",
        params![
            w.id,
            w.bot,
            w.revision,
            raw,
            crate::library::digest(raw.as_bytes())
        ],
    )?;
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub widget: Widget,
    pub digest: String,
    /// Configuration revision restored into this revision, never a source refresh.
    pub restored_from: Option<i64>,
    /// Only the current configuration existed when history was introduced.
    pub legacy_baseline: bool,
}
fn versions(c: &Connection, current: &Widget) -> rusqlite::Result<Vec<Version>> {
    let (bot, first, legacy): (i64, i64, bool) = c.query_row(
        "SELECT bot_id,first_revision,legacy FROM local_dashboard_version_state WHERE widget_id=?",
        [current.id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if bot != current.bot || first <= 0 || first > current.revision {
        return Err(invalid());
    }
    let mut q = c.prepare("SELECT bot_id,revision,snapshot,digest FROM local_dashboard_versions WHERE widget_id=? ORDER BY revision DESC LIMIT 33")?;
    let mut rows = q.query([current.id])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let owner: i64 = r.get(0)?;
        let revision: i64 = r.get(1)?;
        let bytes: String = r.get(2)?;
        let digest: String = r.get(3)?;
        if bytes.len() > 4096 || crate::library::digest(bytes.as_bytes()) != digest {
            return Err(invalid());
        }
        let w: Widget = serde_json::from_str(&bytes).map_err(|_| invalid())?;
        if owner != bot
            || w.bot != bot
            || w.id != current.id
            || w.revision != revision
            || w.source != current.source
            || raw(&w)? != bytes
        {
            return Err(invalid());
        }
        out.push(Version {
            widget: w,
            digest,
            restored_from: None,
            legacy_baseline: legacy && revision == first,
        });
    }
    if out.is_empty()
        || out.len() > HISTORY_LIMIT
        || out[0].widget != *current
        || out.last().is_none_or(|v| v.widget.revision != first)
        || out
            .windows(2)
            .any(|p| p[0].widget.revision.checked_sub(1) != Some(p[1].widget.revision))
    {
        return Err(invalid());
    }
    let mut q = c.prepare("SELECT bot_id,chat_id,revision,source_revision,source_digest,nonce FROM local_dashboard_restores WHERE widget_id=? LIMIT 33")?;
    let mut rows = q.query([current.id])?;
    let mut count = 0;
    while let Some(r) = rows.next()? {
        count += 1;
        let owner: i64 = r.get(0)?;
        let chat: i64 = r.get(1)?;
        let revision: i64 = r.get(2)?;
        let from: i64 = r.get(3)?;
        let digest: String = r.get(4)?;
        let nonce: String = r.get(5)?;
        let original = out
            .iter()
            .find(|v| v.widget.revision == from && v.digest == digest)
            .ok_or_else(invalid)?
            .widget
            .clone();
        let restored = out
            .iter_mut()
            .find(|v| v.widget.revision == revision)
            .ok_or_else(invalid)?;
        if count > HISTORY_LIMIT
            || owner != bot
            || chat < 0
            || from >= revision
            || !valid_nonce(&nonce)
            || original.config != restored.widget.config
            || original.source_revision != restored.widget.source_revision
        {
            return Err(invalid());
        }
        restored.restored_from = Some(from);
    }
    Ok(out)
}
fn scope(c: &Connection, bot: i64, chat: i64, w: &Widget) -> rusqlite::Result<()> {
    if w.bot != bot
        || !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || !list(c, bot)?.contains(w)
    {
        return Err(invalid());
    }
    Ok(())
}
/// Newest first. Caller supplies the current selected chat and exact current card.
pub fn history(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Widget,
) -> rusqlite::Result<Vec<Version>> {
    scope(c, bot, chat, current)?;
    versions(c, current)
}
fn valid_nonce(n: &str) -> bool {
    n.len() == 32
        && n.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// Opaque process-local review. Clones share one-use state, even on failure/rollback.
#[derive(Clone, Debug)]
pub struct RestoreReview {
    chat: i64,
    current: Widget,
    selected: Version,
    source: Table,
    current_report: interactive_report::Selection,
    selected_report: interactive_report::Selection,
    nonce: String,
    until: std::time::Instant,
    epoch: i64,
    spent: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl RestoreReview {
    pub fn matches_nonce(&self, nonce: &str) -> bool {
        self.nonce == nonce
    }
    pub fn current(&self) -> &Widget {
        &self.current
    }
    pub fn selected(&self) -> &Version {
        &self.selected
    }
    pub fn selected_report(&self) -> &interactive_report::Selection {
        &self.selected_report
    }
}
fn review_epoch(c: &Connection) -> rusqlite::Result<i64> {
    // Existing refresh epoch also observes archive/restore cycles and policy edits.
    c.query_row(
        "SELECT revision FROM local_dashboard_refresh_epoch WHERE id=1",
        [],
        |r| {
            let epoch: i64 = r.get(0)?;
            if epoch <= 0 {
                Err(invalid())
            } else {
                Ok(epoch)
            }
        },
    )
}
/// Review contains only local data and expires after five monotonic minutes.
/// Restoring a snapshot whose pinned source revision is no longer current is
/// unavailable; the caller must not substitute the latest table or another source.
pub fn preview_restore(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Widget,
    revision: i64,
    digest: &str,
    nonce: &str,
) -> rusqlite::Result<RestoreReview> {
    if !valid_nonce(nonce)
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_dashboard_restores WHERE nonce=?)",
            [nonce],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let selected = history(c, bot, chat, current)?
        .into_iter()
        .find(|v| {
            v.widget.revision == revision && v.digest == digest && revision < current.revision
        })
        .ok_or_else(invalid)?;
    let tables = table_store::list(c, bot)?;
    let source = source(&selected.widget, &tables)
        .ok_or_else(invalid)?
        .clone();
    let current_report = interactive_report::selection(c, current)?;
    let selected_report = interactive_report::selection(c, &selected.widget)?;
    interactive_report::compatible(&selected_report, &source)?;
    Ok(RestoreReview {
        current_report,
        selected_report,
        chat,
        current: current.clone(),
        selected,
        source,
        nonce: nonce.into(),
        until: std::time::Instant::now() + std::time::Duration::from_secs(300),
        epoch: review_epoch(c)?,
        spent: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    })
}
/// Confirm only the matching native review callback; no refresh/dispatch is called.
/// A failed attempt spends all review clones. Rollback requires a fresh preview.
pub fn restore(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &RestoreReview,
    nonce: &str,
) -> rusqlite::Result<()> {
    if review.spent.swap(true, std::sync::atomic::Ordering::SeqCst)
        || review.nonce != nonce
        || review.chat != chat
        || review.current.bot != bot
        || std::time::Instant::now() >= review.until
        || review_epoch(tx)? != review.epoch
    {
        return Err(invalid());
    }
    let fresh = preview_restore(
        tx,
        bot,
        chat,
        &review.current,
        review.selected.widget.revision,
        &review.selected.digest,
        nonce,
    )?;
    if fresh.selected != review.selected
        || fresh.source != review.source
        || fresh.current_report != review.current_report
        || fresh.selected_report != review.selected_report
    {
        return Err(invalid());
    }
    atomic(tx, "dashboard_restore", || {
        save_with_selection_inner(
            tx,
            bot,
            chat,
            Some(&review.current),
            &review.source,
            &review.selected.widget.config,
            Some(&review.selected_report),
        )?;
        tx.execute(
            "INSERT INTO local_dashboard_restores VALUES(?,?,?,?,?,?,?)",
            params![
                review.current.id,
                bot,
                chat,
                review.current.revision.checked_add(1).ok_or_else(invalid)?,
                review.selected.widget.revision,
                review.selected.digest,
                nonce
            ],
        )?;
        versions(
            tx,
            &list(tx, bot)?
                .into_iter()
                .find(|w| w.id == review.current.id)
                .ok_or_else(invalid)?,
        )?;
        Ok(())
    })
}
fn validate(w: &Widget) -> rusqlite::Result<()> {
    if w.revision <= 0 || w.config.column >= 16 || w.config.title.trim() != w.config.title {
        return Err(invalid());
    }
    if (w.config.kind != Kind::Metric && w.config.aggregate != Aggregate::Sum)
        || (w.config.kind != Kind::Bar && w.config.label_column.is_some())
        || w.config.label_column.as_ref().is_some_and(|n| {
            n.trim().is_empty() || n.len() > 1024 || n.chars().any(char::is_control)
        })
    {
        return Err(invalid());
    }
    if w.config.filter.as_ref().is_some_and(|f| {
        f.column.trim().is_empty()
            || f.column.len() > 512
            || f.equals.len() > 512
            || f.column.chars().any(char::is_control)
            || f.equals.chars().any(char::is_control)
    }) {
        return Err(invalid());
    }
    meta::validate_widget(&metadata(w)).map_err(|_| invalid())
}
fn metadata(w: &Widget) -> meta::WidgetMetadata<'_> {
    meta::WidgetMetadata {
        id: w.id,
        title: &w.config.title,
        kind: match w.config.kind {
            Kind::Table => meta::WidgetKind::Table,
            Kind::Metric => meta::WidgetKind::Metric,
            Kind::Bar => meta::WidgetKind::Bar,
            Kind::Tracker => meta::WidgetKind::Tracker,
        },
        size: match w.config.size {
            Size::S => meta::WidgetSize::S,
            Size::M => meta::WidgetSize::M,
            Size::L => meta::WidgetSize::L,
        },
        source_id: Some(w.source),
        source_revision: Some(w.source_revision),
    }
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Widget>> {
    let mut q=c.prepare("SELECT id,bot_id,revision,source_id,source_revision,config FROM local_dashboard_widgets WHERE bot_id=? ORDER BY id LIMIT 25")?;
    let mut rows = q
        .query_map([bot], |r| {
            let raw: String = r.get(5)?;
            if raw.len() > 2048 {
                return Err(invalid());
            }
            let w = Widget {
                id: r.get(0)?,
                bot: r.get(1)?,
                revision: r.get(2)?,
                source: r.get(3)?,
                source_revision: r.get(4)?,
                config: serde_json::from_str(&raw).map_err(|_| invalid())?,
            };
            validate(&w)?;
            Ok(w)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 24 {
        return Err(invalid());
    }
    let ids = crate::dashboard_history::order(c, bot, &rows)?;
    rows.sort_by_key(|w| ids.iter().position(|id| *id == w.id).unwrap_or(usize::MAX));
    Ok(rows)
}
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Widget>,
    source: &Table,
    config: &Config,
) -> rusqlite::Result<()> {
    atomic(tx, "dashboard_save", || {
        save_inner(tx, bot, chat, expected, source, config)
    })
}
fn save_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Widget>,
    source: &Table,
    config: &Config,
) -> rusqlite::Result<()> {
    save_with_selection_inner(tx, bot, chat, expected, source, config, None)
}
fn save_with_selection_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Widget>,
    source: &Table,
    config: &Config,
    selection: Option<&interactive_report::Selection>,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || source.bot != bot
        || !table_store::list(tx, bot)?.contains(source)
        || !columns_match(config, source)
    {
        return Err(invalid());
    }
    let w = Widget {
        id: expected.map_or(1, |w| w.id),
        bot,
        revision: expected.map_or(1, |w| w.revision),
        source: source.id,
        source_revision: source.revision,
        config: config.clone(),
    };
    validate(&w)?;
    let raw = serde_json::to_string(config).map_err(|_| invalid())?;
    if raw.len() > 2048 {
        return Err(invalid());
    }
    let widgets = list(tx, bot)?;
    if let Some(old) = expected {
        if old.bot != bot || !widgets.contains(old) || old.source != source.id {
            return Err(invalid());
        }
        versions(tx, old)?;
        let next = old.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute("UPDATE local_dashboard_widgets SET revision=?,source_revision=?,config=? WHERE id=? AND bot_id=? AND revision=?",params![next,source.revision,raw,old.id,bot,old.revision])?!=1{return Err(invalid());}
        tx.execute(
            "UPDATE local_dashboard_refresh SET active=0 WHERE widget_id=? AND bot_id=?",
            params![old.id, bot],
        )?;
        crate::dashboard_history::event(
            tx,
            bot,
            old.id,
            next,
            if old.source_revision != source.revision {
                "refreshed"
            } else {
                "edited"
            },
        )?;
    } else {
        if widgets.len() >= 24 {
            return Err(invalid());
        }
        tx.execute("INSERT INTO local_dashboard_widgets(bot_id,revision,source_id,source_revision,config) VALUES(?,1,?,?,?)",params![bot,source.id,source.revision,raw])?;
        let id = tx.last_insert_rowid();
        let ids = widgets.iter().map(|w| w.id).collect::<Vec<_>>();
        crate::dashboard_history::append(tx, bot, &ids, id)?;
        crate::dashboard_history::event(tx, bot, id, 1, "created")?;
    }
    let id = if let Some(w) = expected {
        w.id
    } else {
        list(tx, bot)?
            .iter()
            .find(|w| !widgets.iter().any(|old| old.id == w.id))
            .ok_or_else(invalid)?
            .id
    };
    let current = list(tx, bot)?
        .into_iter()
        .find(|w| w.id == id)
        .ok_or_else(invalid)?;
    capture(tx, &current, expected.is_none(), false)?;
    interactive_report::advance(tx, expected, &current, source, selection)?;
    Ok(())
}
pub fn duplicate(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Widget,
) -> rusqlite::Result<()> {
    atomic(tx, "dashboard_duplicate", || {
        duplicate_inner(tx, bot, chat, expected)
    })
}
fn duplicate_inner(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Widget,
) -> rusqlite::Result<()> {
    let widgets = list(tx, bot)?;
    if expected.bot != bot || !widgets.contains(expected) {
        return Err(invalid());
    }
    versions(tx, expected)?;
    let tables = table_store::list(tx, bot)?;
    let source = source(expected, &tables).ok_or_else(invalid)?;
    let mut config = expected.config.clone();
    let mut end = config.title.len().min(73);
    while !config.title.is_char_boundary(end) {
        end -= 1;
    }
    config.title = format!("{} copy", config.title[..end].trim_end());
    let selection = interactive_report::selection(tx, expected)?;
    save_with_selection_inner(tx, bot, chat, None, source, &config, Some(&selection))?;
    let id = list(tx, bot)?
        .iter()
        .find(|w| !widgets.iter().any(|old| old.id == w.id))
        .ok_or_else(invalid)?
        .id;
    crate::dashboard_history::event(tx, bot, id, 1, "duplicated")?;
    let current = widgets.iter().map(metadata).collect::<Vec<_>>();
    crate::dashboard_card_duplicate::propose_widget_duplicate(
        metadata(expected),
        &current,
        id,
        &config.title,
    )
    .map_err(|_| invalid())?;
    Ok(())
}
pub fn remove(tx: &Transaction<'_>, bot: i64, chat: i64, w: &Widget) -> rusqlite::Result<()> {
    atomic(tx, "dashboard_remove", || remove_inner(tx, bot, chat, w))
}
fn remove_inner(tx: &Transaction<'_>, bot: i64, chat: i64, w: &Widget) -> rusqlite::Result<()> {
    if w.bot != bot || !crate::runs::owner_exists(tx, bot, chat)? || !list(tx, bot)?.contains(w) {
        return Err(invalid());
    }
    versions(tx, w)?;
    let ids = list(tx, bot)?.iter().map(|w| w.id).collect::<Vec<_>>();
    tx.execute(
        "DELETE FROM local_dashboard_refresh WHERE widget_id=? AND bot_id=?",
        params![w.id, bot],
    )?;
    if tx.execute(
        "DELETE FROM local_dashboard_widgets WHERE id=? AND bot_id=? AND revision=?",
        params![w.id, bot, w.revision],
    )? != 1
    {
        return Err(invalid());
    }
    crate::dashboard_history::remove(tx, bot, &ids, w.id)?;
    crate::dashboard_history::event(tx, bot, w.id, w.revision, "removed")?;
    Ok(())
}
pub(crate) fn columns_match(config: &Config, table: &Table) -> bool {
    config.column < table.data.columns.len()
        && config
            .label_column
            .as_ref()
            .is_none_or(|name| table.data.columns.iter().filter(|c| *c == name).count() == 1)
        && config.filter.as_ref().is_none_or(|f| {
            table
                .data
                .columns
                .iter()
                .filter(|c| **c == f.column)
                .count()
                == 1
        })
}
/// Original row indices are retained even when a filter omits earlier rows.
pub fn selected_rows<'a>(
    w: &Widget,
    t: &'a Table,
) -> Result<Vec<(usize, &'a Vec<String>)>, &'static str> {
    if source(w, std::slice::from_ref(t)).is_none() {
        return Err("Stale or unavailable source.");
    }
    let filter = w.config.filter.as_ref().map(|f| {
        (
            t.data.columns.iter().position(|c| c == &f.column).unwrap(),
            f,
        )
    });
    Ok(t.data
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| filter.is_none_or(|(c, f)| r[c] == f.equals))
        .collect())
}
pub fn filtered_tracker(
    w: &Widget,
    t: &Table,
) -> Result<crate::tracker_completion::TrackerSummary, String> {
    let selected = selected_rows(w, t).map_err(str::to_owned)?;
    let mut filtered = t.clone();
    filtered.data.rows = selected.into_iter().map(|(_, r)| r.clone()).collect();
    tracker(&filtered, w.config.column)
}
pub fn numeric_summary(
    w: &Widget,
    t: &Table,
) -> Result<crate::grid_range_summary::RangeSummary, &'static str> {
    if source(w, std::slice::from_ref(t)).is_none() {
        return Err("Stale or unavailable source.");
    }
    let cells = selected_rows(w, t)?
        .into_iter()
        .map(|(_, r)| vec![r[w.config.column].clone()])
        .collect::<Vec<_>>();
    if cells.is_empty() {
        return Ok(Default::default());
    }
    crate::grid_range_summary::summarize_range(&cells)
}
#[derive(Debug, PartialEq)]
pub struct BarRow {
    pub label: String,
    pub value: Option<f64>,
}
#[derive(Debug, PartialEq)]
pub struct BarPreview {
    pub rows: Vec<BarRow>,
    pub omitted: usize,
    pub scale: f64,
}
pub fn bar_preview(w: &Widget, t: &Table, limit: usize) -> Result<BarPreview, &'static str> {
    if w.config.kind != Kind::Bar || !(1..=12).contains(&limit) {
        return Err("Invalid chart settings.");
    }
    let summary = numeric_summary(w, t)?;
    let scale = summary
        .min
        .unwrap_or(0.)
        .abs()
        .max(summary.max.unwrap_or(0.).abs());
    let scale = if scale == 0. { 1. } else { scale };
    let label = w
        .config
        .label_column
        .as_ref()
        .and_then(|name| t.data.columns.iter().position(|c| c == name));
    let selected = selected_rows(w, t)?;
    let count = selected.len();
    let rows = selected
        .into_iter()
        .take(limit)
        .map(|(i, r)| BarRow {
            label: label
                .map(|c| {
                    if r[c].trim().is_empty() {
                        format!("Row {} (blank label)", i + 1)
                    } else {
                        r[c].clone()
                    }
                })
                .unwrap_or_else(|| format!("Row {}", i + 1)),
            value: r[w.config.column].trim().parse::<f64>().ok(),
        })
        .collect();
    Ok(BarPreview {
        rows,
        omitted: count.saturating_sub(limit),
        scale,
    })
}
pub fn source<'a>(w: &Widget, tables: &'a [Table]) -> Option<&'a Table> {
    tables.iter().find(|t| {
        t.bot == w.bot
            && t.id == w.source
            && t.revision == w.source_revision
            && columns_match(&w.config, t)
    })
}
pub fn tracker(
    t: &Table,
    column: usize,
) -> Result<crate::tracker_completion::TrackerSummary, String> {
    use crate::tracker_completion::{TrackerEntry, TrackerState, summarize_tracker};
    let entries =
        t.data
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let state =
                    match r
                        .get(column)
                        .map(|v| v.trim().to_ascii_lowercase())
                        .as_deref()
                    {
                        Some("todo") => TrackerState::Todo,
                        Some("in progress") => TrackerState::InProgress,
                        Some("done") => TrackerState::Done,
                        Some("blocked") => TrackerState::Blocked,
                        _ => return Err(
                            "Tracker requires Todo, In progress, Done or Blocked for every row."
                                .to_owned(),
                        ),
                    };
                Ok(TrackerEntry {
                    id: (i + 1) as i64,
                    state,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
    summarize_tracker(&entries).map_err(str::to_owned)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn history_fixture(c: Connection) -> Connection {
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let mut c = c;
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        let data =
            table_store::parse(r#"{"columns":["Value","Group"],"rows":[["2","A"],["3","B"]]}"#)
                .unwrap();
        table_store::save(&tx, 0, 10, None, "Synthetic", &data).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let config = Config {
            title: "Original".into(),
            kind: Kind::Metric,
            size: Size::S,
            column: 0,
            aggregate: Aggregate::Mean,
            label_column: None,
            filter: Some(Filter {
                column: "Group".into(),
                equals: "A".into(),
            }),
        };
        save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        let mut config = config;
        config.title = "Edited".into();
        config.size = Size::L;
        config.aggregate = Aggregate::Maximum;
        config.filter.as_mut().unwrap().equals = "B".into();
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        tx.commit().unwrap();
        c
    }
    fn memory_history() -> Connection {
        history_fixture(Connection::open_in_memory().unwrap())
    }
    fn current(c: &Connection) -> Widget {
        list(c, 0).unwrap().remove(0)
    }
    fn review(c: &Connection) -> RestoreReview {
        let w = current(c);
        let h = history(c, 0, 10, &w).unwrap();
        preview_restore(
            c,
            0,
            10,
            &w,
            1,
            &h.last().unwrap().digest,
            "00000000000000000000000000000001",
        )
        .unwrap()
    }
    #[test]
    fn configuration_restore_is_exact_append_only_and_keeps_layout_source_and_receipts() {
        let mut c = memory_history();
        let tx = c.transaction().unwrap();
        let w = current(&tx);
        let layout = crate::dashboard_layout_store::get(&tx, 0, &list(&tx, 0).unwrap()).unwrap();
        // Make layout durable, then verify restore does not rewrite its revision.
        let old = layout.rects[0];
        let mut new = old;
        new.width = 6;
        crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, old, new).unwrap();
        crate::dashboard_refresh::configure(&tx, 0, 10, &w, None, 60, 100).unwrap();
        assert!(crate::dashboard_refresh::tick(&tx, 0, 160).unwrap());
        let receipts = crate::dashboard_refresh::history(&tx, 0, w.id).unwrap();
        let layout = crate::dashboard_layout_store::get(&tx, 0, &list(&tx, 0).unwrap()).unwrap();
        let order = crate::dashboard_history::order(&tx, 0, &list(&tx, 0).unwrap()).unwrap();
        let tables = table_store::list(&tx, 0).unwrap();
        let r = review(&tx);
        let before = history(&tx, 0, 10, &w).unwrap();
        restore(&tx, 0, 10, &r, &r.nonce).unwrap();
        let restored = current(&tx);
        assert_eq!(restored.id, w.id);
        assert_eq!(restored.revision, 3);
        assert_eq!(restored.config, before[1].widget.config);
        assert_eq!(
            (restored.source, restored.source_revision),
            (before[1].widget.source, before[1].widget.source_revision)
        );
        let after = history(&tx, 0, 10, &restored).unwrap();
        assert_eq!(after[0].restored_from, Some(1));
        assert_eq!(&after[1..], before.as_slice());
        assert_eq!(
            crate::dashboard_refresh::history(&tx, 0, w.id).unwrap(),
            receipts
        );
        assert!(!crate::dashboard_refresh::list(&tx, 0).unwrap()[0].active);
        assert_eq!(
            crate::dashboard_layout_store::get(&tx, 0, &list(&tx, 0).unwrap()).unwrap(),
            layout
        );
        assert_eq!(
            crate::dashboard_history::order(&tx, 0, &list(&tx, 0).unwrap()).unwrap(),
            order
        );
        assert_eq!(table_store::list(&tx, 0).unwrap(), tables);
        assert!(restore(&tx, 0, 10, &r.clone(), &r.nonce).is_err());
        tx.commit().unwrap();
    }
    #[test]
    fn restore_rejects_scope_archive_cycles_wrong_nonce_expiry_and_stale_callbacks() {
        for case in 0..7 {
            let mut c = memory_history();
            let mut r = review(&c);
            let tx = c.transaction().unwrap();
            let (bot, chat) = match case {
                0 => (1, 11),
                1 => (0, 11),
                _ => (0, 10),
            };
            if case == 2 {
                tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
                    .unwrap();
            }
            if case == 3 {
                tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
                    .unwrap();
                tx.execute("DELETE FROM archived_conversations", [])
                    .unwrap();
            }
            if case == 4 {
                r.until = std::time::Instant::now();
            }
            if case == 6 {
                let w = current(&tx);
                let t = table_store::list(&tx, 0).unwrap().remove(0);
                save(&tx, 0, 10, Some(&w), &t, &w.config).unwrap();
            }
            let nonce = if case == 5 {
                "00000000000000000000000000000002"
            } else {
                &r.nonce
            };
            let before = current(&tx);
            assert!(restore(&tx, bot, chat, &r, nonce).is_err());
            assert_eq!(current(&tx), before);
            // Even a failed callback cannot reuse any clone with corrected arguments.
            assert!(restore(&tx, 0, 10, &r.clone(), &r.nonce).is_err());
        }
    }
    #[test]
    fn restore_never_refreshes_or_rebinds_changed_missing_or_incompatible_source() {
        for incompatible in [false, true] {
            let mut c = memory_history();
            let r = review(&c);
            let tx = c.transaction().unwrap();
            let t = table_store::list(&tx, 0).unwrap().remove(0);
            let mut data = t.data.clone();
            if incompatible {
                data.columns[1] = "Renamed".into();
            } else {
                data.rows[0][0] = "99".into();
            }
            table_store::save(&tx, 0, 10, Some(&t), "Synthetic", &data).unwrap();
            let before = current(&tx);
            assert!(restore(&tx, 0, 10, &r, &r.nonce).is_err());
            assert!(preview_restore(&tx, 0, 10, &before, 1, &r.selected.digest, &r.nonce).is_err());
            assert_eq!(current(&tx), before);
        }
        let mut c = memory_history();
        let r = review(&c);
        // Simulate corrupt/missing source with FK enforcement disabled; no alternate source is selected.
        c.execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM local_table_artifacts;")
            .unwrap();
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r, &r.nonce).is_err());
    }
    #[test]
    fn failed_lineage_insert_rolls_back_even_if_caller_commits_and_review_is_spent() {
        let mut c = memory_history();
        let w = current(&c);
        let r = review(&c);
        let before = history(&c, 0, 10, &w).unwrap();
        c.execute_batch("CREATE TRIGGER deny_widget_restore BEFORE INSERT ON local_dashboard_restores BEGIN SELECT RAISE(ABORT,'synthetic fault'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r, &r.nonce).is_err());
        tx.commit().unwrap();
        assert_eq!(current(&c), w);
        assert_eq!(history(&c, 0, 10, &w).unwrap(), before);
        c.execute_batch("DROP TRIGGER deny_widget_restore").unwrap();
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r, &r.nonce).is_err());
    }
    #[test]
    fn snapshot_immutability_corruption_and_capacity_fail_closed() {
        let mut c = memory_history();
        assert!(
            c.execute("UPDATE local_dashboard_versions SET digest='bad'", [])
                .is_err()
        );
        assert!(
            c.execute("DELETE FROM local_dashboard_versions", [])
                .is_err()
        );
        assert!(
            c.execute("DELETE FROM local_dashboard_version_state", [])
                .is_err()
        );
        let tx = c.transaction().unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        for _ in 2..HISTORY_LIMIT {
            let w = current(&tx);
            save(&tx, 0, 10, Some(&w), &t, &w.config).unwrap();
        }
        let w = current(&tx);
        let h = history(&tx, 0, 10, &w).unwrap();
        assert_eq!(h.len(), HISTORY_LIMIT);
        assert!(save(&tx, 0, 10, Some(&w), &t, &w.config).is_err());
        let r = review(&tx);
        assert!(restore(&tx, 0, 10, &r, &r.nonce).is_err());
        assert_eq!(current(&tx), w);
        assert_eq!(history(&tx, 0, 10, &w).unwrap(), h);
        tx.commit().unwrap();
        // Simulate at-rest corruption after bypassing only the SQL immutability guard.
        c.execute_batch("DROP TRIGGER dashboard_versions_immutable; UPDATE local_dashboard_versions SET snapshot='{}' WHERE revision=1;").unwrap();
        assert!(history(&c, 0, 10, &current(&c)).is_err());
        let tx = c.transaction().unwrap();
        assert!(migrate(&tx).is_err());
    }
    #[test]
    fn canonical_snapshot_and_contiguous_baseline_validation_reject_tampering() {
        for gap in [false, true] {
            let mut c = memory_history();
            if gap {
                c.execute_batch("DROP TRIGGER dashboard_versions_no_delete; DELETE FROM local_dashboard_versions WHERE revision=1;").unwrap();
            } else {
                let bytes: String = c
                    .query_row(
                        "SELECT snapshot FROM local_dashboard_versions WHERE revision=1",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                let bytes = format!(" {bytes}");
                c.execute_batch("DROP TRIGGER dashboard_versions_immutable")
                    .unwrap();
                c.execute(
                    "UPDATE local_dashboard_versions SET snapshot=?,digest=? WHERE revision=1",
                    params![bytes, crate::library::digest(bytes.as_bytes())],
                )
                .unwrap();
            }
            let tx = c.transaction().unwrap();
            assert!(history(&tx, 0, 10, &current(&tx)).is_err());
            let t = table_store::list(&tx, 0).unwrap().remove(0);
            let w = current(&tx);
            assert!(save(&tx, 0, 10, Some(&w), &t, &w.config).is_err());
        }
    }
    #[test]
    fn logical_widget_delete_cleans_configuration_history_without_touching_other_cards() {
        let mut c = memory_history();
        let tx = c.transaction().unwrap();
        let r = review(&tx);
        restore(&tx, 0, 10, &r, &r.nonce).unwrap();
        let w = current(&tx);
        duplicate(&tx, 0, 10, &w).unwrap();
        let cards = list(&tx, 0).unwrap();
        let other = cards.iter().find(|x| x.id != w.id).unwrap().clone();
        let other_history = history(&tx, 0, 10, &other).unwrap();
        remove(&tx, 0, 10, &w).unwrap();
        assert_eq!(list(&tx, 0).unwrap(), vec![other.clone()]);
        assert_eq!(history(&tx, 0, 10, &other).unwrap(), other_history);
        for table in [
            "local_dashboard_versions",
            "local_dashboard_restores",
            "local_dashboard_version_state",
        ] {
            assert_eq!(
                tx.query_row(
                    &format!("SELECT count(*) FROM {table} WHERE widget_id=?"),
                    [w.id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
        }
        assert_eq!(table_store::list(&tx, 0).unwrap().len(), 1);
        crate::dashboard_layout_store::get(&tx, 0, &list(&tx, 0).unwrap()).unwrap();
    }
    #[test]
    fn legacy_migration_seeds_current_only_and_reopen_preserves_restore_lineage() {
        let path = std::env::temp_dir().join(format!(
            "tara-widget-history-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut c = history_fixture(Connection::open(&path).unwrap());
        let w = current(&c);
        // Emulate a legacy database with only the current r2; never invent r1.
        c.execute_batch("DROP TRIGGER dashboard_versions_immutable; DROP TRIGGER dashboard_versions_no_delete; DROP TRIGGER dashboard_version_state_no_delete; DELETE FROM local_dashboard_versions; DELETE FROM local_dashboard_version_state;").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let h = history(&tx, 0, 10, &w).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].widget.revision, 2);
        assert!(h[0].legacy_baseline);
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut config = w.config.clone();
        config.title = "New".into();
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = current(&tx);
        let r = preview_restore(
            &tx,
            0,
            10,
            &w,
            2,
            &h[0].digest,
            "00000000000000000000000000000002",
        )
        .unwrap();
        restore(&tx, 0, 10, &r, &r.nonce).unwrap();
        let expected = history(&tx, 0, 10, &current(&tx)).unwrap();
        tx.commit().unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(history(&c, 0, 10, &current(&c)).unwrap(), expected);
        assert!(preview_restore(&c, 0, 10, &current(&c), 2, &h[0].digest, &r.nonce).is_err());
        drop(c);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn refresh_captures_new_source_revision_and_old_snapshot_cannot_silently_rebind() {
        let mut c = memory_history();
        let tx = c.transaction().unwrap();
        let w = current(&tx);
        let old_history = history(&tx, 0, 10, &w).unwrap();
        crate::dashboard_refresh::configure(&tx, 0, 10, &w, None, 60, 100).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut data = t.data.clone();
        data.rows[0][0] = "7".into();
        table_store::save(&tx, 0, 10, Some(&t), "Synthetic", &data).unwrap();
        assert!(crate::dashboard_refresh::tick(&tx, 0, 160).unwrap());
        let w = current(&tx);
        let h = history(&tx, 0, 10, &w).unwrap();
        assert_eq!(h.len(), 3);
        assert_eq!(&h[1..], old_history.as_slice());
        assert_eq!((h[0].widget.revision, h[0].widget.source_revision), (3, 2));
        assert!(
            preview_restore(
                &tx,
                0,
                10,
                &w,
                1,
                &h[2].digest,
                "00000000000000000000000000000001"
            )
            .is_err()
        );
        assert_eq!(current(&tx), w);
        assert_eq!(
            crate::dashboard_refresh::history(&tx, 0, w.id)
                .unwrap()
                .total,
            1
        );
    }
    #[test]
    fn outer_rollback_preserves_history_but_does_not_revive_review_clones() {
        let mut c = memory_history();
        let w = current(&c);
        let before = history(&c, 0, 10, &w).unwrap();
        let r = review(&c);
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r, &r.nonce).unwrap();
        drop(tx);
        assert_eq!(current(&c), w);
        assert_eq!(history(&c, 0, 10, &w).unwrap(), before);
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r.clone(), &r.nonce).is_err());
    }
    #[test]
    fn global_history_capacity_and_capture_fault_roll_back_widget_event_and_order() {
        for capacity in [true, false] {
            let mut c = memory_history();
            if capacity {
                c.execute_batch("WITH RECURSIVE n(x) AS (VALUES(3) UNION ALL SELECT x+1 FROM n WHERE x<8192) INSERT INTO local_dashboard_versions SELECT -x,0,1,'{}',printf('%064d',0) FROM n;").unwrap();
            } else {
                c.execute_batch("CREATE TRIGGER deny_widget_snapshot BEFORE INSERT ON local_dashboard_versions BEGIN SELECT RAISE(ABORT,'synthetic fault'); END;").unwrap();
            }
            let cards = list(&c, 0).unwrap();
            let events = crate::dashboard_history::events(&c, 0).unwrap();
            let tx = c.transaction().unwrap();
            let t = table_store::list(&tx, 0).unwrap().remove(0);
            assert!(save(&tx, 0, 10, None, &t, &cards[0].config).is_err());
            tx.commit().unwrap();
            assert_eq!(list(&c, 0).unwrap(), cards);
            assert_eq!(crate::dashboard_history::events(&c, 0).unwrap(), events);
            crate::dashboard_history::order(&c, 0, &cards).unwrap();
        }
    }
    #[test]
    fn selected_snapshot_corruption_after_preview_and_lineage_tampering_fail_closed() {
        let mut c = memory_history();
        let r = review(&c);
        c.execute_batch("DROP TRIGGER dashboard_versions_immutable; UPDATE local_dashboard_versions SET digest=printf('%064d',0) WHERE revision=1;").unwrap();
        let tx = c.transaction().unwrap();
        let before = current(&tx);
        assert!(restore(&tx, 0, 10, &r, &r.nonce).is_err());
        assert_eq!(current(&tx), before);
        drop(tx);
        let mut c = memory_history();
        let r = review(&c);
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r, &r.nonce).unwrap();
        tx.commit().unwrap();
        assert!(
            c.execute("DELETE FROM local_dashboard_restores", [])
                .is_err()
        );
        assert!(
            c.execute("UPDATE local_dashboard_restores SET source_revision=2", [])
                .is_err()
        );
        c.execute_batch("DROP TRIGGER dashboard_restores_immutable; UPDATE local_dashboard_restores SET source_revision=2;").unwrap();
        assert!(history(&c, 0, 10, &current(&c)).is_err());
    }
    #[test]
    fn dashboard_filter_projects_all_card_kinds_and_refresh_stops_on_schema_change() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        let mut d=table_store::parse(r#"{"columns":["Group","Value","Status"],"rows":[["Other","100","Todo"],["A","-3","Done"],["A","5","Blocked"],["a","20","Done"],["","0","Todo"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Filtered", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut config = Config {
            title: "Filtered".into(),
            kind: Kind::Bar,
            size: Size::M,
            column: 1,
            aggregate: Aggregate::Sum,
            label_column: None,
            filter: Some(Filter {
                column: "Group".into(),
                equals: "A".into(),
            }),
        };
        save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(
            selected_rows(&w, &t)
                .unwrap()
                .iter()
                .map(|(i, _)| *i)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(numeric_summary(&w, &t).unwrap().sum, Some(2.));
        let bar = bar_preview(&w, &t, 1).unwrap();
        assert_eq!(bar.scale, 5.);
        assert_eq!(bar.omitted, 1);
        assert_eq!(bar.rows[0].label, "Row 2");
        assert_eq!(bar.rows[0].value, Some(-3.));
        let mut other = t.clone();
        other.bot = 1;
        assert!(selected_rows(&w, &other).is_err());
        let mut stale = t.clone();
        stale.revision += 1;
        assert!(selected_rows(&w, &stale).is_err());
        config.kind = Kind::Tracker;
        config.column = 2;
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        let summary = filtered_tracker(&w, &t).unwrap();
        assert_eq!((summary.total, summary.done, summary.blocked), (2, 1, 1));
        config.filter.as_mut().unwrap().equals = "missing".into();
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(filtered_tracker(&w, &t).unwrap().done_percent, None);
        config.kind = Kind::Metric;
        config.column = 1;
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(numeric_summary(&w, &t).unwrap().sum, None);
        config.filter.as_mut().unwrap().equals = "".into();
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(numeric_summary(&w, &t).unwrap().sum, Some(0.));
        crate::dashboard_refresh::configure(&tx, 0, 10, &w, None, 60, 100).unwrap();
        d.columns[0] = "Renamed".into();
        table_store::save(&tx, 0, 10, Some(&t), "Filtered", &d).unwrap();
        assert!(crate::dashboard_refresh::tick(&tx, 0, 160).unwrap());
        assert!(!crate::dashboard_refresh::list(&tx, 0).unwrap()[0].active);
        assert_eq!(list(&tx, 0).unwrap()[0], w);
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0].config.filter, config.filter);
    }
    #[test]
    fn metric_aggregation_and_signed_bars_are_exact_and_revision_pinned() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        table_store::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        let d=table_store::parse(r#"{"columns":["Label","Value"],"rows":[["Loss","-4"],["Gain","2"],["Flat","0"],["Missing",""],["Text","unknown"],["Large","10"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Metrics", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let legacy: Config =
            serde_json::from_str(r#"{"title":"Legacy","kind":"Metric","size":"M","column":1}"#)
                .unwrap();
        assert_eq!(legacy.aggregate, Aggregate::Sum);
        assert!(legacy.label_column.is_none());
        let mut config = Config {
            aggregate: Aggregate::Mean,
            ..legacy
        };
        save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        let summary = numeric_summary(&w, &t).unwrap();
        assert_eq!((summary.numeric, summary.missing, summary.text), (4, 1, 1));
        assert_eq!(
            Aggregate::ALL.map(|a| a.value(&summary)),
            [Some(8.), Some(2.), Some(-4.), Some(10.), Some(4.)]
        );
        assert_eq!(w.config.aggregate.value(&summary), Some(2.));
        assert_eq!(Aggregate::Mean.value(&Default::default()), None);
        assert_eq!(Aggregate::NumericCount.value(&Default::default()), Some(0.));
        config.kind = Kind::Bar;
        assert!(save(&tx, 0, 10, Some(&w), &t, &config).is_err());
        config.aggregate = Aggregate::Sum;
        config.label_column = Some("Label".into());
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        let chart = bar_preview(&w, &t, 5).unwrap();
        assert_eq!(chart.scale, 10.);
        assert_eq!(chart.omitted, 1);
        assert_eq!(
            chart.rows.iter().map(|r| r.value).collect::<Vec<_>>(),
            vec![Some(-4.), Some(2.), Some(0.), None, None]
        );
        assert_eq!(chart.rows[0].label, "Loss");
        assert!(bar_preview(&w, &t, 13).is_err());
        let mut stale = t.clone();
        stale.revision += 1;
        assert!(bar_preview(&w, &stale, 5).is_err());
        let mut other = t.clone();
        other.bot = 1;
        assert!(numeric_summary(&w, &other).is_err());
        duplicate(&tx, 0, 10, &w).unwrap();
        let copy = list(&tx, 0).unwrap().pop().unwrap();
        assert_eq!(copy.config.label_column, Some("Label".into()));
        let mut bad = t.clone();
        bad.data.rows[5][1] = "NaN".into();
        assert!(bar_preview(&w, &bad, 3).is_err());
        config.label_column = Some("Missing column".into());
        assert!(save(&tx, 0, 10, Some(&w), &t, &config).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap().len(), 2);
    }
    #[test]
    fn widget_source_revision_and_owner_are_explicit() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        table_store::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        let data =
            table_store::parse(r#"{"columns":["Status"],"rows":[["Done"],["Todo"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Tracker", &data).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let config = Config {
            title: "Project".into(),
            kind: Kind::Tracker,
            size: Size::M,
            column: 0,
            aggregate: Aggregate::Sum,
            label_column: None,
            filter: None,
        };
        assert!(save(&tx, 1, 11, None, &t, &config).is_err());
        save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        duplicate(&tx, 0, 10, &w).unwrap();
        let copy = list(&tx, 0).unwrap().pop().unwrap();
        assert_ne!(copy.id, w.id);
        assert_eq!(copy.source_revision, w.source_revision);
        let expected = list(&tx, 0).unwrap();
        crate::dashboard_history::move_card(&tx, 0, 10, &expected, &copy, true).unwrap();
        assert_eq!(list(&tx, 0).unwrap()[0].id, copy.id);
        let widgets = list(&tx, 0).unwrap();
        let layout = crate::dashboard_layout_store::get(&tx, 0, &widgets).unwrap();
        let old = layout.rects[0];
        let smaller = crate::dashboard_grid_layout::WidgetRect { width: 6, ..old };
        crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, old, smaller).unwrap();
        assert!(crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, old, smaller).is_err());
        let layout = crate::dashboard_layout_store::get(&tx, 0, &widgets).unwrap();
        let other = layout.rects[1];
        let collision = crate::dashboard_grid_layout::WidgetRect { row: 0, ..other };
        assert!(
            crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, other, collision).is_err()
        );
        let side = crate::dashboard_grid_layout::WidgetRect {
            row: 0,
            column: 6,
            width: 6,
            ..other
        };
        crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, other, side).unwrap();
        assert_eq!(
            crate::dashboard_layout_store::get(&tx, 0, &widgets)
                .unwrap()
                .rects[1],
            side
        );
        duplicate(&tx, 0, 10, &w).unwrap();
        let all = list(&tx, 0).unwrap();
        assert_eq!(
            crate::dashboard_layout_store::get(&tx, 0, &all)
                .unwrap()
                .rects
                .len(),
            3
        );
        remove(&tx, 0, 10, all.last().unwrap()).unwrap();

        assert!(crate::dashboard_history::move_card(&tx, 0, 10, &expected, &copy, true).is_err());
        assert!(crate::dashboard_history::move_card(&tx, 1, 11, &expected, &copy, true).is_err());
        assert_eq!(
            crate::dashboard_history::events(&tx, 0).unwrap()[0].action,
            "removed"
        );
        remove(&tx, 0, 10, &copy).unwrap();

        assert_eq!(tracker(&t, 0).unwrap().done_percent, Some(50));
        assert!(source(&w, std::slice::from_ref(&t)).is_some());
        table_store::save(&tx, 0, 10, Some(&t), "Updated", &data).unwrap();
        let updated = table_store::list(&tx, 0).unwrap().remove(0);
        assert!(source(&w, std::slice::from_ref(&updated)).is_none());
        assert!(save(&tx, 0, 10, Some(&w), &t, &config).is_err());
        save(&tx, 0, 10, Some(&w), &updated, &config).unwrap();
        assert!(remove(&tx, 0, 10, &w).is_err());
        let current = list(&tx, 0).unwrap().remove(0);
        assert!(source(&current, &[updated]).is_some());
        assert!(list(&tx, 1).unwrap().is_empty());
        remove(&tx, 0, 10, &current).unwrap();
        assert!(list(&tx, 0).unwrap().is_empty());
        tx.commit().unwrap();
    }
}
