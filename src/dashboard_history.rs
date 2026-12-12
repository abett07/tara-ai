//! Persistent dashboard order and recorded local mutations, not telemetry.
use crate::{
    dashboard_grid_layout::{WidgetRect, validate_layout},
    dashboard_store::Widget,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    crate::dashboard_layout_store::migrate(tx)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS dashboard_card_order(bot_id INTEGER PRIMARY KEY,ids TEXT NOT NULL CHECK(length(ids)<=1024));
    CREATE TABLE IF NOT EXISTS dashboard_change_events(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,widget_id INTEGER NOT NULL,revision INTEGER NOT NULL,action TEXT NOT NULL CHECK(action IN ('created','edited','refreshed','duplicated','removed','moved')),recorded_at INTEGER NOT NULL);")
}
pub fn order(c: &Connection, bot: i64, widgets: &[Widget]) -> rusqlite::Result<Vec<i64>> {
    let raw: Option<String> = c
        .query_row(
            "SELECT ids FROM dashboard_card_order WHERE bot_id=?",
            [bot],
            |r| r.get(0),
        )
        .optional()?;
    let ids = if let Some(raw) = raw {
        if raw.len() > 1024 {
            return Err(invalid());
        }
        serde_json::from_str::<Vec<i64>>(&raw).map_err(|_| invalid())?
    } else {
        widgets.iter().map(|w| w.id).collect()
    };
    let mut known = widgets.iter().map(|w| w.id).collect::<Vec<_>>();
    known.sort_unstable();
    let mut supplied = ids.clone();
    supplied.sort_unstable();
    if known != supplied {
        return Err(invalid());
    }
    // Current native layout is a full-width stack, 2 abstract rows per card.
    validate_layout(
        60,
        &ids.iter()
            .enumerate()
            .map(|(i, id)| WidgetRect {
                id: *id,
                row: i * 2,
                column: 0,
                width: 12,
                height: 2,
            })
            .collect::<Vec<_>>(),
    )
    .map_err(|_| invalid())?;
    Ok(ids)
}
fn put(tx: &Transaction<'_>, bot: i64, ids: &[i64]) -> rusqlite::Result<()> {
    let raw = serde_json::to_string(ids).map_err(|_| invalid())?;
    tx.execute("INSERT INTO dashboard_card_order VALUES(?,?) ON CONFLICT(bot_id) DO UPDATE SET ids=excluded.ids",params![bot,raw])?;
    Ok(())
}
pub fn append(tx: &Transaction<'_>, bot: i64, old: &[i64], id: i64) -> rusqlite::Result<()> {
    if id <= 0 || old.contains(&id) || old.len() >= 24 {
        return Err(invalid());
    }
    crate::dashboard_layout_store::append(tx, bot, old, id)?;
    let mut ids = old.to_vec();
    ids.push(id);
    put(tx, bot, &ids)
}
pub fn remove(tx: &Transaction<'_>, bot: i64, old: &[i64], id: i64) -> rusqlite::Result<()> {
    if !old.contains(&id) {
        return Err(invalid());
    }
    crate::dashboard_layout_store::remove(tx, bot, old, id)?;
    let ids = old.iter().copied().filter(|v| *v != id).collect::<Vec<_>>();
    put(tx, bot, &ids)
}
pub fn move_card(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &[Widget],
    w: &Widget,
    earlier: bool,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)?
        || w.bot != bot
        || crate::dashboard_store::list(tx, bot)? != expected
    {
        return Err(invalid());
    }
    let mut ids = order(tx, bot, expected)?;
    let i = ids.iter().position(|id| *id == w.id).ok_or_else(invalid)?;
    if expected.get(i) != Some(w) {
        return Err(invalid());
    }
    let j = if earlier {
        i.checked_sub(1)
    } else {
        i.checked_add(1).filter(|v| *v < ids.len())
    }
    .ok_or_else(invalid)?;
    ids.swap(i, j);
    put(tx, bot, &ids)?;
    event(tx, bot, w.id, w.revision, "moved")
}
pub fn event(
    tx: &Transaction<'_>,
    bot: i64,
    id: i64,
    revision: i64,
    action: &str,
) -> rusqlite::Result<()> {
    let n: i64 = tx.query_row(
        "SELECT count(*) FROM dashboard_change_events WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if n >= 2000 || id <= 0 || revision <= 0 {
        return Err(invalid());
    }
    tx.execute("INSERT INTO dashboard_change_events(bot_id,widget_id,revision,action,recorded_at) VALUES(?,?,?,?,?)",params![bot,id,revision,action,crate::runs::unix_now() as i64])?;
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: i64,
    pub widget: i64,
    pub revision: i64,
    pub action: String,
    pub at: i64,
}
pub fn events(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Event>> {
    let mut q=c.prepare("SELECT id,widget_id,revision,action,recorded_at FROM dashboard_change_events WHERE bot_id=? ORDER BY id DESC LIMIT 100")?;
    q.query_map([bot], |r| {
        Ok(Event {
            id: r.get(0)?,
            widget: r.get(1)?,
            revision: r.get(2)?,
            action: r.get(3)?,
            at: r.get(4)?,
        })
    })?
    .collect()
}
