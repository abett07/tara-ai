//! Durable owner-approved local table refresh policy. No provider or network.
use crate::{
    dashboard_store::{self, Widget},
    table_store,
};
use rusqlite::{Connection, Transaction, params};
use std::sync::atomic::{AtomicU64, Ordering};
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
pub const HISTORY_LIMIT: usize = 32;
/// Process-local, one-use UI review. Source values are never persisted as evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub token: u64,
    pub widget: Widget,
    pub old: Option<Policy>,
    pub source: Option<table_store::Table>,
    pub chat: i64,
    pub interval: i64,
    pub stop: bool,
    pub previewed: bool,
    pub created: i64,
    pub pause: crate::dispatch_pause::Pause,
    epoch: i64,
}
fn next_token() -> u64 {
    static TOKEN: AtomicU64 = AtomicU64::new(1);
    TOKEN.fetch_add(1, Ordering::Relaxed)
}
fn owner(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
fn epoch(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row(
        "SELECT revision FROM local_dashboard_refresh_epoch WHERE id=1",
        [],
        |r| {
            let value: i64 = r.get(0)?;
            if value <= 0 {
                Err(invalid())
            } else {
                Ok(value)
            }
        },
    )
}
pub fn review(
    c: &Connection,
    bot: i64,
    chat: i64,
    w: &Widget,
    old: Option<&Policy>,
    stop: bool,
    now: i64,
) -> rusqlite::Result<Review> {
    let pause = crate::dispatch_pause::get(c)?;
    if now < 0
        || pause.paused
        || w.bot != bot
        || !owner(c, bot, chat)?
        || !dashboard_store::list(c, bot)?.contains(w)
        || list(c, bot)?.iter().find(|p| p.widget == w.id) != old
        || (stop && old.is_none_or(|p| !p.active || p.chat != chat))
    {
        return Err(invalid());
    }
    let tables = table_store::list(c, bot)?;
    // Stop can review an already stale card; enabling requires the exact pinned source.
    let source = if stop {
        tables.iter().find(|t| t.id == w.source)
    } else {
        dashboard_store::source(w, &tables)
    }
    .cloned();
    if !stop
        && source.as_ref().is_none_or(|t| {
            dashboard_store::interactive_report::selection(c, w)
                .and_then(|s| dashboard_store::interactive_report::compatible(&s, t))
                .is_err()
        })
    {
        return Err(invalid());
    }
    Ok(Review {
        token: next_token(),
        widget: w.clone(),
        old: old.cloned(),
        source,
        chat,
        interval: old.map_or(300, |p| p.interval),
        stop,
        previewed: false,
        created: now,
        pause,
        epoch: epoch(c)?,
    })
}
fn validate_review(c: &Connection, r: &Review, now: i64) -> rusqlite::Result<()> {
    if r.created < 0
        || now < r.created
        || now - r.created > 300
        || r.pause.paused
        || crate::dispatch_pause::get(c)? != r.pause
        || epoch(c)? != r.epoch
        || !owner(c, r.widget.bot, r.chat)?
        || !dashboard_store::list(c, r.widget.bot)?.contains(&r.widget)
        || table_store::list(c, r.widget.bot)?
            .iter()
            .find(|t| t.id == r.widget.source)
            != r.source.as_ref()
        || list(c, r.widget.bot)?
            .iter()
            .find(|p| p.widget == r.widget.id)
            != r.old.as_ref()
    {
        return Err(invalid());
    }
    Ok(())
}
pub fn preview(c: &Connection, r: &mut Review, interval: i64, now: i64) -> rusqlite::Result<()> {
    validate_review(c, r, now)?;
    if !(60..=86400).contains(&interval) {
        return Err(invalid());
    }
    r.token = next_token();
    r.interval = interval;
    r.previewed = true;
    r.created = now;
    Ok(())
}
/// Caller consumes the review before entering this transaction; a failed confirmation is spent.
pub fn confirm(
    tx: &Transaction<'_>,
    r: Review,
    token: u64,
    interval: i64,
    now: i64,
) -> rusqlite::Result<()> {
    if !r.previewed || r.token != token || interval != r.interval {
        return Err(invalid());
    }
    validate_review(tx, &r, now)?;
    if r.stop {
        stop(tx, r.widget.bot, r.old.as_ref().ok_or_else(invalid)?)
    } else {
        configure(
            tx,
            r.widget.bot,
            r.chat,
            &r.widget,
            r.old.as_ref(),
            r.interval,
            now,
        )
    }
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_dashboard_refresh(widget_id INTEGER PRIMARY KEY REFERENCES local_dashboard_widgets(id) ON DELETE CASCADE,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,widget_revision INTEGER NOT NULL,source_id INTEGER NOT NULL,column_name TEXT NOT NULL,interval_secs INTEGER NOT NULL CHECK(interval_secs BETWEEN 60 AND 86400),next_due INTEGER NOT NULL,active INTEGER NOT NULL CHECK(active IN(0,1)));
    CREATE TABLE IF NOT EXISTS local_dashboard_refresh_epoch(id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL CHECK(revision>0));
    INSERT OR IGNORE INTO local_dashboard_refresh_epoch VALUES(1,1);
    CREATE TRIGGER IF NOT EXISTS dashboard_refresh_insert_epoch AFTER INSERT ON local_dashboard_refresh BEGIN UPDATE local_dashboard_refresh_epoch SET revision=revision+1; END;
    CREATE TRIGGER IF NOT EXISTS dashboard_refresh_update_epoch AFTER UPDATE ON local_dashboard_refresh BEGIN UPDATE local_dashboard_refresh_epoch SET revision=revision+1; END;
    CREATE TRIGGER IF NOT EXISTS dashboard_refresh_delete_epoch AFTER DELETE ON local_dashboard_refresh BEGIN UPDATE local_dashboard_refresh_epoch SET revision=revision+1; END;
    CREATE TABLE IF NOT EXISTS local_dashboard_refresh_history(widget_id INTEGER NOT NULL REFERENCES local_dashboard_widgets(id) ON DELETE CASCADE, bot_id INTEGER NOT NULL, sequence INTEGER NOT NULL CHECK(sequence>0), due INTEGER NOT NULL CHECK(due>0), observed INTEGER NOT NULL CHECK(observed>=due), outcome TEXT NOT NULL CHECK(outcome IN('changed','unchanged','stopped')), reason TEXT NOT NULL CHECK(reason IN('source_advanced','source_current','owner_unavailable','source_or_widget_changed')), old_widget_revision INTEGER NOT NULL CHECK(old_widget_revision>0), new_widget_revision INTEGER, old_source_revision INTEGER, new_source_revision INTEGER, PRIMARY KEY(widget_id,sequence));
    CREATE TABLE IF NOT EXISTS local_dashboard_refresh_history_state(widget_id INTEGER PRIMARY KEY REFERENCES local_dashboard_widgets(id) ON DELETE CASCADE, bot_id INTEGER NOT NULL, total INTEGER NOT NULL CHECK(total>=0), legacy_gap INTEGER NOT NULL CHECK(legacy_gap IN(0,1)));")?;
    // dashboard_store creates the parent after this call on a fresh database.
    let widgets: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='local_dashboard_widgets')",[],|r|r.get(0))?;
    if widgets {
        tx.execute("INSERT OR IGNORE INTO local_dashboard_refresh_history_state SELECT widget_id,bot_id,0,1 FROM local_dashboard_refresh",[])?;
    }
    // Archive/restore cycles also invalidate reviews. This table precedes this migration in Store.
    let archived: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='archived_conversations')",[],|r|r.get(0))?;
    if archived {
        tx.execute_batch("CREATE TRIGGER IF NOT EXISTS dashboard_refresh_archive_epoch AFTER INSERT ON archived_conversations BEGIN UPDATE local_dashboard_refresh_epoch SET revision=revision+1; END; CREATE TRIGGER IF NOT EXISTS dashboard_refresh_restore_epoch AFTER DELETE ON archived_conversations BEGIN UPDATE local_dashboard_refresh_epoch SET revision=revision+1; END;")?;
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub sequence: i64,
    pub due: i64,
    pub observed: i64,
    pub outcome: String,
    pub reason: String,
    pub old_widget_revision: i64,
    pub new_widget_revision: Option<i64>,
    pub old_source_revision: Option<i64>,
    pub new_source_revision: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub total: i64,
    pub legacy_gap: bool,
    pub receipts: Vec<Receipt>,
}
pub fn history(c: &Connection, bot: i64, widget: i64) -> rusqlite::Result<History> {
    if !dashboard_store::list(c, bot)?
        .iter()
        .any(|w| w.id == widget)
    {
        return Err(invalid());
    }
    let (total,gap):(i64,i64)=c.query_row("SELECT COALESCE((SELECT total FROM local_dashboard_refresh_history_state WHERE widget_id=? AND bot_id=?),0), COALESCE((SELECT legacy_gap FROM local_dashboard_refresh_history_state WHERE widget_id=? AND bot_id=?),0)",params![widget,bot,widget,bot],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let mut q=c.prepare("SELECT sequence,due,observed,outcome,reason,old_widget_revision,new_widget_revision,old_source_revision,new_source_revision FROM local_dashboard_refresh_history WHERE widget_id=? AND bot_id=? ORDER BY sequence DESC LIMIT 33")?;
    let receipts = q
        .query_map(params![widget, bot], |r| {
            Ok(Receipt {
                sequence: r.get(0)?,
                due: r.get(1)?,
                observed: r.get(2)?,
                outcome: r.get(3)?,
                reason: r.get(4)?,
                old_widget_revision: r.get(5)?,
                new_widget_revision: r.get(6)?,
                old_source_revision: r.get(7)?,
                new_source_revision: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if total < 0
        || !(0..=1).contains(&gap)
        || receipts.len()
            != usize::try_from(total.min(HISTORY_LIMIT as i64)).map_err(|_| invalid())?
    {
        return Err(invalid());
    }
    for (i, r) in receipts.iter().enumerate() {
        if r.sequence != total - i as i64
            || r.due <= 0
            || r.observed < r.due
            || r.old_widget_revision <= 0
            || r.old_source_revision.is_some_and(|v| v <= 0)
            || r.new_source_revision.is_some_and(|v| v <= 0)
            || !match (r.outcome.as_str(), r.reason.as_str()) {
                ("changed", "source_advanced") => {
                    r.new_widget_revision == r.old_widget_revision.checked_add(1)
                        && r.old_source_revision.is_some()
                        && r.new_source_revision > r.old_source_revision
                }
                ("unchanged", "source_current") => {
                    r.new_widget_revision == Some(r.old_widget_revision)
                        && r.old_source_revision.is_some()
                        && r.new_source_revision == r.old_source_revision
                }
                ("stopped", "owner_unavailable" | "source_or_widget_changed") => {
                    r.new_widget_revision.is_none()
                }
                _ => false,
            }
        {
            return Err(invalid());
        }
    }
    Ok(History {
        total,
        legacy_gap: gap == 1,
        receipts,
    })
}
fn receipt(
    tx: &Transaction<'_>,
    p: &Policy,
    now: i64,
    outcome: &str,
    reason: &str,
    old_source: Option<i64>,
    new_source: Option<i64>,
    new_widget: Option<i64>,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO local_dashboard_refresh_history_state VALUES(?,?,0,0)",
        params![p.widget, p.bot],
    )?;
    tx.execute("UPDATE local_dashboard_refresh_history_state SET total=total+1 WHERE widget_id=? AND bot_id=?",params![p.widget,p.bot])?;
    tx.execute("INSERT INTO local_dashboard_refresh_history SELECT widget_id,bot_id,total,?,?,?,?,?,?,?,? FROM local_dashboard_refresh_history_state WHERE widget_id=? AND bot_id=?",params![p.next_due,now,outcome,reason,p.widget_revision,new_widget,old_source,new_source,p.widget,p.bot])?;
    tx.execute("DELETE FROM local_dashboard_refresh_history WHERE widget_id=? AND sequence <= (SELECT total-32 FROM local_dashboard_refresh_history_state WHERE widget_id=?)",params![p.widget,p.widget])?;
    Ok(())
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
                active: match r.get::<_, i64>(7)? {
                    0 => false,
                    1 => true,
                    _ => return Err(invalid()),
                },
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
        || !owner(tx, bot, chat)?
        || crate::dispatch_pause::get(tx)?.paused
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
    dashboard_store::interactive_report::compatible(
        &dashboard_store::interactive_report::selection(tx, w)?,
        t,
    )?;
    let due = now.checked_add(interval).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_dashboard_refresh VALUES(?,?,?,?,?,?,?,?,1) ON CONFLICT(widget_id) DO UPDATE SET bot_id=excluded.bot_id,chat_id=excluded.chat_id,widget_revision=excluded.widget_revision,source_id=excluded.source_id,column_name=excluded.column_name,interval_secs=excluded.interval_secs,next_due=excluded.next_due,active=1",params![w.id,bot,chat,w.revision,w.source,t.data.columns[w.config.column],interval,due])?;
    tx.execute(
        "INSERT OR IGNORE INTO local_dashboard_refresh_history_state VALUES(?,?,0,0)",
        params![w.id, bot],
    )?;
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
    tx.execute_batch("SAVEPOINT dashboard_refresh_tick")?;
    match tick_inner(tx, bot, now) {
        Ok(changed) => {
            tx.execute_batch("RELEASE dashboard_refresh_tick")?;
            Ok(changed)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO dashboard_refresh_tick; RELEASE dashboard_refresh_tick")?;
            Err(e)
        }
    }
}
fn tick_inner(tx: &Transaction<'_>, bot: i64, now: i64) -> rusqlite::Result<bool> {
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
    history(tx, bot, p.widget)?;
    let widgets = dashboard_store::list(tx, bot)?;
    let tables = table_store::list(tx, bot)?;
    let w = widgets
        .iter()
        .find(|w| w.id == p.widget && w.revision == p.widget_revision && w.source == p.source);
    let t = tables.iter().find(|t| t.id == p.source);
    let selected = w
        .map(|w| dashboard_store::interactive_report::selection(tx, w))
        .transpose()?;
    let pair = w.zip(t).filter(|(w, t)| {
        t.data.columns.get(w.config.column) == Some(&p.column_name)
            && t.revision >= w.source_revision
            && dashboard_store::columns_match(&w.config, t)
            && selected
                .as_ref()
                .is_some_and(|s| dashboard_store::interactive_report::compatible(s, t).is_ok())
    });
    if !owner(tx, bot, p.chat)? {
        receipt(
            tx,
            &p,
            now,
            "stopped",
            "owner_unavailable",
            w.map(|w| w.source_revision),
            t.map(|t| t.revision),
            None,
        )?;
        stop(tx, bot, &p)?;
        return Ok(true);
    }
    let Some((w, t)) = pair else {
        receipt(
            tx,
            &p,
            now,
            "stopped",
            "source_or_widget_changed",
            w.map(|w| w.source_revision),
            t.map(|t| t.revision),
            None,
        )?;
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
    receipt(
        tx,
        &p,
        now,
        if revision != w.revision {
            "changed"
        } else {
            "unchanged"
        },
        if revision != w.revision {
            "source_advanced"
        } else {
            "source_current"
        },
        Some(w.source_revision),
        Some(t.revision),
        Some(revision),
    )?;
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Connection {
        seed(Connection::open_in_memory().unwrap())
    }
    fn seed(mut c: Connection) -> Connection {
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        dashboard_store::migrate(&tx).unwrap();
        let d = table_store::parse(r#"{"columns":["Metric"],"rows":[["2"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Local", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let cfg = dashboard_store::Config {
            title: "Metric".into(),
            kind: dashboard_store::Kind::Metric,
            size: dashboard_store::Size::M,
            column: 0,
            aggregate: dashboard_store::Aggregate::Sum,
            label_column: None,
            filter: None,
        };
        dashboard_store::save(&tx, 0, 10, None, &t, &cfg).unwrap();
        tx.commit().unwrap();
        c
    }
    fn fresh(c: &Connection, stop: bool) -> Review {
        let w = dashboard_store::list(c, 0).unwrap().remove(0);
        let policies = list(c, 0).unwrap();
        let mut r = review(c, 0, 10, &w, policies.first(), stop, 100).unwrap();
        preview(c, &mut r, 60, 100).unwrap();
        r
    }
    fn enable(c: &mut Connection) {
        let r = fresh(c, false);
        let token = r.token;
        let tx = c.transaction().unwrap();
        confirm(&tx, r, token, 60, 100).unwrap();
        tx.commit().unwrap();
    }
    #[test]
    fn review_requires_preview_exact_token_interval_scope_and_expiry() {
        let mut c = fixture();
        let r = fresh(&c, false);
        for (mut copy, token, interval, now) in [
            (r.clone(), r.token + 1, 60, 100),
            (r.clone(), r.token, 61, 100),
            (r.clone(), r.token, 60, 401),
            (r.clone(), r.token, 60, 99),
        ] {
            let tx = c.transaction().unwrap();
            assert!(confirm(&tx, copy.clone(), token, interval, now).is_err());
            copy.previewed = false;
            assert!(confirm(&tx, copy, token, interval, now).is_err());
        }
        let mut copy = r.clone();
        copy.chat = 11;
        let tx = c.transaction().unwrap();
        assert!(confirm(&tx, copy, r.token, 60, 100).is_err());
        drop(tx);
        let mut next = r.clone();
        preview(&c, &mut next, 60, 101).unwrap();
        assert_ne!(next.token, r.token);
        let tx = c.transaction().unwrap();
        assert!(confirm(&tx, next, r.token, 60, 101).is_err());
    }
    #[test]
    fn stale_source_and_widget_config_reject_review() {
        for widget in [false, true] {
            let mut c = fixture();
            let r = fresh(&c, false);
            let tx = c.transaction().unwrap();
            let t = table_store::list(&tx, 0).unwrap().remove(0);
            if widget {
                let mut cfg = r.widget.config.clone();
                cfg.title = "Other".into();
                dashboard_store::save(&tx, 0, 10, Some(&r.widget), &t, &cfg).unwrap();
            } else {
                let mut d = t.data.clone();
                d.rows[0][0] = "9".into();
                table_store::save(&tx, 0, 10, Some(&t), "Local", &d).unwrap();
            }
            let token = r.token;
            assert!(confirm(&tx, r, token, 60, 101).is_err());
        }
    }
    #[test]
    fn policy_aba_never_restores_old_review_and_confirm_is_one_use() {
        let mut c = fixture();
        let r = fresh(&c, false);
        let saved = r.clone();
        let tx = c.transaction().unwrap();
        confirm(&tx, r.clone(), r.token, 60, 100).unwrap();
        assert!(confirm(&tx, saved, r.token, 60, 100).is_err());
        tx.commit().unwrap();
        let r = fresh(&c, false);
        let tx = c.transaction().unwrap();
        let old = list(&tx, 0).unwrap().remove(0);
        stop(&tx, 0, &old).unwrap();
        configure(
            &tx,
            0,
            10,
            &r.widget,
            Some(&list(&tx, 0).unwrap()[0]),
            60,
            100,
        )
        .unwrap();
        assert_eq!(list(&tx, 0).unwrap()[0], old);
        assert!(confirm(&tx, r.clone(), r.token, 60, 100).is_err());
    }
    #[test]
    fn archive_and_pause_cycles_invalidate_reviews_and_pause_emits_no_tick() {
        for archive in [true, false] {
            let mut c = fixture();
            enable(&mut c);
            let r = fresh(&c, false);
            let tx = c.transaction().unwrap();
            if archive {
                tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
                    .unwrap();
                assert!(review(&tx, 0, 10, &r.widget, r.old.as_ref(), false, 101).is_err());
                tx.execute("DELETE FROM archived_conversations", [])
                    .unwrap();
            } else {
                crate::dispatch_pause::set(&tx, crate::dispatch_pause::get(&tx).unwrap(), true)
                    .unwrap();
                assert!(!tick(&tx, 0, 160).unwrap());
                assert_eq!(history(&tx, 0, r.widget.id).unwrap().total, 0);
                crate::dispatch_pause::set(&tx, crate::dispatch_pause::get(&tx).unwrap(), false)
                    .unwrap();
            }
            assert!(confirm(&tx, r.clone(), r.token, 60, 101).is_err());
        }
    }
    #[test]
    fn interval_bounds_and_reviewed_stop() {
        let mut c = fixture();
        let mut r = fresh(&c, false);
        for interval in [i64::MIN, 0, 59, 86401, i64::MAX] {
            assert!(preview(&c, &mut r, interval, 100).is_err());
        }
        preview(&c, &mut r, 86400, 100).unwrap();
        enable(&mut c);
        let r = fresh(&c, true);
        let tx = c.transaction().unwrap();
        confirm(&tx, r.clone(), r.token, 60, 100).unwrap();
        assert!(!list(&tx, 0).unwrap()[0].active);
        assert!(confirm(&tx, r.clone(), r.token, 60, 100).is_err());
        assert_eq!(history(&tx, 0, r.widget.id).unwrap().total, 0);
    }
    #[test]
    fn actual_ticks_coalesce_deduplicate_and_bound_history() {
        let mut c = fixture();
        enable(&mut c);
        let tx = c.transaction().unwrap();
        let id = list(&tx, 0).unwrap()[0].widget;
        assert!(tick(&tx, 0, 10000).unwrap());
        assert!(!tick(&tx, 0, 10000).unwrap());
        let h = history(&tx, 0, id).unwrap();
        assert_eq!(h.total, 1);
        assert!(!h.legacy_gap);
        assert_eq!((h.receipts[0].due, h.receipts[0].observed), (160, 10000));
        assert_eq!(h.receipts[0].outcome, "unchanged");
        assert_eq!(list(&tx, 0).unwrap()[0].next_due, 10060);
        for n in 1..40 {
            assert!(tick(&tx, 0, 10000 + n * 60).unwrap());
        }
        let h = history(&tx, 0, id).unwrap();
        assert_eq!(h.total, 40);
        assert_eq!(h.receipts.len(), HISTORY_LIMIT);
        assert_eq!(h.receipts.last().unwrap().sequence, 9);
        tx.commit().unwrap();
        assert_eq!(history(&c, 0, id).unwrap(), h);
    }
    #[test]
    fn changed_and_stopped_receipts_are_metadata_and_scope_fenced() {
        let mut c = fixture();
        enable(&mut c);
        let tx = c.transaction().unwrap();
        let p = list(&tx, 0).unwrap().remove(0);
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut d = t.data.clone();
        d.rows[0][0] = "private fixture".into();
        table_store::save(&tx, 0, 10, Some(&t), "Local", &d).unwrap();
        assert!(tick(&tx, 0, 160).unwrap());
        let h = history(&tx, 0, p.widget).unwrap();
        assert_eq!(h.receipts[0].outcome, "changed");
        assert_eq!(
            (
                h.receipts[0].old_source_revision,
                h.receipts[0].new_source_revision
            ),
            (Some(1), Some(2))
        );
        assert!(!format!("{h:?}").contains("private fixture"));
        assert!(history(&tx, 1, p.widget).is_err());
        tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(tick(&tx, 0, 220).unwrap());
        let h = history(&tx, 0, p.widget).unwrap();
        assert_eq!(h.receipts[0].reason, "owner_unavailable");
        assert_eq!(h.receipts[0].outcome, "stopped");
        assert!(!tick(&tx, 0, 280).unwrap());
        assert_eq!(h.total, 2);
    }
    #[test]
    fn legacy_gap_migration_is_additive_idempotent_and_restart_preserves_receipts() {
        let mut c = fixture();
        enable(&mut c);
        let tx = c.transaction().unwrap();
        let id = list(&tx, 0).unwrap()[0].widget;
        // Emulate the legacy policy-only schema at migration time.
        tx.execute("DELETE FROM local_dashboard_refresh_history_state", [])
            .unwrap();
        migrate(&tx).unwrap();
        assert!(history(&tx, 0, id).unwrap().legacy_gap);
        assert!(tick(&tx, 0, 160).unwrap());
        let expected = history(&tx, 0, id).unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(history(&c, 0, id).unwrap(), expected);
    }
    #[test]
    fn actual_connection_restart_retains_history_and_does_not_replay_tick() {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "tara-dashboard-refresh-{}-{}",
            std::process::id(),
            next_token()
        ));
        std::fs::create_dir(&dir).unwrap();
        let scratch = Scratch(dir);
        let path = scratch.0.join("synthetic.sqlite3");
        let mut c = seed(Connection::open(&path).unwrap());
        enable(&mut c);
        let tx = c.transaction().unwrap();
        assert!(tick(&tx, 0, 160).unwrap());
        tx.commit().unwrap();
        let id = list(&c, 0).unwrap()[0].widget;
        let expected = history(&c, 0, id).unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        assert_eq!(history(&tx, 0, id).unwrap(), expected);
        assert!(!tick(&tx, 0, 160).unwrap());
        assert!(tick(&tx, 0, 220).unwrap());
        assert_eq!(history(&tx, 0, id).unwrap().total, 2);
        tx.commit().unwrap();
    }
    #[test]
    fn filter_rename_stops_without_advancing_widget_or_dropping_filter() {
        let mut c = fixture();
        let tx = c.transaction().unwrap();
        let w = dashboard_store::list(&tx, 0).unwrap().remove(0);
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut cfg = w.config.clone();
        cfg.filter = Some(dashboard_store::Filter {
            column: "Metric".into(),
            equals: "2".into(),
        });
        dashboard_store::save(&tx, 0, 10, Some(&w), &t, &cfg).unwrap();
        tx.commit().unwrap();
        enable(&mut c);
        let w = dashboard_store::list(&c, 0).unwrap().remove(0);
        let tx = c.transaction().unwrap();
        let mut d = t.data.clone();
        d.columns[0] = "Other".into();
        table_store::save(&tx, 0, 10, Some(&t), "Local", &d).unwrap();
        assert!(tick(&tx, 0, 160).unwrap());
        assert_eq!(dashboard_store::list(&tx, 0).unwrap()[0], w);
        let h = history(&tx, 0, w.id).unwrap();
        assert_eq!(h.receipts[0].outcome, "stopped");
        assert_eq!(h.receipts[0].reason, "source_or_widget_changed");
        assert!(!list(&tx, 0).unwrap()[0].active);
    }
    #[test]
    fn review_scope_and_policy_snapshot_tampering_are_rejected() {
        let mut c = fixture();
        enable(&mut c);
        let r = fresh(&c, false);
        let mut bad = r.clone();
        bad.widget.bot = 1;
        let tx = c.transaction().unwrap();
        assert!(confirm(&tx, bad.clone(), bad.token, 60, 100).is_err());
        drop(tx);
        let mut bad = r.clone();
        bad.old.as_mut().unwrap().interval = 61;
        let tx = c.transaction().unwrap();
        assert!(confirm(&tx, bad.clone(), bad.token, 60, 100).is_err());
        drop(tx);
        let mut bad = r.clone();
        bad.source.as_mut().unwrap().revision += 1;
        let tx = c.transaction().unwrap();
        assert!(confirm(&tx, bad.clone(), bad.token, 60, 100).is_err());
    }
    #[test]
    fn tampered_history_fails_closed_and_tick_changes_roll_back() {
        let mut c = fixture();
        enable(&mut c);
        let tx = c.transaction().unwrap();
        assert!(tick(&tx, 0, 160).unwrap());
        tx.commit().unwrap();
        let p = list(&c, 0).unwrap().remove(0);
        c.execute(
            "UPDATE local_dashboard_refresh_history SET new_widget_revision=99",
            [],
        )
        .unwrap();
        assert!(history(&c, 0, p.widget).is_err());
        let tx = c.transaction().unwrap();
        assert!(tick(&tx, 0, 220).is_err());
        drop(tx);
        assert_eq!(list(&c, 0).unwrap()[0], p);
    }
    #[test]
    fn failed_receipt_insert_rolls_back_card_and_policy_with_tick() {
        let mut c = fixture();
        enable(&mut c);
        let p = list(&c, 0).unwrap().remove(0);
        let w = dashboard_store::list(&c, 0).unwrap().remove(0);
        let tx = c.transaction().unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut d = t.data.clone();
        d.rows[0][0] = "3".into();
        table_store::save(&tx, 0, 10, Some(&t), "Local", &d).unwrap();
        tx.commit().unwrap();
        c.execute_batch("CREATE TRIGGER deny_refresh_receipt BEFORE INSERT ON local_dashboard_refresh_history BEGIN SELECT RAISE(ABORT,'synthetic fault'); END;").unwrap();
        let tx = c.transaction().unwrap();
        assert!(tick(&tx, 0, 160).is_err());
        drop(tx);
        assert_eq!(list(&c, 0).unwrap()[0], p);
        assert_eq!(dashboard_store::list(&c, 0).unwrap()[0], w);
        assert_eq!(history(&c, 0, w.id).unwrap().total, 0);
    }
    #[test]
    fn refresh_stops_when_reviewed_label_column_disappears() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0);INSERT INTO chats VALUES(10,0);").unwrap();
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
        c.execute_batch("CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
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
