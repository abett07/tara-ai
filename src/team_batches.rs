//! Explicit owner-authored dependency batches. Readiness only creates proposals.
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
    CREATE TABLE IF NOT EXISTS coordinator_failed_attempts(batch_id INTEGER NOT NULL REFERENCES coordinator_batches(id),task_id INTEGER NOT NULL,parent_run INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),child_run INTEGER NOT NULL UNIQUE REFERENCES agent_runs(id),PRIMARY KEY(batch_id,task_id,parent_run));")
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
        let ready = graph::execution_readiness(&nodes, 4usize.saturating_sub(occupied))
            .map_err(|_| invalid())?;
        let auto_queue = auto_enabled(c, id)?;
        let worker_until = worker_policy(c, id)?.map(|(_, _, until)| until);
        let retryable = failed_attempts(c, id, &tasks, &nodes)?;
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
    if &b != expected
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
            !pause.paused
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
    if &b != expected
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
    if current != *snapshot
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
        if !runs::owner_exists(tx, bot, b.chat)?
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
    if b != *snapshot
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
#[cfg(test)]
mod tests {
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
