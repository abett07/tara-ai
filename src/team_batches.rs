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
    CREATE TABLE IF NOT EXISTS coordinator_auto_queue(batch_id INTEGER PRIMARY KEY REFERENCES coordinator_batches(id), enabled INTEGER NOT NULL CHECK(enabled IN (0,1)));")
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
        out.push(Batch {
            id,
            bot,
            chat,
            tasks,
            nodes,
            ready,
            auto_queue,
        });
    }
    Ok(out)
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
            if !runs::owner_exists(tx, t.bot, t.chat)? {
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
pub fn propose_ready(tx: &Transaction<'_>, bot: i64, snapshot: &Batch) -> rusqlite::Result<usize> {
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
}
