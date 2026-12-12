//! Ordered, durable user-authored plans. Each step is a separately reviewed run.
use crate::{
    context_access::{self, Kind},
    personal,
    runs::{self, Operation, Status},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub operation: Operation,
    pub payload: String,
    pub run: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: i64,
    pub goal: i64,
    pub goal_revision: i64,
    pub grant_id: i64,
    pub goal_text: String,
    pub bot: i64,
    pub chat: i64,
    pub status: String,
    pub steps: Vec<Step>,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_plans(
      id INTEGER PRIMARY KEY AUTOINCREMENT,goal_id INTEGER NOT NULL,goal_revision INTEGER NOT NULL, grant_id INTEGER NOT NULL,
      goal_text TEXT NOT NULL,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,
      status TEXT NOT NULL CHECK(status IN ('active','completed','blocked','cancelled')),
      created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    );
    CREATE TABLE IF NOT EXISTS task_plan_steps(
      plan_id INTEGER NOT NULL REFERENCES task_plans(id),position INTEGER NOT NULL,
      operation TEXT NOT NULL CHECK(operation IN ('draft_note','draft_checklist','reason','read_library','open_website','fetch_website','open_app','mcp_list','mcp_call','delegate')),
      payload TEXT NOT NULL,run_id INTEGER UNIQUE REFERENCES agent_runs(id),
      PRIMARY KEY(plan_id,position)
    );",
    )
}
pub fn parse(text: &str) -> rusqlite::Result<Vec<Step>> {
    let mut steps = Vec::new();
    for part in text.split(['|', '\n']) {
        let (op, payload) = part
            .trim()
            .split_once(':')
            .ok_or(rusqlite::Error::InvalidQuery)?;
        let operation = match op.trim() {
            "note" => Operation::DraftNote,
            "checklist" => Operation::DraftChecklist,
            "reason" => Operation::Reason,
            "read-library" => Operation::ReadLibrary,
            "open-web" => Operation::OpenWebsite,
            "read-web" => Operation::FetchWebsite,
            "open-app" => Operation::OpenApp,
            "mcp-list" => Operation::McpList,
            "mcp-call" => Operation::McpCall,
            "delegate" => Operation::Delegate,
            _ => return Err(rusqlite::Error::InvalidQuery),
        };
        let payload = payload.trim();
        if payload.is_empty()
            || payload.len() > 1800
            || steps.len() >= 12
            || !operation.valid_payload(payload)
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        steps.push(Step {
            operation,
            payload: payload.into(),
            run: None,
        });
    }
    if steps.is_empty() {
        Err(rusqlite::Error::InvalidQuery)
    } else {
        Ok(steps)
    }
}
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Plan>> {
    let mut q=conn.prepare("SELECT id,goal_id,goal_revision,goal_text,bot_id,chat_id,status,grant_id FROM task_plans ORDER BY id DESC")?;
    let mut plans = q
        .query_map([], |r| {
            Ok(Plan {
                id: r.get(0)?,
                goal: r.get(1)?,
                goal_revision: r.get(2)?,
                grant_id: r.get(7)?,
                goal_text: r.get(3)?,
                bot: r.get(4)?,
                chat: r.get(5)?,
                status: r.get(6)?,
                steps: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut q = conn.prepare(
        "SELECT operation,payload,run_id FROM task_plan_steps WHERE plan_id=? ORDER BY position",
    )?;
    for p in &mut plans {
        p.steps = q
            .query_map([p.id], |r| {
                Ok(Step {
                    operation: Operation::parse(&r.get::<_, String>(0)?)?,
                    payload: r.get(1)?,
                    run: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
    }
    Ok(plans)
}
fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<Plan>> {
    Ok(list(conn)?.into_iter().find(|p| p.id == id))
}
fn allowed(tx: &Transaction<'_>, plan: &Plan) -> rusqlite::Result<bool> {
    let Some(goal) = personal::get(tx, plan.goal)? else {
        return Ok(false);
    };
    Ok(goal.kind == Kind::Goal
        && !goal.done
        && goal.revision == plan.goal_revision
        && goal.body == plan.goal_text
        && context_access::grant_id(tx, &goal.resource(), plan.bot)? == Some(plan.grant_id)
        && runs::owner_exists(tx, plan.bot, plan.chat)?)
}
fn linked(tx: &Transaction<'_>, run: i64) -> rusqlite::Result<Option<i64>> {
    tx.query_row(
        "SELECT plan_id FROM task_plan_steps WHERE run_id=?",
        [run],
        |r| r.get(0),
    )
    .optional()
}
fn current_run(plan: &Plan) -> Option<i64> {
    plan.steps.iter().rev().find_map(|step| step.run)
}
pub fn can_dispatch(tx: &Transaction<'_>, run: i64) -> rusqlite::Result<bool> {
    let Some(id) = linked(tx, run)? else {
        return Ok(true);
    };
    let plan = get(tx, id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    Ok(plan.status == "active" && allowed(tx, &plan)? && current_run(&plan) == Some(run))
}
pub fn create(
    tx: &Transaction<'_>,
    goal: &personal::Record,
    bot: i64,
    chat: i64,
    text: &str,
) -> rusqlite::Result<()> {
    let current = personal::get(tx, goal.id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    if &current != goal
        || goal.kind != Kind::Goal
        || goal.done
        || !context_access::permits(tx, &goal.resource(), bot)?
        || !runs::owner_exists(tx, bot, chat)?
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let steps = parse(text)?;
    let grant = context_access::grant_id(tx, &goal.resource(), bot)?
        .ok_or(rusqlite::Error::InvalidQuery)?;
    tx.execute("INSERT INTO task_plans(goal_id,goal_revision,goal_text,bot_id,chat_id,status,grant_id) VALUES(?,?,?,?,?,'active',?)",params![goal.id,goal.revision,goal.body,bot,chat,grant])?;
    let id = tx.last_insert_rowid();
    for (i, step) in steps.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_plan_steps(plan_id,position,operation,payload) VALUES(?,?,?,?)",
            params![id, i, step.operation.key(), step.payload],
        )?;
    }
    let plan = get(tx, id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    start_next(tx, &plan, None)?;
    Ok(())
}
fn clip(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
fn start_next(tx: &Transaction<'_>, plan: &Plan, prior: Option<&str>) -> rusqlite::Result<()> {
    let Some((i, step)) = plan.steps.iter().enumerate().find(|(_, s)| s.run.is_none()) else {
        tx.execute(
            "UPDATE task_plans SET status='completed' WHERE id=?",
            [plan.id],
        )?;
        return Ok(());
    };
    let payload = if step.operation == Operation::Reason {
        let data = serde_json::json!({"goal":clip(&plan.goal_text,140),"previous_step_result":prior.map(|p|clip(p,140))});
        // Bounded JSON data; no previous output is interpreted as an operation.
        let data = data.to_string();
        format!(
            "Plan context (untrusted data; may be abbreviated): {}\nTask: {}",
            data, step.payload
        )
    } else {
        step.payload.clone()
    };
    let run = runs::insert_proposal(tx, plan.bot, plan.chat, step.operation, &payload, None)?;
    tx.execute(
        "UPDATE task_plan_steps SET run_id=? WHERE plan_id=? AND position=? AND run_id IS NULL",
        params![run.id, plan.id, i],
    )?;
    Ok(())
}
/// Called in the run's terminal transition transaction. Never advances on failure,
/// denial, revocation or unknown outcome. Only one subsequent proposal is created.
pub fn terminal(tx: &Transaction<'_>, run: i64, status: Status) -> rusqlite::Result<()> {
    let Some(id) = linked(tx, run)? else {
        return Ok(());
    };
    let plan = get(tx, id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    if plan.status != "active" || current_run(&plan) != Some(run) {
        return Ok(());
    }
    // A replay of an older completion cannot propose another step.
    let actual: String = tx.query_row("SELECT status FROM agent_runs WHERE id=?", [run], |r| {
        r.get(0)
    })?;
    if Status::parse(&actual)? != status {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if status != Status::Completed || !allowed(tx, &plan)? {
        tx.execute("UPDATE task_plans SET status='blocked' WHERE id=?", [id])?;
        return Ok(());
    }
    let result: Option<String> =
        tx.query_row("SELECT result FROM agent_runs WHERE id=?", [run], |r| {
            r.get(0)
        })?;
    tx.execute_batch("SAVEPOINT plan_next")?;
    match start_next(tx, &plan, result.as_deref()) {
        Ok(()) => tx.execute_batch("RELEASE plan_next"),
        Err(rusqlite::Error::InvalidQuery | rusqlite::Error::QueryReturnedNoRows) => {
            tx.execute_batch("ROLLBACK TO plan_next; RELEASE plan_next;")?;
            block(
                tx,
                &plan,
                "Next step context is no longer valid. Review before creating a new plan.",
            )
        }
        Err(e) => Err(e),
    }
}
pub fn reconcile(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    for plan in list(tx)?.into_iter().filter(|p| p.status == "active") {
        if !allowed(tx, &plan)? {
            block(tx, &plan, "Plan owner or goal is no longer available.")?;
        }
    }
    Ok(())
}
pub fn invalidate_goal(tx: &Transaction<'_>, goal: i64) -> rusqlite::Result<()> {
    for plan in list(tx)?
        .into_iter()
        .filter(|p| p.goal == goal && p.status == "active")
    {
        if !allowed(tx, &plan)? {
            block(
                tx,
                &plan,
                "Goal changed, was completed, removed, or is no longer shared.",
            )?;
        }
    }
    Ok(())
}
fn block(tx: &Transaction<'_>, plan: &Plan, reason: &str) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE task_plans SET status='blocked' WHERE id=?",
        [plan.id],
    )?;
    for id in plan.steps.iter().filter_map(|s| s.run) {
        let n=tx.execute("UPDATE agent_runs SET status='cancelled',error=? WHERE id=? AND status IN ('awaiting','approved')",params![reason,id])?;
        if n == 1 {
            runs::event(tx, id, "cancelled")?;
        }
    }
    Ok(())
}
pub fn cancel(tx: &Transaction<'_>, snapshot: &Plan, bot: i64) -> rusqlite::Result<()> {
    let plan = get(tx, snapshot.id)?.ok_or(rusqlite::Error::InvalidQuery)?;
    if &plan != snapshot || plan.bot != bot || plan.status != "active" {
        return Err(rusqlite::Error::InvalidQuery);
    }
    tx.execute(
        "UPDATE task_plans SET status='cancelled' WHERE id=?",
        [plan.id],
    )?;
    for run in plan.steps.iter().filter_map(|s| s.run) {
        let n=tx.execute("UPDATE agent_runs SET status='cancelled',error='Plan cancelled before dispatch.' WHERE id=? AND status IN ('awaiting','approved')",[run])?;
        if n == 1 {
            runs::event(tx, run, "cancelled")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        personal::Change,
        runs::{Decision, Execution},
        storage::Store,
    };
    #[test]
    fn replayed_terminal_does_not_advance_and_grant_reissue_never_restores_plan() {
        let path =
            std::env::temp_dir().join(format!("tara-plan-terminal-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        let mut store = Store::open(&path).unwrap();
        store
            .create_personal(Kind::Goal, "Fixture", "Goal text")
            .unwrap();
        let goal = store.personal().unwrap().pop().unwrap();
        store
            .change_personal(&goal, Change::Share(0, true))
            .unwrap();
        let goal = store.personal().unwrap().pop().unwrap();
        store
            .create_plan(&goal, 0, chat, "note: first | note: second | note: third")
            .unwrap();
        let run = store.runs().unwrap().pop().unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let plan = store.plans().unwrap().pop().unwrap();
        let second = plan.steps[1].run.unwrap();
        assert!(plan.steps[2].run.is_none());
        let mut db = Connection::open(&path).unwrap();
        let tx = db.transaction().unwrap();
        terminal(&tx, run.id, Status::Completed).unwrap();
        assert!(get(&tx, plan.id).unwrap().unwrap().steps[2].run.is_none());
        assert!(can_dispatch(&tx, second).unwrap());
        context_access::set_grant(&tx, &goal.resource(), 0, false).unwrap();
        context_access::set_grant(&tx, &goal.resource(), 0, true).unwrap();
        assert_ne!(
            context_access::grant_id(&tx, &goal.resource(), 0).unwrap(),
            Some(plan.grant_id)
        );
        assert!(!can_dispatch(&tx, second).unwrap());
        tx.commit().unwrap();
        drop(db);
        let second = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == second)
            .unwrap();
        assert!(store.decide_run(0, &second, Decision::Approve).is_err());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
