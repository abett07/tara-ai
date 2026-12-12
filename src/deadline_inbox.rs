//! Local deadline snapshots. No OS notifications or external delivery.
use rusqlite::{Connection, Transaction, params};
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
      UNIQUE(bot_id,kind,source_id,source_revision,due));")
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Item>> {
    let mut q=c.prepare("SELECT id,kind,source_id,source_revision,due,title,recorded,read,dismissed FROM local_deadline_inbox WHERE bot_id=? ORDER BY id DESC LIMIT 201")?;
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
    if v.len() > 200 {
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
    let existing = list(c, bot)?;
    let mut out = Vec::new();
    let mut push = |kind, id, revision, due: Option<i64>, title: &str| {
        if let Some(due) = due.filter(|d| *d <= now)
            && !existing
                .iter()
                .any(|i| i.kind == kind && i.source == id && i.revision == revision && i.due == due)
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
pub fn scan(tx: &Transaction<'_>, bot: i64, chat: i64, now: i64) -> rusqlite::Result<usize> {
    if !crate::runs::owner_exists(tx, bot, chat)? {
        return Err(invalid());
    }
    let due = candidates(tx, bot, now)?;
    let count = list(tx, bot)?.len();
    if due.len() > 200 - count {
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
    let owned = crate::runs::owner_exists(tx, bot, m.chat)?;
    let count = list(tx, bot)?.len();
    let due = if owned {
        candidates(tx, bot, now)?
    } else {
        Vec::new()
    };
    let remaining = 200usize.saturating_sub(count);
    for d in due.iter().take(remaining) {
        tx.execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(?,?,?,?,?,?,?)",params![bot,d.kind,d.id,d.revision,d.due,d.title,now])?;
    }
    let full = count + due.len() >= 200;
    tx.execute("UPDATE deadline_monitor_policies SET enabled=?,next_due=?,last_scan=?,at_capacity=? WHERE bot_id=? AND revision=?",params![owned&&!full,now.checked_add(60).ok_or_else(invalid)?,now,full,bot,m.revision])?;
    Ok(true)
}
pub fn change(
    tx: &Transaction<'_>,
    bot: i64,
    expected: &Item,
    dismiss: bool,
) -> rusqlite::Result<()> {
    if expected.bot != bot
        || expected.dismissed
        || !list(tx, bot)?.contains(expected)
        || (!dismiss && expected.read)
    {
        return Err(invalid());
    }
    if tx.execute(
        "UPDATE local_deadline_inbox SET read=1,dismissed=? WHERE id=? AND bot_id=?",
        params![dismiss, expected.id, bot],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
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
