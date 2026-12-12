//! Durable one-shot and periodic proposal schedules. A clock never grants execution authority.
use crate::runs::{self, Operation};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub due: u64,
    pub interval: Option<u64>,
    pub operation: Operation,
    pub payload: String,
    pub status: String,
    pub run: Option<i64>,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS scheduled_proposals(
        id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,
        due INTEGER NOT NULL,interval_secs INTEGER CHECK(interval_secs>=60),operation TEXT NOT NULL CHECK(operation IN ('draft_note','draft_checklist','reason')),
        payload TEXT NOT NULL,status TEXT NOT NULL CHECK(status IN ('pending','proposed','cancelled','paused','failed')),
        run_id INTEGER UNIQUE REFERENCES agent_runs(id),
        CHECK(status!='proposed' OR run_id IS NOT NULL)
    );
    CREATE TABLE IF NOT EXISTS scheduled_occurrences(
        schedule_id INTEGER NOT NULL REFERENCES scheduled_proposals(id), due INTEGER NOT NULL,
        run_id INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id), PRIMARY KEY(schedule_id,due)
    );")
}
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn parse(raw: &str) -> rusqlite::Result<(u64, Operation, &str)> {
    let (delay, rest) = raw.split_once(' ').ok_or_else(invalid)?;
    let delay: u64 = delay.parse().map_err(|_| invalid())?;
    if !(1..=31_536_000).contains(&delay) {
        return Err(invalid());
    }
    let (op, payload) = rest.split_once(':').ok_or_else(invalid)?;
    let op = match op.trim() {
        "note" => Operation::DraftNote,
        "checklist" => Operation::DraftChecklist,
        "reason" => Operation::Reason,
        _ => return Err(invalid()),
    };
    let payload = payload.trim();
    if !op.valid_payload(payload) {
        return Err(invalid());
    }
    Ok((delay, op, payload))
}
pub fn create(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    raw: &str,
    now: u64,
    recurring: bool,
) -> rusqlite::Result<()> {
    let (delay, op, payload) = parse(raw)?;
    if recurring && delay < 60 {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM scheduled_proposals WHERE bot_id=? AND status IN ('pending','paused')",
        [bot],
        |r| r.get(0),
    )?;
    if count >= 100 || !runs::owner_exists(tx, bot, chat)? {
        return Err(invalid());
    }
    let due = now.checked_add(delay).ok_or_else(invalid)?;
    tx.execute("INSERT INTO scheduled_proposals(bot_id,chat_id,due,interval_secs,operation,payload,status) VALUES(?,?,?,?,?,?,'pending')",params![bot,chat,due,recurring.then_some(delay),op.key(),payload])?;
    Ok(())
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Schedule> {
    Ok(Schedule {
        id: r.get(0)?,
        bot: r.get(1)?,
        chat: r.get(2)?,
        due: r.get(3)?,
        operation: Operation::parse(&r.get::<_, String>(4)?)?,
        payload: r.get(5)?,
        status: r.get(6)?,
        run: r.get(7)?,
        interval: r.get(8)?,
    })
}
pub fn list(c: &Connection) -> rusqlite::Result<Vec<Schedule>> {
    let mut q=c.prepare("SELECT id,bot_id,chat_id,due,operation,payload,status,run_id,interval_secs FROM scheduled_proposals ORDER BY id DESC")?;
    q.query_map([], row)?.collect()
}
pub fn cancel(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<()> {
    if tx.execute("UPDATE scheduled_proposals SET status='cancelled' WHERE id=? AND bot_id=? AND status IN ('pending','paused')",params![id,bot])?!=1{return Err(invalid());}
    Ok(())
}
pub fn pause(
    tx: &Transaction<'_>,
    bot: i64,
    id: i64,
    pause: bool,
    now: u64,
) -> rusqlite::Result<()> {
    let changed = if pause {
        tx.execute("UPDATE scheduled_proposals SET status='paused' WHERE id=? AND bot_id=? AND status='pending'",params![id,bot])?
    } else {
        // Resuming a periodic schedule starts a fresh interval. A one-shot
        // schedule preserves its original due time and can fire on next poll.
        tx.execute("UPDATE scheduled_proposals SET status='pending',due=CASE WHEN interval_secs IS NULL THEN due ELSE ?+interval_secs END WHERE id=? AND bot_id=? AND status='paused'",params![now,id,bot])?
    };
    if changed != 1 {
        return Err(invalid());
    }
    Ok(())
}
pub fn cancel_orphans(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute("UPDATE scheduled_proposals AS s SET status='cancelled' WHERE status IN ('pending','paused') AND NOT EXISTS(SELECT 1 FROM chats c JOIN bots b ON b.id=c.bot_id WHERE c.id=s.chat_id AND c.bot_id=s.bot_id)",[])?;
    Ok(())
}
pub fn tick(c: &mut Connection, now: u64) -> rusqlite::Result<bool> {
    // Steady-state reads do not take a writer slot. Due selection is repeated
    // under an immediate transaction so two app instances cannot double-fire.
    let due: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduled_proposals WHERE status='pending' AND due<=?)",
        [now],
        |r| r.get(0),
    )?;
    if !due {
        return Ok(false);
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let schedule=tx.query_row("SELECT id,bot_id,chat_id,due,operation,payload,status,run_id,interval_secs FROM scheduled_proposals WHERE status='pending' AND due<=? ORDER BY due,id LIMIT 1",[now],row).optional()?;
    let Some(s) = schedule else {
        tx.commit()?;
        return Ok(false);
    };
    if !runs::owner_exists(&tx, s.bot, s.chat)? {
        cancel(&tx, s.bot, s.id)?;
    } else {
        let next = s.interval.map(|interval| {
            // Coalesce missed intervals; no burst or duplicated review prompts.
            let skipped = now.saturating_sub(s.due) / interval;
            s.due
                .saturating_add(skipped.saturating_add(1).saturating_mul(interval))
        });
        let outstanding: bool = if let Some(run) = s.run {
            tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_runs WHERE id=? AND status IN ('awaiting','approved','running'))",[run],|r|r.get(0))?
        } else {
            false
        };
        if outstanding && let Some(next) = next {
            tx.execute(
                "UPDATE scheduled_proposals SET due=? WHERE id=?",
                params![next, s.id],
            )?;
        } else {
            tx.execute_batch("SAVEPOINT schedule_proposal")?;
            match runs::insert_proposal(&tx, s.bot, s.chat, s.operation, &s.payload, None) {
                Ok(run) => {
                    tx.execute_batch("RELEASE schedule_proposal")?;
                    tx.execute(
                        "INSERT INTO scheduled_occurrences(schedule_id,due,run_id) VALUES(?,?,?)",
                        params![s.id, s.due, run.id],
                    )?;
                    if let Some(next) = next {
                        tx.execute("UPDATE scheduled_proposals SET due=?,run_id=? WHERE id=? AND status='pending'",params![next,run.id,s.id])?;
                    } else {
                        tx.execute("UPDATE scheduled_proposals SET status='proposed',run_id=? WHERE id=? AND status='pending'",params![run.id,s.id])?;
                    }
                }
                Err(rusqlite::Error::InvalidQuery) => {
                    tx.execute_batch("ROLLBACK TO schedule_proposal; RELEASE schedule_proposal;")?;
                    tx.execute(
                        "UPDATE scheduled_proposals SET status='failed' WHERE id=?",
                        [s.id],
                    )?;
                }
                Err(e) => return Err(e),
            }
        }
    }
    tx.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, storage::Store};
    #[test]
    fn recurring_pause_resume_coalescing_and_one_shot_are_durable() {
        let path =
            std::env::temp_dir().join(format!("tara-scheduler-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        let mut c = Connection::open(&path).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        let tx = c.transaction().unwrap();
        assert!(create(&tx, 0, chat, "59 note: invalid", 1000, true).is_err());
        assert!(create(&tx, 0, chat, "60 mcp-call: {}", 1000, false).is_err());
        create(&tx, 0, chat, "60 note: recurring fixture", 1000, true).unwrap();
        create(&tx, 0, chat, "5 checklist: one; two", 1000, false).unwrap();
        tx.commit().unwrap();
        assert!(!tick(&mut c, 1004).unwrap());
        assert!(tick(&mut c, 1005).unwrap());
        assert!(tick(&mut c, 1400).unwrap());
        let all = list(&c).unwrap();
        let recurring = all.iter().find(|s| s.interval.is_some()).unwrap();
        assert_eq!(recurring.due, 1420);
        let run = recurring.run.unwrap();
        assert!(tick(&mut c, 1420).unwrap());
        assert_eq!(
            list(&c)
                .unwrap()
                .iter()
                .find(|s| s.id == recurring.id)
                .unwrap()
                .run,
            Some(run)
        );
        let tx = c.transaction().unwrap();
        assert!(pause(&tx, 99, recurring.id, true, 1421).is_err());
        pause(&tx, 0, recurring.id, true, 1421).unwrap();
        tx.commit().unwrap();
        assert!(!tick(&mut c, 2000).unwrap());
        let tx = c.transaction().unwrap();
        pause(&tx, 0, recurring.id, false, 2000).unwrap();
        tx.commit().unwrap();
        let old = list(&c)
            .unwrap()
            .iter()
            .find(|s| s.id == recurring.id)
            .unwrap()
            .clone();
        assert_eq!(old.due, 2060);
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        assert!(!tick(&mut c, 2059).unwrap());
        assert!(tick(&mut c, 2060).unwrap());
        assert_eq!(
            c.query_row("SELECT count(*) FROM agent_runs", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        let tx = c.transaction().unwrap();
        cancel(&tx, 0, recurring.id).unwrap();
        tx.commit().unwrap();
        assert!(!tick(&mut c, 9999).unwrap());
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn competing_workers_create_exactly_one_due_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-scheduler-race-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        create(&tx, 0, chat, "1 note: race fixture", 1, false).unwrap();
        tx.commit().unwrap();
        drop(c);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let threads: Vec<_> = (0..2)
            .map(|_| {
                let p = path.clone();
                let b = barrier.clone();
                std::thread::spawn(move || {
                    let mut c = Connection::open(p).unwrap();
                    c.busy_timeout(std::time::Duration::from_secs(2)).unwrap();
                    b.wait();
                    tick(&mut c, 2).unwrap()
                })
            })
            .collect();
        let changed = threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|v| *v)
            .count();
        assert_eq!(changed, 1);
        let c = Connection::open(&path).unwrap();
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM agent_runs WHERE status='awaiting'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM scheduled_occurrences", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
}
