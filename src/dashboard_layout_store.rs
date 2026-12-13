//! Reviewed two-dimensional dashboard layout metadata and collision checks.
use crate::{
    dashboard_grid_layout::{WidgetRect, validate_layout},
    dashboard_store::Widget,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub bot: i64,
    pub revision: i64,
    pub rects: Vec<WidgetRect>,
}
// Lead hooks: run migrate in the workspace upgrade transaction and include ready()
// in Storage readiness (three additive tables, six immutable triggers). Expose
// history/preview_restore as reads and restore through the existing revision-checked
// Store write transaction. Never route restore through widget save/refresh.
// State owns Option<RestoreReview>, takes it before confirm,
// and clears it on chat/bot/history/editor changes. Disable restore with an unsaved
// layout draft. Render history's exact rectangles and identities, legacy_baseline,
// restored_from, and both review layouts in the existing native Spaces layout card.
// Generate a fresh random 32-lowercase-hex nonce per preview and bind it into the
// confirm callback. On a history error show history unavailable; keep current
// geometry/removal usable and never manufacture or backfill missing entries.
// No API here grants refresh, provider, tool or dispatch authority.
pub const HISTORY_LIMIT: usize = 64;
const HISTORY_COUNT: i64 = 8192;
const HISTORY_BYTES: i64 = 32 * 1024 * 1024;
const SNAPSHOT_BYTES: usize = 65536;
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    atomic(tx, || {
        tx.execute_batch("CREATE TABLE IF NOT EXISTS dashboard_rect_layouts(bot_id INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),rectangles TEXT NOT NULL CHECK(length(rectangles)<=4096));
        CREATE TABLE IF NOT EXISTS dashboard_layout_baselines(bot_id INTEGER PRIMARY KEY,first_revision INTEGER NOT NULL CHECK(first_revision>0),legacy INTEGER NOT NULL CHECK(legacy IN(0,1)));
        CREATE TABLE IF NOT EXISTS dashboard_layout_versions(bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),snapshot TEXT NOT NULL CHECK(length(CAST(snapshot AS BLOB))<=65536),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(bot_id,revision)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS dashboard_layout_restores(bot_id INTEGER NOT NULL,revision INTEGER NOT NULL,chat_id INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_digest TEXT NOT NULL,nonce TEXT NOT NULL UNIQUE,PRIMARY KEY(bot_id,revision));
        CREATE TRIGGER IF NOT EXISTS layout_versions_no_update BEFORE UPDATE ON dashboard_layout_versions BEGIN SELECT RAISE(ABORT,'immutable layout version'); END;
        CREATE TRIGGER IF NOT EXISTS layout_versions_no_delete BEFORE DELETE ON dashboard_layout_versions BEGIN SELECT RAISE(ABORT,'immutable layout version'); END;
        CREATE TRIGGER IF NOT EXISTS layout_baselines_no_update BEFORE UPDATE ON dashboard_layout_baselines BEGIN SELECT RAISE(ABORT,'immutable layout baseline'); END;
        CREATE TRIGGER IF NOT EXISTS layout_baselines_no_delete BEFORE DELETE ON dashboard_layout_baselines BEGIN SELECT RAISE(ABORT,'immutable layout baseline'); END;
        CREATE TRIGGER IF NOT EXISTS layout_restores_no_update BEFORE UPDATE ON dashboard_layout_restores BEGIN SELECT RAISE(ABORT,'immutable layout restore'); END;
        CREATE TRIGGER IF NOT EXISTS layout_restores_no_delete BEFORE DELETE ON dashboard_layout_restores BEGIN SELECT RAISE(ABORT,'immutable layout restore'); END;")?;
        // On a fresh workspace the widget table is created later by dashboard_store.
        let mut q =
            tx.prepare("SELECT bot_id FROM dashboard_rect_layouts ORDER BY bot_id LIMIT 8193")?;
        let bots = q
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if bots.len() > HISTORY_COUNT as usize {
            return Err(invalid());
        }
        for bot in bots {
            let identities = identities(tx, bot)?;
            let ids = identities.iter().map(|w| w.id).collect::<Vec<_>>();
            let layout = stored(tx, bot, &ids)?.ok_or_else(invalid)?;
            if !has_baseline(tx, bot)? {
                capture(tx, &layout, &identities, true)?;
            }
            // Existing gaps (capacity-safe removal) are deliberately not backfilled.
            read_versions(tx, &layout)?;
        }
        Ok(())
    })
}
/// Additive readiness includes columns, immutable triggers and legacy seeding.
pub fn ready(c: &Connection) -> rusqlite::Result<bool> {
    let triggers: bool = c.query_row("SELECT count(*)=6 FROM sqlite_master WHERE type='trigger' AND name IN ('layout_versions_no_update','layout_versions_no_delete','layout_baselines_no_update','layout_baselines_no_delete','layout_restores_no_update','layout_restores_no_delete')", [], |r| r.get(0))?;
    Ok(triggers && [
        "SELECT bot_id,first_revision,legacy FROM dashboard_layout_baselines LIMIT 0",
        "SELECT bot_id,revision,snapshot,digest FROM dashboard_layout_versions LIMIT 0",
        "SELECT bot_id,revision,chat_id,source_revision,source_digest,nonce FROM dashboard_layout_restores LIMIT 0",
    ].iter().all(|q| c.prepare(q).is_ok()) && c.query_row("SELECT NOT EXISTS(SELECT 1 FROM dashboard_rect_layouts l WHERE NOT EXISTS(SELECT 1 FROM dashboard_layout_baselines b WHERE b.bot_id=l.bot_id))", [], |r| r.get::<_, bool>(0))?)
}
fn atomic(tx: &Transaction<'_>, f: impl FnOnce() -> rusqlite::Result<()>) -> rusqlite::Result<()> {
    tx.execute_batch("SAVEPOINT rectangle_history_write")?;
    match f() {
        Ok(()) => tx.execute_batch("RELEASE rectangle_history_write"),
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO rectangle_history_write; RELEASE rectangle_history_write",
            )?;
            Err(e)
        }
    }
}
/// Refresh revisions/data are intentionally absent: geometry history cannot restore
/// widget values or refresh authority. Config and source ID must still match today.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub id: i64,
    pub source: i64,
    pub config: crate::dashboard_store::Config,
}
fn identities(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Identity>> {
    // append/remove run after inventory mutation, before dashboard_card_order is
    // updated. Do not call dashboard_store::list at this intermediate boundary.
    let mut q = c.prepare("SELECT id,source_id,config FROM local_dashboard_widgets WHERE bot_id=? ORDER BY id LIMIT 25")?;
    let out = q
        .query_map([bot], |r| {
            let raw: String = r.get(2)?;
            if raw.len() > 2048 {
                return Err(invalid());
            }
            Ok(Identity {
                id: r.get(0)?,
                source: r.get(1)?,
                config: serde_json::from_str(&raw).map_err(|_| invalid())?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if out.len() > 24 || out.iter().any(|w| w.id <= 0 || w.source <= 0) {
        return Err(invalid());
    }
    Ok(out)
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    layout: Layout,
    identities: Vec<Identity>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub layout: Layout,
    pub identities: Vec<Identity>,
    pub digest: String,
    pub legacy_baseline: bool,
    pub restored_from: Option<i64>,
}
fn has_baseline(c: &Connection, bot: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM dashboard_layout_baselines WHERE bot_id=?)",
        [bot],
        |r| r.get(0),
    )
}
fn valid_identity(w: &Identity) -> bool {
    use crate::dashboard_store::{Aggregate, Kind};
    let c = &w.config;
    w.id > 0
        && w.source > 0
        && c.column < 16
        && !c.title.is_empty()
        && c.title.trim() == c.title
        && c.title.len() <= 80
        && !c.title.chars().any(char::is_control)
        && (c.kind == Kind::Metric || c.aggregate == Aggregate::Sum)
        && (c.kind == Kind::Bar || c.label_column.is_none())
        && c.label_column.as_ref().is_none_or(|n| {
            !n.trim().is_empty() && n.len() <= 1024 && !n.chars().any(char::is_control)
        })
        && c.filter.as_ref().is_none_or(|f| {
            !f.column.trim().is_empty()
                && f.column.len() <= 512
                && f.equals.len() <= 512
                && !f.column.chars().any(char::is_control)
                && !f.equals.chars().any(char::is_control)
        })
        && serde_json::to_string(c).is_ok_and(|raw| raw.len() <= 2048)
}
fn encoded(layout: &Layout, identities: &[Identity]) -> rusqlite::Result<String> {
    if layout.revision <= 0
        || validate_layout(60, &layout.rects).map_err(|_| invalid())? != layout.rects
    {
        return Err(invalid());
    }
    let mut ids = layout.rects.iter().map(|r| r.id).collect::<Vec<_>>();
    ids.sort_unstable();
    if ids != identities.iter().map(|w| w.id).collect::<Vec<_>>()
        || identities.windows(2).any(|w| w[0].id >= w[1].id)
        || identities.iter().any(|w| !valid_identity(w))
    {
        return Err(invalid());
    }
    let raw = serde_json::to_string(&Snapshot {
        layout: layout.clone(),
        identities: identities.to_vec(),
    })
    .map_err(|_| invalid())?;
    if raw.len() > SNAPSHOT_BYTES {
        return Err(invalid());
    }
    Ok(raw)
}
fn room(c: &Connection, bot: i64, bytes: usize) -> rusqlite::Result<bool> {
    let (n,b,local):(i64,i64,i64)=c.query_row("SELECT count(*),coalesce(sum(length(CAST(snapshot AS BLOB))+64),0),coalesce(sum(bot_id=?),0) FROM dashboard_layout_versions",[bot],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    Ok(n < HISTORY_COUNT
        && local < HISTORY_LIMIT as i64
        && b.checked_add(bytes as i64 + 64)
            .is_some_and(|b| b <= HISTORY_BYTES))
}
fn capture(
    tx: &Transaction<'_>,
    layout: &Layout,
    identities: &[Identity],
    legacy: bool,
) -> rusqlite::Result<()> {
    let raw = encoded(layout, identities)?;
    if !room(tx, layout.bot, raw.len())? {
        return Err(invalid());
    }
    if !has_baseline(tx, layout.bot)? {
        tx.execute(
            "INSERT INTO dashboard_layout_baselines VALUES(?,?,?)",
            params![layout.bot, layout.revision, legacy],
        )?;
    }
    tx.execute(
        "INSERT INTO dashboard_layout_versions VALUES(?,?,?,?)",
        params![
            layout.bot,
            layout.revision,
            raw,
            crate::library::digest(raw.as_bytes())
        ],
    )?;
    Ok(())
}
fn read_versions(c: &Connection, current: &Layout) -> rusqlite::Result<Vec<Version>> {
    let (first, legacy): (i64, bool) = c.query_row(
        "SELECT first_revision,legacy FROM dashboard_layout_baselines WHERE bot_id=?",
        [current.bot],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut q=c.prepare("SELECT revision,snapshot,digest FROM dashboard_layout_versions WHERE bot_id=? ORDER BY revision LIMIT 65")?;
    let mut rows = q.query([current.bot])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let revision: i64 = r.get(0)?;
        let raw: String = r.get(1)?;
        let digest: String = r.get(2)?;
        if raw.len() > SNAPSHOT_BYTES || digest != crate::library::digest(raw.as_bytes()) {
            return Err(invalid());
        }
        let s: Snapshot = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if s.layout.bot != current.bot
            || s.layout.revision != revision
            || revision < first
            || revision > current.revision
            || encoded(&s.layout, &s.identities)? != raw
            || out.len() >= HISTORY_LIMIT
        {
            return Err(invalid());
        }
        if revision != first.checked_add(out.len() as i64).ok_or_else(invalid)? {
            return Err(invalid());
        }
        out.push(Version {
            layout: s.layout,
            identities: s.identities,
            digest,
            legacy_baseline: legacy && revision == first,
            restored_from: None,
        });
    }
    if first <= 0 || first > current.revision {
        return Err(invalid());
    }
    // A capacity removal may leave the durable current ahead of history. Retain
    // old exact evidence; callers must not offer restoration across that gap.
    if let Some(v) = out.iter().find(|v| v.layout.revision == current.revision) {
        if v.layout != *current {
            return Err(invalid());
        }
    }
    let mut q=c.prepare("SELECT revision,source_revision,source_digest,nonce,chat_id FROM dashboard_layout_restores WHERE bot_id=? LIMIT 65")?;
    let mut rows = q.query([current.bot])?;
    let mut count = 0;
    while let Some(r) = rows.next()? {
        count += 1;
        let dest: i64 = r.get(0)?;
        let src: i64 = r.get(1)?;
        let digest: String = r.get(2)?;
        let nonce: String = r.get(3)?;
        let source = out
            .iter()
            .find(|v| v.layout.revision == src)
            .ok_or_else(invalid)?;
        if count > HISTORY_LIMIT
            || src >= dest
            || source.digest != digest
            || !valid_nonce(&nonce)
            || r.get::<_, i64>(4)? < 0
        {
            return Err(invalid());
        }
        let rects = source.layout.rects.clone();
        let ids = source.identities.clone();
        let target = out
            .iter_mut()
            .find(|v| v.layout.revision == dest)
            .ok_or_else(invalid)?;
        if target.layout.rects != rects || target.identities != ids {
            return Err(invalid());
        }
        target.restored_from = Some(src);
    }
    out.reverse();
    Ok(out)
}
fn stored(c: &Connection, bot: i64, ids: &[i64]) -> rusqlite::Result<Option<Layout>> {
    let value: Option<(i64, String)> = c
        .query_row(
            "SELECT revision,rectangles FROM dashboard_rect_layouts WHERE bot_id=?",
            [bot],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((revision, raw)) = value else {
        return Ok(None);
    };
    if revision <= 0 || raw.len() > 4096 {
        return Err(invalid());
    }
    let rects: Vec<WidgetRect> = serde_json::from_str(&raw).map_err(|_| invalid())?;
    let rects = validate_layout(60, &rects).map_err(|_| invalid())?;
    let mut known = ids.to_vec();
    known.sort_unstable();
    let mut found = rects.iter().map(|r| r.id).collect::<Vec<_>>();
    found.sort_unstable();
    if known != found {
        return Err(invalid());
    }
    Ok(Some(Layout {
        bot,
        revision,
        rects,
    }))
}
pub fn get(c: &Connection, bot: i64, widgets: &[Widget]) -> rusqlite::Result<Layout> {
    if widgets.iter().any(|w| w.bot != bot) {
        return Err(invalid());
    }
    let ids = widgets.iter().map(|w| w.id).collect::<Vec<_>>();
    if let Some(layout) = stored(c, bot, &ids)? {
        return Ok(layout);
    }
    derived(bot, &ids)
}
fn derived(bot: i64, ids: &[i64]) -> rusqlite::Result<Layout> {
    let rects = ids
        .iter()
        .enumerate()
        .map(|(i, id)| WidgetRect {
            id: *id,
            row: i * 2,
            column: 0,
            width: 12,
            height: 2,
        })
        .collect::<Vec<_>>();
    Ok(Layout {
        bot,
        revision: 0,
        rects: validate_layout(60, &rects).map_err(|_| invalid())?,
    })
}
fn put(
    tx: &Transaction<'_>,
    old: &Layout,
    rects: &[WidgetRect],
    removal: bool,
) -> rusqlite::Result<()> {
    let next = Layout {
        bot: old.bot,
        revision: old.revision.checked_add(1).ok_or_else(invalid)?,
        rects: validate_layout(60, rects).map_err(|_| invalid())?,
    };
    let identities = identities(tx, old.bot)?;
    let raw = encoded(&next, &identities)?;
    let history_complete = if old.revision == 0 {
        true
    } else if has_baseline(tx, old.bot)? {
        read_versions(tx, old)?
            .first()
            .is_some_and(|v| v.layout == *old)
    } else {
        false
    };
    let keep = history_complete && room(tx, old.bot, raw.len())?;
    if !keep && !removal {
        return Err(invalid());
    }
    // Conservative capacity policy: never delete immutable history or fabricate a
    // missing revision. Stop edits/appends; allow removal with exact current-only
    // geometry and a visible history gap. No further restore across that gap.
    let rects = serde_json::to_string(&next.rects).map_err(|_| invalid())?;
    tx.execute("INSERT INTO dashboard_rect_layouts VALUES(?,?,?) ON CONFLICT(bot_id) DO UPDATE SET revision=excluded.revision,rectangles=excluded.rectangles",params![next.bot,next.revision,rects])?;
    if keep {
        capture(tx, &next, &identities, false)?;
    } else if !has_baseline(tx, next.bot)? {
        // Empty history marker: capacity must not make an implicit-layout removal
        // block migration/reopen or invent a durable revision-zero snapshot.
        tx.execute(
            "INSERT INTO dashboard_layout_baselines VALUES(?,?,0)",
            params![next.bot, next.revision],
        )?;
    }
    Ok(())
}
pub fn append(tx: &Transaction<'_>, bot: i64, old_ids: &[i64], id: i64) -> rusqlite::Result<()> {
    atomic(tx, || {
        if id <= 0 || old_ids.contains(&id) || old_ids.len() >= 24 {
            return Err(invalid());
        }
        let old = stored(tx, bot, old_ids)?.unwrap_or(derived(bot, old_ids)?);
        for width in [12, 6, 4, 2, 1] {
            for row in 0..59 {
                for column in 0..=12 - width {
                    let mut rects = old.rects.clone();
                    rects.push(WidgetRect {
                        id,
                        row,
                        column,
                        width,
                        height: 2,
                    });
                    if validate_layout(60, &rects).is_ok() {
                        return put(tx, &old, &rects, false);
                    }
                }
            }
        }
        Err(invalid())
    })
}
pub fn remove(tx: &Transaction<'_>, bot: i64, old_ids: &[i64], id: i64) -> rusqlite::Result<()> {
    atomic(tx, || {
        if !old_ids.contains(&id) {
            return Err(invalid());
        }
        let old = stored(tx, bot, old_ids)?.unwrap_or(derived(bot, old_ids)?);
        let rects = old
            .rects
            .iter()
            .copied()
            .filter(|r| r.id != id)
            .collect::<Vec<_>>();
        put(tx, &old, &rects, true)
    })
}
fn scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn edit(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Layout,
    old: WidgetRect,
    new: WidgetRect,
) -> rusqlite::Result<()> {
    atomic(tx, || {
        scope(tx, bot, chat)?;
        let widgets = crate::dashboard_store::list(tx, bot)?;
        if expected.bot != bot || get(tx, bot, &widgets)? != *expected {
            return Err(invalid());
        }
        let next = crate::dashboard_layout_edit::edit_layout(60, &expected.rects, old, new)
            .map_err(|_| invalid())?;
        let w = widgets
            .iter()
            .find(|w| w.id == old.id)
            .ok_or_else(invalid)?;
        put(tx, expected, &next, false)?;
        crate::dashboard_history::event(tx, bot, w.id, w.revision, "moved")
    })
}
/// Newest first; revision zero is derived and is never an available history entry.
/// Gaps after a capacity-safe removal make history unavailable (current still loads).
pub fn history(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Layout,
) -> rusqlite::Result<Vec<Version>> {
    scope(c, bot, chat)?;
    if current.bot != bot || get(c, bot, &crate::dashboard_store::list(c, bot)?)? != *current {
        return Err(invalid());
    }
    if current.revision == 0 {
        return Ok(vec![]);
    }
    let out = read_versions(c, current)?;
    if out.first().is_none_or(|v| v.layout != *current) {
        return Err(invalid());
    }
    Ok(out)
}
fn valid_nonce(n: &str) -> bool {
    n.len() == 32
        && n.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// An exact choice for an existing widget. Source identity and A1 typed report
/// selection cannot be changed through personalization; use their own reviews.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WidgetChoice {
    pub id: i64,
    pub config: crate::dashboard_store::Config,
}

/// Process-local, five-minute, single-use review. Deliberately not serializable:
/// reopen requires a fresh review of current sources, selection and geometry.
#[derive(Clone, Debug)]
pub struct ArrangementReview {
    chat: i64,
    before: Layout,
    after: Vec<WidgetRect>,
    choices: Vec<WidgetChoice>,
    widgets: Vec<Widget>,
    reports: Vec<crate::dashboard_store::interactive_report::Projection>,
    nonce: String,
    epoch: i64,
    until: std::time::Instant,
    spent: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl ArrangementReview {
    pub fn before(&self) -> &Layout {
        &self.before
    }
    /// Canonical visual order; also becomes the full-card reading order on save.
    pub fn rectangles(&self) -> &[WidgetRect] {
        &self.after
    }
    pub fn choices(&self) -> &[WidgetChoice] {
        &self.choices
    }
    pub fn widgets(&self) -> &[Widget] {
        &self.widgets
    }
    /// Selected reports only, with the same source fences as A1 open/export.
    pub fn reports(&self) -> &[crate::dashboard_store::interactive_report::Projection] {
        &self.reports
    }
}

/// Lead hooks: State owns Option<ArrangementReview>, clears it on scope/editor/
/// source/history changes, takes it before confirm and binds a fresh random nonce
/// into the callback. Display before/after rectangles and every exact config;
/// widget kind, S/M/L content size and rectangle size are separate choices.
/// Render reports() for current values (never unfiltered fallback). Use
/// dashboard_pixel_rect::responsive_rects for viewport-only reflow. No migration
/// is needed. Lead adds thin Store wrappers: preview reads self.0; confirm checks
/// self.2 then uses intelligence_write, matching edit_dashboard_layout.
pub fn preview_arrangement(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Layout,
    rects: &[WidgetRect],
    choices: &[WidgetChoice],
    nonce: &str,
) -> rusqlite::Result<ArrangementReview> {
    scope(c, bot, chat)?;
    let widgets = crate::dashboard_store::list(c, bot)?;
    if !valid_nonce(nonce)
        || expected.bot != bot
        || choices.len() != widgets.len()
        || get(c, bot, &widgets)? != *expected
    {
        return Err(invalid());
    }
    let after = crate::dashboard_layout_edit::replace_layout(60, &expected.rects, rects)
        .map_err(|_| invalid())?;
    let mut choices = choices.to_vec();
    choices.sort_by_key(|v| v.id);
    let mut ids = after.iter().map(|r| r.id).collect::<Vec<_>>();
    ids.sort_unstable();
    if choices.iter().map(|v| v.id).collect::<Vec<_>>() != ids {
        return Err(invalid());
    }
    let tables = crate::table_store::list(c, bot)?;
    let mut reports = Vec::new();
    for w in &widgets {
        let config = &choices
            .iter()
            .find(|v| v.id == w.id)
            .ok_or_else(invalid)?
            .config;
        let candidate = Widget {
            config: config.clone(),
            ..w.clone()
        };
        if !valid_identity(&Identity {
            id: w.id,
            source: w.source,
            config: config.clone(),
        }) || crate::dashboard_store::source(&candidate, &tables).is_none()
        {
            return Err(invalid());
        }
        reports.push(crate::dashboard_store::interactive_report::open(
            c, bot, chat, w, 200,
        )?);
    }
    if after == expected.rects
        && widgets
            .iter()
            .all(|w| choices.iter().any(|v| v.id == w.id && v.config == w.config))
        && widgets.iter().map(|w| w.id).collect::<Vec<_>>()
            == after.iter().map(|r| r.id).collect::<Vec<_>>()
    {
        return Err(invalid());
    }
    Ok(ArrangementReview {
        chat,
        before: expected.clone(),
        after,
        choices,
        widgets,
        reports,
        nonce: nonce.into(),
        epoch: epoch(c)?,
        until: std::time::Instant::now() + std::time::Duration::from_secs(300),
        spent: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    })
}

/// Save all rectangles/configs/order or none, even if the caller commits after an
/// error. Existing widget saves retain typed selections and disable the affected
/// refresh policy. Geometry-only saves leave widget revisions/policies intact.
/// No source refresh, creation, deletion, provider or tool authority is granted.
pub fn confirm_arrangement(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &ArrangementReview,
    nonce: &str,
) -> rusqlite::Result<()> {
    if review.spent.swap(true, std::sync::atomic::Ordering::SeqCst)
        || review.chat != chat
        || review.before.bot != bot
        || review.nonce != nonce
        || std::time::Instant::now() >= review.until
        || epoch(tx)? != review.epoch
    {
        return Err(invalid());
    }
    let fresh = preview_arrangement(
        tx,
        bot,
        chat,
        &review.before,
        &review.after,
        &review.choices,
        nonce,
    )?;
    if fresh.widgets != review.widgets || fresh.reports != review.reports {
        return Err(invalid());
    }
    atomic(tx, || {
        let tables = crate::table_store::list(tx, bot)?;
        for choice in &review.choices {
            let w = review
                .widgets
                .iter()
                .find(|w| w.id == choice.id)
                .ok_or_else(invalid)?;
            if w.config != choice.config {
                let source = crate::dashboard_store::source(w, &tables).ok_or_else(invalid)?;
                crate::dashboard_store::save(tx, bot, chat, Some(w), source, &choice.config)?;
            }
        }
        put(tx, &review.before, &review.after, false)?;
        let ids = review.after.iter().map(|r| r.id).collect::<Vec<_>>();
        tx.execute("INSERT INTO dashboard_card_order VALUES(?,?) ON CONFLICT(bot_id) DO UPDATE SET ids=excluded.ids",
            params![bot, serde_json::to_string(&ids).map_err(|_| invalid())?])?;
        for w in crate::dashboard_store::list(tx, bot)? {
            crate::dashboard_history::event(tx, bot, w.id, w.revision, "moved")?;
        }
        Ok(())
    })
}
fn epoch(c: &Connection) -> rusqlite::Result<i64> {
    let n: i64 = c.query_row(
        "SELECT revision FROM local_dashboard_refresh_epoch WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    if n <= 0 {
        return Err(invalid());
    }
    Ok(n)
}
#[derive(Clone, Debug)]
pub struct RestoreReview {
    chat: i64,
    current: Layout,
    selected: Version,
    widgets: Vec<Widget>,
    nonce: String,
    epoch: i64,
    until: std::time::Instant,
    spent: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl RestoreReview {
    pub fn matches_nonce(&self, n: &str) -> bool {
        self.nonce == n
    }
    pub fn current(&self) -> &Layout {
        &self.current
    }
    pub fn selected(&self) -> &Version {
        &self.selected
    }
}
pub fn preview_restore(
    c: &Connection,
    bot: i64,
    chat: i64,
    current: &Layout,
    revision: i64,
    digest: &str,
    nonce: &str,
) -> rusqlite::Result<RestoreReview> {
    if !valid_nonce(nonce)
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM dashboard_layout_restores WHERE nonce=?)",
            [nonce],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let selected = history(c, bot, chat, current)?
        .into_iter()
        .find(|v| {
            v.layout.revision == revision && revision < current.revision && v.digest == digest
        })
        .ok_or_else(invalid)?;
    if selected.identities != identities(c, bot)? {
        return Err(invalid());
    }
    Ok(RestoreReview {
        chat,
        current: current.clone(),
        selected,
        widgets: crate::dashboard_store::list(c, bot)?,
        nonce: nonce.into(),
        epoch: epoch(c)?,
        until: std::time::Instant::now() + std::time::Duration::from_secs(300),
        spent: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    })
}
/// No widget, table, refresh policy or dispatch writes. Failed/rolled-back attempts
/// spend all clones; a committed nonce is also rejected after workspace reopen.
pub fn restore(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &RestoreReview,
    nonce: &str,
) -> rusqlite::Result<()> {
    if review.spent.swap(true, std::sync::atomic::Ordering::SeqCst)
        || review.chat != chat
        || review.nonce != nonce
        || review.current.bot != bot
        || std::time::Instant::now() >= review.until
        || epoch(tx)? != review.epoch
    {
        return Err(invalid());
    }
    let fresh = preview_restore(
        tx,
        bot,
        chat,
        &review.current,
        review.selected.layout.revision,
        &review.selected.digest,
        nonce,
    )?;
    if fresh.selected != review.selected || fresh.widgets != review.widgets {
        return Err(invalid());
    }
    atomic(tx, || {
        put(tx, &review.current, &review.selected.layout.rects, false)?;
        tx.execute(
            "INSERT INTO dashboard_layout_restores VALUES(?,?,?,?,?,?)",
            params![
                bot,
                review.current.revision.checked_add(1).ok_or_else(invalid)?,
                chat,
                review.selected.layout.revision,
                review.selected.digest,
                nonce
            ],
        )?;
        read_versions(tx, &get(tx, bot, &review.widgets)?)?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dashboard_store as cards, table_store};
    const NONCE: &str = "0123456789abcdef0123456789abcdef";

    fn seed(mut c: Connection) -> Connection {
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1),(12,0);").unwrap();
        let tx = c.transaction().unwrap();
        table_store::migrate(&tx).unwrap();
        cards::migrate(&tx).unwrap();
        let data = table_store::parse(r#"{"columns":["Value"],"rows":[["2"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Synthetic", &data).unwrap();
        let table = table_store::list(&tx, 0).unwrap().remove(0);
        let config = cards::Config {
            title: "Metric".into(),
            kind: cards::Kind::Metric,
            size: cards::Size::S,
            column: 0,
            aggregate: cards::Aggregate::Sum,
            label_column: None,
            filter: None,
        };
        cards::save(&tx, 0, 10, None, &table, &config).unwrap();
        let layout = current(&tx);
        let old = layout.rects[0];
        edit(
            &tx,
            0,
            10,
            &layout,
            old,
            WidgetRect {
                width: 6,
                height: 3,
                row: 4,
                column: 2,
                ..old
            },
        )
        .unwrap();
        tx.commit().unwrap();
        c
    }
    fn fixture() -> Connection {
        seed(Connection::open_in_memory().unwrap())
    }
    fn current(c: &Connection) -> Layout {
        get(c, 0, &cards::list(c, 0).unwrap()).unwrap()
    }
    fn review(c: &Connection) -> RestoreReview {
        let layout = current(c);
        let h = history(c, 0, 10, &layout).unwrap();
        let selected = h.last().unwrap();
        preview_restore(
            c,
            0,
            10,
            &layout,
            selected.layout.revision,
            &selected.digest,
            NONCE,
        )
        .unwrap()
    }
    fn count(c: &Connection) -> i64 {
        c.query_row("SELECT count(*) FROM dashboard_layout_versions", [], |r| {
            r.get(0)
        })
        .unwrap()
    }
    fn move_again(c: &mut Connection) {
        let tx = c.transaction().unwrap();
        let layout = current(&tx);
        let old = layout.rects[0];
        edit(
            &tx,
            0,
            10,
            &layout,
            old,
            WidgetRect {
                row: old.row + 1,
                ..old
            },
        )
        .unwrap();
        tx.commit().unwrap();
    }

    #[test]
    fn exact_geometry_restore_is_new_revision_and_preserves_widgets_and_policies() {
        let mut c = fixture();
        let widgets = cards::list(&c, 0).unwrap();
        let w = &widgets[0];
        c.execute(
            "INSERT INTO local_dashboard_refresh VALUES(?,0,10,?,?, 'Value',300,1000,1)",
            params![w.id, w.revision, w.source],
        )
        .unwrap();
        let policies = crate::dashboard_refresh::list(&c, 0).unwrap();
        let r = review(&c);
        let old = current(&c);
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r, NONCE).unwrap();
        let now = current(&tx);
        assert_eq!(now.revision, old.revision + 1);
        assert_eq!(now.rects, r.selected.layout.rects);
        assert_eq!(cards::list(&tx, 0).unwrap(), widgets);
        assert_eq!(crate::dashboard_refresh::list(&tx, 0).unwrap(), policies);
        let h = history(&tx, 0, 10, &now).unwrap();
        assert_eq!(h[0].restored_from, Some(r.selected.layout.revision));
        assert_eq!(h[1].layout, old);
        tx.commit().unwrap();
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r.clone(), NONCE).is_err());
    }

    #[test]
    fn collisions_stale_editor_and_invalid_geometry_are_atomic() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let w = cards::list(&tx, 0).unwrap().remove(0);
        cards::duplicate(&tx, 0, 10, &w).unwrap();
        let layout = current(&tx);
        let n = count(&tx);
        let old = layout.rects.iter().find(|r| r.id == w.id).copied().unwrap();
        let other = layout.rects.iter().find(|r| r.id != w.id).copied().unwrap();
        assert!(
            edit(
                &tx,
                0,
                10,
                &layout,
                old,
                WidgetRect {
                    id: old.id,
                    ..other
                }
            )
            .is_err()
        );
        for bad in [
            WidgetRect {
                row: usize::MAX,
                ..old
            },
            WidgetRect { width: 0, ..old },
            WidgetRect { column: 12, ..old },
        ] {
            assert!(edit(&tx, 0, 10, &layout, old, bad).is_err());
        }
        assert_eq!(count(&tx), n);
        assert_eq!(current(&tx), layout);
        let good = WidgetRect { width: 5, ..old };
        edit(&tx, 0, 10, &layout, old, good).unwrap();
        assert!(edit(&tx, 0, 10, &layout, old, good).is_err());
    }

    #[test]
    fn append_remove_capture_exact_inventory_without_resurrection() {
        let mut c = fixture();
        let r = review(&c);
        let before = current(&c);
        let tx = c.transaction().unwrap();
        let w = cards::list(&tx, 0).unwrap().remove(0);
        cards::duplicate(&tx, 0, 10, &w).unwrap();
        let appended = current(&tx);
        assert_eq!(appended.revision, before.revision + 1);
        assert!(appended.rects.contains(&before.rects[0]));
        let copy = cards::list(&tx, 0)
            .unwrap()
            .into_iter()
            .find(|v| v.id != w.id)
            .unwrap();
        let ah = history(&tx, 0, 10, &appended).unwrap()[0].clone();
        assert_eq!(ah.layout, appended);
        assert_eq!(ah.identities.len(), 2);
        assert!(restore(&tx, 0, 10, &r, NONCE).is_err());
        cards::remove(&tx, 0, 10, &copy).unwrap();
        let removed = current(&tx);
        assert_eq!(removed.revision, appended.revision + 1);
        assert_eq!(removed.rects, before.rects);
        let h = history(&tx, 0, 10, &removed).unwrap();
        assert_eq!(h[0].layout, removed);
        assert!(
            preview_restore(&tx, 0, 10, &removed, ah.layout.revision, &ah.digest, NONCE).is_err()
        );
        assert!(cards::list(&tx, 0).unwrap().iter().all(|v| v.id != copy.id));
    }

    #[test]
    fn scope_expiry_wrong_nonce_and_archive_cycles_spend_all_clones() {
        for case in 0..7 {
            let mut c = fixture();
            let mut r = review(&c);
            let tx = c.transaction().unwrap();
            let mut bot = 0;
            let mut chat = 10;
            let mut nonce = NONCE;
            match case {
                0 => bot = 1,
                1 => chat = 12,
                2 => nonce = "ffffffffffffffffffffffffffffffff",
                3 => r.until = std::time::Instant::now() - std::time::Duration::from_secs(1),
                4 => {
                    tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
                        .unwrap();
                }
                5 => {
                    tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
                        .unwrap();
                    tx.execute("DELETE FROM archived_conversations WHERE chat_id=10", [])
                        .unwrap();
                }
                _ => {
                    tx.execute(
                        "UPDATE local_dashboard_refresh_epoch SET revision=revision+1",
                        [],
                    )
                    .unwrap();
                }
            }
            let old = current(&tx);
            assert!(restore(&tx, bot, chat, &r, nonce).is_err(), "case {case}");
            assert!(restore(&tx, 0, 10, &r.clone(), NONCE).is_err());
            assert_eq!(current(&tx), old);
        }
        let c = fixture();
        let l = current(&c);
        assert!(history(&c, 1, 11, &l).is_err());
        assert!(history(&c, 0, 11, &l).is_err());
        for nonce in ["", "ABCDEF0123456789abcdef0123456789ab"] {
            let h = history(&c, 0, 10, &l).unwrap();
            assert!(preview_restore(&c, 0, 10, &l, 1, &h.last().unwrap().digest, nonce).is_err());
        }
    }

    #[test]
    fn stale_callback_config_source_and_policy_changes_fail_closed() {
        for case in 0..4 {
            let mut c = fixture();
            let r = review(&c);
            if case == 0 {
                move_again(&mut c);
            }
            let tx = c.transaction().unwrap();
            let w = cards::list(&tx, 0).unwrap().remove(0);
            match case {
                1 => {
                    let mut config = w.config.clone();
                    config.title = "Changed".into();
                    let table = table_store::list(&tx, 0).unwrap().remove(0);
                    cards::save(&tx, 0, 10, Some(&w), &table, &config).unwrap();
                }
                2 => {
                    let table = table_store::list(&tx, 0).unwrap().remove(0);
                    table_store::save(&tx, 0, 10, None, "Other", &table.data).unwrap();
                    let other = table_store::list(&tx, 0)
                        .unwrap()
                        .into_iter()
                        .find(|t| t.id != w.source)
                        .unwrap();
                    tx.execute(
                        "UPDATE local_dashboard_widgets SET source_id=? WHERE id=?",
                        params![other.id, w.id],
                    )
                    .unwrap();
                }
                3 => {
                    tx.execute(
                        "INSERT INTO local_dashboard_refresh VALUES(?,0,10,?,?,'Value',300,1000,1)",
                        params![w.id, w.revision, w.source],
                    )
                    .unwrap();
                }
                _ => {}
            }
            let old = current(&tx);
            assert!(restore(&tx, 0, 10, &r, NONCE).is_err());
            assert_eq!(current(&tx), old);
            if case == 1 || case == 2 {
                let h = history(&tx, 0, 10, &old).unwrap();
                assert!(
                    preview_restore(&tx, 0, 10, &old, 1, &h.last().unwrap().digest, NONCE).is_err()
                );
            }
        }
    }

    #[test]
    fn independent_source_refresh_preserves_layout_and_can_review_geometry_again() {
        let mut c = fixture();
        let r = review(&c);
        let layout = current(&c);
        let tx = c.transaction().unwrap();
        let table = table_store::list(&tx, 0).unwrap().remove(0);
        let data = table_store::parse(r#"{"columns":["Value"],"rows":[["99"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, Some(&table), "Synthetic", &data).unwrap();
        let next = table_store::list(&tx, 0).unwrap().remove(0);
        let w = cards::list(&tx, 0).unwrap().remove(0);
        cards::save(&tx, 0, 10, Some(&w), &next, &w.config).unwrap();
        assert_eq!(current(&tx), layout);
        assert_eq!(count(&tx), 2);
        assert!(restore(&tx, 0, 10, &r, NONCE).is_err());
        let fresh = review(&tx);
        let widgets = cards::list(&tx, 0).unwrap();
        restore(&tx, 0, 10, &fresh, NONCE).unwrap();
        assert_eq!(cards::list(&tx, 0).unwrap(), widgets);
        assert_eq!(table_store::list(&tx, 0).unwrap()[0], next);
    }

    #[test]
    fn lineage_failure_rolls_back_geometry_and_capture_inside_outer_transaction() {
        let mut c = fixture();
        let r = review(&c);
        let old = current(&c);
        let n = count(&c);
        c.execute_batch("CREATE TRIGGER fail_layout_lineage BEFORE INSERT ON dashboard_layout_restores BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r, NONCE).is_err());
        assert_eq!(current(&tx), old);
        assert_eq!(count(&tx), n);
        tx.commit().unwrap();
        assert!(r.spent.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn outer_rollback_spends_review_without_durable_lineage() {
        let mut c = fixture();
        let r = review(&c);
        let old = current(&c);
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r, NONCE).unwrap();
        tx.rollback().unwrap();
        assert_eq!(current(&c), old);
        assert_eq!(count(&c), 2);
        let tx = c.transaction().unwrap();
        assert!(restore(&tx, 0, 10, &r.clone(), NONCE).is_err());
        let fresh = review(&tx);
        restore(&tx, 0, 10, &fresh, NONCE).unwrap();
    }

    #[test]
    fn reopen_retains_exact_history_lineage_and_committed_nonce_fence() {
        let path = std::env::temp_dir().join(format!(
            "tara-layout-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut c = seed(Connection::open(&path).unwrap());
        let r = review(&c);
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r, NONCE).unwrap();
        tx.commit().unwrap();
        let layout = current(&c);
        let h = history(&c, 0, 10, &layout).unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(ready(&c).unwrap());
        assert_eq!(current(&c), layout);
        assert_eq!(history(&c, 0, 10, &layout).unwrap(), h);
        let selected = &h[1];
        assert!(
            preview_restore(
                &c,
                0,
                10,
                &layout,
                selected.layout.revision,
                &selected.digest,
                NONCE
            )
            .is_err()
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }

    fn remove_history_schema(c: &Connection) {
        c.execute_batch("DROP TRIGGER layout_versions_no_update; DROP TRIGGER layout_versions_no_delete; DROP TRIGGER layout_baselines_no_update; DROP TRIGGER layout_baselines_no_delete; DROP TRIGGER layout_restores_no_update; DROP TRIGGER layout_restores_no_delete; DROP TABLE dashboard_layout_restores; DROP TABLE dashboard_layout_versions; DROP TABLE dashboard_layout_baselines;").unwrap();
    }
    #[test]
    fn legacy_migration_seeds_only_exact_current_revision_and_is_idempotent() {
        let mut c = fixture();
        let layout = current(&c);
        remove_history_schema(&c);
        assert!(!ready(&c).unwrap());
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        let h = history(&c, 0, 10, &layout).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].layout, layout);
        assert!(h[0].legacy_baseline);
        assert!(ready(&c).unwrap());
        move_again(&mut c);
        let r = review(&c);
        assert_eq!(r.selected.layout, layout);
    }

    #[test]
    fn implicit_zero_remains_derived_until_first_exact_edit_append_or_remove() {
        for action in 0..3 {
            let mut c = fixture();
            remove_history_schema(&c);
            c.execute("DELETE FROM dashboard_rect_layouts", []).unwrap();
            let tx = c.transaction().unwrap();
            migrate(&tx).unwrap();
            let layout = current(&tx);
            assert_eq!(layout.revision, 0);
            assert!(history(&tx, 0, 10, &layout).unwrap().is_empty());
            assert_eq!(count(&tx), 0);
            let w = cards::list(&tx, 0).unwrap().remove(0);
            match action {
                0 => edit(
                    &tx,
                    0,
                    10,
                    &layout,
                    layout.rects[0],
                    WidgetRect {
                        width: 6,
                        ..layout.rects[0]
                    },
                )
                .unwrap(),
                1 => cards::duplicate(&tx, 0, 10, &w).unwrap(),
                _ => cards::remove(&tx, 0, 10, &w).unwrap(),
            }
            let now = current(&tx);
            let h = history(&tx, 0, 10, &now).unwrap();
            assert_eq!(now.revision, 1);
            assert_eq!(h.len(), 1);
            assert_eq!(h[0].layout, now);
            assert!(!h[0].legacy_baseline);
        }
    }

    #[test]
    fn corrupt_history_or_current_geometry_rejects_without_partial_restore() {
        for case in 0..4 {
            let mut c = fixture();
            let r = review(&c);
            let old = current(&c);
            c.execute_batch("DROP TRIGGER layout_versions_no_update")
                .unwrap();
            match case {
                0 => {
                    c.execute(
                        "UPDATE dashboard_layout_versions SET digest=? WHERE revision=1",
                        ["0".repeat(64)],
                    )
                    .unwrap();
                }
                1 => {
                    c.execute(
                        "UPDATE dashboard_layout_versions SET snapshot='{}' WHERE revision=1",
                        [],
                    )
                    .unwrap();
                }
                2 => {
                    c.execute(
                        "UPDATE dashboard_rect_layouts SET rectangles='[]' WHERE bot_id=0",
                        [],
                    )
                    .unwrap();
                }
                _ => {
                    let malformed = r#"{"layout":{"bot":0,"revision":1,"rects":[{"id":1,"row":0,"column":0,"width":0,"height":2}]},"identities":[]}"#;
                    c.execute(
                        "UPDATE dashboard_layout_versions SET snapshot=?,digest=? WHERE revision=1",
                        params![malformed, crate::library::digest(malformed.as_bytes())],
                    )
                    .unwrap();
                }
            }
            let n = count(&c);
            let tx = c.transaction().unwrap();
            assert!(restore(&tx, 0, 10, &r, NONCE).is_err());
            assert_eq!(count(&tx), n);
            if case != 2 {
                assert_eq!(current(&tx), old);
            }
        }
    }

    #[test]
    fn immutable_records_and_lineage_corruption_are_checked() {
        let mut c = fixture();
        let r = review(&c);
        let tx = c.transaction().unwrap();
        restore(&tx, 0, 10, &r, NONCE).unwrap();
        tx.commit().unwrap();
        for sql in [
            "DELETE FROM dashboard_layout_versions",
            "UPDATE dashboard_layout_versions SET digest='bad'",
            "DELETE FROM dashboard_layout_baselines",
            "UPDATE dashboard_layout_baselines SET legacy=1",
            "DELETE FROM dashboard_layout_restores",
            "UPDATE dashboard_layout_restores SET source_revision=2",
        ] {
            assert!(c.execute(sql, []).is_err());
        }
        c.execute_batch("DROP TRIGGER layout_restores_no_update; UPDATE dashboard_layout_restores SET source_revision=2;").unwrap();
        assert!(history(&c, 0, 10, &current(&c)).is_err());
    }

    #[test]
    fn capacity_stops_edit_append_but_removal_retains_exact_survivor_geometry() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let w = cards::list(&tx, 0).unwrap().remove(0);
        cards::duplicate(&tx, 0, 10, &w).unwrap();
        tx.commit().unwrap();
        while count(&c) < HISTORY_LIMIT as i64 {
            let tx = c.transaction().unwrap();
            let layout = current(&tx);
            let old = layout.rects.iter().find(|r| r.id == w.id).copied().unwrap();
            let new = WidgetRect {
                width: if old.width == 6 { 5 } else { 6 },
                ..old
            };
            edit(&tx, 0, 10, &layout, old, new).unwrap();
            tx.commit().unwrap();
        }
        let layout = current(&c);
        let tx = c.transaction().unwrap();
        let old = layout.rects.iter().find(|r| r.id == w.id).copied().unwrap();
        assert!(edit(&tx, 0, 10, &layout, old, WidgetRect { width: 4, ..old }).is_err());
        assert!(cards::duplicate(&tx, 0, 10, &w).is_err());
        assert_eq!(current(&tx), layout);
        cards::remove(&tx, 0, 10, &w).unwrap();
        let now = current(&tx);
        assert_eq!(now.revision, layout.revision + 1);
        assert_eq!(
            now.rects,
            layout
                .rects
                .iter()
                .copied()
                .filter(|r| r.id != w.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(count(&tx), HISTORY_LIMIT as i64);
        assert!(history(&tx, 0, 10, &now).is_err());
        tx.commit().unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(ready(&c).unwrap());
        assert_eq!(current(&c), now);
        let tx = c.transaction().unwrap();
        let last = cards::list(&tx, 0).unwrap().remove(0);
        cards::remove(&tx, 0, 10, &last).unwrap();
        assert!(current(&tx).rects.is_empty());
    }

    #[test]
    fn global_count_and_byte_capacity_also_allow_current_only_removal() {
        for byte_limit in [false, true] {
            let mut c = fixture();
            // Synthetic unrelated rows exercise aggregate bounds without changing
            // the selected bot's exact, validated history.
            if byte_limit {
                c.execute_batch("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<512) INSERT INTO dashboard_layout_versions SELECT 99,x,CAST(zeroblob(65536) AS TEXT),printf('%064d',0) FROM n;").unwrap();
            } else {
                c.execute_batch("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<8190) INSERT INTO dashboard_layout_versions SELECT 99,x,'{}',printf('%064d',0) FROM n;").unwrap();
            }
            let old = current(&c);
            assert!(!room(&c, 0, 100).unwrap());
            let tx = c.transaction().unwrap();
            let rect = old.rects[0];
            assert!(edit(&tx, 0, 10, &old, rect, WidgetRect { width: 5, ..rect }).is_err());
            let w = cards::list(&tx, 0).unwrap().remove(0);
            assert!(cards::duplicate(&tx, 0, 10, &w).is_err());
            cards::remove(&tx, 0, 10, &w).unwrap();
            let now = current(&tx);
            assert!(now.rects.is_empty());
            assert_eq!(now.revision, old.revision + 1);
            assert!(history(&tx, 0, 10, &now).is_err());
        }
    }

    #[test]
    fn migration_failure_rolls_back_additive_schema_without_fabricating_baseline() {
        let mut c = fixture();
        let layout = current(&c);
        remove_history_schema(&c);
        c.execute("UPDATE dashboard_rect_layouts SET rectangles='[]'", [])
            .unwrap();
        let tx = c.transaction().unwrap();
        assert!(migrate(&tx).is_err());
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='dashboard_layout_versions')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!exists);
        tx.execute(
            "UPDATE dashboard_rect_layouts SET rectangles=?",
            [serde_json::to_string(&layout.rects).unwrap()],
        )
        .unwrap();
        migrate(&tx).unwrap();
        assert_eq!(history(&tx, 0, 10, &layout).unwrap().len(), 1);
    }

    #[test]
    fn edit_event_failure_rolls_back_layout_and_snapshot() {
        let mut c = fixture();
        let layout = current(&c);
        let n = count(&c);
        c.execute_batch("CREATE TRIGGER fail_layout_event BEFORE INSERT ON dashboard_change_events BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        let tx = c.transaction().unwrap();
        let old = layout.rects[0];
        assert!(edit(&tx, 0, 10, &layout, old, WidgetRect { width: 5, ..old }).is_err());
        assert_eq!(current(&tx), layout);
        assert_eq!(count(&tx), n);
        tx.commit().unwrap();
        assert_eq!(current(&c), layout);
    }

    fn arrangement(c: &mut Connection) -> ArrangementReview {
        let tx = c.transaction().unwrap();
        let w = cards::list(&tx, 0).unwrap().remove(0);
        cards::duplicate(&tx, 0, 10, &w).unwrap();
        tx.commit().unwrap();
        let layout = current(c);
        let mut rects = layout.rects.clone();
        // Swap occupied rectangles in one review, with no transient collision.
        let id = rects[0].id;
        rects[0].id = rects[1].id;
        rects[1].id = id;
        let mut choices = cards::list(c, 0)
            .unwrap()
            .iter()
            .map(|w| WidgetChoice {
                id: w.id,
                config: w.config.clone(),
            })
            .collect::<Vec<_>>();
        choices[0].config.title = "My selected table".into();
        choices[0].config.kind = cards::Kind::Table;
        choices[0].config.size = cards::Size::L;
        preview_arrangement(c, 0, 10, &layout, &rects, &choices, NONCE).unwrap()
    }

    #[test]
    fn arrangement_swaps_sizes_choices_and_reading_order_with_one_history_revision() {
        let mut c = fixture();
        let r = arrangement(&mut c);
        let before = cards::list(&c, 0).unwrap();
        let n = count(&c);
        let tx = c.transaction().unwrap();
        confirm_arrangement(&tx, 0, 10, &r, NONCE).unwrap();
        let after = cards::list(&tx, 0).unwrap();
        assert_eq!(
            after.iter().map(|w| w.id).collect::<Vec<_>>(),
            r.after.iter().map(|r| r.id).collect::<Vec<_>>()
        );
        assert_eq!(current(&tx).revision, r.before.revision + 1);
        assert_eq!(current(&tx).rects, r.after);
        assert_eq!(count(&tx), n + 1);
        for w in &after {
            let old = before.iter().find(|v| v.id == w.id).unwrap();
            assert_eq!(
                w.config,
                r.choices.iter().find(|v| v.id == w.id).unwrap().config
            );
            assert_eq!(
                (w.source, w.source_revision),
                (old.source, old.source_revision)
            );
        }
        assert_eq!(
            history(&tx, 0, 10, &current(&tx)).unwrap()[0].identities,
            identities(&tx, 0).unwrap()
        );
        tx.commit().unwrap();
        let tx = c.transaction().unwrap();
        assert!(confirm_arrangement(&tx, 0, 10, &r.clone(), NONCE).is_err());
    }

    #[test]
    fn arrangement_rejects_missing_foreign_duplicate_overlap_and_out_of_range() {
        let mut c = fixture();
        let r = arrangement(&mut c);
        let old = current(&c);
        for mode in 0..6 {
            let mut rects = r.after.clone();
            let mut choices = r.choices.clone();
            match mode {
                0 => {
                    rects.pop();
                }
                1 => {
                    choices.pop();
                }
                2 => {
                    choices[0].id = 99999;
                }
                3 => {
                    choices[0].id = choices[1].id;
                }
                4 => {
                    rects[1] = WidgetRect {
                        id: rects[1].id,
                        ..rects[0]
                    };
                }
                _ => {
                    rects[0].row = usize::MAX;
                }
            }
            assert!(preview_arrangement(&c, 0, 10, &old, &rects, &choices, NONCE).is_err());
            assert_eq!(current(&c), old);
        }
    }

    #[test]
    fn arrangement_stale_source_scope_epoch_expiry_and_nonce_spend_all_clones() {
        for mode in 0..8 {
            let mut c = fixture();
            let mut r = arrangement(&mut c);
            match mode {
                0 => move_again(&mut c),
                1 => {
                    c.execute(
                        "UPDATE local_dashboard_refresh_epoch SET revision=revision+1",
                        [],
                    )
                    .unwrap();
                }
                2 => {
                    let tx = c.transaction().unwrap();
                    let t = crate::table_store::list(&tx, 0).unwrap().remove(0);
                    // Even identical visible data at a new revision requires its own refresh.
                    crate::table_store::save(&tx, 0, 10, Some(&t), "Revised", &t.data).unwrap();
                    tx.commit().unwrap();
                }
                3 => {
                    r.until = std::time::Instant::now();
                }
                4 => {
                    c.execute("INSERT INTO archived_conversations VALUES(10)", [])
                        .unwrap();
                }
                _ => {}
            }
            let old = current(&c);
            let widgets = cards::list(&c, 0).unwrap();
            let tx = c.transaction().unwrap();
            assert!(
                confirm_arrangement(
                    &tx,
                    if mode == 5 { 1 } else { 0 },
                    if mode == 6 { 12 } else { 10 },
                    &r,
                    if mode == 7 { "bad" } else { NONCE }
                )
                .is_err()
            );
            assert!(confirm_arrangement(&tx, 0, 10, &r.clone(), NONCE).is_err());
            assert_eq!(current(&tx), old);
            assert_eq!(cards::list(&tx, 0).unwrap(), widgets);
        }
    }

    #[test]
    fn arrangement_preserves_a1_selection_and_old_export_is_stale_after_config_change() {
        use cards::interactive_report as report;
        let mut c = fixture();
        let w = cards::list(&c, 0).unwrap().remove(0);
        let selected = report::Selection {
            columns: vec!["Value".into()],
            filters: vec![report::ColumnFilter {
                column: "Value".into(),
                predicate: report::Predicate::Present,
            }],
        };
        let review = report::preview_selection(&c, 0, 10, &w, &selected, 200, NONCE).unwrap();
        let tx = c.transaction().unwrap();
        report::confirm_selection(&tx, 0, 10, &review, NONCE).unwrap();
        tx.commit().unwrap();
        let r = arrangement(&mut c);
        let old_reports = r.reports.clone();
        let tx = c.transaction().unwrap();
        confirm_arrangement(&tx, 0, 10, &r, NONCE).unwrap();
        for w in cards::list(&tx, 0).unwrap() {
            let p = report::open(&tx, 0, 10, &w, 200).unwrap();
            assert_eq!(p.selection, selected);
            assert_eq!(
                p.rows,
                old_reports
                    .iter()
                    .find(|p| p.widget.id == w.id)
                    .unwrap()
                    .rows
            );
            report::export(&tx, 0, 10, &p).unwrap();
        }
        let changed = old_reports
            .iter()
            .find(|p| {
                r.choices
                    .iter()
                    .any(|v| v.id == p.widget.id && v.config != p.widget.config)
            })
            .unwrap();
        assert!(report::export(&tx, 0, 10, changed).is_err());
    }

    #[test]
    fn arrangement_event_failure_rolls_back_configs_order_geometry_history_and_selection() {
        let mut c = fixture();
        let w = cards::list(&c, 0).unwrap().remove(0);
        c.execute(
            "INSERT INTO local_dashboard_refresh VALUES(?,0,10,?,?,'Value',300,1000,1)",
            params![w.id, w.revision, w.source],
        )
        .unwrap();
        let r = arrangement(&mut c);
        let before = cards::list(&c, 0).unwrap();
        let policies = crate::dashboard_refresh::list(&c, 0).unwrap();
        let n = count(&c);
        let histories = before
            .iter()
            .map(|w| cards::interactive_report::history(&c, 0, 10, w).unwrap())
            .collect::<Vec<_>>();
        c.execute_batch("CREATE TRIGGER fail_arrangement BEFORE INSERT ON dashboard_change_events WHEN NEW.action='moved' BEGIN SELECT RAISE(ABORT,'synthetic late failure'); END;").unwrap();
        let tx = c.transaction().unwrap();
        let error = confirm_arrangement(&tx, 0, 10, &r, NONCE).unwrap_err();
        assert!(error.to_string().contains("synthetic late failure"));
        assert_eq!(current(&tx), r.before);
        assert_eq!(cards::list(&tx, 0).unwrap(), before);
        assert_eq!(crate::dashboard_refresh::list(&tx, 0).unwrap(), policies);
        assert_eq!(count(&tx), n);
        for (w, h) in before.iter().zip(histories) {
            assert_eq!(
                cards::interactive_report::history(&tx, 0, 10, w).unwrap(),
                h
            );
        }
        tx.commit().unwrap();
        assert_eq!(current(&c), r.before);
    }

    #[test]
    fn arrangement_reopen_uses_existing_persisted_formats_and_fresh_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-arrangement-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut c = seed(Connection::open(&path).unwrap());
        let r = arrangement(&mut c);
        let tx = c.transaction().unwrap();
        confirm_arrangement(&tx, 0, 10, &r, NONCE).unwrap();
        tx.commit().unwrap();
        let expected = current(&c);
        let widgets = cards::list(&c, 0).unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        cards::migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(current(&c), expected);
        assert_eq!(cards::list(&c, 0).unwrap(), widgets);
        assert!(preview_arrangement(&c, 0, 10, &r.before, &r.after, &r.choices, NONCE).is_err());
        assert_eq!(
            serde_json::from_str::<Layout>(&serde_json::to_string(&expected).unwrap()).unwrap(),
            expected
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn arrangement_missing_widget_or_changed_configuration_cannot_apply_old_review() {
        for remove in [false, true] {
            let mut c = fixture();
            let r = arrangement(&mut c);
            let tx = c.transaction().unwrap();
            let w = cards::list(&tx, 0).unwrap().remove(0);
            if remove {
                cards::remove(&tx, 0, 10, &w).unwrap();
            } else {
                let table = table_store::list(&tx, 0).unwrap().remove(0);
                let mut config = w.config.clone();
                config.title = "New independent choice".into();
                cards::save(&tx, 0, 10, Some(&w), &table, &config).unwrap();
            }
            let old = current(&tx);
            let widgets = cards::list(&tx, 0).unwrap();
            assert!(confirm_arrangement(&tx, 0, 10, &r, NONCE).is_err());
            assert_eq!(current(&tx), old);
            assert_eq!(cards::list(&tx, 0).unwrap(), widgets);
            tx.commit().unwrap();
        }
    }

    #[test]
    fn geometry_only_arrangement_keeps_widget_revisions_selection_and_refresh_policy() {
        let mut c = fixture();
        let w = cards::list(&c, 0).unwrap().remove(0);
        c.execute(
            "INSERT INTO local_dashboard_refresh VALUES(?,0,10,?,?,'Value',300,1000,1)",
            params![w.id, w.revision, w.source],
        )
        .unwrap();
        let before = current(&c);
        let mut rects = before.rects.clone();
        rects[0].width = 5;
        rects[0].height = 4;
        let choices = [WidgetChoice {
            id: w.id,
            config: w.config.clone(),
        }];
        let r = preview_arrangement(&c, 0, 10, &before, &rects, &choices, NONCE).unwrap();
        let policies = crate::dashboard_refresh::list(&c, 0).unwrap();
        let report = cards::interactive_report::open(&c, 0, 10, &w, 200).unwrap();
        let tx = c.transaction().unwrap();
        confirm_arrangement(&tx, 0, 10, &r, NONCE).unwrap();
        assert_eq!(cards::list(&tx, 0).unwrap(), vec![w]);
        assert_eq!(crate::dashboard_refresh::list(&tx, 0).unwrap(), policies);
        assert_eq!(
            cards::interactive_report::open(&tx, 0, 10, &report.widget, 200).unwrap(),
            report
        );
    }
}
