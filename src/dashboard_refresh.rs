//! Durable owner-approved local table refresh policy. No provider or network.
use crate::{
    dashboard_store::{self, Widget},
    table_store,
};
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub bot: i64,
    pub chat: i64,
    pub widget: i64,
    pub widget_revision: i64,
    pub source: i64,
    pub column_name: String,
    pub interval: i64,
    pub next_due: i64,
    pub active: bool,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_dashboard_refresh(widget_id INTEGER PRIMARY KEY REFERENCES local_dashboard_widgets(id) ON DELETE CASCADE,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,widget_revision INTEGER NOT NULL,source_id INTEGER NOT NULL,column_name TEXT NOT NULL,interval_secs INTEGER NOT NULL CHECK(interval_secs BETWEEN 60 AND 86400),next_due INTEGER NOT NULL,active INTEGER NOT NULL CHECK(active IN(0,1)));")
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Policy>> {
    let mut q=c.prepare("SELECT chat_id,widget_id,widget_revision,source_id,column_name,interval_secs,next_due,active FROM local_dashboard_refresh WHERE bot_id=? ORDER BY widget_id LIMIT 25")?;
    let v = q
        .query_map([bot], |r| {
            let p = Policy {
                bot,
                chat: r.get(0)?,
                widget: r.get(1)?,
                widget_revision: r.get(2)?,
                source: r.get(3)?,
                column_name: r.get(4)?,
                interval: r.get(5)?,
                next_due: r.get(6)?,
                active: r.get(7)?,
            };
            if p.chat < 0
                || p.widget <= 0
                || p.widget_revision <= 0
                || p.source <= 0
                || p.column_name.is_empty()
                || p.column_name.len() > 1024
                || !(60..=86400).contains(&p.interval)
                || p.next_due <= 0
            {
                return Err(invalid());
            }
            Ok(p)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if v.len() > 24 {
        return Err(invalid());
    }
    Ok(v)
}
pub fn configure(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    w: &Widget,
    old: Option<&Policy>,
    interval: i64,
    now: i64,
) -> rusqlite::Result<()> {
    if w.bot != bot
        || !crate::runs::owner_exists(tx, bot, chat)?
        || !dashboard_store::list(tx, bot)?.contains(w)
        || !(60..=86400).contains(&interval)
        || now < 0
    {
        return Err(invalid());
    }
    if list(tx, bot)?.iter().find(|p| p.widget == w.id) != old {
        return Err(invalid());
    }
    let tables = table_store::list(tx, bot)?;
    let t = dashboard_store::source(w, &tables).ok_or_else(invalid)?;
    let due = now.checked_add(interval).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_dashboard_refresh VALUES(?,?,?,?,?,?,?,?,1) ON CONFLICT(widget_id) DO UPDATE SET bot_id=excluded.bot_id,chat_id=excluded.chat_id,widget_revision=excluded.widget_revision,source_id=excluded.source_id,column_name=excluded.column_name,interval_secs=excluded.interval_secs,next_due=excluded.next_due,active=1",params![w.id,bot,chat,w.revision,w.source,t.data.columns[w.config.column],interval,due])?;
    Ok(())
}
pub fn stop(tx: &Transaction<'_>, bot: i64, expected: &Policy) -> rusqlite::Result<()> {
    if expected.bot != bot || !expected.active || !list(tx, bot)?.contains(expected) {
        return Err(invalid());
    }
    tx.execute(
        "UPDATE local_dashboard_refresh SET active=0 WHERE widget_id=? AND bot_id=?",
        params![expected.widget, bot],
    )?;
    Ok(())
}
pub fn has_due(c: &Connection, bot: i64, now: i64) -> rusqlite::Result<bool> {
    Ok(!crate::dispatch_pause::get(c)?.paused
        && list(c, bot)?.iter().any(|p| p.active && p.next_due <= now))
}
pub fn tick(tx: &Transaction<'_>, bot: i64, now: i64) -> rusqlite::Result<bool> {
    if crate::dispatch_pause::get(tx)?.paused {
        return Ok(false);
    }
    let Some(p) = list(tx, bot)?
        .into_iter()
        .filter(|p| p.active && p.next_due <= now)
        .min_by_key(|p| (p.next_due, p.widget))
    else {
        return Ok(false);
    };
    let widgets = dashboard_store::list(tx, bot)?;
    let tables = table_store::list(tx, bot)?;
    let w = widgets
        .iter()
        .find(|w| w.id == p.widget && w.revision == p.widget_revision && w.source == p.source);
    let t = tables.iter().find(|t| t.id == p.source);
    let pair = w.zip(t).filter(|(w, t)| {
        t.data.columns.get(w.config.column) == Some(&p.column_name)
            && t.revision >= w.source_revision
            && dashboard_store::columns_match(&w.config, t)
    });
    if !crate::runs::owner_exists(tx, bot, p.chat)? {
        stop(tx, bot, &p)?;
        return Ok(true);
    }
    let Some((w, t)) = pair else {
        stop(tx, bot, &p)?;
        return Ok(true);
    };
    let mut revision = w.revision;
    if t.revision != w.source_revision {
        dashboard_store::save(tx, bot, p.chat, Some(w), t, &w.config)?;
        revision = revision.checked_add(1).ok_or_else(invalid)?;
    }
    let due = now.checked_add(p.interval).ok_or_else(invalid)?;
    // A manual card edit disables the old policy; only this authorized tick renews it.
    tx.execute("UPDATE local_dashboard_refresh SET widget_revision=?,next_due=?,active=1 WHERE widget_id=? AND bot_id=?",params![revision,due,p.widget,bot])?;
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_stops_when_reviewed_label_column_disappears() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0);INSERT INTO chats VALUES(10,0);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        dashboard_store::migrate(&tx).unwrap();
        let mut d =
            table_store::parse(r#"{"columns":["Value","Label"],"rows":[["2","A"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Local", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let cfg = dashboard_store::Config {
            title: "Chart".into(),
            kind: dashboard_store::Kind::Bar,
            size: dashboard_store::Size::M,
            column: 0,
            aggregate: Default::default(),
            label_column: Some("Label".into()),
            filter: None,
        };
        dashboard_store::save(&tx, 0, 10, None, &t, &cfg).unwrap();
        let w = dashboard_store::list(&tx, 0).unwrap().remove(0);
        configure(&tx, 0, 10, &w, None, 60, 100).unwrap();
        d.rows[0][0] = "-3".into();
        table_store::save(&tx, 0, 10, Some(&t), "Local", &d).unwrap();
        assert!(tick(&tx, 0, 160).unwrap());
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let w = dashboard_store::list(&tx, 0).unwrap().remove(0);
        assert_eq!(w.source_revision, 2);
        assert_eq!(
            dashboard_store::bar_preview(&w, &t, 3).unwrap().rows[0].value,
            Some(-3.)
        );
        d.columns[1] = "Renamed".into();
        table_store::save(&tx, 0, 10, Some(&t), "Local", &d).unwrap();
        assert!(tick(&tx, 0, 220).unwrap());
        assert!(!list(&tx, 0).unwrap()[0].active);
        assert_eq!(dashboard_store::list(&tx, 0).unwrap()[0], w);
        assert!(dashboard_store::source(&w, &table_store::list(&tx, 0).unwrap()).is_none());
        tx.commit().unwrap();
    }
    #[test]
    fn refreshes_same_local_column_and_pauses_after_manual_edit() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        dashboard_store::migrate(&tx).unwrap();
        let d = table_store::parse(r#"{"columns":["Metric"],"rows":[["2"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Local", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let config = dashboard_store::Config {
            title: "Metric".into(),
            kind: dashboard_store::Kind::Metric,
            size: dashboard_store::Size::M,
            column: 0,
            aggregate: dashboard_store::Aggregate::Sum,
            label_column: None,
            filter: None,
        };
        dashboard_store::save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = dashboard_store::list(&tx, 0).unwrap().remove(0);
        assert!(configure(&tx, 1, 11, &w, None, 60, 100).is_err());
        configure(&tx, 0, 10, &w, None, 60, 100).unwrap();
        assert!(!tick(&tx, 0, 159).unwrap());
        assert!(list(&tx, 1).unwrap().is_empty());
        let mut d = d;
        d.rows[0][0] = "3".into();
        table_store::save(&tx, 0, 10, Some(&t), "Local", &d).unwrap();
        assert!(tick(&tx, 0, 160).unwrap());
        let w = dashboard_store::list(&tx, 0).unwrap().remove(0);
        assert_eq!(w.source_revision, 2);
        let p = list(&tx, 0).unwrap().remove(0);
        assert!(p.active);
        assert_eq!(p.widget_revision, w.revision);
        assert!(!tick(&tx, 0, 160).unwrap());
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        dashboard_store::save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        assert!(!list(&tx, 0).unwrap()[0].active);
        assert!(!tick(&tx, 0, 300).unwrap());
        tx.commit().unwrap();
        assert!(!list(&c, 0).unwrap()[0].active);
    }
}
