//! Reviewed two-dimensional dashboard layout metadata and collision checks.
use crate::{
    dashboard_grid_layout::{WidgetRect, validate_layout},
    dashboard_store::Widget,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub bot: i64,
    pub revision: i64,
    pub rects: Vec<WidgetRect>,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS dashboard_rect_layouts(bot_id INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),rectangles TEXT NOT NULL CHECK(length(rectangles)<=4096));")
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
fn put(tx: &Transaction<'_>, old: &Layout, rects: &[WidgetRect]) -> rusqlite::Result<()> {
    let next = old.revision.checked_add(1).ok_or_else(invalid)?;
    let valid = validate_layout(60, rects).map_err(|_| invalid())?;
    let raw = serde_json::to_string(&valid).map_err(|_| invalid())?;
    tx.execute("INSERT INTO dashboard_rect_layouts VALUES(?,?,?) ON CONFLICT(bot_id) DO UPDATE SET revision=excluded.revision,rectangles=excluded.rectangles",params![old.bot,next,raw])?;
    Ok(())
}
pub fn append(tx: &Transaction<'_>, bot: i64, old_ids: &[i64], id: i64) -> rusqlite::Result<()> {
    let Some(old) = stored(tx, bot, old_ids)? else {
        return Ok(());
    };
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
                    return put(tx, &old, &rects);
                }
            }
        }
    }
    Err(invalid())
}
pub fn remove(tx: &Transaction<'_>, bot: i64, old_ids: &[i64], id: i64) -> rusqlite::Result<()> {
    if let Some(old) = stored(tx, bot, old_ids)? {
        let rects = old
            .rects
            .iter()
            .copied()
            .filter(|r| r.id != id)
            .collect::<Vec<_>>();
        put(tx, &old, &rects)?;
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
    if expected.bot != bot || !crate::runs::owner_exists(tx, bot, chat)? {
        return Err(invalid());
    }
    let widgets = crate::dashboard_store::list(tx, bot)?;
    if get(tx, bot, &widgets)? != *expected {
        return Err(invalid());
    }
    let next = crate::dashboard_layout_edit::edit_layout(60, &expected.rects, old, new)
        .map_err(|_| invalid())?;
    let w = widgets
        .iter()
        .find(|w| w.id == old.id)
        .ok_or_else(invalid)?;
    put(tx, expected, &next)?;
    crate::dashboard_history::event(tx, bot, w.id, w.revision, "moved")
}
