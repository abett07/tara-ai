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
