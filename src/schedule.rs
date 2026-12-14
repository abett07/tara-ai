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
    crate::zoned_calendar::migrate(tx)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS schedule_cron_rules(schedule_id INTEGER PRIMARY KEY REFERENCES scheduled_proposals(id),rule TEXT NOT NULL CHECK(length(rule)<=512));")?;
    migrate_lifecycle(tx)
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
/// Read the exact reviewed five-field cron rule, if any.
pub fn cron_rule(c: &Connection, id: i64) -> rusqlite::Result<Option<crate::schedule_cron::Rule>> {
    use rusqlite::OptionalExtension;
    let raw: Option<String> = c
        .query_row(
            "SELECT rule FROM schedule_cron_rules WHERE schedule_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    raw.map(|value| {
        serde_json::from_str::<crate::schedule_cron::Rule>(&value)
            .map_err(|_| rusqlite::Error::InvalidQuery)
    })
    .transpose()
}
/// Parse `/cron` input: expression | IANA zone | earlier/later | operation: payload.
pub fn parse_cron(raw: &str) -> rusqlite::Result<(crate::schedule_cron::Rule, Operation, String)> {
    let parts = raw.split('|').map(str::trim).collect::<Vec<_>>();
    if parts.len() != 4 {
        return Err(invalid());
    }
    let rule =
        crate::schedule_cron::Rule::parse(parts[0], parts[1], parts[2]).map_err(|_| invalid())?;
    let (op, payload) = parts[3].split_once(':').ok_or_else(invalid)?;
    let operation = match op.trim() {
        "note" => Operation::DraftNote,
        "checklist" => Operation::DraftChecklist,
        "reason" => Operation::Reason,
        _ => return Err(invalid()),
    };
    let payload = payload.trim();
    if !operation.valid_payload(payload) {
        return Err(invalid());
    }
    Ok((rule, operation, payload.to_owned()))
}
/// Create a cron schedule from a reviewed rule. The first due instant is the
/// next future occurrence; missed slots are never replayed.
pub fn create_cron(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    raw: &str,
    now: u64,
) -> rusqlite::Result<()> {
    let (rule, operation, payload) = parse_cron(raw)?;
    if now == 0
        || now > MAX_TIMESTAMP
        || !runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let mut count = 0;
    for schedule in scan(tx, true)?.valid.into_iter().filter(|s| s.bot == bot) {
        if runs::owner_exists(tx, schedule.bot, schedule.chat)? {
            count += 1;
            if count >= 100 {
                return Err(invalid());
            }
        }
    }
    let next = rule
        .next_after(i64::try_from(now).map_err(|_| invalid())?)
        .map_err(|_| invalid())?;
    let due = u64::try_from(next.due).map_err(|_| invalid())?;
    if due > MAX_TIMESTAMP {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO scheduled_proposals(bot_id,chat_id,due,interval_secs,operation,payload,status) VALUES(?,?,?,NULL,?,?,'pending')",
        params![bot, chat, due, operation.key(), payload],
    )?;
    let id = tx.last_insert_rowid();
    let encoded = serde_json::to_string(&rule).map_err(|_| invalid())?;
    tx.execute(
        "INSERT INTO schedule_cron_rules(schedule_id,rule) VALUES(?,?)",
        params![id, encoded],
    )?;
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
/// All committed occurrence links and the latest legacy pointer must be
/// reconciled by the schedule owner before a new recurring proposal.
fn unresolved_occurrence(c: &Connection, schedule: i64, owner: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_runs r WHERE r.id IN (
            SELECT run_id FROM scheduled_occurrences WHERE schedule_id=?1
            UNION SELECT run_id FROM scheduled_proposals WHERE id=?1
        ) AND r.status='unknown' AND NOT EXISTS(
            SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=r.id AND x.owner=?2
        ))",
        params![schedule, owner],
        |r| r.get(0),
    )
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
        // Malformed cron bytes are unreadable evidence, like malformed zoned
        // bytes below: report no eligibility instead of failing inspection.
        let (cron, cron_unreadable) = match cron_rule(c, current.id) {
            Ok(v) => (v, false),
            Err(rusqlite::Error::InvalidQuery) => (None, true),
            Err(e) => return Err(e),
        };
        let rule = crate::zoned_calendar::rule(c, current.id);
        match rule {
            Err(rusqlite::Error::InvalidQuery) => {
                "Named recurrence unreadable; no eligibility asserted".into()
            }
            Err(e) => return Err(e),
            Ok(rule) => {
                let due = current.due;
                let recurring = current.interval.is_some()
                    || rule.is_some()
                    || cron.is_some()
                    || cron_unreadable;
                let invalid_rule = cron_unreadable
                    || (rule.is_some() && cron.is_some())
                    || rule.as_ref().is_some_and(|r| {
                        current.interval.is_some()
                            || !r.next_after(due as i64 - 1).is_ok_and(|o| {
                                o.due as u64 == due
                                    && crate::zoned_calendar::validate_identity(
                                        r, bot, current.id, &o,
                                    )
                                    .is_ok()
                            })
                    })
                    || cron.as_ref().is_some_and(|r| {
                        current.interval.is_some()
                            || !r
                                .next_after(due as i64 - 1)
                                .is_ok_and(|o| o.due as u64 == due)
                    });
                let unresolved = recurring && unresolved_occurrence(c, current.id, bot)?;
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
                let time = if let Some(rule) = cron.as_ref() {
                    match rule.next_after(i64::try_from(now).map_err(|_| invalid())?) {
                        Ok(next) => format!(
                            "Recorded due UTC epoch {due}; next {} (epoch {})",
                            next.label, next.due
                        ),
                        Err(_) => format!("Recorded due UTC epoch {due}; cron next unavailable"),
                    }
                } else if now < due {
                    format!("Next recorded due UTC epoch {due} (not yet due)")
                } else {
                    format!("Recorded due UTC epoch {due} reached")
                };
                if invalid_rule {
                    "Named recurrence identity invalid; no eligibility asserted".into()
                } else if unresolved {
                    format!(
                        "{time}; {} held by unresolved prior unknown outcome",
                        if cron.is_some() || rule.is_some() {
                            "named recurrence"
                        } else {
                            "interval recurrence"
                        }
                    )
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
        || cron_rule(tx, current.id)?.is_some()
        || current != *expected
        || !matches!(current.status.as_str(), "pending" | "paused")
        || current.due <= now
        || !runs::owner_exists(tx, bot, current.chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [current.chat],
            |r| r.get::<_, bool>(0),
        )?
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CronEditReview {
    evidence: LifecycleEvidence,
    pub raw: String,
    pub rule: crate::schedule_cron::Rule,
    pub operation: Operation,
    pub payload: String,
    pub due: u64,
    pub label: String,
    issued: u64,
}
pub fn prepare_cron_edit(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Schedule,
    old_raw: &str,
    raw: &str,
    now: u64,
) -> rusqlite::Result<CronEditReview> {
    if now == 0
        || now > MAX_TIMESTAMP
        || expected.due <= now
        || expected.interval.is_some()
        || !matches!(expected.status.as_str(), "pending" | "paused")
        || raw.len() > 8192
    {
        return Err(invalid());
    }
    let evidence = lifecycle_evidence(c, bot, chat, expected)?;
    if evidence.rule.as_deref() != Some(old_raw)
        || !evidence.resume_safe
        || crate::zoned_calendar::rule(c, expected.id)?.is_some()
    {
        return Err(invalid());
    }
    let old = cron_rule(c, expected.id)?.ok_or_else(invalid)?;
    if old
        .next_after(expected.due as i64 - 1)
        .map_err(|_| invalid())?
        .due
        != expected.due as i64
    {
        return Err(invalid());
    }
    let (rule, operation, payload) = parse_cron(raw)?;
    let next = rule.next_after(now as i64).map_err(|_| invalid())?;
    let due = u64::try_from(next.due).map_err(|_| invalid())?;
    if due>MAX_TIMESTAMP || due<=now || c.query_row("SELECT EXISTS(SELECT 1 FROM scheduled_occurrences WHERE schedule_id=? AND due IN (?,?))",params![expected.id,expected.due,due],|r|r.get::<_,bool>(0))? {return Err(invalid());}
    Ok(CronEditReview {
        evidence,
        raw: raw.into(),
        rule,
        operation,
        payload,
        due,
        label: next.label,
        issued: now,
    })
}
pub fn confirm_cron_edit(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &CronEditReview,
    raw: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if raw != review.raw
        || now < review.issued
        || now >= review.issued.saturating_add(300)
        || now >= review.due
    {
        return Err(invalid());
    }
    let old = review.evidence.rule.as_deref().ok_or_else(invalid)?;
    let current = prepare_cron_edit(tx, bot, chat, &review.evidence.schedule, old, raw, now)?;
    if current.evidence != review.evidence
        || current.rule != review.rule
        || current.operation != review.operation
        || current.payload != review.payload
        || current.due != review.due
    {
        return Err(invalid());
    }
    let encoded = serde_json::to_string(&review.rule).map_err(|_| invalid())?;
    tx.execute_batch("SAVEPOINT cron_edit_exact")?;
    let result = (|| {
        if tx.execute(
            "UPDATE schedule_cron_rules SET rule=? WHERE schedule_id=? AND rule=?",
            params![encoded, review.evidence.schedule.id, old],
        )? != 1
        {
            return Err(invalid());
        }
        if tx.execute("UPDATE scheduled_proposals SET due=?,operation=?,payload=? WHERE id=? AND bot_id=? AND chat_id=?",
            params![review.due,review.operation.key(),review.payload,review.evidence.schedule.id,bot,chat])?!=1 {return Err(invalid());}
        Ok(())
    })();
    if result.is_ok() {
        tx.execute_batch("RELEASE cron_edit_exact")?;
    } else {
        tx.execute_batch("ROLLBACK TO cron_edit_exact; RELEASE cron_edit_exact")?;
    }
    result
}
// C101-D integration contract (lead owns State/UI/store files):
// * Add `schedule_lifecycle: LifecycleUi` to State (Default); clear on selection,
//   chat/agent/tab/navigation changes, archive and workspace reload.
// * Store readiness must call lifecycle_ready; schedule::migrate installs this
//   additive component in the existing migration transaction (no version bump).
// * Store wrappers begin IMMEDIATE, call prepare_lifecycle/confirm_lifecycle,
//   commit, then reload schedules/history. Never publish a receipt before commit.
// * Activity mounts lifecycle_card, routes Review -> prepare, Confirm -> confirm,
//   Discard -> clear; recheck live_allowed, active bot/chat, Activity tab and archive
//   in handlers. Remove direct pause_schedule/cancel_schedule UI handlers there.
//   Retain old service paths for orphan/worker safety; they are NOT review APIs.
// * On denial, show stale/expired/scope/unknown evidence as unavailable. Overdue
//   one-shots require a separately reviewed replacement (not provided here; the
//   existing edit API also rejects overdue rows). Never fall back to direct resume.
// * These APIs only change future proposal eligibility, never dispatch or approve.
const LIFECYCLE_HISTORY: usize = 32;

pub fn migrate_lifecycle(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schedule_lifecycle_state(
        schedule_id INTEGER PRIMARY KEY REFERENCES scheduled_proposals(id),
        revision INTEGER NOT NULL DEFAULT 0 CHECK(revision>=0),
        total INTEGER NOT NULL DEFAULT 0 CHECK(total>=0),
        legacy_unknown INTEGER NOT NULL CHECK(legacy_unknown IN (0,1))
    );
    INSERT OR IGNORE INTO schedule_lifecycle_state(schedule_id,legacy_unknown)
        SELECT id,1 FROM scheduled_proposals;
    CREATE TABLE IF NOT EXISTS schedule_lifecycle_reviews(
        schedule_id INTEGER PRIMARY KEY REFERENCES scheduled_proposals(id),
        nonce TEXT NOT NULL UNIQUE, revision INTEGER NOT NULL,
        digest BLOB NOT NULL CHECK(length(digest)=32),
        action TEXT NOT NULL CHECK(action IN ('pause','resume','cancel')),
        reviewed INTEGER NOT NULL, expires INTEGER NOT NULL,
        next_due INTEGER NOT NULL, next_label TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS schedule_lifecycle_receipts(
        schedule_id INTEGER NOT NULL REFERENCES scheduled_proposals(id),
        ordinal INTEGER NOT NULL, nonce TEXT NOT NULL,
        action TEXT NOT NULL CHECK(action IN ('pause','resume','cancel')),
        reviewed INTEGER NOT NULL, confirmed INTEGER NOT NULL,
        before_status TEXT NOT NULL, after_status TEXT NOT NULL,
        before_due INTEGER NOT NULL, after_due INTEGER NOT NULL,
        digest BLOB NOT NULL CHECK(length(digest)=32),
        PRIMARY KEY(schedule_id,ordinal)
    );
    CREATE TRIGGER IF NOT EXISTS schedule_lifecycle_insert AFTER INSERT ON scheduled_proposals
    BEGIN INSERT INTO schedule_lifecycle_state(schedule_id,legacy_unknown) VALUES(NEW.id,0); END;
    CREATE TRIGGER IF NOT EXISTS schedule_lifecycle_revision AFTER UPDATE ON scheduled_proposals
    BEGIN UPDATE schedule_lifecycle_state SET revision=revision+1 WHERE schedule_id=NEW.id; END;
    CREATE TRIGGER IF NOT EXISTS schedule_lifecycle_receipts_no_update
    BEFORE UPDATE ON schedule_lifecycle_receipts
    BEGIN SELECT RAISE(ABORT,'schedule lifecycle receipts are immutable'); END;",
    )
}
/// Include this column/trigger probe in current-schema Store component readiness.
pub fn lifecycle_ready(c: &Connection) -> rusqlite::Result<bool> {
    for sql in [
        "SELECT schedule_id,revision,total,legacy_unknown FROM schedule_lifecycle_state LIMIT 0",
        "SELECT schedule_id,nonce,revision,digest,action,reviewed,expires,next_due,next_label FROM schedule_lifecycle_reviews LIMIT 0",
        "SELECT schedule_id,ordinal,nonce,action,reviewed,confirmed,before_status,after_status,before_due,after_due,digest FROM schedule_lifecycle_receipts LIMIT 0",
    ] {
        if c.prepare(sql).is_err() {
            return Ok(false);
        }
    }
    c.query_row("SELECT count(*)=3 FROM sqlite_master WHERE type='trigger' AND name IN ('schedule_lifecycle_insert','schedule_lifecycle_revision','schedule_lifecycle_receipts_no_update')", [], |r| r.get(0))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleAction {
    Pause,
    Resume,
    Cancel,
}
impl LifecycleAction {
    pub fn key(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Cancel => "cancel",
        }
    }
    fn parse(s: &str) -> rusqlite::Result<Self> {
        match s {
            "pause" => Ok(Self::Pause),
            "resume" => Ok(Self::Resume),
            "cancel" => Ok(Self::Cancel),
            _ => Err(invalid()),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleEvidence {
    pub schedule: Schedule,
    /// Exact stored rule bytes, including malformed legacy rule evidence.
    pub rule: Option<String>,
    pub total_occurrences: usize,
    pub recent: Vec<String>,
    pub current_run: String,
    pub lineage: &'static str,
    revision: i64,
    digest: Vec<u8>,
    resume_safe: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleReview {
    pub evidence: LifecycleEvidence,
    pub action: LifecycleAction,
    pub reviewed: u64,
    pub expires: u64,
    pub next_due: u64,
    pub next_label: String,
    nonce: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleReceipt {
    pub ordinal: i64,
    pub action: LifecycleAction,
    pub reviewed: u64,
    pub confirmed: u64,
    pub before_status: String,
    pub after_status: String,
    pub before_due: u64,
    pub after_due: u64,
    pub nonce: String,
    pub evidence_digest: Vec<u8>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifecycleHistory {
    pub schedule_id: i64,
    pub total: i64,
    pub legacy_unknown: bool,
    pub receipts: Vec<LifecycleReceipt>,
}
#[derive(Clone, Debug, Default)]
pub struct LifecycleUi {
    pub review: Option<LifecycleReview>,
    pub history: Option<LifecycleHistory>,
    pub notice: Option<String>,
}
/// Hash exact SQLite values with type and length framing. All historical links,
/// complete run rows, approvals and reconciliations are bound, not only counts or
/// the newest 32. Memory stays bounded even for long-lived schedules.
fn hash_evidence_rows(
    c: &Connection,
    hash: &mut ring::digest::Context,
    sql: &str,
    id: i64,
) -> rusqlite::Result<()> {
    use rusqlite::types::ValueRef;
    hash.update(&(sql.len() as u64).to_le_bytes());
    hash.update(sql.as_bytes());
    let mut q = c.prepare(sql)?;
    let columns = q.column_count();
    let mut rows = q.query([id])?;
    while let Some(row) = rows.next()? {
        hash.update(b"row");
        for i in 0..columns {
            match row.get_ref(i)? {
                ValueRef::Null => hash.update(b"n"),
                ValueRef::Integer(n) => {
                    hash.update(b"i");
                    hash.update(&n.to_le_bytes());
                }
                ValueRef::Real(n) => {
                    hash.update(b"r");
                    hash.update(&n.to_bits().to_le_bytes());
                }
                ValueRef::Text(b) | ValueRef::Blob(b) => {
                    hash.update(if matches!(row.get_ref(i)?, ValueRef::Text(_)) {
                        b"t"
                    } else {
                        b"b"
                    });
                    hash.update(&(b.len() as u64).to_le_bytes());
                    hash.update(b);
                }
            }
        }
    }
    Ok(())
}
fn lifecycle_evidence(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Schedule,
) -> rusqlite::Result<LifecycleEvidence> {
    use rusqlite::OptionalExtension;
    if expected.bot != bot
        || expected.chat != chat
        || !runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let current = c.query_row("SELECT id,bot_id,chat_id,due,operation,payload,status,run_id,interval_secs FROM scheduled_proposals WHERE id=? AND NOT EXISTS(SELECT 1 FROM schedule_quarantine WHERE schedule_id=scheduled_proposals.id)", [expected.id], row)?;
    if current != *expected {
        return Err(invalid());
    }
    let revision = c.query_row(
        "SELECT revision FROM schedule_lifecycle_state WHERE schedule_id=?",
        [current.id],
        |r| r.get(0),
    )?;
    let rule = c
        .query_row(
            "SELECT rule FROM zoned_schedule_rules WHERE schedule_id=?",
            [current.id],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let cron_raw = c
        .query_row(
            "SELECT rule FROM schedule_cron_rules WHERE schedule_id=?",
            [current.id],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if rule.is_some() && cron_raw.is_some() {
        return Err(invalid());
    }
    let rule = cron_raw.or(rule);
    let total_occurrences = c.query_row(
        "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
        [current.id],
        |r| r.get(0),
    )?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for sql in [
        "SELECT * FROM scheduled_proposals WHERE id=?",
        "SELECT * FROM schedule_lifecycle_state WHERE schedule_id=?",
        "SELECT * FROM zoned_schedule_rules WHERE schedule_id=?",
        "SELECT * FROM schedule_cron_rules WHERE schedule_id=?",
        "SELECT * FROM scheduled_occurrences WHERE schedule_id=? ORDER BY due,run_id",
        "SELECT * FROM agent_runs WHERE id IN (SELECT run_id FROM scheduled_occurrences WHERE schedule_id=?1 UNION SELECT run_id FROM scheduled_proposals WHERE id=?1) ORDER BY id",
        "SELECT * FROM agent_run_approvals WHERE run_id IN (SELECT run_id FROM scheduled_occurrences WHERE schedule_id=?1 UNION SELECT run_id FROM scheduled_proposals WHERE id=?1) ORDER BY run_id",
        "SELECT * FROM backend_worker_reconciliations WHERE run_id IN (SELECT run_id FROM scheduled_occurrences WHERE schedule_id=?1 UNION SELECT run_id FROM scheduled_proposals WHERE id=?1) ORDER BY run_id",
    ] {
        hash_evidence_rows(c, &mut hash, sql, current.id)?;
    }
    // Missing/mis-scoped legacy links are unknown, never invented. Safety stops
    // remain possible; resume requires complete trustworthy occurrence lineage.
    let bad: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM scheduled_occurrences o LEFT JOIN agent_runs r ON r.id=o.run_id WHERE o.schedule_id=?1 AND (o.due<=0 OR o.due>253402300799 OR r.id IS NULL OR r.bot_id!=?2 OR r.chat_id!=?3 OR r.operation NOT IN ('draft_note','draft_checklist','reason') OR r.status NOT IN ('awaiting','approved','running','denied','revoked','completed','cancelled','failed','unknown') OR (r.status='unknown' AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=r.id AND x.owner=?2))))", params![current.id,bot,chat], |r|r.get(0))?;
    let foreign: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM agent_runs r WHERE r.id IN (SELECT run_id FROM scheduled_occurrences WHERE schedule_id=?1 UNION SELECT run_id FROM scheduled_proposals WHERE id=?1) AND (r.bot_id!=?2 OR r.chat_id!=?3))", params![current.id,bot,chat], |r|r.get(0))?;
    if foreign {
        return Err(invalid());
    }
    let latest: Option<i64> = c.query_row(
        "SELECT max(run_id) FROM scheduled_occurrences WHERE schedule_id=?",
        [current.id],
        |r| r.get(0),
    )?;
    let mut resume_safe = !bad && latest == current.run;
    let current_run = if let Some(id) = current.run {
        match runs::find(c, id) {
            Ok(Some(r)) if r.bot == bot && r.chat == chat => {
                if r.status == runs::Status::OutcomeUnknown {
                    let resolved = c.query_row("SELECT EXISTS(SELECT 1 FROM backend_worker_reconciliations WHERE run_id=? AND owner=?)", params![id,bot], |r| r.get::<_,bool>(0))?;
                    resume_safe &= resolved;
                }
                format!(
                    "Run #{id} · agent #{} · chat #{} · {} · {} · exact payload: {} · {}",
                    r.bot,
                    r.chat,
                    r.operation.label(),
                    r.status.label(),
                    r.payload,
                    if runs::approval_matches(c, &r)? {
                        "exact stored approval"
                    } else {
                        "no matching approval; no authority inferred"
                    }
                )
            }
            Ok(_)
            | Err(
                rusqlite::Error::InvalidQuery
                | rusqlite::Error::InvalidColumnType(..)
                | rusqlite::Error::FromSqlConversionFailure(..)
                | rusqlite::Error::IntegralValueOutOfRange(..),
            ) => {
                resume_safe = false;
                format!("Run #{id}: legacy evidence unknown/unavailable")
            }
            Err(e) => return Err(e),
        }
    } else {
        "No latest run recorded; no delivery inferred".into()
    };
    let mut q = c.prepare("SELECT o.due,o.run_id,r.status FROM scheduled_occurrences o LEFT JOIN agent_runs r ON r.id=o.run_id WHERE o.schedule_id=? ORDER BY o.run_id DESC LIMIT 32")?;
    let recent = q
        .query_map([current.id], |r| {
            Ok(format!(
                "Due UTC {} · run #{} · stored status {}",
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<String>>(2)?
                    .unwrap_or_else(|| "unknown/missing".into())
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(LifecycleEvidence {
        schedule: current,
        rule,
        total_occurrences,
        recent,
        current_run,
        lineage: if resume_safe {
            "Stored occurrence lineage available; no delivery inferred"
        } else {
            "Occurrence lineage incomplete, foreign, or unresolved unknown; resume unavailable"
        },
        revision,
        digest: hash.finish().as_ref().to_vec(),
        resume_safe,
    })
}
fn lifecycle_target(
    c: &Connection,
    e: &LifecycleEvidence,
    action: LifecycleAction,
    now: u64,
) -> rusqlite::Result<(u64, String)> {
    let s = &e.schedule;
    if now == 0 || now > MAX_TIMESTAMP {
        return Err(invalid());
    }
    match action {
        LifecycleAction::Pause if s.status == "pending" => Ok((
            s.due,
            "Pause future proposals; existing runs and approvals remain unchanged".into(),
        )),
        LifecycleAction::Cancel if matches!(s.status.as_str(), "pending" | "paused") => Ok((
            s.due,
            "Cancel future proposals; existing runs and approvals remain unchanged".into(),
        )),
        LifecycleAction::Resume if s.status == "paused" && e.resume_safe => {
            let (due, label) = if let Some(rule) = cron_rule(c, s.id)? {
                if s.interval.is_some() || crate::zoned_calendar::rule(c, s.id)?.is_some() {
                    return Err(invalid());
                }
                let old = rule.next_after(s.due as i64 - 1).map_err(|_| invalid())?;
                if old.due as u64 != s.due {
                    return Err(invalid());
                }
                let next = rule.next_after(now as i64).map_err(|_| invalid())?;
                (
                    u64::try_from(next.due).map_err(|_| invalid())?,
                    format!("{} · UTC epoch {}", next.label, next.due),
                )
            } else if let Some(rule) = crate::zoned_calendar::rule(c, s.id)? {
                if s.interval.is_some() {
                    return Err(invalid());
                }
                let old = rule.next_after(s.due as i64 - 1).map_err(|_| invalid())?;
                if old.due as u64 != s.due
                    || crate::zoned_calendar::validate_identity(&rule, s.bot, s.id, &old).is_err()
                {
                    return Err(invalid());
                }
                let next = rule.next_after(now as i64).map_err(|_| invalid())?;
                crate::zoned_calendar::validate_identity(&rule, s.bot, s.id, &next)
                    .map_err(|_| invalid())?;
                (
                    u64::try_from(next.due).map_err(|_| invalid())?,
                    format!(
                        "{} · UTC epoch {} · offset {} minutes",
                        next.label, next.due, next.offset
                    ),
                )
            } else if let Some(interval) = s.interval {
                let due = now.checked_add(interval).ok_or_else(invalid)?;
                (
                    due,
                    format!("Fresh interval {interval} seconds from review · UTC epoch {due}"),
                )
            } else {
                // No implicit immediate overdue proposal. Lead must offer an
                // independently reviewed replacement; existing edit also rejects overdue rows.
                (
                    s.due,
                    format!(
                        "Keep existing one-shot due UTC epoch {}; overdue one-shots require replacement",
                        s.due
                    ),
                )
            };
            let used: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM scheduled_occurrences WHERE schedule_id=? AND due=?)",
                params![s.id, due],
                |r| r.get(0),
            )?;
            if due <= now || due > MAX_TIMESTAMP || used {
                return Err(invalid());
            }
            Ok((due, label))
        }
        _ => Err(invalid()),
    }
}
/// Caller owns an IMMEDIATE transaction. A second review replaces the first
/// nonce; neither nonce nor a persisted review is execution/tool authorization.
pub fn prepare_lifecycle(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Schedule,
    action: LifecycleAction,
    now: u64,
) -> rusqlite::Result<LifecycleReview> {
    let evidence = lifecycle_evidence(tx, bot, chat, expected)?;
    let (next_due, next_label) = lifecycle_target(tx, &evidence, action, now)?;
    let expires = now
        .checked_add(300)
        .filter(|v| *v <= MAX_TIMESTAMP)
        .ok_or_else(invalid)?;
    let nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    tx.execute("INSERT INTO schedule_lifecycle_reviews(schedule_id,nonce,revision,digest,action,reviewed,expires,next_due,next_label) VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(schedule_id) DO UPDATE SET nonce=excluded.nonce,revision=excluded.revision,digest=excluded.digest,action=excluded.action,reviewed=excluded.reviewed,expires=excluded.expires,next_due=excluded.next_due,next_label=excluded.next_label",params![expected.id,nonce,evidence.revision,evidence.digest,action.key(),now,expires,next_due,next_label])?;
    Ok(LifecycleReview {
        evidence,
        action,
        reviewed: now,
        expires,
        next_due,
        next_label,
        nonce,
    })
}
/// Rehydrate only a still-exact, unexpired pending review after restart. Use a
/// consistent read transaction; confirmation always revalidates under the writer.
pub fn load_lifecycle_review(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Schedule,
    now: u64,
) -> rusqlite::Result<LifecycleReview> {
    let evidence = lifecycle_evidence(c, bot, chat, expected)?;
    let review = c.query_row("SELECT nonce,revision,digest,action,reviewed,expires,next_due,next_label FROM schedule_lifecycle_reviews WHERE schedule_id=?",[expected.id], |r| {
        let revision: i64=r.get(1)?;
        let digest: Vec<u8>=r.get(2)?;
        if revision!=evidence.revision || digest!=evidence.digest { return Err(invalid()); }
        Ok(LifecycleReview { evidence:evidence.clone(), nonce:r.get(0)?, action:LifecycleAction::parse(&r.get::<_,String>(3)?)?, reviewed:r.get(4)?, expires:r.get(5)?, next_due:r.get(6)?, next_label:r.get(7)? })
    })?;
    if now < review.reviewed
        || now >= review.expires
        || review.expires != review.reviewed.checked_add(300).ok_or_else(invalid)?
    {
        return Err(invalid());
    }
    // Interval target is intentionally fixed at review time, never shifted by a
    // confirm click. Named-zone targets are re-resolved to catch timezone drift.
    let target = lifecycle_target(c, &review.evidence, review.action, review.reviewed)?;
    if target != (review.next_due, review.next_label.clone())
        || (review.action == LifecycleAction::Resume && review.next_due <= now)
    {
        return Err(invalid());
    }
    Ok(review)
}
/// Savepoint protects callers that catch an error and still commit their outer
/// transaction: receipt failure rolls back schedule, revision, pruning and nonce.
pub fn confirm_lifecycle(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &LifecycleReview,
    now: u64,
) -> rusqlite::Result<LifecycleReceipt> {
    tx.execute_batch("SAVEPOINT schedule_lifecycle_confirm")?;
    let result = (|| {
        let stored = load_lifecycle_review(tx, bot, chat, &review.evidence.schedule, now)?;
        if stored != *review {
            return Err(invalid());
        }
        let s = &review.evidence.schedule;
        let after = match review.action {
            LifecycleAction::Pause => "paused",
            LifecycleAction::Resume => "pending",
            LifecycleAction::Cancel => "cancelled",
        };
        if tx.execute(
            "DELETE FROM schedule_lifecycle_reviews WHERE schedule_id=? AND nonce=?",
            params![s.id, review.nonce],
        )? != 1
        {
            return Err(invalid());
        }
        if tx.execute(
            "UPDATE scheduled_proposals SET status=?,due=? WHERE id=?",
            params![after, review.next_due, s.id],
        )? != 1
        {
            return Err(invalid());
        }
        tx.execute(
            "UPDATE schedule_lifecycle_state SET total=total+1 WHERE schedule_id=?",
            [s.id],
        )?;
        let ordinal = tx.query_row(
            "SELECT total FROM schedule_lifecycle_state WHERE schedule_id=?",
            [s.id],
            |r| r.get(0),
        )?;
        let receipt = LifecycleReceipt {
            ordinal,
            action: review.action,
            reviewed: review.reviewed,
            confirmed: now,
            before_status: s.status.clone(),
            after_status: after.into(),
            before_due: s.due,
            after_due: review.next_due,
            nonce: review.nonce.clone(),
            evidence_digest: review.evidence.digest.clone(),
        };
        tx.execute("INSERT INTO schedule_lifecycle_receipts(schedule_id,ordinal,nonce,action,reviewed,confirmed,before_status,after_status,before_due,after_due,digest) VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![s.id,ordinal,receipt.nonce,receipt.action.key(),receipt.reviewed,now,receipt.before_status,receipt.after_status,receipt.before_due,receipt.after_due,receipt.evidence_digest])?;
        tx.execute(
            "DELETE FROM schedule_lifecycle_receipts WHERE schedule_id=? AND ordinal<=?",
            params![s.id, ordinal - LIFECYCLE_HISTORY as i64],
        )?;
        Ok(receipt)
    })();
    match result {
        Ok(v) => {
            tx.execute_batch("RELEASE schedule_lifecycle_confirm")?;
            Ok(v)
        }
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO schedule_lifecycle_confirm; RELEASE schedule_lifecycle_confirm",
            )?;
            Err(e)
        }
    }
}
pub fn lifecycle_history(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Schedule,
) -> rusqlite::Result<LifecycleHistory> {
    lifecycle_evidence(c, bot, chat, expected)?;
    let (total, legacy_unknown) = c.query_row(
        "SELECT total,legacy_unknown FROM schedule_lifecycle_state WHERE schedule_id=?",
        [expected.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut q=c.prepare("SELECT ordinal,action,reviewed,confirmed,before_status,after_status,before_due,after_due,nonce,digest FROM schedule_lifecycle_receipts WHERE schedule_id=? ORDER BY ordinal DESC LIMIT 32")?;
    let receipts = q
        .query_map([expected.id], |r| {
            Ok(LifecycleReceipt {
                ordinal: r.get(0)?,
                action: LifecycleAction::parse(&r.get::<_, String>(1)?)?,
                reviewed: r.get(2)?,
                confirmed: r.get(3)?,
                before_status: r.get(4)?,
                after_status: r.get(5)?,
                before_due: r.get(6)?,
                after_due: r.get(7)?,
                nonce: r.get(8)?,
                evidence_digest: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(LifecycleHistory {
        schedule_id: expected.id,
        total,
        legacy_unknown,
        receipts,
    })
}
/// Native contextual card. Lead supplies State handlers; rendering never mutates
/// storage. Confirm carries the exact displayed review, not just schedule ID.
pub fn lifecycle_card<S: 'static>(
    kit: &rune_kit::Kit,
    schedule: &Schedule,
    ui: &LifecycleUi,
    prepare: fn(&mut S, &Schedule, LifecycleAction),
    confirm: fn(&mut S, &LifecycleReview),
    discard: fn(&mut S),
) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let mut card = col()
        .w_full()
        .gap(6.)
        .padding(12.)
        .radius(12.)
        .fill(kit.c.layer_01)
        .child(
            text("Scheduled proposal lifecycle · no dispatch")
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base)
                .wrap_anywhere(),
        );
    for action in [
        LifecycleAction::Pause,
        LifecycleAction::Resume,
        LifecycleAction::Cancel,
    ] {
        if (action == LifecycleAction::Pause && schedule.status == "pending")
            || (action == LifecycleAction::Resume && schedule.status == "paused")
            || (action == LifecycleAction::Cancel
                && matches!(schedule.status.as_str(), "pending" | "paused"))
        {
            let s = schedule.clone();
            card = card.child(
                Button::new(format!("Review {}", action.key()))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |state: &mut S| prepare(state, &s, action))
                    .build(kit)
                    .key(format!(
                        "schedule-lifecycle-{}-{}",
                        schedule.id,
                        action.key()
                    ))
                    .h(44.)
                    .press_on_return(),
            );
        }
    }
    if let Some(r) = ui
        .review
        .as_ref()
        .filter(|r| r.evidence.schedule == *schedule)
    {
        let s = &r.evidence.schedule;
        card=card.child(text(format!("{} schedule #{} · agent #{} · chat #{}\nStatus {} · due UTC {} · interval {:?}\nOperation {}\nExact payload: {}\nExact named rule: {}\n{}\n{} recorded occurrence links; newest {} below\n{}\nReview UTC {} to {} (five minutes). Existing runs, approvals and quarantine remain; no backfill or unknown-outcome replay.",r.action.key(),s.id,s.bot,s.chat,s.status,s.due,s.interval,s.operation.label(),s.payload,r.evidence.rule.as_deref().unwrap_or("none"),r.evidence.current_run,r.evidence.total_occurrences,r.evidence.recent.len(),r.next_label,r.reviewed,r.expires)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
        card = card.child(
            text(format!(
                "Exact full evidence SHA-256: {}",
                r.evidence
                    .digest
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            ))
            .font(kit.ty.small)
            .wrap_anywhere(),
        );
        card = card.child(text(r.evidence.lineage).font(kit.ty.small).wrap_anywhere());
        for line in &r.evidence.recent {
            card = card.child(text(line).font(kit.ty.small).wrap_anywhere());
        }
        let review = r.clone();
        card = card
            .child(
                Button::new(format!("Confirm {} of this exact schedule", r.action.key()))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |state: &mut S| confirm(state, &review))
                    .build(kit)
                    .key(format!("schedule-lifecycle-confirm-{}", s.id))
                    .h(44.)
                    .press_on_return(),
            )
            .child(
                Button::new("Discard lifecycle review")
                    .on_press(discard)
                    .build(kit)
                    .key(format!("schedule-lifecycle-discard-{}", s.id))
                    .h(44.)
                    .press_on_return(),
            );
    }
    if let Some(h) = ui.history.as_ref().filter(|h| h.schedule_id == schedule.id) {
        card = card.child(
            text(format!(
                "{} reviewed transitions recorded · {} shown · legacy history {}",
                h.total,
                h.receipts.len(),
                if h.legacy_unknown {
                    "unknown"
                } else {
                    "no earlier legacy evidence"
                }
            ))
            .font(kit.ty.small)
            .wrap_anywhere(),
        );
        for r in &h.receipts {
            card = card.child(
                text(format!(
                    "#{} · {} · confirmed UTC {} · {} → {} · due {} → {}",
                    r.ordinal,
                    r.action.key(),
                    r.confirmed,
                    r.before_status,
                    r.after_status,
                    r.before_due,
                    r.after_due
                ))
                .font(kit.ty.small)
                .wrap_anywhere(),
            );
        }
    }
    if let Some(n) = &ui.notice {
        card = card.child(text(n).font(kit.ty.small).wrap_anywhere());
    }
    card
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
    let zoned = crate::zoned_calendar::rule(tx, id)?;
    let cron = cron_rule(tx, id)?;
    if cron.is_some() && zoned.is_some() {
        return Err(invalid());
    }
    if !pause {
        let interval: bool = tx.query_row(
            "SELECT interval_secs IS NOT NULL FROM scheduled_proposals WHERE id=? AND bot_id=?",
            params![id, bot],
            |r| r.get(0),
        )?;
        if (zoned.is_some() || cron.is_some() || interval) && unresolved_occurrence(tx, id, bot)? {
            return Err(invalid());
        }
    }
    let changed = if pause {
        tx.execute("UPDATE scheduled_proposals SET status='paused' WHERE id=? AND bot_id=? AND status='pending'",params![id,bot])?
    } else if let Some(rule) = cron.as_ref() {
        let next = rule
            .next_after(i64::try_from(now).map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
        tx.execute("UPDATE scheduled_proposals SET status='pending',due=? WHERE id=? AND bot_id=? AND status='paused'",params![next.due,id,bot])?
    } else if let Some(rule) = zoned {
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
/// Latest reviewed occurrence in [first, now], without enumerating missed slots.
/// The predicate "next occurrence at or after t is elapsed" is monotone.
/// Search at most 38 timestamp bits over the supported UTC range. The caller
/// verifies the stored first due and the next future occurrence before use.
fn latest_elapsed(
    first: u64,
    now: u64,
    mut next_after: impl FnMut(i64) -> Result<crate::zoned_calendar::Occurrence, String>,
) -> rusqlite::Result<u64> {
    if first == 0 || first > now || now > MAX_TIMESTAMP {
        return Err(invalid());
    }
    let mut lo = first;
    let mut hi = now;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let candidate = next_after(mid as i64 - 1).map_err(|_| invalid())?;
        let due = u64::try_from(candidate.due).map_err(|_| invalid())?;
        if due < mid || due > MAX_TIMESTAMP {
            return Err(invalid());
        }
        if due <= now {
            lo = due;
        } else {
            hi = mid - 1;
        }
    }
    Ok(lo)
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
        // A malformed persisted rule must not propagate: this row is the
        // earliest due on every poll, so an error would exit the worker,
        // exhaust the systemd restart burst, and starve every later
        // schedule after each service restart. Pause fail-closed, exactly
        // like conflicting or invalid-identity rules below; the lifecycle
        // cancel safety stop remains available for the paused row.
        let cron = match cron_rule(&tx, s.id) {
            Ok(v) => v,
            Err(rusqlite::Error::InvalidQuery) => {
                tx.execute(
                    "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                    [s.id],
                )?;
                tx.commit()?;
                return Ok(true);
            }
            Err(e) => return Err(e),
        };
        let zoned = match crate::zoned_calendar::rule(&tx, s.id) {
            Ok(v) => v,
            Err(rusqlite::Error::InvalidQuery) => {
                tx.execute(
                    "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                    [s.id],
                )?;
                tx.commit()?;
                return Ok(true);
            }
            Err(e) => return Err(e),
        };
        if cron.is_some() && zoned.is_some() {
            tx.execute(
                "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                [s.id],
            )?;
            tx.commit()?;
            return Ok(true);
        }
        let next = if let Some(rule) = cron.as_ref() {
            if s.interval.is_some()
                || !rule
                    .next_after(s.due as i64 - 1)
                    .is_ok_and(|o| o.due as u64 == s.due)
            {
                tx.execute(
                    "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                    [s.id],
                )?;
                tx.commit()?;
                return Ok(true);
            }
            match rule.next_after(i64::try_from(now).map_err(|_| invalid())?) {
                Ok(o) => Some(u64::try_from(o.due).map_err(|_| invalid())?),
                Err(_) => {
                    tx.execute(
                        "UPDATE scheduled_proposals SET status='failed' WHERE id=?",
                        [s.id],
                    )?;
                    tx.commit()?;
                    return Ok(true);
                }
            }
        } else {
            match zoned.as_ref() {
                Some(rule) => {
                    if !rule.next_after(s.due as i64 - 1).is_ok_and(|o| {
                        o.due as u64 == s.due
                            && crate::zoned_calendar::validate_identity(rule, s.bot, s.id, &o)
                                .is_ok()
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
                            if crate::zoned_calendar::validate_identity(rule, s.bot, s.id, &o)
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
                None => s.interval.map(|interval| {
                    let skipped = now.saturating_sub(s.due) / interval;
                    s.due
                        .saturating_add(skipped.saturating_add(1).saturating_mul(interval))
                }),
            }
        };
        if next.is_some_and(|due| due > MAX_TIMESTAMP) {
            tx.execute("INSERT OR IGNORE INTO schedule_quarantine(schedule_id,reason) VALUES(?,'Next occurrence exceeds supported timestamp range.')",[s.id])?;
            tx.commit()?;
            return Ok(true);
        }
        if next.is_some() && unresolved_occurrence(&tx, s.id, s.bot)? {
            tx.execute(
                "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                [s.id],
            )?;
            tx.commit()?;
            return Ok(true);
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
            // Do not mutate old reviewed/approved occurrences. Only a NEW
            // proposal after an idle outage is bound to the latest elapsed
            // instant, and all earlier missed instants stay unexecuted.
            let occurrence = if let Some(rule) = cron.as_ref() {
                latest_elapsed(s.due, now, |after| rule.next_after(after))
            } else if let Some(rule) = zoned.as_ref() {
                latest_elapsed(s.due, now, |after| {
                    let o = rule.next_after(after)?;
                    crate::zoned_calendar::validate_identity(rule, s.bot, s.id, &o)?;
                    Ok(o)
                })
            } else if let Some(interval) = s.interval {
                Ok(s.due + ((now - s.due) / interval) * interval)
            } else {
                Ok(s.due)
            };
            let due = match occurrence {
                Ok(due) if due >= s.due && due <= now && due <= MAX_TIMESTAMP => due,
                _ => {
                    tx.execute(
                        "UPDATE scheduled_proposals SET status='failed' WHERE id=?",
                        [s.id],
                    )?;
                    tx.commit()?;
                    return Ok(true);
                }
            };
            // An already recorded instant must never produce a second run.
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM scheduled_occurrences WHERE schedule_id=? AND due=?)",
                params![s.id, due],
                |r| r.get::<_, bool>(0),
            )? {
                tx.execute(
                    "UPDATE scheduled_proposals SET status='paused' WHERE id=?",
                    [s.id],
                )?;
                tx.commit()?;
                return Ok(true);
            }
            tx.execute_batch("SAVEPOINT schedule_proposal")?;
            match runs::insert_proposal(&tx, s.bot, s.chat, s.operation, &s.payload, None) {
                Ok(run) => {
                    tx.execute_batch("RELEASE schedule_proposal")?;
                    tx.execute(
                        "INSERT INTO scheduled_occurrences(schedule_id,due,run_id) VALUES(?,?,?)",
                        params![s.id, due, run.id],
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

    // These tests are authored for lead integration; C101-D does not run cargo.
    fn lifecycle_fixture(recurring: bool) -> (std::path::PathBuf, Connection, i64) {
        let path = std::env::temp_dir().join(format!(
            "tara-lifecycle-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        let mut c = Connection::open(&path).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        migrate_lifecycle(&tx).unwrap();
        create(
            &tx,
            0,
            chat,
            if recurring {
                "60 note: lifecycle"
            } else {
                "5 note: one shot"
            },
            1000,
            recurring,
        )
        .unwrap();
        tx.commit().unwrap();
        assert!(lifecycle_ready(&c).unwrap());
        (path, c, chat)
    }
    fn selected(c: &Connection) -> Schedule {
        list(c).unwrap().valid.remove(0)
    }
    fn review(c: &mut Connection, chat: i64, action: LifecycleAction, now: u64) -> LifecycleReview {
        let s = selected(c);
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let r = prepare_lifecycle(&tx, 0, chat, &s, action, now).unwrap();
        tx.commit().unwrap();
        r
    }
    fn confirm(
        c: &mut Connection,
        chat: i64,
        r: &LifecycleReview,
        now: u64,
    ) -> rusqlite::Result<LifecycleReceipt> {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = confirm_lifecycle(&tx, 0, chat, r, now);
        // Deliberately commit even on errors to test the internal savepoint.
        tx.commit()?;
        result
    }
    fn remove_fixture(path: std::path::PathBuf, c: Connection) {
        drop(c);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn lifecycle_interval_exact_future_resume_nonce_receipt_and_restart() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        assert!(
            !lifecycle_history(&c, 0, chat, &selected(&c))
                .unwrap()
                .legacy_unknown
        );
        let pause_review = review(&mut c, chat, LifecycleAction::Pause, 1001);
        assert_eq!(selected(&c).status, "pending");
        let receipt = confirm(&mut c, chat, &pause_review, 1002).unwrap();
        assert_eq!(
            (
                receipt.before_status.as_str(),
                receipt.after_status.as_str()
            ),
            ("pending", "paused")
        );
        assert!(confirm(&mut c, chat, &pause_review, 1003).is_err());
        assert!(!tick(&mut c, 2000).unwrap());
        let resume = review(&mut c, chat, LifecycleAction::Resume, 2000);
        assert_eq!(resume.next_due, 2060);
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        assert_eq!(
            load_lifecycle_review(&tx, 0, chat, &selected(&tx), 2001).unwrap(),
            resume
        );
        tx.commit().unwrap();
        let r = confirm(&mut c, chat, &resume, 2001).unwrap();
        assert_eq!(r.after_due, 2060); // Fixed reviewed time; no silent shift.
        assert!(!tick(&mut c, 2059).unwrap());
        assert!(tick(&mut c, 2060).unwrap());
        let current = selected(&c);
        assert!(current.run.is_some());
        let cancel = review(&mut c, chat, LifecycleAction::Cancel, 2061);
        confirm(&mut c, chat, &cancel, 2062).unwrap();
        assert_eq!(selected(&c).run, current.run);
        assert!(!tick(&mut c, 10000).unwrap());
        let h = lifecycle_history(&c, 0, chat, &selected(&c)).unwrap();
        assert_eq!(h.total, 3);
        assert_eq!(h.receipts[0].after_status, "cancelled");
        assert_eq!(h.receipts[0].evidence_digest, cancel.evidence.digest);
        assert_eq!(h.receipts[2], receipt);
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_one_shot_preserves_future_due_and_rejects_overdue_replacement() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        let p = review(&mut c, chat, LifecycleAction::Pause, 1001);
        confirm(&mut c, chat, &p, 1001).unwrap();
        let r = review(&mut c, chat, LifecycleAction::Resume, 1002);
        assert_eq!(r.next_due, 1005);
        assert!(r.next_label.contains("Keep existing one-shot"));
        assert!(confirm(&mut c, chat, &r, 1005).is_err());
        let s = selected(&c);
        let tx = c.transaction().unwrap();
        assert!(prepare_lifecycle(&tx, 0, chat, &s, LifecycleAction::Resume, 1005).is_err());
        tx.commit().unwrap();
        assert_eq!(selected(&c).status, "paused");
        assert_eq!(
            c.query_row("SELECT count(*) FROM agent_runs", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        let stop = review(&mut c, chat, LifecycleAction::Cancel, 1006);
        confirm(&mut c, chat, &stop, 1006).unwrap();
        remove_fixture(path, c);
        let (path, mut c, chat) = lifecycle_fixture(false);
        let p = review(&mut c, chat, LifecycleAction::Pause, 1001);
        confirm(&mut c, chat, &p, 1001).unwrap();
        let r = review(&mut c, chat, LifecycleAction::Resume, 1002);
        confirm(&mut c, chat, &r, 1003).unwrap();
        assert_eq!(selected(&c).due, 1005);
        assert!(tick(&mut c, 1005).unwrap());
        assert_eq!(selected(&c).status, "proposed");
        assert!(confirm(&mut c, chat, &r, 1004).is_err());
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_named_zone_exact_dst_next_and_rule_byte_fence() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        let rule = crate::zoned_calendar::Rule::parse(
            "2027-03-07 02:30\nweekly forever",
            "America/Chicago;earlier;skip",
        )
        .unwrap()
        .unwrap();
        let first = rule.next_after(0).unwrap();
        c.execute(
            "UPDATE scheduled_proposals SET interval_secs=NULL,due=?",
            [first.due],
        )
        .unwrap();
        let id = selected(&c).id;
        let raw = serde_json::to_string(&rule).unwrap();
        c.execute(
            "INSERT INTO zoned_schedule_rules VALUES(?,?)",
            params![id, raw],
        )
        .unwrap();
        let p = review(&mut c, chat, LifecycleAction::Pause, first.due as u64 - 1);
        confirm(&mut c, chat, &p, first.due as u64 - 1).unwrap();
        let now = first.due as u64 + 1;
        let r = review(&mut c, chat, LifecycleAction::Resume, now);
        let next = rule.next_after(now as i64).unwrap();
        assert_eq!(r.next_due, next.due as u64);
        assert!(r.next_label.contains(&next.label));
        // March 14 is a DST gap; weekly recurrence skips it.
        assert!(r.next_label.contains("2027-03-21"));
        c.execute(
            "UPDATE zoned_schedule_rules SET rule=?",
            [format!(" {raw}")],
        )
        .unwrap();
        assert!(confirm(&mut c, chat, &r, now + 1).is_err());
        let r = review(&mut c, chat, LifecycleAction::Resume, now + 2);
        confirm(&mut c, chat, &r, now + 3).unwrap();
        assert_eq!(selected(&c).due, next.due as u64);
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_unknown_and_legacy_evidence_allow_safety_stop_only() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        tick(&mut c, 1060).unwrap();
        let id = selected(&c).run.unwrap();
        c.execute("UPDATE agent_runs SET status='unknown' WHERE id=?", [id])
            .unwrap();
        let p = review(&mut c, chat, LifecycleAction::Pause, 1061);
        assert!(p.evidence.current_run.contains("unknown"));
        confirm(&mut c, chat, &p, 1062).unwrap();
        let s = selected(&c);
        let tx = c.transaction().unwrap();
        assert!(prepare_lifecycle(&tx, 0, chat, &s, LifecycleAction::Resume, 1063).is_err());
        tx.commit().unwrap();
        // Legacy latest-run pointer without an occurrence link is retained.
        c.execute("DELETE FROM scheduled_occurrences", []).unwrap();
        let stop = review(&mut c, chat, LifecycleAction::Cancel, 1064);
        confirm(&mut c, chat, &stop, 1065).unwrap();
        assert_eq!(
            runs::find(&c, id).unwrap().unwrap().status,
            runs::Status::OutcomeUnknown
        );
        assert_eq!(selected(&c).run, Some(id));
        assert!(!tick(&mut c, 9999).unwrap());
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_preserves_approved_run_and_worker_claim_fences() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        tick(&mut c, 1060).unwrap();
        let id = selected(&c).run.unwrap();
        let run = runs::find(&c, id).unwrap().unwrap();
        runs::decide(&mut c, 0, &run, runs::Decision::Approve).unwrap();
        let approved = runs::find(&c, id).unwrap().unwrap();
        assert!(runs::approval_matches(&c, &approved).unwrap());
        let p = review(&mut c, chat, LifecycleAction::Pause, 1061);
        confirm(&mut c, chat, &p, 1062).unwrap();
        let r = review(&mut c, chat, LifecycleAction::Resume, 2000);
        confirm(&mut c, chat, &r, 2001).unwrap();
        tick(&mut c, r.next_due).unwrap();
        assert_eq!(selected(&c).run, Some(id));
        assert_eq!(runs::find(&c, id).unwrap().unwrap(), approved);
        assert!(runs::approval_matches(&c, &approved).unwrap());
        assert_eq!(
            c.query_row("SELECT count(*) FROM scheduled_occurrences", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        let stop = review(&mut c, chat, LifecycleAction::Cancel, 2061);
        confirm(&mut c, chat, &stop, 2061).unwrap();
        assert_eq!(runs::find(&c, id).unwrap().unwrap(), approved);
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_transition_matrix_and_forged_review_denial() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        for (status, allowed) in [
            (
                "pending",
                vec![LifecycleAction::Pause, LifecycleAction::Cancel],
            ),
            (
                "paused",
                vec![LifecycleAction::Resume, LifecycleAction::Cancel],
            ),
            ("cancelled", vec![]),
            ("failed", vec![]),
        ] {
            c.execute("UPDATE scheduled_proposals SET status=?", [status])
                .unwrap();
            let s = selected(&c);
            let tx = c.transaction().unwrap();
            for action in [
                LifecycleAction::Pause,
                LifecycleAction::Resume,
                LifecycleAction::Cancel,
            ] {
                assert_eq!(
                    prepare_lifecycle(&tx, 0, chat, &s, action, 1001).is_ok(),
                    allowed.contains(&action),
                    "{status} {action:?}"
                );
            }
            tx.commit().unwrap();
        }
        c.execute("UPDATE scheduled_proposals SET status='pending'", [])
            .unwrap();
        let p = review(&mut c, chat, LifecycleAction::Pause, 1001);
        let mut forged = p.clone();
        forged.action = LifecycleAction::Cancel;
        assert!(confirm(&mut c, chat, &forged, 1002).is_err());
        forged = p.clone();
        forged.nonce.push('x');
        assert!(confirm(&mut c, chat, &forged, 1002).is_err());
        forged = p.clone();
        forged.next_due += 1;
        assert!(confirm(&mut c, chat, &forged, 1002).is_err());
        confirm(&mut c, chat, &p, 1002).unwrap();
        let s = selected(&c);
        let tx = c.transaction().unwrap();
        assert!(prepare_lifecycle(&tx, 0, chat, &s, LifecycleAction::Cancel, 0).is_err());
        assert!(
            prepare_lifecycle(&tx, 0, chat, &s, LifecycleAction::Cancel, MAX_TIMESTAMP).is_err()
        );
        tx.commit().unwrap();
        // Unsupported named rules cannot grant resume, but still permit a stop.
        c.execute(
            "INSERT INTO zoned_schedule_rules VALUES(?,'malformed legacy rule')",
            [s.id],
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        assert!(prepare_lifecycle(&tx, 0, chat, &s, LifecycleAction::Resume, 1003).is_err());
        tx.commit().unwrap();
        let stop = review(&mut c, chat, LifecycleAction::Cancel, 1004);
        confirm(&mut c, chat, &stop, 1004).unwrap();
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_binds_all_occurrences_approvals_and_current_runs() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        for _ in 0..34 {
            let s = selected(&c);
            tick(&mut c, s.due).unwrap();
            let r = runs::find(&c, selected(&c).run.unwrap()).unwrap().unwrap();
            runs::decide(&mut c, 0, &r, runs::Decision::Deny).unwrap();
        }
        let now = selected(&c).due - 1;
        let p = review(&mut c, chat, LifecycleAction::Pause, now);
        assert_eq!(p.evidence.recent.len(), 32);
        assert_eq!(p.evidence.total_occurrences, 34);
        // Equal-count swap outside the displayed window must invalidate review.
        c.execute("UPDATE scheduled_occurrences SET due=due+1 WHERE run_id=(SELECT min(run_id) FROM scheduled_occurrences)",[]).unwrap();
        assert!(confirm(&mut c, chat, &p, now).is_err());
        let p = review(&mut c, chat, LifecycleAction::Pause, now);
        let id = selected(&c).run.unwrap();
        c.execute(
            "INSERT INTO agent_run_approvals(run_id,snapshot_digest) VALUES(?,zeroblob(32))",
            [id],
        )
        .unwrap();
        assert!(confirm(&mut c, chat, &p, now).is_err());
        let p = review(&mut c, chat, LifecycleAction::Pause, now);
        c.execute("UPDATE agent_runs SET status='cancelled' WHERE id=?", [id])
            .unwrap();
        assert!(confirm(&mut c, chat, &p, now).is_err());
        let p = review(&mut c, chat, LifecycleAction::Pause, now);
        confirm(&mut c, chat, &p, now).unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM scheduled_occurrences", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            34
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM agent_run_approvals", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_exact_scope_archive_quarantine_stale_nonce_and_expiry() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        let p = review(&mut c, chat, LifecycleAction::Pause, 1001);
        let s = selected(&c);
        let tx = c.transaction().unwrap();
        assert!(prepare_lifecycle(&tx, 1, chat, &s, LifecycleAction::Pause, 1002).is_err());
        assert!(prepare_lifecycle(&tx, 0, chat + 1, &s, LifecycleAction::Pause, 1002).is_err());
        assert!(confirm_lifecycle(&tx, 1, chat, &p, 1002).is_err());
        assert!(confirm_lifecycle(&tx, 0, chat + 1, &p, 1002).is_err());
        tx.commit().unwrap();
        assert!(confirm(&mut c, chat, &p, 1000).is_err());
        assert!(confirm(&mut c, chat, &p, 1301).is_err());
        let replacement = review(&mut c, chat, LifecycleAction::Pause, 1002);
        assert!(confirm(&mut c, chat, &p, 1003).is_err());
        c.execute(
            "INSERT INTO archived_conversations(chat_id) VALUES(?)",
            [chat],
        )
        .unwrap();
        assert!(confirm(&mut c, chat, &replacement, 1003).is_err());
        c.execute("DELETE FROM archived_conversations", []).unwrap();
        c.execute(
            "INSERT INTO schedule_quarantine(schedule_id,reason) VALUES(?,'fixture')",
            [s.id],
        )
        .unwrap();
        assert!(confirm(&mut c, chat, &replacement, 1003).is_err());
        c.execute("DELETE FROM schedule_quarantine", []).unwrap();
        // ABA direct lifecycle changes still increment the durable revision.
        c.execute("UPDATE scheduled_proposals SET status='paused'", [])
            .unwrap();
        c.execute("UPDATE scheduled_proposals SET status='pending'", [])
            .unwrap();
        assert!(confirm(&mut c, chat, &replacement, 1003).is_err());
        let p = review(&mut c, chat, LifecycleAction::Pause, 1004);
        c.execute(
            "UPDATE scheduled_proposals SET payload='changed exact payload'",
            [],
        )
        .unwrap();
        assert!(confirm(&mut c, chat, &p, 1005).is_err());
        assert_eq!(selected(&c).status, "pending");
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_receipt_failure_rolls_back_even_if_outer_transaction_commits() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        let p = review(&mut c, chat, LifecycleAction::Pause, 1001);
        c.execute_batch("CREATE TRIGGER fixture_receipt_fail BEFORE INSERT ON schedule_lifecycle_receipts BEGIN SELECT RAISE(ABORT,'fixture receipt unavailable'); END;").unwrap();
        assert!(confirm(&mut c, chat, &p, 1002).is_err());
        assert_eq!(selected(&c), p.evidence.schedule);
        assert_eq!(
            load_lifecycle_review(&c, 0, chat, &selected(&c), 1002).unwrap(),
            p
        );
        assert_eq!(
            lifecycle_history(&c, 0, chat, &selected(&c)).unwrap().total,
            0
        );
        c.execute_batch("DROP TRIGGER fixture_receipt_fail")
            .unwrap();
        let receipt = confirm(&mut c, chat, &p, 1003).unwrap();
        assert_eq!(receipt.ordinal, 1);
        let r = review(&mut c, chat, LifecycleAction::Resume, 1004);
        let tx = c.transaction().unwrap();
        confirm_lifecycle(&tx, 0, chat, &r, 1005).unwrap();
        tx.rollback().unwrap();
        assert_eq!(selected(&c).status, "paused");
        assert_eq!(
            lifecycle_history(&c, 0, chat, &selected(&c)).unwrap().total,
            1
        );
        assert_eq!(
            load_lifecycle_review(&c, 0, chat, &selected(&c), 1005).unwrap(),
            r
        );
        remove_fixture(path, c);
    }
    #[test]
    fn lifecycle_bounded_history_capacity_stop_and_legacy_migration() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        let original = selected(&c);
        let first = review(&mut c, chat, LifecycleAction::Pause, 1001);
        confirm(&mut c, chat, &first, 1001).unwrap();
        for n in 0..35 {
            let now = 1002 + n * 2;
            let r = review(&mut c, chat, LifecycleAction::Resume, now);
            confirm(&mut c, chat, &r, now).unwrap();
            let p = review(&mut c, chat, LifecycleAction::Pause, now + 1);
            confirm(&mut c, chat, &p, now + 1).unwrap();
        }
        let h = lifecycle_history(&c, 0, chat, &selected(&c)).unwrap();
        assert_eq!(h.total, 71);
        assert_eq!(h.receipts.len(), 32);
        assert_eq!(h.receipts.last().unwrap().ordinal, 40);
        assert!(confirm(&mut c, chat, &first, 1073).is_err());
        // Active schedule quota and a full history cannot prevent safety stop.
        let tx = c.transaction().unwrap();
        for _ in 0..99 {
            create(&tx, 0, chat, "60 note: capacity", 1080, true).unwrap();
        }
        assert!(create(&tx, 0, chat, "60 note: full", 1080, true).is_err());
        let s=tx.query_row("SELECT id,bot_id,chat_id,due,operation,payload,status,run_id,interval_secs FROM scheduled_proposals WHERE id=?",[original.id],row).unwrap();
        let stop = prepare_lifecycle(&tx, 0, chat, &s, LifecycleAction::Cancel, 1080).unwrap();
        confirm_lifecycle(&tx, 0, chat, &stop, 1080).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM schedule_lifecycle_receipts WHERE schedule_id=?",
                [original.id],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
            32
        );
        // An upgraded pre-component schedule explicitly retains legacy unknown.
        let tx = c.transaction().unwrap();
        tx.execute_batch("DROP TRIGGER schedule_lifecycle_insert")
            .unwrap();
        // Simulate a retained row created before this component existed.
        tx.execute("INSERT INTO scheduled_proposals(bot_id,chat_id,due,operation,payload,status) VALUES(0,?,2000,'draft_note','legacy','cancelled')",[chat]).unwrap();
        let legacy_id = tx.last_insert_rowid();
        migrate_lifecycle(&tx).unwrap();
        migrate_lifecycle(&tx).unwrap();
        tx.commit().unwrap();
        assert!(
            c.query_row(
                "SELECT legacy_unknown FROM schedule_lifecycle_state WHERE schedule_id=?",
                [legacy_id],
                |r| r.get::<_, bool>(0)
            )
            .unwrap()
        );
        assert_eq!(
            c.query_row(
                "SELECT total FROM schedule_lifecycle_state WHERE schedule_id=?",
                [original.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            72
        );
        remove_fixture(path, c);
    }

    fn edit_fixture() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO chats VALUES(10,0),(11,1); CREATE TABLE agent_runs(id INTEGER PRIMARY KEY,status TEXT,payload TEXT); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);").unwrap();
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
    fn edit_rejects_archived_originating_chat() {
        let mut c = edit_fixture();
        let tx = c.transaction().unwrap();
        let expected = list(&tx).unwrap().valid.remove(0);
        tx.execute("INSERT INTO archived_conversations(chat_id) VALUES(10)", [])
            .unwrap();
        assert!(edit(&tx, 0, &expected, "120 note: archived", 101, false).is_err());
        assert_eq!(list(&tx).unwrap().valid, vec![expected.clone()]);
        tx.execute("DELETE FROM archived_conversations", [])
            .unwrap();
        edit(&tx, 0, &expected, "120 note: unarchived", 101, false).unwrap();
        assert_eq!(list(&tx).unwrap().valid[0].payload, "unarchived");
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

    #[test]
    fn dot_coalesce_due_03_latest_idle_cron_and_interval_only() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        let first = 1_797_202_380u64;
        let latest = first + 180;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        cancel(&tx, 0, selected(&tx).id).unwrap();
        create_cron(
            &tx,
            0,
            chat,
            "* * * * * | UTC | earlier | note: latest cron",
            first - 1,
        )
        .unwrap();
        create(&tx, 0, chat, "60 note: latest interval", first - 60, true).unwrap();
        tx.commit().unwrap();
        assert!(tick(&mut c, latest + 1).unwrap());
        assert!(tick(&mut c, latest + 1).unwrap());
        let rows: Vec<(i64, u64, u64, String)> = {
            let mut q=c.prepare("SELECT s.id,o.due,s.due,r.status FROM scheduled_occurrences o JOIN scheduled_proposals s ON s.id=o.schedule_id JOIN agent_runs r ON r.id=o.run_id ORDER BY s.id").unwrap();
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert_eq!(rows.len(), 2);
        for (_, due, next, status) in &rows {
            assert_eq!(
                (*due, *next, status.as_str()),
                (latest, latest + 60, "awaiting")
            );
        }
        assert!(!tick(&mut c, latest + 1).unwrap());
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        assert!(!tick(&mut c, latest + 1).unwrap());
        // Outstanding reviewed proposal is not silently moved to a later slot.
        assert!(tick(&mut c, latest + 181).unwrap());
        assert!(tick(&mut c, latest + 181).unwrap());
        assert_eq!(
            c.query_row(
                "SELECT COUNT(*) FROM scheduled_occurrences WHERE due=?",
                [latest],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM scheduled_occurrences", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn dot_coalesce_latest_named_rule_respects_fold_and_gap() {
        use jiff::{civil::DateTime, tz::TimeZone};
        let epoch = |value: &str| {
            value
                .parse::<DateTime>()
                .unwrap()
                .to_zoned(TimeZone::UTC)
                .unwrap()
                .timestamp()
                .as_second() as u64
        };
        let first = epoch("2027-11-06T06:30:00");
        let now = epoch("2027-11-07T07:31:00");
        let earlier =
            crate::schedule_cron::Rule::parse("30 1 * * *", "America/Chicago", "earlier").unwrap();
        let later =
            crate::schedule_cron::Rule::parse("30 1 * * *", "America/Chicago", "later").unwrap();
        assert_eq!(
            latest_elapsed(first, now, |t| earlier.next_after(t)).unwrap(),
            epoch("2027-11-07T06:30:00")
        );
        assert_eq!(
            latest_elapsed(first, now, |t| later.next_after(t)).unwrap(),
            epoch("2027-11-07T07:30:00")
        );
        let rule = crate::zoned_calendar::Rule {
            anchor: "2027-03-07 02:30".into(),
            zone: "America/Chicago;earlier;skip".into(),
            days: 7,
        };
        let first = epoch("2027-03-07T08:30:00");
        let now = epoch("2027-03-14T12:00:00");
        assert_eq!(
            latest_elapsed(first, now, |t| rule.next_after(t)).unwrap(),
            first
        );
        let now = epoch("2027-03-21T12:00:00");
        assert_eq!(
            latest_elapsed(first, now, |t| rule.next_after(t)).unwrap(),
            epoch("2027-03-21T07:30:00")
        );
    }

    #[test]
    fn cron_create_tick_coalesce_and_persist_next_due() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        // lifecycle_fixture seeds a one-shot due at 1005; isolate the cron clock assertions.
        let existing = selected(&tx);
        cancel(&tx, 0, existing.id).unwrap();
        create_cron(
            &tx,
            0,
            chat,
            "* * * * * | UTC | earlier | note: cron test",
            1000,
        )
        .unwrap();
        tx.commit().unwrap();
        let s = list(&c)
            .unwrap()
            .valid
            .into_iter()
            .find(|s| s.payload == "cron test")
            .unwrap();
        assert_eq!(s.due, 1020);
        assert_eq!(s.interval, None);
        assert_eq!(
            cron_rule(&c, s.id).unwrap().unwrap().expression,
            "* * * * *"
        );
        assert!(!tick(&mut c, 1019).unwrap());
        assert!(tick(&mut c, 1020).unwrap());
        let after = list(&c)
            .unwrap()
            .valid
            .into_iter()
            .find(|v| v.id == s.id)
            .unwrap();
        assert_eq!(after.due, 1080);
        assert!(after.run.is_some());
        let total: usize = c
            .query_row(
                "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
                [s.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(total, 1);
        let run = runs::find(&c, after.run.unwrap()).unwrap().unwrap();
        assert_eq!(run.status, runs::Status::AwaitingApproval);
        assert!(!runs::approval_matches(&c, &run).unwrap());
        // A missed long gap coalesces: only the next future minute is proposed.
        assert!(tick(&mut c, 5000).unwrap());
        let missed = list(&c)
            .unwrap()
            .valid
            .into_iter()
            .find(|v| v.id == s.id)
            .unwrap();
        assert_eq!(missed.due, 5040);
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        pause(&tx, 0, s.id, true, 5050).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            list(&c)
                .unwrap()
                .valid
                .into_iter()
                .find(|v| v.id == s.id)
                .unwrap()
                .status,
            "paused"
        );
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        pause(&tx, 0, s.id, false, 6000).unwrap();
        tx.commit().unwrap();
        let resumed = list(&c)
            .unwrap()
            .valid
            .into_iter()
            .find(|v| v.id == s.id)
            .unwrap();
        assert_eq!(resumed.due, 6060);
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        assert!(
            edit(&tx, 0, &resumed, "60 note: changed", 6001, true).is_err(),
            "cron rows cannot be edited as interval rows"
        );
        tx.commit().unwrap();
        remove_fixture(path, c);
    }

    #[test]
    fn named_cron_edit_exact_review_future_and_stale_denial() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        let tx = c.transaction().unwrap();
        let existing = selected(&tx);
        cancel(&tx, 0, existing.id).unwrap();
        create_cron(&tx, 0, chat, "* * * * * | UTC | earlier | note: old", 1000).unwrap();
        tx.commit().unwrap();
        let s = list(&c)
            .unwrap()
            .valid
            .into_iter()
            .find(|s| s.payload == "old")
            .unwrap();
        let old: String = c
            .query_row(
                "SELECT rule FROM schedule_cron_rules WHERE schedule_id=?",
                [s.id],
                |r| r.get(0),
            )
            .unwrap();
        let raw = "*/5 * * * * | UTC | later | note: new";
        let r = prepare_cron_edit(&c, 0, chat, &s, &old, raw, 1001).unwrap();
        assert_eq!(r.due, 1200);
        let tx = c.transaction().unwrap();
        assert!(confirm_cron_edit(&tx, 1, chat, &r, raw, 1002).is_err());
        assert!(
            confirm_cron_edit(
                &tx,
                0,
                chat,
                &r,
                "* * * * * | UTC | earlier | note: changed",
                1002
            )
            .is_err()
        );
        confirm_cron_edit(&tx, 0, chat, &r, raw, 1002).unwrap();
        tx.commit().unwrap();
        let current = list(&c)
            .unwrap()
            .valid
            .into_iter()
            .find(|candidate| candidate.id == s.id && candidate.payload == "new")
            .unwrap();
        assert_eq!(current.due, 1200);
        assert_eq!(
            cron_rule(&c, current.id).unwrap().unwrap().fold,
            crate::schedule_cron::Fold::Later
        );
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
                [current.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        let tx = c.transaction().unwrap();
        assert!(confirm_cron_edit(&tx, 0, chat, &r, raw, 1003).is_err());
        tx.commit().unwrap();
        remove_fixture(path, c);
    }
    #[test]
    fn cron_command_and_rule_validation_are_strict() {
        for bad in [
            "",
            "* * * * * | UTC | earlier",
            "* * * * * | UTC | earlier | note: x | extra",
            "60 * * * * | UTC | earlier | note: x",
            "* * * * * | Invalid/Zone | earlier | note: x",
            "* * * * * | UTC | nearest | note: x",
            "* * * * * | UTC | earlier | send: x",
            "* * * * * | UTC | earlier | note:",
        ] {
            assert!(parse_cron(bad).is_err(), "{bad}");
        }
        let (rule, op, payload) =
            parse_cron("0 9 * * 1-5 | Europe/Berlin | later | checklist: weekly").unwrap();
        assert_eq!(rule.expression, "0 9 * * 1-5");
        assert_eq!(op, Operation::DraftChecklist);
        assert_eq!(payload, "weekly");
    }
    #[test]
    fn cron_native_lifecycle_resume_and_exact_rule_review() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        {
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            create_cron(
                &tx,
                0,
                chat,
                "* * * * * | UTC | earlier | note: native cron",
                1000,
            )
            .unwrap();
            tx.commit().unwrap();
        }
        let s = selected(&c);
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let pause = prepare_lifecycle(&tx, 0, chat, &s, LifecycleAction::Pause, 1001).unwrap();
        tx.commit().unwrap();
        assert!(
            pause
                .evidence
                .rule
                .as_ref()
                .is_some_and(|r| r.contains("expression"))
        );
        confirm(&mut c, chat, &pause, 1002).unwrap();
        let paused = selected(&c);
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let resume =
            prepare_lifecycle(&tx, 0, chat, &paused, LifecycleAction::Resume, 5000).unwrap();
        tx.commit().unwrap();
        assert_eq!(resume.next_due, 5040);
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        assert_eq!(
            load_lifecycle_review(&c, 0, chat, &paused, 5001).unwrap(),
            resume
        );
        // A valid rule edit, even with the same next UTC instant, invalidates review.
        let mut rule = cron_rule(&c, s.id).unwrap().unwrap();
        rule.fold = crate::schedule_cron::Fold::Later;
        c.execute(
            "UPDATE schedule_cron_rules SET rule=? WHERE schedule_id=?",
            params![serde_json::to_string(&rule).unwrap(), s.id],
        )
        .unwrap();
        assert!(confirm(&mut c, chat, &resume, 5002).is_err());
        assert_eq!(selected(&c).status, "paused");
        remove_fixture(path, c);
    }
    #[test]
    fn cron_creation_rejects_archived_scope_and_bad_clock() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        let tx = c.transaction().unwrap();
        let raw = "* * * * * | UTC | earlier | note: synthetic";
        for now in [0, MAX_TIMESTAMP + 1] {
            assert!(create_cron(&tx, 0, chat, raw, now).is_err());
        }
        assert!(create_cron(&tx, 99, chat, raw, 1000).is_err());
        tx.execute(
            "INSERT INTO archived_conversations(chat_id) VALUES(?)",
            [chat],
        )
        .unwrap();
        assert!(create_cron(&tx, 0, chat, raw, 1000).is_err());
        tx.rollback().unwrap();
        remove_fixture(path, c);
    }
    #[test]
    fn interval_unknown_outcome_pauses_without_replay_or_resume_authority() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        assert!(tick(&mut c, 1060).unwrap());
        let before = selected(&c);
        let id = before.run.unwrap();
        c.execute("UPDATE agent_runs SET status='unknown' WHERE id=?", [id])
            .unwrap();
        let observed = inspect(&c, 0, chat, &before, 1061).unwrap();
        assert!(
            observed
                .next
                .contains("interval recurrence held by unresolved prior unknown outcome")
        );
        assert_eq!(observed.occurrences.len(), 1);
        assert_eq!(observed.occurrences[0].status, runs::Status::OutcomeUnknown);
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        assert!(tick(&mut c, 1120).unwrap());
        let paused = selected(&c);
        assert_eq!(paused.status, "paused");
        assert_eq!(paused.run, Some(id));
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
                [paused.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert!(!tick(&mut c, 5000).unwrap());
        let tx = c.transaction().unwrap();
        assert!(prepare_lifecycle(&tx, 0, chat, &paused, LifecycleAction::Resume, 5000).is_err());
        assert!(pause(&tx, 0, paused.id, false, 5000).is_err());
        tx.rollback().unwrap();
        remove_fixture(path, c);
    }
    #[test]
    fn historical_unknown_occurrence_fences_newer_interval_run() {
        let (path, mut c, chat) = lifecycle_fixture(true);
        assert!(tick(&mut c, 1060).unwrap());
        let first = selected(&c).run.unwrap();
        // Fixture reproduces an older database with multiple links: a known
        // failure permitted a fresh proposal, then historical evidence became
        // unresolved. Do not let the newer pointer hide that older unknown.
        c.execute("UPDATE agent_runs SET status='failed' WHERE id=?", [first])
            .unwrap();
        assert!(tick(&mut c, 1120).unwrap());
        let newer = selected(&c);
        assert_ne!(newer.run, Some(first));
        c.execute("UPDATE agent_runs SET status='unknown' WHERE id=?", [first])
            .unwrap();
        assert!(
            inspect(&c, 0, chat, &newer, 1121)
                .unwrap()
                .next
                .contains("interval recurrence held")
        );
        assert!(tick(&mut c, 1180).unwrap());
        let paused = selected(&c);
        assert_eq!(paused.status, "paused");
        assert_eq!(paused.run, newer.run);
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
                [paused.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
        let tx = c.transaction().unwrap();
        assert!(pause(&tx, 0, paused.id, false, 5000).is_err());
        assert!(prepare_lifecycle(&tx, 0, chat, &paused, LifecycleAction::Resume, 5000).is_err());
        tx.rollback().unwrap();
        remove_fixture(path, c);
    }
    #[test]
    fn cron_unknown_outcome_pauses_without_replay_or_resume_authority() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        {
            let tx = c.transaction().unwrap();
            cancel(&tx, 0, selected(&tx).id).unwrap();
            create_cron(
                &tx,
                0,
                chat,
                "* * * * * | UTC | earlier | note: unknown guard",
                1000,
            )
            .unwrap();
            tx.commit().unwrap();
        }
        assert!(tick(&mut c, 1020).unwrap());
        let id = selected(&c).run.unwrap();
        c.execute("UPDATE agent_runs SET status='unknown' WHERE id=?", [id])
            .unwrap();
        assert!(tick(&mut c, 1080).unwrap());
        let paused = selected(&c);
        assert_eq!(paused.status, "paused");
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
                [paused.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert!(!tick(&mut c, 5000).unwrap());
        let tx = c.transaction().unwrap();
        assert!(prepare_lifecycle(&tx, 0, chat, &paused, LifecycleAction::Resume, 5000).is_err());
        assert!(pause(&tx, 0, paused.id, false, 5000).is_err());
        tx.rollback().unwrap();
        remove_fixture(path, c);
    }
    #[test]
    fn conflicting_cron_and_named_rules_fail_closed() {
        let (path, mut c, chat) = lifecycle_fixture(false);
        {
            let tx = c.transaction().unwrap();
            cancel(&tx, 0, selected(&tx).id).unwrap();
            create_cron(
                &tx,
                0,
                chat,
                "* * * * * | UTC | earlier | note: conflict guard",
                1000,
            )
            .unwrap();
            tx.commit().unwrap();
        }
        let s = selected(&c);
        let rule = crate::zoned_calendar::Rule::parse(
            "2027-03-07 02:30\nweekly forever",
            "America/Chicago;earlier;skip",
        )
        .unwrap()
        .unwrap();
        c.execute(
            "INSERT INTO zoned_schedule_rules VALUES(?,?)",
            params![s.id, serde_json::to_string(&rule).unwrap()],
        )
        .unwrap();
        assert!(tick(&mut c, 1020).unwrap());
        assert_eq!(selected(&c).status, "paused");
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
                [s.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        remove_fixture(path, c);
    }

    #[test]
    fn malformed_named_rule_pauses_instead_of_poisoning_worker_tick() {
        for table in ["schedule_cron_rules", "zoned_schedule_rules"] {
            let (path, mut c, chat) = lifecycle_fixture(false);
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            create(&tx, 0, chat, "10 note: healthy later", 1000, false).unwrap();
            tx.commit().unwrap();
            let bad = list(&c)
                .unwrap()
                .valid
                .into_iter()
                .find(|s| s.payload == "one shot")
                .unwrap();
            assert_eq!(bad.due, 1005);
            c.execute(
                &format!("INSERT INTO {table} VALUES(?,'malformed rule')"),
                [bad.id],
            )
            .unwrap();
            // Service restart: the malformed bytes survive reopening and must
            // neither fail inspection nor poison the first due tick.
            drop(c);
            let mut c = Connection::open(&path).unwrap();
            c.pragma_update(None, "foreign_keys", "ON").unwrap();
            let inspection = inspect(&c, 0, chat, &bad, 1001).unwrap();
            assert!(
                inspection.next.contains("no eligibility asserted"),
                "{table}: {}",
                inspection.next
            );
            assert!(tick(&mut c, 1005).unwrap(), "{table}");
            let paused = list(&c)
                .unwrap()
                .valid
                .into_iter()
                .find(|s| s.id == bad.id)
                .unwrap();
            assert_eq!(paused.status, "paused", "{table}");
            assert_eq!(
                c.query_row(
                    "SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",
                    [bad.id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0,
                "{table}"
            );
            // Head-of-line cleared: the healthy later schedule still fires.
            assert!(tick(&mut c, 1010).unwrap(), "{table}");
            assert_eq!(
                c.query_row(
                    "SELECT count(*) FROM agent_runs WHERE status='awaiting' AND payload='healthy later'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                1,
                "{table}"
            );
            // Safety stop remains available for the paused malformed row.
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            cancel(&tx, 0, bad.id).unwrap();
            tx.commit().unwrap();
            assert_eq!(
                list(&c)
                    .unwrap()
                    .valid
                    .into_iter()
                    .find(|s| s.id == bad.id)
                    .unwrap()
                    .status,
                "cancelled",
                "{table}"
            );
            remove_fixture(path, c);
        }
    }
}
