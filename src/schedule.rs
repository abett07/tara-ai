//! Durable one-shot and periodic proposal schedules. A clock never grants execution authority.
use crate::runs::{self, Operation};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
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
impl Schedule {
    pub fn timing_label(&self, now: u64) -> String {
        let timing = match self.status.as_str() {
            "pending" => format!(
                "due in {} seconds · requires fresh approval",
                self.due.saturating_sub(now)
            ),
            "paused" => "Paused · no future occurrence until resumed".into(),
            "cancelled" => "Cancelled · no future occurrences".into(),
            "failed" => "Failed · no future occurrences".into(),
            "proposed" => "One-time proposal created · no future occurrences".into(),
            _ => "Unavailable".into(),
        };
        format!("{} · {timing}", self.operation.label())
    }
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    crate::dispatch_pause::migrate(tx)?;
    crate::calendar_plan::migrate(tx)?;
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
    );
    CREATE TABLE IF NOT EXISTS schedule_quarantine(
        schedule_id INTEGER PRIMARY KEY REFERENCES scheduled_proposals(id),
        reason TEXT NOT NULL, recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    );")?;
    crate::zoned_calendar::migrate(tx)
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
/// An inert, owned proposal description; previewing never creates a run or approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchedulePreview {
    pub due: u64,
    pub interval: Option<u64>,
    pub operation: Operation,
    pub payload: String,
}

/// Validate the existing seconds + operation grammar without storage or execution.
pub fn preview(raw: &str, now: u64, recurring: bool) -> rusqlite::Result<SchedulePreview> {
    let (delay, operation, payload) = parse(raw)?;
    if recurring && delay < 60 {
        return Err(invalid());
    }
    let due = now
        .checked_add(delay)
        .filter(|d| *d > now && *d <= MAX_TIMESTAMP)
        .ok_or_else(invalid)?;
    Ok(SchedulePreview {
        due,
        interval: recurring.then_some(delay),
        operation,
        payload: payload.to_owned(),
    })
}

pub fn create(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    raw: &str,
    now: u64,
    recurring: bool,
) -> rusqlite::Result<()> {
    let proposed = preview(raw, now, recurring)?;
    if !runs::owner_exists(tx, bot, chat)? {
        return Err(invalid());
    }
    // Apply the same decoding and quarantine rules as the worker. Neither a
    // retained forensic row nor a malformed row awaiting quarantine occupies
    // a healthy schedule slot. All checks and insertion share this transaction.
    let mut count = 0;
    for schedule in scan(tx, true)?.valid.into_iter().filter(|s| s.bot == bot) {
        if runs::owner_exists(tx, schedule.bot, schedule.chat)? {
            count += 1;
            if count >= 100 {
                return Err(invalid());
            }
        }
    }
    tx.execute("INSERT INTO scheduled_proposals(bot_id,chat_id,due,interval_secs,operation,payload,status) VALUES(?,?,?,?,?,?,'pending')",params![bot,chat,proposed.due,proposed.interval,proposed.operation.key(),proposed.payload])?;
    Ok(())
}
const MAX_TIMESTAMP: u64 = 253_402_300_799;
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Schedule> {
    let s = Schedule {
        id: r.get(0)?,
        bot: r.get(1)?,
        chat: r.get(2)?,
        due: r.get(3)?,
        operation: Operation::parse(&r.get::<_, String>(4)?)?,
        payload: r.get(5)?,
        status: r.get(6)?,
        run: r.get(7)?,
        interval: r.get(8)?,
    };
    if s.id <= 0
        || s.bot < 0
        || s.chat < 0
        || s.due == 0
        || s.due > MAX_TIMESTAMP
        || s.interval.is_some_and(|i| !(60..=31_536_000).contains(&i))
        || !matches!(
            s.operation,
            Operation::DraftNote | Operation::DraftChecklist | Operation::Reason
        )
        || !s.operation.valid_payload(&s.payload)
        || !matches!(
            s.status.as_str(),
            "pending" | "paused" | "cancelled" | "failed" | "proposed"
        )
        || s.run.is_some_and(|id| id <= 0)
        || (s.status == "proposed" && s.run.is_none())
    {
        return Err(invalid());
    }
    Ok(s)
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduleList {
    pub valid: Vec<Schedule>,
    pub unreadable: Vec<i64>,
    pub max_chat: i64,
}
fn scan(c: &Connection, active_only: bool) -> rusqlite::Result<ScheduleList> {
    let filter = if active_only {
        "WHERE s.status IN ('pending','paused') AND q.schedule_id IS NULL"
    } else {
        ""
    };
    let mut q=c.prepare(&format!("SELECT s.id,s.bot_id,s.chat_id,s.due,s.operation,s.payload,s.status,s.run_id,s.interval_secs,q.schedule_id FROM scheduled_proposals s LEFT JOIN schedule_quarantine q ON q.schedule_id=s.id {filter} ORDER BY s.id DESC"))?;
    let mut rows = q.query([])?;
    let mut report = ScheduleList::default();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        if let Ok(chat) = r.get::<_, i64>(2) {
            report.max_chat = report.max_chat.max(chat);
        }
        if r.get::<_, Option<i64>>(9)?.is_some() {
            report.unreadable.push(id);
            continue;
        }
        match row(r) {
            Ok(s) => report.valid.push(s),
            Err(
                rusqlite::Error::InvalidQuery
                | rusqlite::Error::InvalidColumnType(..)
                | rusqlite::Error::FromSqlConversionFailure(..)
                | rusqlite::Error::IntegralValueOutOfRange(..),
            ) => report.unreadable.push(id),
            Err(e) => return Err(e),
        }
    }
    Ok(report)
}
pub fn list(c: &Connection) -> rusqlite::Result<ScheduleList> {
    scan(c, false)
}
/// Read-only projection of the most recent committed occurrence links.
const HISTORY_LIMIT: usize = 32;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OccurrenceEvidence {
    pub due: u64,
    pub run: i64,
    pub operation: Operation,
    pub status: runs::Status,
    pub approval: &'static str,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub schedule: Schedule,
    pub viewing_chat: i64,
    pub inspected_at: u64,
    pub total: usize,
    pub occurrences: Vec<OccurrenceEvidence>,
    pub next: String,
}
pub fn inspect(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Schedule,
    now: u64,
) -> rusqlite::Result<Inspection> {
    if expected.bot != bot
        || !runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let current=c.query_row("SELECT id,bot_id,chat_id,due,operation,payload,status,run_id,interval_secs FROM scheduled_proposals WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM schedule_quarantine WHERE schedule_id=?)",params![expected.id,bot,expected.id],row)?;
    if current != *expected {
        return Err(invalid());
    }
    let total: usize = c.query_row(
        "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
        [current.id],
        |r| r.get(0),
    )?;
    let mut q=c.prepare("SELECT due,run_id FROM scheduled_occurrences WHERE schedule_id=? ORDER BY run_id DESC LIMIT ?")?;
    let links = q
        .query_map(params![current.id, HISTORY_LIMIT], |r| {
            Ok((r.get::<_, u64>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if links.len() != total.min(HISTORY_LIMIT) || links.first().map(|(_, id)| *id) != current.run {
        return Err(invalid());
    }
    let mut occurrences = Vec::with_capacity(links.len());
    for (due, id) in links {
        let r = runs::find(c, id)?.ok_or_else(invalid)?;
        if due == 0
            || due > MAX_TIMESTAMP
            || id <= 0
            || r.bot != bot
            || r.chat != current.chat
            || !matches!(
                r.operation,
                Operation::DraftNote | Operation::DraftChecklist | Operation::Reason
            )
            || !r.operation.valid_payload(&r.payload)
        {
            return Err(invalid());
        }
        let has_receipt: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_run_approvals WHERE run_id=?)",
            [id],
            |row| row.get(0),
        )?;
        let approval = if runs::approval_matches(c, &r)? {
            "Exact stored approval receipt"
        } else if has_receipt {
            "Stored approval receipt does not match"
        } else {
            "No approval receipt"
        };
        occurrences.push(OccurrenceEvidence {
            due,
            run: id,
            operation: r.operation,
            status: r.status,
            approval,
        });
    }
    let latest = occurrences.first();
    let next = if current.status != "pending" {
        match current.status.as_str() {
            "paused" => "Schedule paused",
            "cancelled" => "Schedule cancelled",
            "failed" => "Schedule failed",
            "proposed" => "One-time proposal already created",
            _ => "Schedule unavailable",
        }
        .into()
    } else if now == 0 || now > MAX_TIMESTAMP {
        "Clock unavailable or unsupported".into()
    } else if !runs::owner_exists(c, bot, current.chat)? {
        "Originating chat/agent unavailable".into()
    } else if crate::dispatch_pause::get(c)?.paused {
        "Workspace dispatch paused".into()
    } else {
        let rule = crate::zoned_calendar::rule(c, current.id);
        match rule {
            Err(rusqlite::Error::InvalidQuery) => {
                "Named recurrence unreadable; no eligibility asserted".into()
            }
            Err(e) => return Err(e),
            Ok(rule) => {
                let due = current.due;
                let recurring = current.interval.is_some() || rule.is_some();
                let invalid_rule = rule.as_ref().is_some_and(|r| {
                    current.interval.is_some()
                        || !r.next_after(due as i64 - 1).is_ok_and(|o| {
                            o.due as u64 == due
                                && crate::zoned_calendar::validate_identity(r, bot, current.id, &o)
                                    .is_ok()
                        })
                });
                let unresolved = if rule.is_some()
                    && latest.is_some_and(|r| r.status == runs::Status::OutcomeUnknown)
                {
                    !c.query_row("SELECT EXISTS(SELECT 1 FROM backend_worker_reconciliations WHERE run_id=?)",[current.run.unwrap()],|r|r.get::<_,bool>(0))?
                } else {
                    false
                };
                let outstanding = recurring
                    && latest.is_some_and(|r| {
                        matches!(
                            r.status,
                            runs::Status::AwaitingApproval
                                | runs::Status::Approved
                                | runs::Status::Running
                        )
                    });
                // The worker coalesces overdue intervals, never promises a tick.
                let time = if now < due {
                    format!("Next recorded due UTC epoch {due} (not yet due)")
                } else {
                    format!("Recorded due UTC epoch {due} reached")
                };
                if invalid_rule {
                    "Named recurrence identity invalid; no eligibility asserted".into()
                } else if unresolved {
                    format!("{time}; named recurrence held by unresolved prior unknown outcome")
                } else if outstanding {
                    format!(
                        "{time}; new proposal held while prior review/run remains outstanding; worker may coalesce"
                    )
                } else {
                    format!(
                        "{time}; {} fresh approval required",
                        if now < due {
                            "future proposal only;"
                        } else {
                            "eligible for proposal on worker tick;"
                        }
                    )
                }
            }
        }
    };
    Ok(Inspection {
        schedule: current,
        viewing_chat: chat,
        inspected_at: now,
        total,
        occurrences,
        next,
    })
}
impl crate::app::State {
    pub fn inspect_schedule_occurrences(&mut self, s: &Schedule) {
        self.schedule_inspection = None;
        if !self.live_allowed()
            || self.current().archived
            || self.active_bot_id() != s.bot
            || self.activity_tab != 1
        {
            return;
        }
        let result = (|| {
            let tx = self
                .store
                .as_ref()
                .ok_or_else(invalid)?
                .connection()
                .unchecked_transaction()?;
            let v = inspect(
                &tx,
                self.active_bot_id(),
                self.current().id,
                s,
                runs::unix_now(),
            )?;
            tx.commit()?;
            Ok::<_, rusqlite::Error>(v)
        })();
        match result{
            Ok(v)=>self.schedule_inspection=Some(v),
            Err(_)=>self.run_error=Some("Schedule or occurrence evidence unavailable, changed or incomplete. No history or next eligibility inferred.".into()),
        }
    }
}
/// Replace only future proposal fields using the complete reviewed snapshot.
/// Existing runs, approvals and occurrence history are never rewritten.
pub fn edit(
    tx: &Transaction<'_>,
    bot: i64,
    expected: &Schedule,
    raw: &str,
    now: u64,
    recurring: bool,
) -> rusqlite::Result<()> {
    let proposed = preview(raw, now, recurring)?;
    let current = tx.query_row(
        "SELECT id,bot_id,chat_id,due,operation,payload,status,run_id,interval_secs FROM scheduled_proposals WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM schedule_quarantine WHERE schedule_id=?)",
        params![expected.id, bot, expected.id],
        row,
    )?;
    if crate::zoned_calendar::rule(tx, current.id)?.is_some()
        || current != *expected
        || !matches!(current.status.as_str(), "pending" | "paused")
        || current.due <= now
        || !runs::owner_exists(tx, bot, current.chat)?
    {
        return Err(invalid());
    }
    let used: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduled_occurrences WHERE schedule_id=? AND due IN (?,?))",
        params![current.id, current.due, proposed.due],
        |r| r.get(0),
    )?;
    if used {
        return Err(invalid());
    }
    // SQLite serializes writers within this transaction; the full compare-and-set
    // also binds the write to every persisted field in the caller's snapshot.
    let changed = tx.execute(
        "UPDATE scheduled_proposals SET due=?,interval_secs=?,operation=?,payload=? WHERE id=? AND bot_id=? AND chat_id=? AND due=? AND interval_secs IS ? AND operation=? AND payload=? AND status=? AND run_id IS ?",
        params![proposed.due, proposed.interval, proposed.operation.key(), proposed.payload,
            expected.id, expected.bot, expected.chat, expected.due, expected.interval,
            expected.operation.key(), expected.payload, expected.status, expected.run],
    )?;
    if changed != 1 {
        return Err(invalid());
    }
    Ok(())
}
fn validate_mutation(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<()> {
    let s=tx.query_row("SELECT id,bot_id,chat_id,due,operation,payload,status,run_id,interval_secs FROM scheduled_proposals WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM schedule_quarantine WHERE schedule_id=?)",params![id,bot,id],row)?;
    if !matches!(s.status.as_str(), "pending" | "paused") {
        return Err(invalid());
    }
    Ok(())
}
pub fn cancel(tx: &Transaction<'_>, bot: i64, id: i64) -> rusqlite::Result<()> {
    validate_mutation(tx, bot, id)?;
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
    validate_mutation(tx, bot, id)?;
    if now > MAX_TIMESTAMP - 31_536_000 {
        return Err(invalid());
    }
    let rule = crate::zoned_calendar::rule(tx, id)?;
    if !pause && rule.is_some() {
        let unresolved:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM scheduled_proposals s JOIN agent_runs r ON r.id=s.run_id WHERE s.id=? AND r.status='unknown' AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=r.id))",[id],|r|r.get(0))?;
        if unresolved {
            return Err(invalid());
        }
    }
    let changed = if pause {
        tx.execute("UPDATE scheduled_proposals SET status='paused' WHERE id=? AND bot_id=? AND status='pending'",params![id,bot])?
    } else if let Some(rule) = rule {
        let next = rule
            .next_after(i64::try_from(now).map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
        tx.execute("UPDATE scheduled_proposals SET status='pending',due=? WHERE id=? AND bot_id=? AND status='paused'",params![next.due,id,bot])?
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
    tx.execute("UPDATE scheduled_proposals AS s SET status='cancelled' WHERE status IN ('pending','paused') AND NOT EXISTS(SELECT 1 FROM schedule_quarantine q WHERE q.schedule_id=s.id) AND NOT EXISTS(SELECT 1 FROM chats c JOIN bots b ON b.id=c.bot_id WHERE c.id=s.chat_id AND c.bot_id=s.bot_id)",[])?;
    Ok(())
}
pub fn tick(c: &mut Connection, now: u64) -> rusqlite::Result<bool> {
    // Decode every active record independently. A read-only healthy idle
    // pass takes no write lock. Re-read under an immediate transaction.
    let report = scan(c, true)?;
    if report.unreadable.is_empty()
        && !report
            .valid
            .iter()
            .any(|s| s.status == "pending" && s.due <= now)
    {
        return Ok(false);
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if crate::dispatch_pause::get(&tx)?.paused {
        tx.commit()?;
        return Ok(false);
    }
    let report = scan(&tx, true)?;
    let isolated = !report.unreadable.is_empty();
    for id in report.unreadable {
        tx.execute("INSERT OR IGNORE INTO schedule_quarantine(schedule_id,reason) VALUES(?,'Invalid schedule data; retained without execution.')",[id])?;
    }
    let Some(s) = report
        .valid
        .into_iter()
        .filter(|s| s.status == "pending" && s.due <= now)
        .min_by_key(|s| (s.due, s.id))
    else {
        tx.commit()?;
        return Ok(isolated);
    };
    if !runs::owner_exists(&tx, s.bot, s.chat)? {
        cancel(&tx, s.bot, s.id)?;
    } else {
        let rule = crate::zoned_calendar::rule(&tx, s.id);
        let next = match rule {
            Ok(Some(rule)) if s.interval.is_none() => {
                if !rule.next_after(s.due as i64 - 1).is_ok_and(|o| {
                    o.due as u64 == s.due
                        && crate::zoned_calendar::validate_identity(&rule, s.bot, s.id, &o).is_ok()
                }) {
                    tx.execute(
                        "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                        [s.id],
                    )?;
                    tx.commit()?;
                    return Ok(true);
                }
                match rule.next_after(i64::try_from(now).map_err(|_| invalid())?) {
                    Ok(o)
                        if crate::zoned_calendar::validate_identity(&rule, s.bot, s.id, &o)
                            .is_ok() =>
                    {
                        Some(u64::try_from(o.due).map_err(|_| invalid())?)
                    }
                    _ => {
                        tx.execute(
                            "UPDATE scheduled_proposals SET status='failed' WHERE id=?",
                            [s.id],
                        )?;
                        tx.commit()?;
                        return Ok(true);
                    }
                }
            }
            Ok(None) => s.interval.map(|interval| {
                let skipped = now.saturating_sub(s.due) / interval;
                s.due
                    .saturating_add(skipped.saturating_add(1).saturating_mul(interval))
            }),
            _ => {
                tx.execute("INSERT OR IGNORE INTO schedule_quarantine(schedule_id,reason) VALUES(?,'Invalid named recurrence; retained without execution.')",[s.id])?;
                tx.commit()?;
                return Ok(true);
            }
        };
        if next.is_some_and(|due| due > MAX_TIMESTAMP) {
            tx.execute("INSERT OR IGNORE INTO schedule_quarantine(schedule_id,reason) VALUES(?,'Next occurrence exceeds supported timestamp range.')",[s.id])?;
            tx.commit()?;
            return Ok(true);
        }
        if crate::zoned_calendar::rule(&tx, s.id)?.is_some() {
            if let Some(run) = s.run {
                let unknown: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM agent_runs WHERE id=? AND status='unknown' AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=agent_runs.id))",
                    [run],
                    |r| r.get(0),
                )?;
                if unknown {
                    tx.execute(
                        "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                        [s.id],
                    )?;
                    tx.commit()?;
                    return Ok(true);
                }
            }
        }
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

    fn edit_fixture() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO chats VALUES(10,0),(11,1); CREATE TABLE agent_runs(id INTEGER PRIMARY KEY,status TEXT,payload TEXT);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        create(&tx, 0, 10, "60 note: original", 100, true).unwrap();
        tx.commit().unwrap();
        c
    }

    #[test]
    fn indefinite_wall_clock_routine_coalesces_and_survives_restart() {
        let path =
            std::env::temp_dir().join(format!("tara-indefinite-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let now = 1_800_000_000;
        let p = crate::calendar_plan::Preview::prepare(
            0,
            chat,
            now,
            "2027-03-07 02:30\nweekly forever",
            "America/Chicago;earlier;skip",
            false,
            "note: Synthetic recurrence",
        )
        .unwrap();
        store.save_calendar(&p, now).unwrap();
        let initial = store.schedules().unwrap().valid.remove(0);
        assert!(initial.interval.is_none());
        drop(store);
        let mut c = Connection::open(&path).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        let first = p.due[0] as u64;
        assert!(tick(&mut c, first).unwrap());
        let s = list(&c).unwrap().valid.remove(0);
        assert_eq!(s.status, "pending");
        // March 14 is a nonexistent local time, March 21 is the next valid occurrence.
        assert_eq!(s.due - first, 14 * 86400 - 3600);
        assert_eq!(runs::list(&c).unwrap().len(), 1);
        let later = s.due + 20 * 86400;
        assert!(tick(&mut c, later).unwrap());
        assert_eq!(runs::list(&c).unwrap().len(), 1);
        let s = list(&c).unwrap().valid.remove(0);
        assert!(s.due > later);
        assert!(!tick(&mut c, later).unwrap());
        let tx = c.transaction().unwrap();
        assert!(edit(&tx, 0, &s, "60 note: changed", later, false).is_err());
        pause(&tx, 0, s.id, true, later).unwrap();
        tx.commit().unwrap();
        assert!(!tick(&mut c, s.due).unwrap());
        let tx = c.transaction().unwrap();
        pause(&tx, 0, s.id, false, s.due + 10).unwrap();
        tx.commit().unwrap();
        assert!(list(&c).unwrap().valid[0].due > s.due + 10);
        let tx = c.transaction().unwrap();
        cancel(&tx, 0, s.id).unwrap();
        tx.commit().unwrap();
        assert!(!tick(&mut c, s.due + 365 * 86400).unwrap());
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn preview_is_owned_bounded_and_shared_with_create() {
        let raw = String::from("60 checklist: one; two");
        let proposed = preview(&raw, 100, true).unwrap();
        drop(raw);
        assert_eq!(proposed.due, 160);
        assert_eq!(proposed.interval, Some(60));
        assert_eq!(proposed.operation, Operation::DraftChecklist);
        assert_eq!(proposed.payload, "one; two");
        assert_eq!(preview("1 note: a", 0, false).unwrap().due, 1);
        assert_eq!(
            preview("1 note: a", MAX_TIMESTAMP - 1, false).unwrap().due,
            MAX_TIMESTAMP
        );
        let mut c = edit_fixture();
        let tx = c.transaction().unwrap();
        for (raw, now, recurring) in [
            ("0 note: a", 100, false),
            ("31536001 note: a", 100, false),
            ("59 note: a", 100, true),
            ("1 unknown: a", 100, false),
            ("1 note: ", 100, false),
            ("not a schedule", 100, false),
            ("1 note: a", MAX_TIMESTAMP, false),
            ("1 note: a", u64::MAX, false),
        ] {
            assert!(preview(raw, now, recurring).is_err());
            assert!(create(&tx, 0, 10, raw, now, recurring).is_err());
            let expected = list(&tx).unwrap().valid.remove(0);
            assert!(edit(&tx, 0, &expected, raw, now, recurring).is_err());
            assert_eq!(list(&tx).unwrap().valid, vec![expected]);
        }
    }

    #[test]
    fn edit_requires_every_snapshot_field_and_owning_agent() {
        let mut c = edit_fixture();
        let expected = list(&c).unwrap().valid.remove(0);
        let tx = c.transaction().unwrap();
        let mut snapshots = Vec::new();
        for field in 0..10 {
            let mut stale = expected.clone();
            match field {
                0 => stale.id += 1,
                1 => stale.bot = 1,
                2 => stale.chat = 11,
                3 => stale.due += 1,
                4 => stale.interval = None,
                5 => stale.operation = Operation::Reason,
                6 => stale.payload = "changed".into(),
                7 => stale.status = "paused".into(),
                8 => stale.run = Some(1),
                _ => stale.interval = Some(120),
            }
            snapshots.push(stale);
        }
        for stale in snapshots {
            assert!(edit(&tx, 0, &stale, "120 reason: revised", 101, true).is_err());
        }
        assert!(edit(&tx, 1, &expected, "120 reason: revised", 101, true).is_err());
        assert_eq!(list(&tx).unwrap().valid, vec![expected.clone()]);
        edit(&tx, 0, &expected, "120 reason: revised", 101, true).unwrap();
        assert!(edit(&tx, 0, &expected, "180 note: stale", 101, true).is_err());
        let actual = list(&tx).unwrap().valid.remove(0);
        assert_eq!(actual.due, 221);
        assert_eq!(actual.payload, "revised");
    }

    #[test]
    fn edit_rejects_due_terminal_quarantined_and_orphaned_schedules() {
        let mut c = edit_fixture();
        let tx = c.transaction().unwrap();
        let expected = list(&tx).unwrap().valid.remove(0);
        for now in [160, 161] {
            assert!(edit(&tx, 0, &expected, "120 note: late", now, false).is_err());
        }
        tx.execute("INSERT INTO agent_runs VALUES(1,'awaiting','original')", [])
            .unwrap();
        for status in ["cancelled", "failed", "proposed"] {
            tx.execute("UPDATE scheduled_proposals SET status=?,run_id=1", [status])
                .unwrap();
            let expected = list(&tx).unwrap().valid.remove(0);
            assert!(edit(&tx, 0, &expected, "120 note: terminal", 101, false).is_err());
        }
        tx.execute("UPDATE scheduled_proposals SET status='pending'", [])
            .unwrap();
        let expected = list(&tx).unwrap().valid.remove(0);
        tx.execute(
            "INSERT INTO schedule_quarantine(schedule_id,reason) VALUES(1,'fixture')",
            [],
        )
        .unwrap();
        assert!(edit(&tx, 0, &expected, "120 note: quarantined", 101, false).is_err());
        tx.execute("DELETE FROM schedule_quarantine", []).unwrap();
        tx.execute("DELETE FROM chats WHERE id=10", []).unwrap();
        assert!(edit(&tx, 0, &expected, "120 note: orphan", 101, false).is_err());
        assert_eq!(list(&tx).unwrap().valid, vec![expected]);
    }

    #[test]
    fn paused_edits_preserve_run_and_history_and_reject_used_due() {
        let mut c = edit_fixture();
        let tx = c.transaction().unwrap();
        tx.execute(
            "INSERT INTO agent_runs VALUES(1,'awaiting','original review')",
            [],
        )
        .unwrap();
        tx.execute("INSERT INTO scheduled_occurrences VALUES(1,90,1)", [])
            .unwrap();
        tx.execute(
            "UPDATE scheduled_proposals SET status='paused',run_id=1",
            [],
        )
        .unwrap();
        let expected = list(&tx).unwrap().valid.remove(0);
        // A used due is rejected even when the caller's clock precedes it.
        assert!(edit(&tx, 0, &expected, "10 note: collision", 80, false).is_err());
        // A schedule whose current due was already recorded cannot be rewritten.
        tx.execute("UPDATE scheduled_proposals SET due=90", [])
            .unwrap();
        let used = list(&tx).unwrap().valid.remove(0);
        assert!(edit(&tx, 0, &used, "120 note: collision", 80, false).is_err());
        tx.execute("UPDATE scheduled_proposals SET due=160", [])
            .unwrap();
        edit(&tx, 0, &expected, "120 reason: future only", 101, false).unwrap();
        let actual = list(&tx).unwrap().valid.remove(0);
        assert_eq!(
            actual,
            Schedule {
                due: 221,
                interval: None,
                operation: Operation::Reason,
                payload: "future only".into(),
                ..expected
            }
        );
        assert_eq!(
            tx.query_row(
                "SELECT schedule_id,due,run_id FROM scheduled_occurrences",
                [],
                |r| Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, u64>(1)?,
                    r.get::<_, i64>(2)?
                ))
            )
            .unwrap(),
            (1, 90, 1)
        );
        assert_eq!(
            tx.query_row(
                "SELECT status,payload FROM agent_runs WHERE id=1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            )
            .unwrap(),
            ("awaiting".into(), "original review".into())
        );
        assert_eq!(
            tx.query_row("SELECT count(*) FROM agent_runs", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        tx.commit().unwrap();
        assert!(!tick(&mut c, 1000).unwrap());
    }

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
        let all = list(&c).unwrap().valid;
        let recurring = all.iter().find(|s| s.interval.is_some()).unwrap();
        assert_eq!(recurring.due, 1420);
        let run = recurring.run.unwrap();
        assert!(tick(&mut c, 1420).unwrap());
        assert_eq!(
            list(&c)
                .unwrap()
                .valid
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
            .valid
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
    fn occurrence_inspection_exact_history_approval_scope_and_bounds() {
        let path = std::env::temp_dir().join(format!(
            "tara-occurrence-inspect-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        let mut c = Connection::open(&path).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        let tx = c.transaction().unwrap();
        create(&tx, 0, chat, "60 note: Synthetic schedule", 1000, true).unwrap();
        tx.commit().unwrap();
        let first = list(&c).unwrap().valid.remove(0);
        let h = inspect(&c, 0, chat, &first, 1001).unwrap();
        assert_eq!(h.total, 0);
        assert!(h.next.contains("not yet due"));
        assert!(inspect(&c, 1, chat, &first, 1001).is_err());
        assert!(inspect(&c, 0, chat + 1, &first, 1001).is_err());
        tick(&mut c, 1060).unwrap();
        let current = list(&c).unwrap().valid.remove(0);
        assert!(inspect(&c, 0, chat, &first, 1060).is_err());
        let h = inspect(&c, 0, chat, &current, 1060).unwrap();
        assert_eq!(h.total, 1);
        assert_eq!(h.occurrences[0].status, runs::Status::AwaitingApproval);
        assert_eq!(h.occurrences[0].approval, "No approval receipt");
        assert!(h.next.contains("outstanding"));
        let run = runs::find(&c, current.run.unwrap()).unwrap().unwrap();
        runs::decide(&mut c, 0, &run, runs::Decision::Approve).unwrap();
        let h = inspect(&c, 0, chat, &current, 1060).unwrap();
        assert_eq!(h.occurrences[0].approval, "Exact stored approval receipt");
        assert!(matches!(
            runs::execute_one(&mut c, 1061).unwrap(),
            runs::Execution::Changed
        ));
        assert_eq!(
            inspect(&c, 0, chat, &current, 1062).unwrap().occurrences[0].status,
            runs::Status::Completed
        );
        // 33 actual recorded links, not fabricated slots. A gap in due time is not a receipt.
        for _ in 1..33 {
            let s = list(&c).unwrap().valid.remove(0);
            tick(&mut c, s.due + 120).unwrap();
            let s = list(&c).unwrap().valid.remove(0);
            let r = runs::find(&c, s.run.unwrap()).unwrap().unwrap();
            runs::decide(&mut c, 0, &r, runs::Decision::Deny).unwrap();
        }
        let s = list(&c).unwrap().valid.remove(0);
        let h = inspect(&c, 0, chat, &s, s.due - 1).unwrap();
        assert_eq!(h.total, 33);
        assert_eq!(h.occurrences.len(), 32);
        assert_eq!(h.occurrences[0].status, runs::Status::Denied);
        assert_eq!(h.occurrences[0].run, s.run.unwrap());
        let tx = c.transaction().unwrap();
        let p = crate::dispatch_pause::get(&tx).unwrap();
        crate::dispatch_pause::set(&tx, p, true).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            inspect(&c, 0, chat, &s, s.due).unwrap().next,
            "Workspace dispatch paused"
        );
        drop(c);
        let c = Connection::open(&path).unwrap();
        assert_eq!(inspect(&c, 0, chat, &s, s.due).unwrap().total, 33);
        c.execute(
            "UPDATE agent_runs SET chat_id=? WHERE id=?",
            params![chat + 1, s.run.unwrap()],
        )
        .unwrap();
        assert!(inspect(&c, 0, chat, &s, s.due).is_err());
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
    #[test]
    fn corrupt_schedules_are_quarantined_and_healthy_work_survives_restart() {
        let path = std::env::temp_dir().join(format!(
            "tara-schedule-quarantine-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        let mut c = Connection::open(&path).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        let tx = c.transaction().unwrap();
        for name in ["negative", "wrong type", "healthy", "paused corrupt"] {
            create(&tx, 0, chat, &format!("1 note: {name}"), 10, false).unwrap();
        }
        tx.commit().unwrap();
        c.execute("UPDATE scheduled_proposals SET due=-1 WHERE id=1", [])
            .unwrap();
        c.execute(
            "UPDATE scheduled_proposals SET due='unreadable' WHERE id=2",
            [],
        )
        .unwrap();
        c.execute("UPDATE scheduled_proposals SET status='paused',interval_secs='not an integer' WHERE id=4",[]).unwrap();
        let report = list(&c).unwrap();
        assert_eq!(report.unreadable.len(), 3);
        assert_eq!(report.valid.len(), 1);
        drop(c);
        // Startup must keep the saved chat, not fall back to recovery/demo.
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(state.live_allowed());
        assert_eq!(state.current().id, chat);
        assert_eq!(state.unreadable_schedules.len(), 3);
        drop(state);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let mut c = Connection::open(path).unwrap();
                    c.busy_timeout(std::time::Duration::from_secs(3)).unwrap();
                    barrier.wait();
                    tick(&mut c, 100).unwrap()
                })
            })
            .collect();
        assert_eq!(
            threads
                .into_iter()
                .map(|t| t.join().unwrap())
                .filter(|v| *v)
                .count(),
            1
        );
        let mut c = Connection::open(&path).unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM schedule_quarantine", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            3
        );
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM agent_runs WHERE status='awaiting' AND payload='healthy'",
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
        assert_eq!(
            c.query_row("SELECT due FROM scheduled_proposals WHERE id=1", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            -1
        );
        assert_eq!(
            c.query_row("SELECT due FROM scheduled_proposals WHERE id=2", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "unreadable"
        );
        assert!(!tick(&mut c, 101).unwrap());
        let tx = c.transaction().unwrap();
        assert!(cancel(&tx, 0, 1).is_err());
        assert!(pause(&tx, 0, 4, false, 100).is_err());
        tx.commit().unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
            0
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn only_pending_schedules_display_future_due_labels() {
        let mut s = Schedule {
            id: 1,
            bot: 0,
            chat: 1,
            due: 7200,
            interval: Some(60),
            operation: Operation::DraftNote,
            payload: "fixture".into(),
            status: "pending".into(),
            run: None,
        };
        assert!(s.timing_label(1).contains("due in 7199 seconds"));
        for status in ["paused", "cancelled", "failed", "proposed"] {
            s.status = status.into();
            assert!(!s.timing_label(1).contains("due in"));
            assert!(!s.timing_label(1).contains("requires fresh approval"));
        }
    }
    #[test]
    fn quarantined_and_unreadable_rows_do_not_consume_healthy_agent_quota() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO chats VALUES(10,0),(11,1); CREATE TABLE agent_runs(id INTEGER PRIMARY KEY);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        for _ in 0..100 {
            create(&tx, 0, 10, "60 note: quota fixture", 100, true).unwrap();
        }
        assert!(create(&tx, 0, 10, "60 note: over limit", 100, true).is_err());
        tx.execute("UPDATE scheduled_proposals SET due=-1 WHERE id=1", [])
            .unwrap();
        tx.execute("UPDATE scheduled_proposals SET due='bad' WHERE id=2", [])
            .unwrap();
        tx.execute(
            "INSERT INTO schedule_quarantine(schedule_id,reason) VALUES(1,'fixture')",
            [],
        )
        .unwrap();
        create(&tx, 0, 10, "60 note: replacement one", 100, true).unwrap();
        create(&tx, 0, 10, "60 note: replacement two", 100, true).unwrap();
        assert!(create(&tx, 0, 10, "60 note: over limit", 100, true).is_err());
        create(&tx, 1, 11, "60 note: independent quota", 100, true).unwrap();
        tx.commit().unwrap();
        assert!(tick(&mut c, 100).unwrap());
        assert_eq!(
            c.query_row("SELECT count(*) FROM schedule_quarantine", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            c.query_row("SELECT due FROM scheduled_proposals WHERE id=1", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            -1
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM agent_runs", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        let tx = c.transaction().unwrap();
        tx.execute(
            "UPDATE scheduled_proposals SET due=-1 WHERE bot_id=0 AND status='pending'",
            [],
        )
        .unwrap();
        tx.commit().unwrap();
        assert!(tick(&mut c, 100).unwrap());
        let tx = c.transaction().unwrap();
        create(&tx, 0, 10, "60 note: recovered capacity", 100, true).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            list(&c)
                .unwrap()
                .valid
                .iter()
                .filter(|s| s.bot == 0)
                .count(),
            1
        );
        assert_eq!(
            list(&c)
                .unwrap()
                .valid
                .iter()
                .filter(|s| s.bot == 1)
                .count(),
            1
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM schedule_quarantine", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            102
        );
    }
}
