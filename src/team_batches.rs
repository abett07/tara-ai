//! Explicit owner-authored dependency batches. Readiness only creates proposals.
#[path = "specialist_execution.rs"]
pub mod specialist_execution;
use crate::{
    runs::{self, Operation, Status},
    team_dependencies as graph,
};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS coordinator_batches(
      id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,spec TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS coordinator_batch_runs(
      batch_id INTEGER NOT NULL REFERENCES coordinator_batches(id),task_id INTEGER NOT NULL,
      parent_run INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),PRIMARY KEY(batch_id,task_id));
    CREATE TABLE IF NOT EXISTS coordinator_auto_queue(batch_id INTEGER PRIMARY KEY REFERENCES coordinator_batches(id), enabled INTEGER NOT NULL CHECK(enabled IN (0,1)));
    CREATE TABLE IF NOT EXISTS coordinator_worker_policies(batch_id INTEGER PRIMARY KEY REFERENCES coordinator_batches(id), spec_hash TEXT NOT NULL, pause_revision INTEGER NOT NULL, expires INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS coordinator_failed_attempts(batch_id INTEGER NOT NULL REFERENCES coordinator_batches(id),task_id INTEGER NOT NULL,parent_run INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),child_run INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),PRIMARY KEY(batch_id,task_id,parent_run));
    CREATE TABLE IF NOT EXISTS coordinator_batch_stop_reviews(
      batch_id INTEGER PRIMARY KEY REFERENCES coordinator_batches(id), nonce TEXT NOT NULL UNIQUE,
      bot_id INTEGER NOT NULL, chat_id INTEGER NOT NULL, snapshot TEXT NOT NULL,
      issued INTEGER NOT NULL, expires INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS coordinator_batch_stops(
      batch_id INTEGER PRIMARY KEY REFERENCES coordinator_batches(id), nonce TEXT NOT NULL UNIQUE,
      bot_id INTEGER NOT NULL, chat_id INTEGER NOT NULL, snapshot TEXT NOT NULL,
      stopped_at INTEGER NOT NULL);
    CREATE TRIGGER IF NOT EXISTS coordinator_batch_stops_no_update BEFORE UPDATE ON coordinator_batch_stops
      BEGIN SELECT RAISE(ABORT,'permanent batch stop'); END;
    CREATE TRIGGER IF NOT EXISTS coordinator_batch_stops_no_delete BEFORE DELETE ON coordinator_batch_stops
      BEGIN SELECT RAISE(ABORT,'permanent batch stop'); END;")?;
    specialist_execution::migrate(tx)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub dependencies: Vec<i64>,
    pub task: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub tasks: Vec<Task>,
    pub nodes: Vec<graph::Node>,
    pub ready: graph::Readiness,
    pub auto_queue: bool,
    pub worker_until: Option<i64>,
    pub retryable: Vec<FailedAttempt>,
    pub stopped: bool,
    pub stop_receipt: Option<StopReceipt>,
    pub recipient_policies: Vec<crate::connector_policy::RecipientPolicy>,
}
fn node(t: &Task, state: graph::TaskState) -> graph::Node {
    graph::Node {
        id: t.id,
        assigned_agent_id: t.bot,
        assigned_chat_id: t.chat,
        dependencies: t.dependencies.clone(),
        state,
    }
}
pub fn parse(raw: &str) -> rusqlite::Result<Vec<Task>> {
    if raw.len() > 16384 {
        return Err(invalid());
    }
    let tasks: Vec<Task> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if tasks.is_empty()
        || tasks.len() > 12
        || tasks.iter().any(|t| {
            t.task.trim() != t.task
                || t.task.is_empty()
                || t.task.len() > 1000
                || t.task.chars().any(char::is_control)
                || t.task.starts_with("TARA_REVIEWED_PLAN_V1")
                || t.task.starts_with("TARA_TEAM_ASSIST_V1")
                || t.task.starts_with(crate::resume_review::PREFIX)
        })
    {
        return Err(invalid());
    }
    graph::validate_graph(
        &tasks
            .iter()
            .map(|t| node(t, graph::TaskState::Pending))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| invalid())?;
    Ok(tasks)
}
pub fn create(tx: &Transaction<'_>, bot: i64, chat: i64, raw: &str) -> rusqlite::Result<()> {
    if !runs::owner_exists(tx, bot, chat)? {
        return Err(invalid());
    }
    let tasks = parse(raw)?;
    for t in &tasks {
        if t.bot == bot || !runs::owner_exists(tx, t.bot, t.chat)? {
            return Err(invalid());
        }
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM coordinator_batches WHERE bot_id=?",
        [bot],
        |r| r.get(0),
    )?;
    if count >= 32 {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO coordinator_batches(bot_id,chat_id,spec) VALUES(?,?,?)",
        params![
            bot,
            chat,
            serde_json::to_string(&tasks).map_err(|_| invalid())?
        ],
    )?;
    Ok(())
}
fn state(s: &str) -> rusqlite::Result<graph::TaskState> {
    use graph::TaskState as T;
    Ok(match Status::parse(s)? {
        Status::AwaitingApproval | Status::Approved => T::AwaitingApproval,
        Status::Running => T::Running,
        Status::Completed => T::Completed,
        Status::Failed => T::Failed,
        Status::Denied | Status::Revoked => T::Denied,
        Status::Cancelled => T::Cancelled,
        Status::OutcomeUnknown => T::Unknown,
    })
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Batch>> {
    let mut q = c.prepare(
        "SELECT id,chat_id,spec FROM coordinator_batches WHERE bot_id=? ORDER BY id DESC LIMIT 33",
    )?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    let mut out = Vec::new();
    for (id, chat, spec) in rows {
        let tasks = parse(&spec)?;
        let mut nodes = Vec::new();
        for t in &tasks {
            let mut q=c.prepare("SELECT p.status,r.status,r.bot_id,r.chat_id FROM coordinator_batch_runs b JOIN agent_runs p ON p.id=b.parent_run LEFT JOIN coordinator_handoffs h ON h.parent_run=p.id LEFT JOIN agent_runs r ON r.id=h.child_run WHERE b.batch_id=? AND b.task_id=?")?;
            let mut row = q.query(params![id, t.id])?;
            let st = if let Some(r) = row.next()? {
                let parent: String = r.get(0)?;
                let child: Option<String> = r.get(1)?;
                if parent == "completed" {
                    if let Some(child) = child {
                        if r.get::<_, Option<i64>>(2)? != Some(t.bot)
                            || r.get::<_, Option<i64>>(3)? != Some(t.chat)
                        {
                            return Err(invalid());
                        }
                        state(&child)?
                    } else {
                        graph::TaskState::Unknown
                    }
                } else {
                    state(&parent)?
                }
            } else {
                graph::TaskState::Pending
            };
            nodes.push(node(t, st));
        }
        let occupied = nodes
            .iter()
            .filter(|n| {
                matches!(
                    n.state,
                    graph::TaskState::AwaitingApproval | graph::TaskState::Running
                )
            })
            .count();
        let mut ready = graph::execution_readiness(&nodes, 4usize.saturating_sub(occupied))
            .map_err(|_| invalid())?;
        let auto_queue = auto_enabled(c, id)?;
        let worker_until = worker_policy(c, id)?.map(|(_, _, until)| until);
        let stop_receipt = stop_receipt(c, bot, chat, id)?;
        let stopped = stop_receipt.is_some();
        let mut retryable = failed_attempts(c, id, &tasks, &nodes)?;
        if stopped {
            ready.ready_ids.clear();
            retryable.clear();
        }
        let recipients = tasks
            .iter()
            .map(|t| t.bot)
            .collect::<std::collections::BTreeSet<_>>();
        let recipient_policies = recipients
            .into_iter()
            .map(|recipient| crate::connector_policy::recipient_policy(c, bot, recipient))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.push(Batch {
            id,
            bot,
            chat,
            tasks,
            nodes,
            ready,
            auto_queue,
            worker_until,
            retryable,
            stopped,
            stop_receipt,
            recipient_policies,
        });
    }
    Ok(out)
}
use rusqlite::OptionalExtension;
fn worker_policy(c: &Connection, id: i64) -> rusqlite::Result<Option<(String, i64, i64)>> {
    c.query_row(
        "SELECT spec_hash,pause_revision,expires FROM coordinator_worker_policies WHERE batch_id=?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
}
fn spec_hash(b: &Batch) -> rusqlite::Result<String> {
    Ok(crate::library::digest(
        &serde_json::to_vec(&(b.bot, b.chat, &b.tasks)).map_err(|_| invalid())?,
    ))
}
fn recipients_allowed(c: &Connection, b: &Batch) -> rusqlite::Result<bool> {
    for t in &b.tasks {
        if !crate::connector_policy::permits_recipient(c, b.bot, t.bot, t.chat)? {
            return Ok(false);
        }
    }
    Ok(true)
}
pub fn set_worker(
    tx: &Transaction<'_>,
    owner: i64,
    expected: &Batch,
    enable: bool,
    now: i64,
) -> rusqlite::Result<()> {
    let b = list(tx, owner)?
        .into_iter()
        .find(|b| b.id == expected.id)
        .ok_or_else(invalid)?;
    let pause = crate::dispatch_pause::get(tx)?;
    if b.stopped
        || &b != expected
        || !runs::owner_exists(tx, owner, b.chat)?
        || b.worker_until.is_some() == enable
        || now < 0
    {
        return Err(invalid());
    }
    if enable {
        tx.execute(
            "UPDATE coordinator_auto_queue SET enabled=0 WHERE batch_id=?",
            [b.id],
        )?;
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM coordinator_worker_policies",
            [],
            |r| r.get(0),
        )?;
        if count >= 64 {
            return Err(invalid());
        }
        if pause.paused
            || !recipients_allowed(tx, &b)?
            || b.nodes.iter().any(|n| {
                matches!(
                    n.state,
                    graph::TaskState::Unknown
                        | graph::TaskState::Failed
                        | graph::TaskState::Denied
                        | graph::TaskState::Cancelled
                )
            })
            || b.ready.completed_count == b.tasks.len()
        {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO coordinator_worker_policies VALUES(?,?,?,?)",
            params![
                b.id,
                spec_hash(&b)?,
                pause.revision,
                now.checked_add(86400).ok_or_else(invalid)?
            ],
        )?;
    } else {
        tx.execute(
            "DELETE FROM coordinator_worker_policies WHERE batch_id=?",
            [b.id],
        )?;
    }
    Ok(())
}
/// Separate opt-in from old foreground auto-queue. No execution grant.
pub fn tick_worker(tx: &Transaction<'_>, now: i64) -> rusqlite::Result<bool> {
    let pause = crate::dispatch_pause::get(tx)?;
    let mut q=tx.prepare("SELECT p.batch_id,b.bot_id FROM coordinator_worker_policies p JOIN coordinator_batches b ON b.id=p.batch_id ORDER BY p.expires,p.batch_id LIMIT 64")?;
    let enabled = q
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut changed = false;
    for (id, bot) in enabled {
        let p = worker_policy(tx, id)?.ok_or_else(invalid)?;
        let b = match list(tx, bot) {
            Ok(v) => v.into_iter().find(|b| b.id == id),
            Err(rusqlite::Error::InvalidQuery) => None,
            Err(e) => return Err(e),
        };
        let valid = b.as_ref().is_some_and(|b| {
            !b.stopped
                && !pause.paused
                && p.1 == pause.revision
                && p.2 > now
                && spec_hash(b).is_ok_and(|h| h == p.0)
                && runs::owner_exists(tx, bot, b.chat).unwrap_or(false)
                && recipients_allowed(tx, b).unwrap_or(false)
                && b.ready.completed_count < b.tasks.len()
                && !b.nodes.iter().any(|n| {
                    matches!(
                        n.state,
                        graph::TaskState::Unknown
                            | graph::TaskState::Failed
                            | graph::TaskState::Denied
                            | graph::TaskState::Cancelled
                    )
                })
        });
        if !valid {
            tx.execute(
                "DELETE FROM coordinator_worker_policies WHERE batch_id=?",
                [id],
            )?;
            changed = true;
            continue;
        }
        let b = b.unwrap();
        if b.ready.ready_ids.is_empty() {
            continue;
        }
        if b.tasks
            .iter()
            .filter(|t| b.ready.ready_ids.contains(&t.id))
            .any(|t| {
                !crate::connector_policy::permits_recipient(tx, bot, t.bot, t.chat).unwrap_or(false)
            })
        {
            tx.execute(
                "DELETE FROM coordinator_worker_policies WHERE batch_id=?",
                [id],
            )?;
            changed = true;
            continue;
        }
        return Ok(propose_ready(tx, bot, &b)? > 0 || changed);
    }
    Ok(changed)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedAttempt {
    pub task: i64,
    pub parent: i64,
    pub child: i64,
}
fn failed_attempts(
    c: &Connection,
    id: i64,
    tasks: &[Task],
    nodes: &[graph::Node],
) -> rusqlite::Result<Vec<FailedAttempt>> {
    let mut out = Vec::new();
    for t in tasks {
        if !nodes
            .iter()
            .any(|n| n.id == t.id && n.state == graph::TaskState::Failed)
        {
            continue;
        }
        let row:Option<(i64,i64)>=c.query_row("SELECT b.parent_run,h.child_run FROM coordinator_batch_runs b JOIN coordinator_handoffs h ON h.parent_run=b.parent_run JOIN agent_runs p ON p.id=b.parent_run JOIN agent_runs r ON r.id=h.child_run WHERE b.batch_id=? AND b.task_id=? AND p.status='completed' AND r.status='failed' AND r.operation='reason' AND r.bot_id=? AND r.chat_id=?",params![id,t.id,t.bot,t.chat],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        if let Some((parent, child)) = row {
            let count: i64 = c.query_row(
                "SELECT count(*) FROM coordinator_failed_attempts WHERE batch_id=? AND task_id=?",
                params![id, t.id],
                |r| r.get(0),
            )?;
            if count < 2 {
                out.push(FailedAttempt {
                    task: t.id,
                    parent,
                    child,
                });
            }
        }
    }
    Ok(out)
}
pub fn retry_failed(
    tx: &Transaction<'_>,
    owner: i64,
    expected: &Batch,
    attempt: &FailedAttempt,
) -> rusqlite::Result<i64> {
    let b = list(tx, owner)?
        .into_iter()
        .find(|b| b.id == expected.id)
        .ok_or_else(invalid)?;
    if b.stopped
        || &b != expected
        || !b.retryable.contains(attempt)
        || crate::dispatch_pause::get(tx)?.paused
        || !runs::owner_exists(tx, owner, b.chat)?
    {
        return Err(invalid());
    }
    if b.nodes
        .iter()
        .filter(|n| {
            matches!(
                n.state,
                graph::TaskState::AwaitingApproval | graph::TaskState::Running
            )
        })
        .count()
        >= 4
    {
        return Err(invalid());
    }
    let t = b
        .tasks
        .iter()
        .find(|t| t.id == attempt.task)
        .ok_or_else(invalid)?;
    if !runs::owner_exists(tx, t.bot, t.chat)?
        || t.dependencies.iter().any(|id| {
            !b.nodes
                .iter()
                .any(|n| n.id == *id && n.state == graph::TaskState::Completed)
        })
    {
        return Err(invalid());
    }
    let p = runs::find(tx, attempt.parent)?.ok_or_else(invalid)?;
    let r = runs::find(tx, attempt.child)?.ok_or_else(invalid)?;
    if p.bot != owner
        || p.chat != b.chat
        || p.operation != Operation::Delegate
        || p.status != Status::Completed
        || r.status != Status::Failed
        || !runs::approval_matches(tx, &p)?
        || !runs::approval_matches(tx, &r)?
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO coordinator_failed_attempts VALUES(?,?,?,?)",
        params![b.id, t.id, p.id, r.id],
    )?;
    let fresh = runs::insert_proposal(
        tx,
        owner,
        b.chat,
        Operation::Delegate,
        &format!("{}/{} {}", t.bot, t.chat, t.task),
        None,
    )?;
    if tx.execute("UPDATE coordinator_batch_runs SET parent_run=? WHERE batch_id=? AND task_id=? AND parent_run=?",params![fresh.id,b.id,t.id,p.id])?!=1{return Err(invalid());}
    tx.execute(
        "DELETE FROM coordinator_worker_policies WHERE batch_id=?",
        [b.id],
    )?;
    tx.execute(
        "UPDATE coordinator_auto_queue SET enabled=0 WHERE batch_id=?",
        [b.id],
    )?;
    Ok(fresh.id)
}
pub fn synthesis_data(
    c: &Transaction<'_>,
    owner: i64,
    chat: i64,
    id: i64,
) -> rusqlite::Result<serde_json::Value> {
    let b = list(c, owner)?
        .into_iter()
        .find(|b| b.id == id && b.chat == chat)
        .ok_or_else(invalid)?;
    if b.ready.completed_count != b.tasks.len() || !runs::owner_exists(c, owner, chat)? {
        return Err(invalid());
    }
    let mut items = Vec::new();
    for t in &b.tasks {
        let (parent,child,body):(i64,i64,String)=c.query_row("SELECT b.parent_run,h.child_run,s.body FROM coordinator_batch_runs b JOIN coordinator_handoffs h ON h.parent_run=b.parent_run JOIN coordinator_shared_results s ON s.parent_run=b.parent_run AND s.child_run=h.child_run WHERE b.batch_id=? AND b.task_id=?",params![id,t.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let p = runs::find(c, parent)?.ok_or_else(invalid)?;
        let r = runs::find(c, child)?.ok_or_else(invalid)?;
        if p.bot != owner
            || p.chat != chat
            || r.bot != t.bot
            || r.chat != t.chat
            || p.status != Status::Completed
            || r.status != Status::Completed
            || !runs::owner_exists(c, t.bot, t.chat)?
            || !runs::approval_matches(c, &p)?
            || !runs::approval_matches(c, &r)?
            || body.is_empty()
            || !r.result.as_ref().is_some_and(|v| v.contains(&body))
        {
            return Err(invalid());
        }
        crate::team_registry::validate_shared(
            c,
            owner,
            &crate::team_registry::Shared {
                parent,
                child,
                body: body.clone(),
            },
        )?;
        items.push(serde_json::json!({"task_id":t.id,"handoff":parent,"recipient_run":child,"shared_excerpt":body}));
    }
    let data = serde_json::json!({"batch_id":id,"shared_results":items});
    if data.to_string().len() > 3100 {
        return Err(invalid());
    }
    Ok(data)
}
fn auto_enabled(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM coordinator_auto_queue WHERE batch_id=? AND enabled=1)",
        [id],
        |r| r.get(0),
    )
}
pub fn set_auto(
    tx: &Transaction<'_>,
    bot: i64,
    snapshot: &Batch,
    enabled: bool,
) -> rusqlite::Result<()> {
    let current = list(tx, bot)?
        .into_iter()
        .find(|b| b.id == snapshot.id)
        .ok_or_else(invalid)?;
    if current.stopped
        || current != *snapshot
        || current.bot != bot
        || current.auto_queue == enabled
        || (enabled && (current.worker_until.is_some() || !recipients_allowed(tx, &current)?))
        || !runs::owner_exists(tx, bot, current.chat)?
    {
        return Err(invalid());
    }
    tx.execute("INSERT INTO coordinator_auto_queue(batch_id,enabled) VALUES(?,?) ON CONFLICT(batch_id) DO UPDATE SET enabled=excluded.enabled",params![current.id,enabled])?;
    Ok(())
}
/// Queue at most one eligible batch per tick. No approval or remote dispatch.
/// Missing recipient or malformed batch is paused, not retried indefinitely.
pub fn tick_auto(tx: &Transaction<'_>) -> rusqlite::Result<usize> {
    let mut q=tx.prepare("SELECT b.id,b.bot_id FROM coordinator_auto_queue a JOIN coordinator_batches b ON b.id=a.batch_id WHERE a.enabled=1 ORDER BY b.id")?;
    let enabled = q
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    for (id, bot) in enabled {
        let b = match list(tx, bot) {
            Ok(v) => v.into_iter().find(|b| b.id == id),
            Err(rusqlite::Error::InvalidQuery) => None,
            Err(e) => return Err(e),
        };
        let Some(b) = b else {
            tx.execute(
                "UPDATE coordinator_auto_queue SET enabled=0 WHERE batch_id=?",
                [id],
            )?;
            continue;
        };
        if b.stopped
            || !runs::owner_exists(tx, bot, b.chat)?
            || !recipients_allowed(tx, &b)?
            || b.nodes.iter().any(|n| {
                matches!(
                    n.state,
                    graph::TaskState::Unknown
                        | graph::TaskState::Failed
                        | graph::TaskState::Denied
                        | graph::TaskState::Cancelled
                )
            })
        {
            tx.execute(
                "UPDATE coordinator_auto_queue SET enabled=0 WHERE batch_id=?",
                [id],
            )?;
            continue;
        }
        if b.ready.ready_ids.is_empty() {
            continue;
        }
        // Preflight every recipient to avoid partial work.
        let mut valid = true;
        for t in b.tasks.iter().filter(|t| b.ready.ready_ids.contains(&t.id)) {
            if !crate::connector_policy::permits_recipient(tx, bot, t.bot, t.chat)? {
                valid = false;
                break;
            }
        }
        if !valid {
            tx.execute(
                "UPDATE coordinator_auto_queue SET enabled=0 WHERE batch_id=?",
                [id],
            )?;
            continue;
        }
        return propose_ready(tx, bot, &b);
    }
    Ok(0)
}
pub fn hold_recipient(tx: &Transaction<'_>, bot: i64, recipient: i64) -> rusqlite::Result<()> {
    // Minimal run fixtures do not install the optional batch component.
    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='coordinator_batches')",[],|r|r.get::<_,bool>(0))?{return Ok(());}
    for b in list(tx, bot)? {
        if b.tasks.iter().any(|t| t.bot == recipient) {
            tx.execute(
                "DELETE FROM coordinator_worker_policies WHERE batch_id=?",
                [b.id],
            )?;
            tx.execute(
                "UPDATE coordinator_auto_queue SET enabled=0 WHERE batch_id=?",
                [b.id],
            )?;
        }
    }
    Ok(())
}
pub fn propose_ready(tx: &Transaction<'_>, bot: i64, snapshot: &Batch) -> rusqlite::Result<usize> {
    if crate::dispatch_pause::get(tx)?.paused {
        return Err(invalid());
    }
    let b = list(tx, bot)?
        .into_iter()
        .find(|b| b.id == snapshot.id)
        .ok_or_else(invalid)?;
    if b.stopped
        || b != *snapshot
        || b.bot != bot
        || !runs::owner_exists(tx, bot, b.chat)?
        || b.ready.ready_ids.is_empty()
    {
        return Err(invalid());
    }
    for t in b.tasks.iter().filter(|t| b.ready.ready_ids.contains(&t.id)) {
        if !crate::connector_policy::permits_recipient(tx, bot, t.bot, t.chat)? {
            return Err(invalid());
        }
    }
    let mut count = 0;
    for id in &b.ready.ready_ids {
        let t = b.tasks.iter().find(|t| t.id == *id).ok_or_else(invalid)?;
        if !runs::owner_exists(tx, t.bot, t.chat)? {
            return Err(invalid());
        }
        let run = runs::insert_proposal(
            tx,
            bot,
            b.chat,
            Operation::Delegate,
            &format!("{}/{} {}", t.bot, t.chat, t.task),
            None,
        )?;
        tx.execute(
            "INSERT INTO coordinator_batch_runs VALUES(?,?,?)",
            params![b.id, t.id, run.id],
        )?;
        count += 1;
    }
    Ok(count)
}
/// Absence of this additive table is a migration error, never permission to queue.
#[cfg(test)]
pub fn is_stopped(c: &Connection, batch: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM coordinator_batch_stops WHERE batch_id=?)",
        [batch],
        |r| r.get(0),
    )
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopRun {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub status: String,
    /// Canonical content plus execution state; no private recipient output in the card.
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopLink {
    pub task: i64,
    pub parent: StopRun,
    pub child: Option<StopRun>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopReceipt {
    pub stopped_at: i64,
    pub nonce: String,
    pub snapshot_digest: String,
    /// Historical review statuses; recipient work can progress after the stop.
    pub links: Vec<StopLink>,
}
fn stop_receipt(
    c: &Connection,
    owner: i64,
    chat: i64,
    batch: i64,
) -> rusqlite::Result<Option<StopReceipt>> {
    let row: Option<(i64,i64,i64,String,String)> = c.query_row("SELECT bot_id,chat_id,stopped_at,nonce,snapshot FROM coordinator_batch_stops WHERE batch_id=?",[batch],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
    let Some((bot, scope, stopped_at, nonce, snapshot)) = row else {
        return Ok(None);
    };
    if bot != owner || scope != chat || stopped_at < 0 || nonce.is_empty() {
        return Err(invalid());
    }
    let value: serde_json::Value = serde_json::from_str(&snapshot).map_err(|_| invalid())?;
    let links = serde_json::from_value(value.get("links").cloned().ok_or_else(invalid)?)
        .map_err(|_| invalid())?;
    Ok(Some(StopReceipt {
        stopped_at,
        nonce,
        snapshot_digest: crate::library::digest(snapshot.as_bytes()),
        links,
    }))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopPreview {
    pub batch: Batch,
    pub links: Vec<StopLink>,
    pub nonce: String,
    pub issued: i64,
    pub expires: i64,
    snapshot: String,
}
fn stop_run(c: &Connection, r: &runs::Run) -> rusqlite::Result<StopRun> {
    // Bind raw storage as well as typed canonical identity (including claim and receipt).
    let raw: String = c.query_row("SELECT json_array(id,bot_id,chat_id,operation,target,payload,status,result,submission_revision,context,error,claim,lease_until,(SELECT hex(snapshot_digest) FROM agent_run_approvals WHERE run_id=agent_runs.id)) FROM agent_runs WHERE id=?", [r.id], |row| row.get(0))?;
    if matches!(
        r.status,
        Status::Approved
            | Status::Running
            | Status::Completed
            | Status::Failed
            | Status::OutcomeUnknown
    ) && !runs::approval_matches(c, r)?
    {
        return Err(invalid());
    }
    Ok(StopRun {
        id: r.id,
        bot: r.bot,
        chat: r.chat,
        status: r.status.key().into(),
        digest: crate::library::digest(raw.as_bytes()),
    })
}
fn stop_snapshot(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    id: i64,
) -> rusqlite::Result<(Batch, Vec<StopLink>, String)> {
    let b = list(tx, owner)?
        .into_iter()
        .find(|b| b.id == id && b.chat == chat)
        .ok_or_else(invalid)?;
    if b.stopped
        || !runs::owner_exists(tx, owner, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let mut q = tx.prepare(
        "SELECT task_id,parent_run FROM coordinator_batch_runs WHERE batch_id=? ORDER BY task_id",
    )?;
    let rows = q
        .query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut links = Vec::new();
    for (task, parent) in rows {
        let t = b.tasks.iter().find(|t| t.id == task).ok_or_else(invalid)?;
        let p = runs::find(tx, parent)?.ok_or_else(invalid)?;
        let payload = crate::tools::snapshot(
            tx,
            owner,
            Operation::Delegate,
            &format!("{}/{} {}", t.bot, t.chat, t.task),
        )?;
        if p.bot != owner
            || p.chat != chat
            || p.operation != Operation::Delegate
            || p.payload != payload
            || p.context.is_some()
        {
            return Err(invalid());
        }
        let child: Option<i64> = tx
            .query_row(
                "SELECT child_run FROM coordinator_handoffs WHERE parent_run=?",
                [parent],
                |r| r.get(0),
            )
            .optional()?;
        let child = if let Some(child) = child {
            let r = runs::find(tx, child)?.ok_or_else(invalid)?;
            if p.status != Status::Completed
                || r.bot != t.bot
                || r.chat != t.chat
                || r.operation != Operation::Reason
                || r.payload != t.task
                || !runs::owner_exists(tx, r.bot, r.chat)?
            {
                return Err(invalid());
            }
            Some(stop_run(tx, &r)?)
        } else {
            None
        };
        links.push(StopLink {
            task,
            parent: stop_run(tx, &p)?,
            child,
        });
    }
    // Full Batch equality includes policy revisions, graph, recipient eligibility and exact specification.
    let spec: String = tx.query_row(
        "SELECT spec FROM coordinator_batches WHERE id=?",
        [id],
        |r| r.get(0),
    )?;
    let snapshot = serde_json::json!({"batch":format!("{b:?}"),"spec":spec,"links":links,"worker":worker_policy(tx,id)?,"auto":tx.query_row("SELECT enabled FROM coordinator_auto_queue WHERE batch_id=?",[id],|r|r.get::<_,i64>(0)).optional()?,"pause":format!("{:?}",crate::dispatch_pause::get(tx)?)}).to_string();
    Ok((b, links, snapshot))
}
/// A new review supersedes the previous nonce; no approval or run is created.
pub fn preview_stop(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: &Batch,
    now: i64,
) -> rusqlite::Result<StopPreview> {
    let (batch, links, snapshot) = stop_snapshot(tx, owner, chat, expected.id)?;
    if batch != *expected || now < 0 {
        return Err(invalid());
    }
    let expires = now.checked_add(300).ok_or_else(invalid)?;
    let nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    tx.execute("INSERT INTO coordinator_batch_stop_reviews VALUES(?,?,?,?,?,?,?) ON CONFLICT(batch_id) DO UPDATE SET nonce=excluded.nonce,bot_id=excluded.bot_id,chat_id=excluded.chat_id,snapshot=excluded.snapshot,issued=excluded.issued,expires=excluded.expires",params![batch.id,nonce,owner,chat,snapshot,now,expires])?;
    Ok(StopPreview {
        batch,
        links,
        nonce,
        issued: now,
        expires,
        snapshot,
    })
}
/// All validation precedes writes; the savepoint also rolls back event/SQL failures
/// if a caller catches the error and commits its outer transaction.
pub fn confirm_stop(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &StopPreview,
    nonce: &str,
    now: i64,
) -> rusqlite::Result<()> {
    if nonce != review.nonce
        || now < review.issued
        || now >= review.expires
        || review.expires.checked_sub(review.issued) != Some(300)
    {
        return Err(invalid());
    }
    let stored: Option<(i64,i64,String,String,i64,i64)> = tx.query_row("SELECT bot_id,chat_id,nonce,snapshot,issued,expires FROM coordinator_batch_stop_reviews WHERE batch_id=?",[review.batch.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
    if stored
        != Some((
            owner,
            chat,
            nonce.into(),
            review.snapshot.clone(),
            review.issued,
            review.expires,
        ))
    {
        return Err(invalid());
    }
    let (batch, links, snapshot) = stop_snapshot(tx, owner, chat, review.batch.id)?;
    if batch != review.batch || links != review.links || snapshot != review.snapshot {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT exact_batch_stop")?;
    let result = (|| {
        tx.execute(
            "INSERT INTO coordinator_batch_stops VALUES(?,?,?,?,?,?)",
            params![batch.id, nonce, owner, chat, snapshot, now],
        )?;
        tx.execute(
            "UPDATE coordinator_auto_queue SET enabled=0 WHERE batch_id=?",
            [batch.id],
        )?;
        tx.execute(
            "DELETE FROM coordinator_worker_policies WHERE batch_id=?",
            [batch.id],
        )?;
        for link in &links {
            let next = match link.parent.status.as_str() {
                "awaiting" => "cancelled",
                "approved" => "revoked",
                _ => continue,
            };
            if tx.execute(
                "UPDATE agent_runs SET status=? WHERE id=? AND status=?",
                params![next, link.parent.id, link.parent.status],
            )? != 1
            {
                return Err(invalid());
            }
            runs::event(tx, link.parent.id, next)?;
        }
        tx.execute(
            "DELETE FROM coordinator_batch_stop_reviews WHERE batch_id=?",
            [batch.id],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE exact_batch_stop"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO exact_batch_stop; RELEASE exact_batch_stop")?;
            Err(e)
        }
    }
}
#[derive(Default)]
pub struct Panel {
    pub review: Option<StopPreview>,
}
impl crate::app::State {
    pub fn review_team_batch_stop(&mut self, b: &Batch) {
        self.batch_stop = Panel::default();
        if !self.live_allowed()
            || self.current().archived
            || self.active_bot_id() != b.bot
            || self.current().id != b.chat
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result =
            self.store.as_mut().unwrap().intelligence_write(|tx| {
                preview_stop(tx, b.bot, b.chat, b, runs::unix_now() as i64)
            });
        match result {
            Ok(p) => self.batch_stop.review = Some(p),
            Err(_) => {
                self.personal_error = Some("Batch links or ownership changed; review again.".into())
            }
        }
    }
    pub fn confirm_team_batch_stop(&mut self, nonce: &str) {
        if !self
            .batch_stop
            .review
            .as_ref()
            .is_some_and(|p| p.nonce == nonce)
        {
            return;
        }
        let Some(p) = self.batch_stop.review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.current().archived
            || self.active_bot_id() != p.batch.bot
            || self.current().id != p.batch.chat
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                confirm_stop(
                    tx,
                    p.batch.bot,
                    p.batch.chat,
                    &p,
                    nonce,
                    runs::unix_now() as i64,
                )
            })
            .is_ok();
        self.personal_error=Some(if ok {"Batch permanently stopped. Queued parents cancelled/revoked; independent recipient work and terminal results retained."} else {"Stop review expired or changed; nothing stopped. Review again."}.into());
        self.refresh_runs();
        self.refresh_registry();
    }
}
/// Mount in the existing Activity batch area. No separate navigation surface.
pub fn card(s: &crate::app::State, k: &rune_kit::Kit) -> rune::El {
    use crate::app::State;
    use rune::{col, text};
    use rune_kit::Button;
    let mut out = col().gap(8.0).w_full();
    for b in s
        .team_batches
        .iter()
        .filter(|b| b.bot == s.active_bot_id() && b.chat == s.current().id)
    {
        out = out.child(
            text(format!(
                "Batch #{} · {}",
                b.id,
                if b.stopped {
                    "Permanently stopped · receipt retained"
                } else {
                    "Active"
                }
            ))
            .font(k.ty.ui_medium),
        );
        out=out.child(text("Shared specialist admission: up to two independently approved Reason claims for distinct agents. Unknown/cancelled outcomes stay quarantined; no automatic replay. Historical receipts do not prove live execution.").font(k.ty.small).wrap_anywhere());
        if let Some(c) = s.store.as_ref().map(|v| v.connection()) {
            match specialist_execution::receipts(c, b.bot, b.id) {
                Ok(receipts) => {
                    for r in receipts {
                        out=out.child(text(format!("Task {} · specialist #{} / chat #{} · run #{} · {} at UTC epoch {}",r.task,r.bot,r.chat,r.run,r.kind,r.recorded_at)).font(k.ty.small).wrap_anywhere().key(format!("specialist-receipt-{}-{}",r.run,r.kind)));
                    }
                }
                Err(_) => {
                    out = out.child(
                        text("Specialist receipt inventory unavailable.")
                            .font(k.ty.small)
                            .wrap_anywhere(),
                    )
                }
            }
        }
        if let Some(receipt) = &b.stop_receipt {
            out=out.child(text(format!("Stopped at UTC epoch {} · receipt {} · snapshot {}. Historical linked statuses at confirmation; independent recipient runs may have progressed since.",receipt.stopped_at,receipt.nonce,receipt.snapshot_digest)).font(k.ty.small).wrap_anywhere());
            for link in &receipt.links {
                out = out.child(
                    text(format!(
                        "Task {} · parent #{} {} → {} · child {}",
                        link.task,
                        link.parent.id,
                        link.parent.status,
                        match link.parent.status.as_str() {
                            "awaiting" => "cancelled",
                            "approved" => "revoked",
                            _ => "retained unchanged",
                        },
                        link.child
                            .as_ref()
                            .map(|c| format!(
                                "#{} owner #{} / chat #{} · {} retained independently",
                                c.id, c.bot, c.chat, c.status
                            ))
                            .unwrap_or_else(|| "none linked".into())
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                );
            }
        }
        if !b.stopped {
            let b = b.clone();
            out = out.child(
                Button::new("Review permanent batch stop")
                    .on_press(move |s: &mut State| s.review_team_batch_stop(&b))
                    .build(k),
            );
        }
    }
    if let Some(p) = s
        .batch_stop
        .review
        .as_ref()
        .filter(|p| p.batch.bot == s.active_bot_id() && p.batch.chat == s.current().id)
    {
        out=out.child(text(format!("Stop batch #{} permanently · coordinator #{} / chat #{} · auto {} · worker {:?} · confirm before UTC epoch {}. Both queue policies turn off; no retry or re-enable. Only awaiting/approved PARENT Delegate runs change. Recipient approval and work remain independent.",p.batch.id,p.batch.bot,p.batch.chat,p.batch.auto_queue,p.batch.worker_until,p.expires)).font(k.ty.small).wrap_anywhere());
        for t in &p.batch.tasks {
            out = out.child(
                text(format!(
                    "Task {} · recipient #{} / chat #{} · dependencies {:?} · {}{}",
                    t.id,
                    t.bot,
                    t.chat,
                    t.dependencies,
                    t.task,
                    if p.links.iter().any(|l| l.task == t.id) {
                        ""
                    } else {
                        " · not proposed; permanently blocked"
                    }
                ))
                .font(k.ty.small)
                .wrap_anywhere(),
            );
        }
        for l in &p.links {
            let action = match l.parent.status.as_str() {
                "awaiting" => "cancel parent",
                "approved" => "revoke parent",
                "unknown" => "preserve UNKNOWN outcome; no replay",
                "running" => "already dispatched; preserve",
                _ => "preserve terminal result/status",
            };
            out = out.child(
                text(format!(
                    "Task {} · parent #{} owner #{} / chat #{} · {} · {}",
                    l.task, l.parent.id, l.parent.bot, l.parent.chat, l.parent.status, action
                ))
                .font(k.ty.small)
                .wrap_anywhere(),
            );
            let child = l
                .child
                .as_ref()
                .map(|c| {
                    format!(
                        "Independent child #{} owner #{} / chat #{} · {} · {}",
                        c.id,
                        c.bot,
                        c.chat,
                        c.status,
                        match c.status.as_str() {
                            "awaiting" =>
                                "held awaiting independent recipient approval; retained unchanged",
                            "approved" => "independently approved and queued; retained unchanged",
                            "unknown" => "UNKNOWN outcome retained; no replay",
                            "running" => "already dispatched; retained unchanged",
                            _ => "terminal result/status retained",
                        }
                    )
                })
                .unwrap_or_else(|| {
                    if l.parent.status == "completed" {
                        "No linked child: outcome UNKNOWN; no recall or replay claimed.".into()
                    } else {
                        "No linked child.".into()
                    }
                });
            out = out.child(text(child).font(k.ty.small).wrap_anywhere());
        }
        let nonce = p.nonce.clone();
        out = out
            .child(
                Button::new("Confirm exact permanent stop")
                    .on_press(move |s: &mut State| s.confirm_team_batch_stop(&nonce))
                    .build(k)
                    .key("team-batch-stop-confirm"),
            )
            .child(
                Button::new("Discard stop review")
                    .on_press(|s: &mut State| s.batch_stop = Panel::default())
                    .build(k),
            );
    }
    out
}
#[cfg(test)]
mod tests {
    /// Disposable actual-schema/approval fixture. Provider dispatch is never run;
    /// tests below simulate the lead's shared claim/finalize transaction hooks.
    fn specialist_fixture() -> (std::path::PathBuf, crate::storage::Store, i64, Vec<i64>) {
        use super::*;
        let (path, mut store, chat) = stop_fixture();
        for (bot, target_chat) in [(2_i64, 998_i64), (3, 997)] {
            for (table, source) in [("bots", 1), ("chats", 999)] {
                let c = store.connection();
                let columns: Vec<String> = {
                    let mut q = c.prepare(&format!("PRAGMA table_info({table})")).unwrap();
                    q.query_map([], |r| r.get(1))
                        .unwrap()
                        .collect::<rusqlite::Result<_>>()
                        .unwrap()
                };
                let values = columns
                    .iter()
                    .map(|v| match v.as_str() {
                        "id" => if table == "bots" { bot } else { target_chat }.to_string(),
                        "bot_id" if table == "chats" => bot.to_string(),
                        _ => v.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                c.execute(
                    &format!(
                        "INSERT INTO {table}({}) SELECT {values} FROM {table} WHERE id=?",
                        columns.join(",")
                    ),
                    [source],
                )
                .unwrap();
            }
        }
        // Owner-authored fixture plan, before any task has been reviewed/queued.
        store.connection().execute("UPDATE coordinator_batches SET spec=?", [r#"[{"id":1,"bot":1,"chat":999,"dependencies":[],"task":"One"},{"id":2,"bot":2,"chat":998,"dependencies":[],"task":"Two"},{"id":3,"bot":3,"chat":997,"dependencies":[],"task":"Three"},{"id":4,"bot":1,"chat":999,"dependencies":[1],"task":"Four"}]"#]).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        store.propose_ready_tasks(0, &b).unwrap();
        let parents = store.runs().unwrap();
        for p in parents {
            store.decide_run(0, &p, runs::Decision::Approve).unwrap();
            assert!(matches!(
                store.execute_run().unwrap(),
                runs::Execution::Changed
            ));
        }
        let mut children = Vec::new();
        for payload in ["One", "Two", "Three"] {
            let r = store
                .runs()
                .unwrap()
                .into_iter()
                .find(|r| r.payload == payload)
                .unwrap();
            store
                .decide_run(r.bot, &r, runs::Decision::Approve)
                .unwrap();
            children.push(r.id);
        }
        (path, store, chat, children)
    }

    fn specialist_claim(
        store: &mut crate::storage::Store,
        batch: i64,
        run: i64,
        now: i64,
    ) -> rusqlite::Result<String> {
        use super::specialist_execution as s;
        let token = format!("{run:032x}");
        store.intelligence_write(|tx| {
            let review = s::prepare_claim(tx, 0, batch, run)?;
            // Synthetic substitution for the lead-owned shared claim update.
            // Normal shared context/quota enforcement is an integration gate.
            tx.execute("UPDATE agent_runs SET status='running',claim=?,lease_until=? WHERE id=? AND status='approved'", rusqlite::params![token,now+60,run])?;
            s::record_claim(tx, review, &token, now)?;
            Ok(())
        })?;
        Ok(token)
    }

    #[test]
    fn sr029_shared_dispatch_two_claims_and_receipts_without_transport() {
        use super::specialist_execution as s;
        use crate::runs::{Execution, Status};
        let (path, mut store, chat, mut children) = specialist_fixture();
        children.sort_unstable();
        let batch = store.team_batches(0).unwrap()[0].id;
        let Execution::Reason {
            run: first,
            claim: a,
        } = store.execute_parallel_run().unwrap()
        else {
            panic!("first exact claim")
        };
        let Execution::Reason {
            run: second,
            claim: b,
        } = store.execute_parallel_run().unwrap()
        else {
            panic!("second exact claim")
        };
        assert_ne!(first.bot, second.bot);
        assert_eq!(first.id, children[0]);
        assert_eq!(second.id, children[1]);
        assert!(matches!(
            store.execute_parallel_run().unwrap(),
            Execution::Idle
        ));
        let receipts = s::receipts(store.connection(), 0, batch).unwrap();
        assert_eq!(receipts.len(), 2);
        assert!(receipts.iter().all(|r| r.kind == "claimed"));
        assert_eq!(
            receipts[0].claim_digest,
            crate::library::digest(a.as_bytes())
        );
        // Synthetic completions through the real shared finalizer; no provider or live work.
        assert!(
            store
                .finish_run(first.id, &a, &Ok("Synthetic specialist one".into()), false)
                .unwrap()
        );
        assert!(
            !store
                .finish_run(first.id, &a, &Ok("Replay".into()), false)
                .unwrap()
        );
        let Execution::Reason {
            run: third,
            claim: c,
        } = store.execute_parallel_run().unwrap()
        else {
            panic!("third claim after first completed")
        };
        assert_eq!(third.id, children[2]);
        assert!(store.cancel_worker(second.bot, second.id).unwrap());
        assert!(
            !store
                .finish_run(second.id, &b, &Ok("Late synthetic result".into()), false)
                .unwrap()
        );
        assert!(matches!(
            store.execute_parallel_run().unwrap(),
            Execution::Changed | Execution::Idle
        ));
        assert!(
            store
                .finish_run(
                    third.id,
                    &c,
                    &Ok("Synthetic specialist three".into()),
                    false
                )
                .unwrap()
        );
        let receipts = s::receipts(store.connection(), 0, batch).unwrap();
        assert!(
            receipts
                .iter()
                .any(|r| r.run == second.id && r.kind == "cancel_requested")
        );
        assert!(
            receipts
                .iter()
                .any(|r| r.run == second.id && r.kind == "unknown")
        );
        assert_eq!(
            store
                .runs()
                .unwrap()
                .iter()
                .find(|r| r.id == second.id)
                .unwrap()
                .status,
            Status::OutcomeUnknown
        );
        assert!(s::receipts(store.connection(), 1, batch).is_err());
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::write(
                std::path::PathBuf::from(e).join("sr029-specialist-fixture-receipts.json"),
                serde_json::to_vec(&receipts).unwrap(),
            )
            .unwrap();
        }
        drop(store);
        let store = crate::storage::Store::open(&path).unwrap();
        assert_eq!(s::receipts(store.connection(), 0, batch).unwrap(), receipts);
        assert_eq!(store.team_batches(0).unwrap()[0].chat, chat);
        drop(store);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn specialist_two_distinct_claims_bound_capacity_and_exact_receipts() {
        use super::specialist_execution as s;
        let (path, mut store, _, children) = specialist_fixture();
        let batch = store.team_batches(0).unwrap()[0].id;
        let now = crate::runs::unix_now() as i64;
        let first = specialist_claim(&mut store, batch, children[0], now).unwrap();
        let mut candidate = crate::runs::find(store.connection(), children[1])
            .unwrap()
            .unwrap();
        assert!(s::permits_shared_claim(store.connection(), &candidate, 2).unwrap());
        assert!(!s::permits_shared_claim(store.connection(), &candidate, 1).unwrap());
        assert!(s::permits_shared_claim(store.connection(), &candidate, 3).is_err());
        // This restriction applies to non-team candidates and tools as well.
        candidate.bot = 1;
        assert!(!s::permits_shared_claim(store.connection(), &candidate, 2).unwrap());
        candidate.bot = 2;
        candidate.operation = crate::runs::Operation::McpCall;
        assert!(!s::permits_shared_claim(store.connection(), &candidate, 2).unwrap());
        specialist_claim(&mut store, batch, children[1], now).unwrap();
        assert!(specialist_claim(&mut store, batch, children[2], now).is_err());
        assert!(specialist_claim(&mut store, batch, children[0], now).is_err());
        assert_eq!(
            s::target(store.connection(), children[0]).unwrap(),
            Some((0, batch))
        );
        assert!(s::receipts(store.connection(), 1, batch).is_err());
        let receipts = s::receipts(store.connection(), 0, batch).unwrap();
        assert_eq!(receipts.len(), 2);
        assert_eq!(
            receipts[0].claim_digest,
            crate::library::digest(first.as_bytes())
        );
        assert_eq!(
            (
                receipts[0].batch,
                receipts[0].task,
                receipts[0].bot,
                receipts[0].chat
            ),
            (batch, 1, 1, 999)
        );
        assert_eq!(receipts[0].kind, "claimed");
        assert!(
            store
                .connection()
                .execute("DELETE FROM specialist_execution_receipts", [])
                .is_err()
        );
        assert!(
            store
                .connection()
                .execute("UPDATE specialist_execution_claims SET task_id=99", [])
                .is_err()
        );
        assert!(store.connection().execute("INSERT OR REPLACE INTO specialist_execution_receipts SELECT * FROM specialist_execution_receipts LIMIT 1", []).is_err());
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn specialist_cancel_restart_unknown_never_retries_or_releases_capacity() {
        use super::specialist_execution as s;
        let (path, mut store, _, children) = specialist_fixture();
        let batch = store.team_batches(0).unwrap()[0].id;
        let now = crate::runs::unix_now() as i64;
        let token = specialist_claim(&mut store, batch, children[0], now).unwrap();
        store
            .intelligence_write(|tx| {
                assert!(s::request_cancel(tx, 1, batch, children[0], &token, now).is_err());
                assert!(s::request_cancel(tx, 0, batch, children[0], "wrong", now).is_err());
                assert!(s::completion_allowed(tx, children[0], &token, now)?);
                s::request_cancel(tx, 0, batch, children[0], &token, now)?;
                assert!(!s::completion_allowed(tx, children[0], &token, now)?);
                assert!(s::request_cancel(tx, 0, batch, children[0], &token, now).is_err());
                Ok(())
            })
            .unwrap();
        drop(store);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        store
            .intelligence_write(|tx| {
                assert_eq!(s::recover_expired(tx, now + 61)?, 1);
                assert_eq!(s::recover_expired(tx, now + 62)?, 0);
                assert!(s::record_terminal(tx, children[0], &token, now + 62).is_err());
                Ok(())
            })
            .unwrap();
        // Simulate the shared expiry recovery. Its unknown must still occupy
        // this contract's slot, even after the shared running count drops.
        store
            .connection()
            .execute(
                "UPDATE agent_runs SET status='unknown',claim=NULL,lease_until=NULL WHERE id=?",
                [children[0]],
            )
            .unwrap();
        assert!(specialist_claim(&mut store, batch, children[0], now + 62).is_err());
        specialist_claim(&mut store, batch, children[1], now + 62).unwrap();
        assert!(specialist_claim(&mut store, batch, children[2], now + 62).is_err());
        let receipts = s::receipts(store.connection(), 0, batch).unwrap();
        assert_eq!(
            receipts
                .iter()
                .filter(|r| r.run == children[0])
                .map(|r| r.kind.as_str())
                .collect::<Vec<_>>(),
            ["claimed", "cancel_requested", "unknown"]
        );
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn specialist_dependency_requires_completed_recipient_and_one_use_terminal() {
        use super::*;
        use specialist_execution as s;
        let (path, mut store, chat, children) = specialist_fixture();
        let batch = store.team_batches(0).unwrap()[0].id;
        let now = runs::unix_now() as i64;
        // Eager dependency proposal is deliberately hostile fixture input:
        // an independently approved handoff is still not dependency readiness.
        let parent = store
            .intelligence_write(|tx| {
                let p =
                    runs::insert_proposal(tx, 0, chat, Operation::Delegate, "1/999 Four", None)?;
                tx.execute(
                    "INSERT INTO coordinator_batch_runs VALUES(?,?,?)",
                    params![batch, 4, p.id],
                )?;
                Ok(p)
            })
            .unwrap();
        store
            .decide_run(0, &parent, runs::Decision::Approve)
            .unwrap();
        // Other children are approved first; keep them awaiting while the local
        // delegation executes, then restore their actual existing approvals.
        store
            .connection()
            .execute(
                "UPDATE agent_runs SET status='awaiting' WHERE operation='reason'",
                [],
            )
            .unwrap();
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Changed
        ));
        store.connection().execute("UPDATE agent_runs SET status='approved' WHERE operation='reason' AND id!= (SELECT max(id) FROM agent_runs)", []).unwrap();
        let child = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.payload == "Four")
            .unwrap();
        store
            .decide_run(1, &child, runs::Decision::Approve)
            .unwrap();
        assert!(specialist_claim(&mut store, batch, child.id, now).is_err());
        for status in ["failed", "unknown", "denied", "cancelled"] {
            store
                .connection()
                .execute(
                    "UPDATE agent_runs SET status=? WHERE id=?",
                    params![status, children[0]],
                )
                .unwrap();
            assert!(specialist_claim(&mut store, batch, child.id, now).is_err());
        }
        store
            .connection()
            .execute(
                "UPDATE agent_runs SET status='approved' WHERE id=?",
                [children[0]],
            )
            .unwrap();
        let token = specialist_claim(&mut store, batch, children[0], now).unwrap();
        let historical = s::receipts(store.connection(), 0, batch).unwrap();
        store.intelligence_write(|tx| {
            assert!(s::completion_allowed(tx, children[0], &token, now)?);
            tx.execute("UPDATE agent_runs SET status='completed',result='synthetic complete',claim=NULL,lease_until=NULL WHERE id=?", [children[0]])?;
            let r = s::record_terminal(tx, children[0], &token, now)?;
            assert_eq!(r.kind,"completed");
            assert!(s::record_terminal(tx, children[0], &token, now).is_err());
            Ok(())
        }).unwrap();
        assert_eq!(
            s::receipts(store.connection(), 0, batch).unwrap()[0],
            historical[0]
        );
        specialist_claim(&mut store, batch, child.id, now).unwrap();
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn specialist_claim_revalidates_plan_pause_and_stored_approval() {
        use super::specialist_execution as s;
        let (path, mut store, _, children) = specialist_fixture();
        let batch = store.team_batches(0).unwrap()[0].id;
        let now = crate::runs::unix_now() as i64;
        for field in ["plan", "pause", "approval"] {
            assert!(store.intelligence_write(|tx| {
                let review = s::prepare_claim(tx, 0, batch, children[0])?;
                tx.execute("UPDATE agent_runs SET status='running',claim=?,lease_until=? WHERE id=?", rusqlite::params!["a".repeat(32),now+60,children[0]])?;
                match field {
                    "plan" => { tx.execute("UPDATE coordinator_batches SET spec=spec||' ' WHERE id=?", [batch])?; },
                    "pause" => { tx.execute("UPDATE workspace_dispatch_pause SET revision=revision+2 WHERE id=1", [])?; },
                    _ => { tx.execute("DELETE FROM agent_run_approvals WHERE run_id=?", [children[0]])?; },
                }
                s::record_claim(tx, review, &"a".repeat(32), now)?;
                Ok(())
            }).is_err()); // full mutation rolls back with the rejected claim
        }
        assert!(
            s::receipts(store.connection(), 0, batch)
                .unwrap()
                .is_empty()
        );
        specialist_claim(&mut store, batch, children[0], now).unwrap();
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn specialist_known_failure_releases_slot_but_never_reuses_task_admission() {
        use super::specialist_execution as s;
        let (path, mut store, _, children) = specialist_fixture();
        let batch = store.team_batches(0).unwrap()[0].id;
        let now = crate::runs::unix_now() as i64;
        let token = specialist_claim(&mut store, batch, children[0], now).unwrap();
        specialist_claim(&mut store, batch, children[1], now).unwrap();
        store.intelligence_write(|tx| {
            assert!(s::completion_allowed(tx, children[0], &token, now)?);
            tx.execute("UPDATE agent_runs SET status='failed',error='synthetic known failure',claim=NULL,lease_until=NULL WHERE id=?", [children[0]])?;
            assert!(s::record_terminal(tx,children[0],"wrong",now).is_err());
            assert_eq!(s::record_terminal(tx,children[0],&token,now)?.kind,"failed");
            Ok(())
        }).unwrap();
        specialist_claim(&mut store, batch, children[2], now).unwrap();
        assert!(specialist_claim(&mut store, batch, children[0], now).is_err());
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn specialist_pause_cycle_invalidates_completion_and_expiry_still_records_unknown() {
        use super::specialist_execution as s;
        let (path, mut store, _, children) = specialist_fixture();
        let batch = store.team_batches(0).unwrap()[0].id;
        let now = crate::runs::unix_now() as i64;
        let token = specialist_claim(&mut store, batch, children[0], now).unwrap();
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE workspace_dispatch_pause SET revision=revision+2 WHERE id=1",
                    [],
                )?;
                assert!(!s::completion_allowed(tx, children[0], &token, now)?);
                tx.execute(
                    "UPDATE workspace_dispatch_pause SET paused=1 WHERE id=1",
                    [],
                )?;
                assert_eq!(s::recover_expired(tx, now + 61)?, 1);
                assert_eq!(s::recover_expired(tx, now + 62)?, 0);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            s::receipts(store.connection(), 0, batch)
                .unwrap()
                .last()
                .unwrap()
                .kind,
            "unknown"
        );
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    fn stop_fixture() -> (std::path::PathBuf, crate::storage::Store, i64) {
        use crate::{app::State, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-stop-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let c = store.connection();
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(bots)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let bot_cols = cols.join(",");
        let bot_values = cols
            .iter()
            .map(|v| if v == "id" { "1" } else { v.as_str() })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO bots({bot_cols}) SELECT {bot_values} FROM bots WHERE id=0"),
            [],
        )
        .unwrap();
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(chats)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let chat_cols = cols.join(",");
        let chat_values = cols
            .iter()
            .map(|v| match v.as_str() {
                "id" => "999",
                "bot_id" => "1",
                _ => v.as_str(),
            })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO chats({chat_cols}) SELECT {chat_values} FROM chats WHERE id=?"),
            [chat],
        )
        .unwrap();
        store.create_team_batch(0,chat,r#"[{"id":1,"bot":1,"chat":999,"dependencies":[],"task":"One"},{"id":2,"bot":1,"chat":999,"dependencies":[],"task":"Two"},{"id":3,"bot":1,"chat":999,"dependencies":[],"task":"Three"},{"id":4,"bot":1,"chat":999,"dependencies":[1],"task":"Four"}]"#).unwrap();
        (path, store, chat)
    }
    #[test]
    fn stop_both_policy_modes_replay_reopen_and_worker_fences() {
        use super::*;
        use crate::runs::Decision;
        for worker in [false, true] {
            let (path, mut store, chat) = stop_fixture();
            let b = store.team_batches(0).unwrap().remove(0);
            if worker {
                store
                    .intelligence_write(|tx| set_worker(tx, 0, &b, true, 100))
                    .unwrap();
            } else {
                store.set_team_auto(0, &b, true).unwrap();
            }
            let b = store.team_batches(0).unwrap().remove(0);
            store.propose_ready_tasks(0, &b).unwrap();
            let parents = store.runs().unwrap();
            store.decide_run(0, &parents[0], Decision::Approve).unwrap();
            let b = store.team_batches(0).unwrap().remove(0);
            let p = store
                .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 100))
                .unwrap();
            assert_eq!(p.links.len(), 3);
            let before = store.runs().unwrap();
            assert!(
                store
                    .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, "wrong", 101))
                    .is_err()
            );
            assert!(
                store
                    .intelligence_write(|tx| confirm_stop(tx, 1, chat, &p, &p.nonce, 101))
                    .is_err()
            );
            assert!(
                store
                    .intelligence_write(|tx| confirm_stop(tx, 0, 999, &p, &p.nonce, 101))
                    .is_err()
            );
            for at in [99, 400] {
                assert!(
                    store
                        .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, &p.nonce, at))
                        .is_err()
                );
            }
            assert_eq!(store.runs().unwrap(), before);
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, &p.nonce, 399))
                .unwrap();
            assert!(
                store
                    .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, &p.nonce, 399))
                    .is_err()
            );
            for r in store.runs().unwrap() {
                assert_eq!(
                    r.status,
                    if r.id == parents[0].id {
                        Status::Revoked
                    } else {
                        Status::Cancelled
                    }
                );
            }
            let stopped = store.team_batches(0).unwrap().remove(0);
            assert!(stopped.stopped && !stopped.auto_queue && stopped.worker_until.is_none());
            assert!(stopped.ready.ready_ids.is_empty());
            assert_eq!(
                store
                    .connection()
                    .query_row("SELECT count(*) FROM agent_run_approvals", [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                1
            ); // stop creates no approval

            assert!(store.set_team_auto(0, &stopped, true).is_err());
            assert!(store.propose_ready_tasks(0, &stopped).is_err());
            assert!(
                store
                    .intelligence_write(|tx| set_worker(tx, 0, &stopped, true, 101))
                    .is_err()
            );
            assert!(
                store
                    .intelligence_write(|tx| retry_failed(
                        tx,
                        0,
                        &stopped,
                        &FailedAttempt {
                            task: 1,
                            parent: 1,
                            child: 2
                        }
                    ))
                    .is_err()
            );
            drop(store);
            let mut store =
                crate::app::State::from_store(crate::storage::Store::open(&path).unwrap())
                    .unwrap()
                    .store
                    .unwrap();
            assert!(store.team_batches(0).unwrap()[0].stopped);
            assert_eq!(store.tick_team_auto().unwrap(), 0);
            assert!(!store.scheduler_maintenance().unwrap());
            assert_eq!(store.runs().unwrap().len(), 3);
            // Even stale externally restored policy rows cannot bypass the marker.
            store
                .connection()
                .execute(
                    "INSERT INTO coordinator_auto_queue VALUES(?,1) ON CONFLICT(batch_id) DO UPDATE SET enabled=1",
                    [b.id],
                )
                .unwrap();
            store
                .connection()
                .execute(
                    "INSERT INTO coordinator_worker_policies VALUES(?,'stale',1,9999999999)",
                    [b.id],
                )
                .unwrap();
            assert_eq!(store.tick_team_auto().unwrap(), 0);
            assert!(store.scheduler_maintenance().unwrap());
            assert!(!store.scheduler_maintenance().unwrap());
            assert_eq!(store.runs().unwrap().len(), 3);
            assert_eq!(
                store
                    .connection()
                    .query_row("SELECT count(*) FROM coordinator_batch_stops", [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                1
            );
            assert!(
                store
                    .connection()
                    .execute("DELETE FROM coordinator_batch_stops", [])
                    .is_err()
            );
            drop(store);
            std::fs::remove_file(path).unwrap();
        }
    }
    #[test]
    fn stop_stale_equal_count_swap_and_invalid_canonical_links_fail_closed() {
        use super::*;
        let (path, mut store, chat) = stop_fixture();
        let b = store.team_batches(0).unwrap().remove(0);
        store.propose_ready_tasks(0, &b).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        let p = store
            .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 100))
            .unwrap();
        let old = p.links[0].parent.id;
        let fresh = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, Operation::Delegate, "1/999 One", None)
            })
            .unwrap();
        store
            .connection()
            .execute(
                "UPDATE coordinator_batch_runs SET parent_run=? WHERE batch_id=? AND task_id=1",
                params![fresh.id, b.id],
            )
            .unwrap();
        assert_eq!(store.team_batches(0).unwrap()[0], b); // identical readiness and counts
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, &p.nonce, 101))
                .is_err()
        );
        let fresh_review = store
            .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 101))
            .unwrap();
        assert_ne!(fresh_review.nonce, p.nonce);
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, &p.nonce, 102))
                .is_err()
        );
        store
            .connection()
            .execute("UPDATE agent_runs SET payload='{}' WHERE id=?", [fresh.id])
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(
                    tx,
                    0,
                    chat,
                    &fresh_review,
                    &fresh_review.nonce,
                    102
                ))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 102))
                .is_err()
        );
        assert!(!is_stopped(store.connection(), b.id).unwrap());
        assert_eq!(
            runs::find(store.connection(), old).unwrap().unwrap().status,
            Status::AwaitingApproval
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn stop_preserves_independent_held_running_unknown_and_completed_children() {
        use super::*;
        use crate::runs::{Decision, Execution};
        for status in [
            Status::AwaitingApproval,
            Status::Approved,
            Status::Running,
            Status::OutcomeUnknown,
            Status::Completed,
            Status::Denied,
            Status::Revoked,
            Status::Cancelled,
            Status::Failed,
        ] {
            let (path, mut store, chat) = stop_fixture();
            let b = store.team_batches(0).unwrap().remove(0);
            store.propose_ready_tasks(0, &b).unwrap();
            let parent = store
                .runs()
                .unwrap()
                .into_iter()
                .find(|r| r.payload.contains("One"))
                .unwrap();
            store.decide_run(0, &parent, Decision::Approve).unwrap();
            assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
            let child = store
                .runs()
                .unwrap()
                .into_iter()
                .find(|r| r.bot == 1)
                .unwrap();
            if status != Status::AwaitingApproval {
                store.decide_run(1, &child, Decision::Approve).unwrap();
            }
            if matches!(
                status,
                Status::Running
                    | Status::OutcomeUnknown
                    | Status::Completed
                    | Status::Denied
                    | Status::Revoked
                    | Status::Cancelled
                    | Status::Failed
            ) {
                store
                    .connection()
                    .execute(
                        "UPDATE agent_runs SET status=?1,result=?2,claim=CASE WHEN ?1='running' THEN 'synthetic-stop-claim' END,lease_until=CASE WHEN ?1='running' THEN 9999999999 END WHERE id=?3",
                        params![
                            status.key(),
                            if status == Status::Completed {
                                Some("Retained result")
                            } else {
                                None
                            },
                            child.id
                        ],
                    )
                    .unwrap();
            }
            let independent = runs::find(store.connection(), child.id).unwrap().unwrap();
            let parent = runs::find(store.connection(), parent.id).unwrap().unwrap();
            let b = store.team_batches(0).unwrap().remove(0);
            let p = store
                .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 100))
                .unwrap();
            assert_eq!(
                p.links
                    .iter()
                    .find(|l| l.task == 1)
                    .unwrap()
                    .child
                    .as_ref()
                    .unwrap()
                    .status,
                status.key()
            );
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, &p.nonce, 101))
                .unwrap();
            assert_eq!(
                runs::find(store.connection(), child.id).unwrap().unwrap(),
                independent
            );
            assert_eq!(
                runs::find(store.connection(), parent.id).unwrap().unwrap(),
                parent
            );
            // Held recipient can still independently approve after the batch stop.
            if status == Status::AwaitingApproval {
                store
                    .decide_run(1, &independent, Decision::Approve)
                    .unwrap();
            }
            drop(store);
            std::fs::remove_file(path).unwrap();
        }
    }
    #[test]
    fn stop_sql_failure_rolls_back_even_if_outer_transaction_commits() {
        use super::*;
        let (path, mut store, chat) = stop_fixture();
        let b = store.team_batches(0).unwrap().remove(0);
        store.set_team_auto(0, &b, true).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        store.propose_ready_tasks(0, &b).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        let p = store
            .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 100))
            .unwrap();
        let before = store.runs().unwrap();
        store.connection().execute_batch("CREATE TRIGGER stop_test_failure BEFORE INSERT ON agent_run_events WHEN NEW.event='cancelled' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
        store
            .intelligence_write(|tx| {
                assert!(confirm_stop(tx, 0, chat, &p, &p.nonce, 101).is_err());
                Ok(())
            })
            .unwrap();
        assert_eq!(store.runs().unwrap(), before);
        assert_eq!(store.team_batches(0).unwrap()[0], b);
        assert!(!is_stopped(store.connection(), b.id).unwrap());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn stop_additive_migration_retains_existing_batches_without_fabricated_history() {
        use super::*;
        let (path, mut store, _) = stop_fixture();
        let b = store.team_batches(0).unwrap().remove(0);
        store.propose_ready_tasks(0, &b).unwrap();
        let before = store.runs().unwrap();
        let batch = store.team_batches(0).unwrap().remove(0);
        store
            .connection()
            .execute_batch(
                "DROP TABLE coordinator_batch_stop_reviews; DROP TABLE coordinator_batch_stops;",
            )
            .unwrap();
        assert!(store.team_batches(0).is_err()); // missing migration fails closed
        store.intelligence_write(|tx| migrate(tx)).unwrap();
        store.intelligence_write(|tx| migrate(tx)).unwrap();
        assert_eq!(store.team_batches(0).unwrap()[0], batch);
        assert_eq!(store.runs().unwrap(), before);
        for table in ["coordinator_batch_stops", "coordinator_batch_stop_reviews"] {
            assert_eq!(
                store
                    .connection()
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn stop_rejects_child_link_to_unrelated_recipient_task_without_mutation() {
        use super::*;
        use crate::runs::{Decision, Execution};
        let (path, mut store, chat) = stop_fixture();
        let b = store.team_batches(0).unwrap().remove(0);
        store.propose_ready_tasks(0, &b).unwrap();
        let parent = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.payload.contains("One"))
            .unwrap();
        store.decide_run(0, &parent, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let b = store.team_batches(0).unwrap().remove(0);
        let p = store
            .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 100))
            .unwrap();
        let unrelated = store
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    1,
                    999,
                    Operation::Reason,
                    "Independent unrelated work",
                    None,
                )
            })
            .unwrap();
        store
            .connection()
            .execute(
                "UPDATE coordinator_handoffs SET child_run=? WHERE parent_run=?",
                params![unrelated.id, parent.id],
            )
            .unwrap();
        assert_eq!(store.team_batches(0).unwrap()[0], b);
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &p, &p.nonce, 101))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| preview_stop(tx, 0, chat, &b, 101))
                .is_err()
        );
        assert!(!is_stopped(store.connection(), b.id).unwrap());
        assert_eq!(
            runs::find(store.connection(), unrelated.id)
                .unwrap()
                .unwrap(),
            unrelated
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn rejects_invalid_graphs() {
        let raw = r#"[{"id":1,"bot":2,"chat":3,"dependencies":[1],"task":"one"}]"#;
        assert!(super::parse(raw).is_err());
        let good = r#"[{"id":1,"bot":2,"chat":3,"dependencies":[],"task":"one"},{"id":2,"bot":3,"chat":4,"dependencies":[1],"task":"two"}]"#;
        assert_eq!(super::parse(good).unwrap().len(), 2);
    }

    #[test]
    fn dependency_waits_for_recipient_and_survives_restart() {
        use crate::{
            app::State,
            runs::{Decision, Execution, Status},
            storage::Store,
        };
        let path =
            std::env::temp_dir().join(format!("tara-team-batch-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        // A second synthetic owner/conversation via the existing full schema.
        let c = store.connection();
        let sql: String = c
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='bots'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let _ = sql; // fixture rows are copied from existing persisted identity below
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(bots)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let bot_cols = cols.join(",");
        let bot_values = cols
            .iter()
            .map(|v| if v == "id" { "1" } else { v.as_str() })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO bots({bot_cols}) SELECT {bot_values} FROM bots WHERE id=0"),
            [],
        )
        .unwrap();
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(chats)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let chat_cols = cols.join(",");
        let chat_values = cols
            .iter()
            .map(|v| match v.as_str() {
                "id" => "999",
                "bot_id" => "1",
                _ => v.as_str(),
            })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO chats({chat_cols}) SELECT {chat_values} FROM chats WHERE id=?"),
            [chat],
        )
        .unwrap();
        let raw = r#"[{"id":1,"bot":1,"chat":999,"dependencies":[],"task":"First"},{"id":2,"bot":1,"chat":999,"dependencies":[1],"task":"Second"}]"#;
        store.create_team_batch(0, chat, raw).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        assert_eq!(b.ready.ready_ids, [1]);
        assert!(store.propose_ready_tasks(1, &b).is_err());
        store.set_team_auto(0, &b, true).unwrap();
        assert_eq!(store.tick_team_auto().unwrap(), 1);
        assert_eq!(store.tick_team_auto().unwrap(), 0);
        assert!(store.propose_ready_tasks(0, &b).is_err());
        let parent = store.runs().unwrap().remove(0);
        store.decide_run(0, &parent, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let child = store.runs().unwrap().remove(0);
        assert_eq!(child.status, Status::AwaitingApproval);
        assert!(store.team_batches(0).unwrap()[0].ready.ready_ids.is_empty());
        store.decide_run(1, &child, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!("recipient claim")
        };
        assert!(
            store
                .finish_run(run.id, &claim, &Ok("Synthetic shared result".into()), false)
                .unwrap()
        );
        let child = store.runs().unwrap().remove(0);
        assert!(store.shared_results(0).unwrap().is_empty());
        assert!(
            store
                .share_handoff(0, &child, "Synthetic shared result")
                .is_err()
        );
        store
            .share_handoff(1, &child, "Synthetic shared result")
            .unwrap();
        assert_eq!(
            store.shared_results(0).unwrap()[0].body,
            "Synthetic shared result"
        );
        assert!(store.shared_results(1).unwrap().is_empty());
        assert!(
            store
                .share_handoff(1, &child, "Synthetic shared result")
                .is_err()
        );
        store
            .save_skill(1, &child, "Synthetic skill", "Review the result.")
            .unwrap();
        assert_eq!(store.procedures(1).unwrap().len(), 1);
        assert!(store.procedures(0).unwrap().is_empty());
        drop(store);
        let reopened = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = reopened.store.unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        assert_eq!(b.ready.ready_ids, [2]);
        assert_eq!(b.ready.completed_count, 1);
        assert!(b.auto_queue);
        assert_eq!(store.tick_team_auto().unwrap(), 1);
        assert_eq!(store.tick_team_auto().unwrap(), 0);
        assert_eq!(store.runs().unwrap()[0].status, Status::AwaitingApproval);
        let denied = store.runs().unwrap().remove(0);
        store.decide_run(0, &denied, Decision::Deny).unwrap();
        assert_eq!(store.tick_team_auto().unwrap(), 0);
        assert!(!store.team_batches(0).unwrap()[0].auto_queue);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn restricted_batch_automation_and_delegation_preflight() {
        use crate::{
            app::State,
            connector_policy as policy,
            runs::{Decision, Execution, Status},
            security_preflight as preflight,
            storage::Store,
        };
        let path = std::env::temp_dir().join(format!(
            "tara-restricted-batch-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        // A second synthetic owner/conversation via the existing full schema.
        let c = store.connection();
        let sql: String = c
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='bots'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let _ = sql; // fixture rows are copied from existing persisted identity below
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(bots)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let bot_cols = cols.join(",");
        let bot_values = cols
            .iter()
            .map(|v| if v == "id" { "1" } else { v.as_str() })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO bots({bot_cols}) SELECT {bot_values} FROM bots WHERE id=0"),
            [],
        )
        .unwrap();
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(chats)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let chat_cols = cols.join(",");
        let chat_values = cols
            .iter()
            .map(|v| match v.as_str() {
                "id" => "999",
                "bot_id" => "1",
                _ => v.as_str(),
            })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO chats({chat_cols}) SELECT {chat_values} FROM chats WHERE id=?"),
            [chat],
        )
        .unwrap();

        let raw = r#"[{"id":1,"bot":1,"chat":999,"dependencies":[],"task":"First"},{"id":2,"bot":1,"chat":999,"dependencies":[1],"task":"Second"}]"#;
        store.create_team_batch(0, chat, raw).unwrap();
        let initial = store.team_batches(0).unwrap().remove(0);
        store.set_team_auto(0, &initial, true).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        let now = crate::runs::unix_now();
        store
            .intelligence_write(|tx| super::set_worker(tx, 0, &b, true, now as i64))
            .unwrap();
        let p = policy::recipient_policy(store.connection(), 0, 1).unwrap();
        store
            .intelligence_write(|tx| policy::toggle_recipient(tx, 0, chat, &p))
            .unwrap();
        let blocked = store.team_batches(0).unwrap().remove(0);
        assert!(!blocked.auto_queue && blocked.worker_until.is_none());
        assert!(store.set_team_auto(0, &blocked, true).is_err());
        assert!(
            store
                .intelligence_write(|tx| super::set_worker(tx, 0, &blocked, true, now as i64))
                .is_err()
        );
        assert!(store.propose_ready_tasks(0, &blocked).is_err());
        assert_eq!(store.tick_team_auto().unwrap(), 0);
        assert!(!store.scheduler_maintenance().unwrap());
        let p = policy::recipient_policy(store.connection(), 0, 1).unwrap();
        store
            .intelligence_write(|tx| policy::toggle_recipient(tx, 0, chat, &p))
            .unwrap();
        assert!(store.set_team_auto(0, &initial, true).is_err());
        assert!(
            store
                .intelligence_write(|tx| super::set_worker(tx, 0, &initial, true, now as i64))
                .is_err()
        );
        let fresh = store.team_batches(0).unwrap().remove(0);
        assert!(!fresh.auto_queue && fresh.worker_until.is_none());
        let pf = preflight::policy(store.connection(), 0).unwrap();
        store
            .intelligence_write(|tx| preflight::toggle(tx, 0, chat, pf))
            .unwrap();
        store
            .intelligence_write(|tx| super::set_worker(tx, 0, &fresh, true, now as i64))
            .unwrap();
        assert!(store.scheduler_maintenance().unwrap());
        let parent = store.runs().unwrap().remove(0);
        assert!(store.decide_run(0, &parent, Decision::Approve).is_err());
        store
            .intelligence_write(|tx| preflight::record(tx, 0, chat, &parent, now))
            .unwrap();
        store.decide_run(0, &parent, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let child = store.runs().unwrap().remove(0);
        assert_eq!(child.bot, 1);
        assert_eq!(child.status, Status::AwaitingApproval);
        let p = policy::recipient_policy(store.connection(), 0, 1).unwrap();
        store
            .intelligence_write(|tx| policy::toggle_recipient(tx, 0, chat, &p))
            .unwrap();
        assert_eq!(
            store
                .runs()
                .unwrap()
                .iter()
                .find(|r| r.id == child.id)
                .unwrap()
                .status,
            Status::AwaitingApproval
        );
        assert!(store.team_batches(0).unwrap()[0].worker_until.is_none());
        store.decide_run(1, &child, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!("synthetic child")
        };
        store
            .finish_run(run.id, &claim, &Ok("Synthetic result".into()), false)
            .unwrap();
        assert_eq!(store.team_batches(0).unwrap()[0].ready.ready_ids, [2]);
        assert!(!store.scheduler_maintenance().unwrap());
        drop(store);
        let mut store = State::from_store(Store::open(&path).unwrap())
            .unwrap()
            .store
            .unwrap();
        assert!(!store.scheduler_maintenance().unwrap());
        assert_eq!(store.tick_team_auto().unwrap(), 0);
        let p = policy::recipient_policy(store.connection(), 0, 1).unwrap();
        store
            .intelligence_write(|tx| policy::toggle_recipient(tx, 0, chat, &p))
            .unwrap();
        let fresh = store.team_batches(0).unwrap().remove(0);
        assert!(fresh.worker_until.is_none() && !fresh.auto_queue);
        store.set_team_auto(0, &fresh, true).unwrap();
        assert_eq!(store.tick_team_auto().unwrap(), 1);
        let parent = store.runs().unwrap().remove(0);
        // Directly inject a restriction to exercise the independent preflight fence.
        store.connection().execute("UPDATE local_delegate_recipient_policy SET blocked=1 WHERE bot_id=0 AND recipient=1",[]).unwrap();
        assert!(
            store
                .intelligence_write(|tx| preflight::record(tx, 0, chat, &parent, now))
                .is_err()
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn supervised_progression_retry_and_scoped_synthesis() {
        use crate::{
            app::State,
            runs::{Decision, Execution, Status},
            storage::Store,
        };
        let path = std::env::temp_dir().join(format!(
            "tara-team-supervised-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        // A second synthetic owner/conversation via the existing full schema.
        let c = store.connection();
        let sql: String = c
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='bots'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let _ = sql; // fixture rows are copied from existing persisted identity below
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(bots)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let bot_cols = cols.join(",");
        let bot_values = cols
            .iter()
            .map(|v| if v == "id" { "1" } else { v.as_str() })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO bots({bot_cols}) SELECT {bot_values} FROM bots WHERE id=0"),
            [],
        )
        .unwrap();
        let cols: Vec<String> = {
            let mut q = c.prepare("PRAGMA table_info(chats)").unwrap();
            q.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let chat_cols = cols.join(",");
        let chat_values = cols
            .iter()
            .map(|v| match v.as_str() {
                "id" => "999",
                "bot_id" => "1",
                _ => v.as_str(),
            })
            .collect::<Vec<_>>()
            .join(",");
        c.execute(
            &format!("INSERT INTO chats({chat_cols}) SELECT {chat_values} FROM chats WHERE id=?"),
            [chat],
        )
        .unwrap();

        let raw = r#"[{"id":1,"bot":1,"chat":999,"dependencies":[],"task":"First"},{"id":2,"bot":1,"chat":999,"dependencies":[1],"task":"Second"}]"#;
        store.create_team_batch(0, chat, raw).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        let now = crate::runs::unix_now() as i64;
        assert!(!store.scheduler_maintenance().unwrap());
        store
            .intelligence_write(|tx| super::set_worker(tx, 0, &b, true, now))
            .unwrap();
        assert!(store.scheduler_maintenance().unwrap());
        assert!(!store.scheduler_maintenance().unwrap());
        let p = store.runs().unwrap().remove(0);
        assert_eq!(p.status, Status::AwaitingApproval);
        store.decide_run(0, &p, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let child = store.runs().unwrap().remove(0);
        store.decide_run(1, &child, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        store
            .finish_run(
                run.id,
                &claim,
                &Err("Synthetic known terminal failure".into()),
                false,
            )
            .unwrap();
        assert!(store.scheduler_maintenance().unwrap());
        let b = store.team_batches(0).unwrap().remove(0);
        assert!(b.worker_until.is_none());
        assert_eq!(b.retryable.len(), 1);
        assert!(b.ready.ready_ids.is_empty());
        let a = b.retryable[0].clone();
        assert!(
            store
                .intelligence_write(|tx| super::retry_failed(tx, 1, &b, &a))
                .is_err()
        );
        let fresh = store
            .intelligence_write(|tx| super::retry_failed(tx, 0, &b, &a))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| super::retry_failed(tx, 0, &b, &a))
                .is_err()
        );
        assert_ne!(fresh, p.id);
        let mut b = store.team_batches(0).unwrap().remove(0);
        assert!(b.worker_until.is_none());
        store
            .intelligence_write(|tx| super::set_worker(tx, 0, &b, true, now))
            .unwrap();
        // Fresh approvals on both agents, dependency two is not ready before completion.
        let p = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == fresh)
            .unwrap();
        store.decide_run(0, &p, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let child = store.runs().unwrap().remove(0);
        assert_eq!(child.status, Status::AwaitingApproval);
        store.decide_run(1, &child, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        store
            .finish_run(
                run.id,
                &claim,
                &Ok("First shared synthetic result. Private remainder.".into()),
                false,
            )
            .unwrap();
        let first = store.runs().unwrap().remove(0);
        store
            .share_handoff(1, &first, "First shared synthetic result.")
            .unwrap();
        b = store.team_batches(0).unwrap().remove(0);
        assert_eq!(b.ready.ready_ids, [2]);
        let batch = b.id;
        assert!(
            store
                .intelligence_write(|tx| super::synthesis_data(tx, 0, chat, batch))
                .is_err()
        );
        drop(store);
        let mut store = State::from_store(Store::open(&path).unwrap())
            .unwrap()
            .store
            .unwrap();
        assert!(store.scheduler_maintenance().unwrap());
        let p = store.runs().unwrap().remove(0);
        store.decide_run(0, &p, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let child = store.runs().unwrap().remove(0);
        store.decide_run(1, &child, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        store
            .finish_run(
                run.id,
                &claim,
                &Ok("Second shared synthetic result.".into()),
                false,
            )
            .unwrap();
        let second = store.runs().unwrap().remove(0);
        assert!(
            store
                .intelligence_write(|tx| super::synthesis_data(tx, 0, chat, batch))
                .is_err()
        );
        store
            .share_handoff(1, &second, "Second shared synthetic result.")
            .unwrap();
        let data = store
            .intelligence_write(|tx| super::synthesis_data(tx, 0, chat, batch))
            .unwrap()
            .to_string();
        assert!(
            data.contains("First shared synthetic result.")
                && data.contains("Second shared synthetic result.")
                && !data.contains("Private remainder")
        );
        // Even a different contiguous excerpt from the same completed result was
        // not the excerpt explicitly shared. Neither display nor synthesis may use it.
        store
            .connection()
            .execute(
                "UPDATE coordinator_shared_results SET body='Private remainder.' WHERE child_run=?",
                [first.id],
            )
            .unwrap();
        assert!(store.shared_results(0).is_err());
        assert!(
            store
                .intelligence_write(|tx| super::synthesis_data(tx, 0, chat, batch))
                .is_err()
        );
        store.connection().execute("UPDATE coordinator_shared_results SET body='First shared synthetic result.' WHERE child_run=?",[first.id]).unwrap();
        store.connection().execute("UPDATE agent_runs SET result='First shared synthetic result. Changed remainder.' WHERE id=?",[first.id]).unwrap();
        assert!(store.shared_results(0).is_err());
        store.connection().execute("UPDATE agent_runs SET result='First shared synthetic result. Private remainder.' WHERE id=?",[first.id]).unwrap();
        assert_eq!(store.shared_results(0).unwrap().len(), 2);
        let synth = store
            .request_team_assist(0, chat, &crate::team_ai::Input::SynthesizeBatch { batch })
            .unwrap();
        assert_eq!(synth.status, Status::AwaitingApproval);
        let ctx = synth.context.as_ref().unwrap();
        assert!(
            ctx.memory_data.is_empty()
                && ctx.personal_data.is_empty()
                && ctx.memory_trace.is_empty()
        );
        assert!(!synth.payload.contains("Private remainder"));
        store.decide_run(0, &synth, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!()
        };
        assert_eq!(run.id, synth.id);
        store
            .finish_run(
                run.id,
                &claim,
                &Ok("Synthetic synthesis only".into()),
                false,
            )
            .unwrap();

        assert!(store.scheduler_maintenance().unwrap());
        assert!(store.team_batches(0).unwrap()[0].worker_until.is_none());
        // Fresh policy stops on pause/resume even if no scan ran while paused.
        store.create_team_batch(0, chat, raw).unwrap();
        let b = store.team_batches(0).unwrap().remove(0);
        store
            .intelligence_write(|tx| super::set_worker(tx, 0, &b, true, now))
            .unwrap();
        let pause = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(pause, true).unwrap();
        let pause = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(pause, false).unwrap();
        assert!(store.scheduler_maintenance().unwrap());
        let b = store.team_batches(0).unwrap().remove(0);
        assert!(b.worker_until.is_none());
        assert_eq!(b.ready.ready_ids, [1]);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
