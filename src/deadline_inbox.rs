//! Local deadline snapshots. No OS notifications or external delivery.
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: i64,
    pub bot: i64,
    pub kind: String,
    pub source: i64,
    pub revision: i64,
    pub due: i64,
    pub title: String,
    pub recorded: i64,
    pub read: bool,
    pub dismissed: bool,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_deadline_inbox(
      id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,
      kind TEXT NOT NULL CHECK(kind IN ('project','milestone','commitment')),
      source_id INTEGER NOT NULL,source_revision INTEGER NOT NULL,due INTEGER NOT NULL,title TEXT NOT NULL,
      recorded INTEGER NOT NULL,read INTEGER NOT NULL DEFAULT 0 CHECK(read IN(0,1)),
      dismissed INTEGER NOT NULL DEFAULT 0 CHECK(dismissed IN(0,1)),
      UNIQUE(bot_id,kind,source_id,source_revision,due));")?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS deadline_inbox_transitions(item_id INTEGER NOT NULL REFERENCES local_deadline_inbox(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,action TEXT NOT NULL CHECK(action IN('read','dismiss')),nonce TEXT NOT NULL UNIQUE,recorded INTEGER NOT NULL,evidence TEXT NOT NULL CHECK(length(evidence)<=4096),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(item_id,action));
    CREATE TRIGGER IF NOT EXISTS deadline_transition_no_update BEFORE UPDATE ON deadline_inbox_transitions BEGIN SELECT RAISE(ABORT,'immutable deadline receipt'); END;
    CREATE TRIGGER IF NOT EXISTS deadline_transition_no_delete BEFORE DELETE ON deadline_inbox_transitions BEGIN SELECT RAISE(ABORT,'immutable deadline receipt'); END;
    CREATE TRIGGER IF NOT EXISTS deadline_no_redelivery BEFORE UPDATE OF read,dismissed ON local_deadline_inbox WHEN NEW.read<OLD.read OR NEW.dismissed<OLD.dismissed BEGIN SELECT RAISE(ABORT,'deadline cannot be reissued'); END;
    CREATE TRIGGER IF NOT EXISTS deadline_occurrence_no_delete BEFORE DELETE ON local_deadline_inbox BEGIN SELECT RAISE(ABORT,'retained occurrence deduplication'); END;")
}
pub fn lifecycle_ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.prepare("SELECT item_id,bot_id,chat_id,action,nonce,recorded,evidence,digest FROM deadline_inbox_transitions LIMIT 0").is_ok()&&c.query_row("SELECT count(*)=4 FROM sqlite_master WHERE type='trigger' AND name IN ('deadline_transition_no_update','deadline_transition_no_delete','deadline_no_redelivery','deadline_occurrence_no_delete')",[],|r|r.get::<_,bool>(0))?)
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Item>> {
    let mut q=c.prepare("SELECT id,kind,source_id,source_revision,due,title,recorded,read,dismissed FROM local_deadline_inbox WHERE bot_id=?1 AND (dismissed=0 OR id IN(SELECT id FROM local_deadline_inbox WHERE bot_id=?1 AND dismissed=1 ORDER BY id DESC LIMIT 200)) ORDER BY id DESC LIMIT 401")?;
    let v = q
        .query_map([bot], |r| {
            let i = Item {
                id: r.get(0)?,
                bot,
                kind: r.get(1)?,
                source: r.get(2)?,
                revision: r.get(3)?,
                due: r.get(4)?,
                title: r.get(5)?,
                recorded: r.get(6)?,
                read: r.get(7)?,
                dismissed: r.get(8)?,
            };
            if i.id <= 0
                || i.source <= 0
                || i.revision <= 0
                || i.due < 0
                || i.recorded < i.due
                || i.title.is_empty()
                || i.title.len() > 240
                || i.title.chars().any(char::is_control)
            {
                return Err(invalid());
            }
            Ok(i)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if v.len() > 400 || v.iter().filter(|i| !i.dismissed).count() > 200 {
        return Err(invalid());
    }
    Ok(v)
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Due {
    kind: &'static str,
    id: i64,
    revision: i64,
    due: i64,
    title: String,
}
fn candidates(c: &Connection, bot: i64, now: i64) -> rusqlite::Result<Vec<Due>> {
    if now < 0 {
        return Err(invalid());
    }
    let projects = crate::project_store::list(c, bot)?;
    let mut q=c.prepare("SELECT kind,source_id,source_revision,due FROM local_deadline_inbox WHERE bot_id=? ORDER BY id LIMIT 4097")?;
    let existing = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()?;
    if existing.len() > 4096 {
        return Err(invalid());
    }
    let mut out = Vec::new();
    let mut push = |kind: &'static str, id, revision, due: Option<i64>, title: &str| {
        if let Some(due) = due.filter(|d| *d <= now)
            && !existing.contains(&(kind.to_owned(), id, revision, due))
        {
            out.push(Due {
                kind,
                id,
                revision,
                due,
                title: title.into(),
            });
        }
    };
    for p in projects
        .iter()
        .filter(|p| p.record.state == crate::project_record::ProjectState::Active)
    {
        let r = &p.record;
        push("project", r.key.id, r.key.revision, r.due, &r.title);
        for m in p.milestones.iter().filter(|m| m.completed_at.is_none()) {
            push("milestone", m.key.id, m.key.revision, m.due, &m.title);
        }
        for m in p
            .commitments
            .iter()
            .filter(|m| m.state == crate::commitment_record::CommitmentState::Open)
        {
            push("commitment", m.key.id, m.key.revision, m.due, &m.statement);
        }
    }
    out.sort_by_key(|d| (d.due, d.kind, d.id));
    Ok(out)
}
pub fn has_due(c: &Connection, bot: i64, now: i64) -> rusqlite::Result<bool> {
    Ok(!candidates(c, bot, now)?.is_empty())
}
fn remaining(c: &Connection, bot: i64) -> rusqlite::Result<usize> {
    let (total, active): (usize, usize) = c.query_row(
        "SELECT count(*),coalesce(sum(dismissed=0),0) FROM local_deadline_inbox WHERE bot_id=?",
        [bot],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let global: usize = c.query_row("SELECT count(*) FROM local_deadline_inbox", [], |r| {
        r.get(0)
    })?;
    Ok(200usize
        .saturating_sub(active)
        .min(4096usize.saturating_sub(total))
        .min(65536usize.saturating_sub(global)))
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
pub fn scan(tx: &Transaction<'_>, bot: i64, chat: i64, now: i64) -> rusqlite::Result<usize> {
    scope(tx, bot, chat)?;
    let due = candidates(tx, bot, now)?;
    if due.len() > remaining(tx, bot)? {
        return Err(invalid());
    }
    for d in &due {
        tx.execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(?,?,?,?,?,?,?)",params![bot,d.kind,d.id,d.revision,d.due,d.title,now])?;
    }
    Ok(due.len())
}
/// Explicitly enabled, durable local deadline monitoring. No external
/// notification channel, provider access or run dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub bot: i64,
    pub chat: i64,
    pub revision: i64,
    pub enabled: bool,
    pub next_due: i64,
    pub last_scan: Option<i64>,
    pub at_capacity: bool,
}
pub fn migrate_monitor(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS deadline_monitor_policies(bot_id INTEGER PRIMARY KEY,chat_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),enabled INTEGER NOT NULL CHECK(enabled IN(0,1)),next_due INTEGER NOT NULL CHECK(next_due>=0),last_scan INTEGER,at_capacity INTEGER NOT NULL DEFAULT 0 CHECK(at_capacity IN(0,1)));")
}
pub fn monitor(c: &Connection, bot: i64) -> rusqlite::Result<Option<Monitor>> {
    use rusqlite::OptionalExtension;
    c.query_row("SELECT chat_id,revision,enabled,next_due,last_scan,at_capacity FROM deadline_monitor_policies WHERE bot_id=?",[bot],|r|{
        let m=Monitor{bot,chat:r.get(0)?,revision:r.get(1)?,enabled:r.get(2)?,next_due:r.get(3)?,last_scan:r.get(4)?,at_capacity:r.get(5)?};
        if m.bot<0||m.chat<0||m.revision<=0||m.next_due<0||m.last_scan.is_some_and(|v|v<0||v>m.next_due){return Err(invalid());}
        Ok(m)
    }).optional()
}
pub fn set_monitor(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<Monitor>,
    enabled: bool,
    now: i64,
) -> rusqlite::Result<()> {
    if now < 0
        || monitor(tx, bot)? != expected
        || !crate::runs::owner_exists(tx, bot, chat)?
        || expected.is_some_and(|m| m.enabled == enabled)
        || (!enabled && expected.is_none())
    {
        return Err(invalid());
    }
    if enabled {
        scope(tx, bot, chat)?;
        if remaining(tx, bot)? == 0 {
            return Err(invalid());
        }
    }
    let rev = expected
        .map_or(Some(1), |m| m.revision.checked_add(1))
        .ok_or_else(invalid)?;
    tx.execute("INSERT INTO deadline_monitor_policies(bot_id,chat_id,revision,enabled,next_due,last_scan,at_capacity) VALUES(?,?,?,?,?,NULL,0) ON CONFLICT(bot_id) DO UPDATE SET chat_id=excluded.chat_id,revision=excluded.revision,enabled=excluded.enabled,next_due=excluded.next_due,last_scan=NULL,at_capacity=0",params![bot,chat,rev,enabled,now])?;
    Ok(())
}
pub fn tick_monitor(tx: &Transaction<'_>, now: i64) -> rusqlite::Result<bool> {
    use rusqlite::OptionalExtension;
    if now < 0 || crate::dispatch_pause::get(tx)?.paused {
        return Ok(false);
    }
    let bot:Option<i64>=tx.query_row("SELECT bot_id FROM deadline_monitor_policies WHERE enabled=1 AND next_due<=? ORDER BY next_due,bot_id LIMIT 1",[now],|r|r.get(0)).optional()?;
    let Some(bot) = bot else {
        return Ok(false);
    };
    let m = monitor(tx, bot)?.ok_or_else(invalid)?;
    let owned = crate::runs::owner_exists(tx, bot, m.chat)?
        && !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [m.chat],
            |r| r.get::<_, bool>(0),
        )?;
    let due = if owned {
        candidates(tx, bot, now)?
    } else {
        Vec::new()
    };
    let remaining = remaining(tx, bot)?;
    for d in due.iter().take(remaining) {
        tx.execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(?,?,?,?,?,?,?)",params![bot,d.kind,d.id,d.revision,d.due,d.title,now])?;
    }
    let full = due.len() >= remaining;
    tx.execute("UPDATE deadline_monitor_policies SET enabled=?,next_due=?,last_scan=?,at_capacity=? WHERE bot_id=? AND revision=?",params![owned&&!full,now.checked_add(60).ok_or_else(invalid)?,now,full,bot,m.revision])?;
    Ok(true)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub item: i64,
    pub bot: i64,
    pub chat: i64,
    pub kind: String,
    pub source: i64,
    pub revision: i64,
    pub due: i64,
    pub recorded: i64,
    pub title_digest: String,
    pub before_read: bool,
    pub action: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub item: Item,
    pub evidence: Evidence,
    pub nonce: String,
    issued: u64,
    expires: u64,
}
fn exact(
    c: &Connection,
    bot: i64,
    chat: i64,
    item: &Item,
    dismiss: bool,
) -> rusqlite::Result<Evidence> {
    scope(c, bot, chat)?;
    if item.bot != bot || item.dismissed || (!dismiss && item.read) || !list(c, bot)?.contains(item)
    {
        return Err(invalid());
    }
    Ok(Evidence {
        item: item.id,
        bot,
        chat,
        kind: item.kind.clone(),
        source: item.source,
        revision: item.revision,
        due: item.due,
        recorded: item.recorded,
        title_digest: crate::library::digest(item.title.as_bytes()),
        before_read: item.read,
        action: if dismiss { "dismiss" } else { "read" }.into(),
    })
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    item: &Item,
    dismiss: bool,
    now: u64,
) -> rusqlite::Result<Review> {
    Ok(Review {
        item: item.clone(),
        evidence: exact(c, bot, chat, item, dismiss)?,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: now,
        expires: now.checked_add(300).ok_or_else(invalid)?,
    })
}
pub fn confirm(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &Review,
    nonce: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if nonce != r.nonce
        || now < r.issued
        || now >= r.expires
        || r.expires - r.issued != 300
        || exact(tx, bot, chat, &r.item, r.evidence.action == "dismiss")? != r.evidence
    {
        return Err(invalid());
    }
    let raw = serde_json::to_string(&r.evidence).map_err(|_| invalid())?;
    tx.execute_batch("SAVEPOINT deadline_reviewed_change")?;
    let result = (|| {
        if tx.execute("UPDATE local_deadline_inbox SET read=1,dismissed=? WHERE id=? AND bot_id=? AND read=? AND dismissed=0",params![r.evidence.action=="dismiss",r.item.id,bot,r.item.read])?!=1{return Err(invalid());}
        tx.execute(
            "INSERT INTO deadline_inbox_transitions VALUES(?,?,?,?,?,?,?,?)",
            params![
                r.item.id,
                bot,
                chat,
                r.evidence.action,
                nonce,
                now,
                raw,
                crate::library::digest(raw.as_bytes())
            ],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE deadline_reviewed_change"),
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO deadline_reviewed_change; RELEASE deadline_reviewed_change",
            )?;
            Err(e)
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transition {
    pub evidence: Evidence,
    pub at: u64,
    pub digest: String,
}
pub fn history(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<Vec<Transition>> {
    scope(c, bot, chat)?;
    let mut q=c.prepare("SELECT t.item_id,t.chat_id,t.action,t.recorded,t.evidence,t.digest,i.kind,i.source_id,i.source_revision,i.due,i.recorded,i.title,i.read,i.dismissed FROM deadline_inbox_transitions t JOIN local_deadline_inbox i ON i.id=t.item_id AND i.bot_id=t.bot_id WHERE t.bot_id=? ORDER BY t.recorded DESC,t.item_id DESC,t.action LIMIT 201")?;
    let mut rows = q.query([bot])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        if out.len() == 200 {
            break;
        }
        let raw: String = r.get(4)?;
        let digest: String = r.get(5)?;
        let at: u64 = r.get(3)?;
        let e: Evidence = serde_json::from_str(&raw).map_err(|_| invalid())?;
        let title: String = r.get(11)?;
        if raw.len() > 4096
            || crate::library::digest(raw.as_bytes()) != digest
            || e.item != r.get::<_, i64>(0)?
            || e.bot != bot
            || e.chat != r.get::<_, i64>(1)?
            || e.action != r.get::<_, String>(2)?
            || e.kind != r.get::<_, String>(6)?
            || e.source != r.get::<_, i64>(7)?
            || e.revision != r.get::<_, i64>(8)?
            || e.due != r.get::<_, i64>(9)?
            || e.recorded != r.get::<_, i64>(10)?
            || e.title_digest != crate::library::digest(title.as_bytes())
            || !r.get::<_, bool>(12)?
            || (e.action == "dismiss" && !r.get::<_, bool>(13)?)
        {
            return Err(invalid());
        }
        out.push(Transition {
            evidence: e,
            at,
            digest,
        });
    }
    Ok(out)
}
#[cfg(test)]
pub fn change(tx: &Transaction<'_>, bot: i64, item: &Item, dismiss: bool) -> rusqlite::Result<()> {
    let chat:i64=tx.query_row("SELECT id FROM chats WHERE bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id) ORDER BY id LIMIT 1",[bot],|r|r.get(0))?;
    let r = preview(tx, bot, chat, item, dismiss, crate::runs::unix_now())?;
    confirm(tx, bot, chat, &r, &r.nonce, crate::runs::unix_now())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_deadline_capacity_recovery_retains_occurrences_and_desktop_rows() {
        use crate::{
            app::State,
            project_record::{ProjectEdit, ProjectState},
            storage::Store,
        };
        let p = std::env::temp_dir().join(format!(
            "tara-deadline-life-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&p).unwrap()).unwrap();
        let chat = state.current().id;
        let mut st = state.store.unwrap();
        st.save_project(
            0,
            chat,
            None,
            ProjectEdit {
                title: "Synthetic project".into(),
                objective: "test".into(),
                state: ProjectState::Active,
                due: Some(100),
            },
            10,
        )
        .unwrap();
        st.intelligence_write(|tx|{for i in 1000..1200{tx.execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(0,'project',?,1,99,'Fixture deadline',100)",[i])?;}Ok(())}).unwrap();
        assert!(st.scan_deadlines(0, chat, 100).is_err());
        assert_eq!(remaining(st.connection(), 0).unwrap(), 0);
        let item = st.deadline_inbox(0).unwrap().remove(0);
        st.connection()
            .execute(
                "INSERT INTO desktop_deadline_deliveries VALUES(?,0,1,1,'unknown',100)",
                [item.id],
            )
            .unwrap();
        let review = preview(st.connection(), 0, chat, &item, true, 1000).unwrap();
        for (owner, scope, nonce, at) in [
            (1, chat, review.nonce.as_str(), 1001),
            (0, chat + 1, review.nonce.as_str(), 1001),
            (0, chat, "wrong", 1001),
            (0, chat, review.nonce.as_str(), 1300),
        ] {
            assert!(
                st.intelligence_write(|tx| confirm(tx, owner, scope, &review, nonce, at))
                    .is_err()
            );
        }
        st.intelligence_write(|tx| confirm(tx, 0, chat, &review, &review.nonce, 1001))
            .unwrap();
        assert_eq!(remaining(st.connection(), 0).unwrap(), 1);
        assert_eq!(st.scan_deadlines(0, chat, 100).unwrap(), 1);
        assert_eq!(st.scan_deadlines(0, chat, 100).unwrap(), 0);
        assert!(
            st.intelligence_write(|tx| confirm(tx, 0, chat, &review, &review.nonce, 1002))
                .is_err()
        );
        assert_eq!(
            st.connection()
                .query_row(
                    "SELECT count(*) FROM desktop_deadline_deliveries WHERE item_id=?",
                    [item.id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        assert!(
            st.connection()
                .execute("DELETE FROM local_deadline_inbox WHERE id=?", [item.id])
                .is_err()
        );
        let receipts = history(st.connection(), 0, chat).unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].evidence.action, "dismiss");
        drop(st);
        let state = State::from_store(Store::open(&p).unwrap()).unwrap();
        let mut st = state.store.unwrap();
        assert_eq!(history(st.connection(), 0, chat).unwrap(), receipts);
        assert_eq!(st.scan_deadlines(0, chat, 120).unwrap(), 0);
        drop(st);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn reviewed_deadline_read_and_dismiss_atomic_and_no_title_in_receipt() {
        use crate::{app::State, storage::Store};
        let p = std::env::temp_dir().join(format!(
            "tara-deadline-receipt-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&p).unwrap()).unwrap();
        let chat = state.current().id;
        let mut st = state.store.unwrap();
        st.connection().execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(0,'project',1,1,99,'Private fixture title',100)",[]).unwrap();
        let item = st.deadline_inbox(0).unwrap().remove(0);
        let r = preview(st.connection(), 0, chat, &item, false, 1000).unwrap();
        st.connection().execute_batch("CREATE TRIGGER deadline_fixture_failure BEFORE INSERT ON deadline_inbox_transitions BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        st.intelligence_write(|tx| {
            assert!(confirm(tx, 0, chat, &r, &r.nonce, 1001).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(st.deadline_inbox(0).unwrap(), [item.clone()]);
        st.connection()
            .execute_batch("DROP TRIGGER deadline_fixture_failure")
            .unwrap();
        st.intelligence_write(|tx| confirm(tx, 0, chat, &r, &r.nonce, 1001))
            .unwrap();
        assert!(preview(st.connection(), 0, chat, &item, true, 1002).is_err());
        let item = st.deadline_inbox(0).unwrap().remove(0);
        let r = preview(st.connection(), 0, chat, &item, true, 1002).unwrap();
        st.intelligence_write(|tx| confirm(tx, 0, chat, &r, &r.nonce, 1003))
            .unwrap();
        let rows = history(st.connection(), 0, chat).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].evidence.before_read);
        let raw: String = st
            .connection()
            .query_row(
                "SELECT evidence FROM deadline_inbox_transitions WHERE action='dismiss'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!raw.contains("Private fixture title"));
        assert!(
            st.connection()
                .execute("UPDATE deadline_inbox_transitions SET digest='bad'", [])
                .is_err()
        );
        drop(st);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn persistent_monitor_survives_restart_and_respects_pause_without_dispatch() {
        use crate::{
            app::State,
            project_record::{ProjectEdit, ProjectState},
            storage::Store,
        };
        let path = std::env::temp_dir().join(format!(
            "tara-monitor-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        store
            .save_project(
                0,
                chat,
                None,
                ProjectEdit {
                    title: "Synthetic due",
                    objective: "Monitor test",
                    state: ProjectState::Active,
                    due: Some(100),
                },
                10,
            )
            .unwrap();
        store
            .intelligence_write(|tx| super::set_monitor(tx, 0, chat, None, true, 100))
            .unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, true).unwrap();
        assert!(
            !store
                .intelligence_write(|tx| super::tick_monitor(tx, 100))
                .unwrap()
        );
        drop(store);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, false).unwrap();
        assert!(
            store
                .intelligence_write(|tx| super::tick_monitor(tx, 100))
                .unwrap()
        );
        assert_eq!(store.deadline_inbox(0).unwrap().len(), 1);
        assert!(
            !store
                .intelligence_write(|tx| super::tick_monitor(tx, 100))
                .unwrap()
        );
        assert!(
            store
                .intelligence_write(|tx| super::tick_monitor(tx, 160))
                .unwrap()
        );
        assert_eq!(store.deadline_inbox(0).unwrap().len(), 1);
        assert!(store.deadline_inbox(1).unwrap().is_empty());
        assert!(store.runs().unwrap().is_empty());
        let m = super::monitor(store.connection(), 0).unwrap();
        store
            .intelligence_write(|tx| super::set_monitor(tx, 0, chat, m, false, 160))
            .unwrap();
        assert!(
            !store
                .intelligence_write(|tx| super::tick_monitor(tx, 220))
                .unwrap()
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn local_deadlines_are_deduplicated_scoped_and_not_replayed_after_dismissal() {
        use crate::{
            app::State,
            goal_tracking::ItemKind,
            project_record::{ProjectEdit, ProjectState},
            storage::Store,
        };
        let path = std::env::temp_dir().join(format!(
            "tara-deadline-inbox-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        store
            .save_project(
                0,
                chat,
                None,
                ProjectEdit {
                    title: "Synthetic",
                    objective: "Test deadline",
                    state: ProjectState::Active,
                    due: Some(100),
                },
                10,
            )
            .unwrap();
        let p = store.projects(0).unwrap().remove(0).record;
        store
            .add_project_item(0, chat, &p, ItemKind::Milestone, "Milestone", Some(110), 11)
            .unwrap();
        assert_eq!(store.scan_deadlines(0, chat, 99).unwrap(), 0);
        assert_eq!(store.scan_deadlines(0, chat, 100).unwrap(), 1);
        assert_eq!(store.scan_deadlines(0, chat, 100).unwrap(), 0);
        let item = store.deadline_inbox(0).unwrap().remove(0);
        assert!(store.change_deadline(1, &item, false).is_err());
        store.change_deadline(0, &item, false).unwrap();
        assert!(store.change_deadline(0, &item, true).is_err());
        let item = store.deadline_inbox(0).unwrap().remove(0);
        store.change_deadline(0, &item, true).unwrap();
        assert_eq!(store.scan_deadlines(0, chat, 110).unwrap(), 1);
        assert!(store.deadline_inbox(1).unwrap().is_empty());
        drop(store);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        assert_eq!(store.scan_deadlines(0, chat, 120).unwrap(), 0);
        let rows = store.deadline_inbox(0).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[1].dismissed);
        assert!(!rows[0].read);
        assert!(store.runs().unwrap().is_empty());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
