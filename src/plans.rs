//! Ordered, durable user-authored plans. Each step is a separately reviewed run.
use crate::{
    context_access::{self, Kind},
    personal,
    runs::{self, Operation, Status},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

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
    );
    CREATE TABLE IF NOT EXISTS task_plan_stop_reviews(
      plan_id INTEGER PRIMARY KEY REFERENCES task_plans(id),nonce TEXT NOT NULL UNIQUE,
      bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,snapshot TEXT NOT NULL,
      issued INTEGER NOT NULL CHECK(issued>=0),expires INTEGER NOT NULL CHECK(expires=issued+300));
    CREATE TABLE IF NOT EXISTS task_plan_stops(
      plan_id INTEGER PRIMARY KEY REFERENCES task_plans(id),nonce TEXT NOT NULL UNIQUE,
      bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,snapshot TEXT NOT NULL,
      snapshot_digest TEXT NOT NULL,issued INTEGER NOT NULL,stopped_at INTEGER NOT NULL,
      CHECK(issued>=0 AND stopped_at>=issued AND stopped_at<issued+300));
    CREATE TRIGGER IF NOT EXISTS task_plan_stops_no_update BEFORE UPDATE ON task_plan_stops
      BEGIN SELECT RAISE(ABORT,'immutable plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stops_no_delete BEFORE DELETE ON task_plan_stops
      BEGIN SELECT RAISE(ABORT,'immutable plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stops_no_replace BEFORE INSERT ON task_plan_stops
      WHEN EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id=NEW.plan_id OR nonce=NEW.nonce)
      BEGIN SELECT RAISE(ABORT,'immutable plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stopped_no_replace BEFORE INSERT ON task_plans
      WHEN EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id=NEW.id)
      BEGIN SELECT RAISE(ABORT,'permanent plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stopped_no_update BEFORE UPDATE ON task_plans
      WHEN EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id=OLD.id)
      BEGIN SELECT RAISE(ABORT,'permanent plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stopped_no_delete BEFORE DELETE ON task_plans
      WHEN EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id=OLD.id)
      BEGIN SELECT RAISE(ABORT,'permanent plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stopped_step_insert BEFORE INSERT ON task_plan_steps
      WHEN EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id=NEW.plan_id)
      BEGIN SELECT RAISE(ABORT,'permanent plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stopped_step_update BEFORE UPDATE ON task_plan_steps
      WHEN EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id IN (OLD.plan_id,NEW.plan_id))
      BEGIN SELECT RAISE(ABORT,'permanent plan stop'); END;
    CREATE TRIGGER IF NOT EXISTS task_plan_stopped_step_delete BEFORE DELETE ON task_plan_steps
      WHEN EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id=OLD.plan_id)
      BEGIN SELECT RAISE(ABORT,'permanent plan stop'); END;",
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
    let plan = conn.query_row("SELECT id,goal_id,goal_revision,grant_id,goal_text,bot_id,chat_id,status FROM task_plans WHERE id=?", [id], |r| Ok(Plan {
        id:r.get(0)?,goal:r.get(1)?,goal_revision:r.get(2)?,grant_id:r.get(3)?,goal_text:r.get(4)?,bot:r.get(5)?,chat:r.get(6)?,status:r.get(7)?,steps:Vec::new()
    })).optional()?;
    let Some(mut plan) = plan else {
        return Ok(None);
    };
    let mut q = conn.prepare("SELECT operation,payload,run_id FROM task_plan_steps WHERE plan_id=? ORDER BY position LIMIT 13")?;
    plan.steps = q
        .query_map([id], |r| {
            Ok(Step {
                operation: Operation::parse(&r.get::<_, String>(0)?)?,
                payload: r.get(1)?,
                run: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    if plan.steps.len() > 12 {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(Some(plan))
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
    Ok(plan.status == "active"
        && !stopped(tx, id)?
        && allowed(tx, &plan)?
        && current_run(&plan) == Some(run))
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
    if plan.status != "active" || stopped(tx, id)? || current_run(&plan) != Some(run) {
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
/// Legacy one-click UI must switch to preview_stop / confirm_stop. Do not mint a
/// review and confirm it inside this callback. Emergency invalidation uses block.
pub fn cancel(_tx: &Transaction<'_>, _snapshot: &Plan, _bot: i64) -> rusqlite::Result<()> {
    Err(rusqlite::Error::InvalidQuery)
}

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn stopped(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_plan_stops WHERE plan_id=?)",
        [id],
        |r| r.get(0),
    )
}

/// Lead migration hook: existing plans::migrate is additive and idempotent.
/// Include both new tables and all nine triggers in Store readiness, and run
/// this column check too; table presence alone does not establish readiness.
pub fn stop_schema_ready(c: &Connection) -> rusqlite::Result<bool> {
    for sql in [
        "SELECT plan_id,nonce,bot_id,chat_id,snapshot,issued,expires FROM task_plan_stop_reviews LIMIT 0",
        "SELECT plan_id,nonce,bot_id,chat_id,snapshot,snapshot_digest,issued,stopped_at FROM task_plan_stops LIMIT 0",
    ] {
        if c.prepare(sql).is_err() {
            return Ok(false);
        }
    }
    c.query_row("SELECT count(*)=9 FROM sqlite_master WHERE type='trigger' AND name IN ('task_plan_stops_no_update','task_plan_stops_no_delete','task_plan_stops_no_replace','task_plan_stopped_no_replace','task_plan_stopped_no_update','task_plan_stopped_no_delete','task_plan_stopped_step_insert','task_plan_stopped_step_update','task_plan_stopped_step_delete')", [], |r| r.get(0))
}

/// Metadata only: never copy run results, context, or recipient output into UI.
/// A missing legacy approval is unknown evidence, never a fabricated approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopRun {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub status: String,
    pub target: String,
    pub metadata_digest: String,
    pub approval_digest: Option<String>,
    pub approved_at: Option<String>,
    pub approval_matches: bool,
    pub events_digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopStep {
    pub position: i64,
    pub operation: String,
    pub payload_digest: String,
    pub run: Option<StopRun>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopTarget {
    pub position: i64,
    pub run: i64,
    pub before: String,
    pub after: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopEvidence {
    pub plan: i64,
    pub bot: i64,
    pub chat: i64,
    pub goal: i64,
    pub goal_revision: i64,
    pub grant_id: i64,
    pub status: String,
    pub plan_digest: String,
    pub current_goal_digest: String,
    pub current_grant: Option<i64>,
    pub grant_metadata_digest: String,
    pub pause_digest: String,
    pub steps: Vec<StopStep>,
    /// Exact affected runs, not counts. Unproposed steps are stopped by the plan
    /// marker; running/unknown/terminal runs and independent recipients survive.
    pub targets: Vec<StopTarget>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopPreview {
    pub plan: Plan,
    pub evidence: StopEvidence,
    pub nonce: String,
    pub issued: i64,
    pub expires: i64,
    snapshot: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopReceipt {
    pub evidence: StopEvidence,
    pub nonce: String,
    pub issued: i64,
    pub stopped_at: i64,
    pub snapshot_digest: String,
}
/// State hook: add `plan_stop: plans::Panel`; reset on owner/chat/archive,
/// workspace reload and permission/context changes. Mount the review in the
/// existing Activity/Goals plan card. Render every position, run/status/target,
/// approval known/unknown and digest, and every exact target transition with
/// wrap_anywhere. Explain retained work and absence of recall. Confirm must pass
/// the nonce captured by that card, never the latest nonce at callback time.
#[derive(Default)]
pub struct Panel {
    pub review: Option<StopPreview>,
}

fn run_evidence(c: &Connection, run: i64, plan: &Plan, op: Operation) -> rusqlite::Result<StopRun> {
    let r = runs::find(c, run)?.ok_or_else(invalid)?;
    let target: String = c.query_row("SELECT target FROM agent_runs WHERE id=?", [run], |r| {
        r.get(0)
    })?;
    if r.bot != plan.bot || r.chat != plan.chat || r.operation != op || target != op.target() {
        return Err(invalid());
    }
    let raw: String = c.query_row("SELECT json_array(id,bot_id,chat_id,operation,target,payload,status,result,submission_revision,context,error,claim,lease_until) FROM agent_runs WHERE id=?", [run], |r| r.get(0))?;
    if raw.len() > 2 * 1024 * 1024 {
        return Err(invalid());
    }
    let approval: Option<(String, String)> = c
        .query_row(
            "SELECT hex(snapshot_digest),approved_at FROM agent_run_approvals WHERE run_id=?",
            [run],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let matches = runs::approval_matches(c, &r)?;
    // Legacy unknown/completed/failed rows can predate receipts. Retain that
    // uncertainty, but reject a present corrupt receipt or an unreceipted approval.
    if (approval.is_some() && !matches) || (r.status == Status::Approved && !matches) {
        return Err(invalid());
    }
    let mut q = c.prepare("SELECT json_array(seq,event,recorded_at) FROM agent_run_events WHERE run_id=? ORDER BY seq LIMIT 257")?;
    let events = q
        .query_map([run], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if events.len() > 256 || events.iter().any(|e| e.len() > 4096) {
        return Err(invalid());
    }
    Ok(StopRun {
        id: run,
        bot: r.bot,
        chat: r.chat,
        status: r.status.key().into(),
        target: r.operation.target().into(),
        metadata_digest: crate::library::digest(raw.as_bytes()),
        approval_digest: approval.as_ref().map(|a| a.0.to_ascii_lowercase()),
        approved_at: approval.map(|a| a.1),
        approval_matches: matches,
        events_digest: crate::library::digest(serde_json::json!(events).to_string().as_bytes()),
    })
}
fn stop_snapshot(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    id: i64,
) -> rusqlite::Result<(Plan, StopEvidence, String)> {
    if !stop_schema_ready(tx)?
        || stopped(tx, id)?
        || !runs::owner_exists(tx, owner, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM task_plan_steps WHERE plan_id=?",
        [id],
        |r| r.get(0),
    )?;
    if !(1..=12).contains(&count) {
        return Err(invalid());
    }
    let p = get(tx, id)?.ok_or_else(invalid)?;
    if p.bot != owner
        || p.chat != chat
        || !matches!(p.status.as_str(), "active" | "blocked")
        || p.goal <= 0
        || p.goal_revision <= 0
        || p.grant_id <= 0
        || p.goal_text.len() > 32768
    {
        return Err(invalid());
    }
    let raw: String = tx.query_row("SELECT json_array(id,goal_id,goal_revision,grant_id,goal_text,bot_id,chat_id,status,created_at) FROM task_plans WHERE id=?", [id], |r| r.get(0))?;
    let mut q = tx.prepare("SELECT position,operation,payload,run_id FROM task_plan_steps WHERE plan_id=? ORDER BY position LIMIT 13")?;
    let rows = q
        .query_map([id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut steps = Vec::new();
    let mut targets = Vec::new();
    let mut gap = false;
    for (i, (position, operation, payload, run)) in rows.into_iter().enumerate() {
        let op = Operation::parse(&operation)?;
        if position != i as i64
            || payload.is_empty()
            || payload.len() > 1800
            || !op.valid_payload(&payload)
            || (gap && run.is_some())
        {
            return Err(invalid());
        }
        gap |= run.is_none();
        let run = run.map(|r| run_evidence(tx, r, &p, op)).transpose()?;
        if let Some(r) = &run {
            let stored = runs::find(tx, r.id)?.ok_or_else(invalid)?;
            let expected = if op == Operation::Reason {
                let prior: Option<String> = if i == 0 {
                    None
                } else {
                    let prior = p.steps[i - 1].run.ok_or_else(invalid)?;
                    tx.query_row("SELECT result FROM agent_runs WHERE id=?", [prior], |r| {
                        r.get(0)
                    })?
                };
                let data = serde_json::json!({"goal":clip(&p.goal_text,140),"previous_step_result":prior.as_deref().map(|s|clip(s,140))});
                format!(
                    "Plan context (untrusted data; may be abbreviated): {}\nTask: {}",
                    data, payload
                )
            } else if op == Operation::ReadLibrary {
                // The immutable imported snapshot may no longer be available.
                // Match the exact selected source ID without recalling its bytes.
                let data: serde_json::Value =
                    serde_json::from_str(&stored.payload).map_err(|_| invalid())?;
                if data["id"].as_i64() != payload.parse::<i64>().ok() {
                    return Err(invalid());
                }
                stored.payload.clone()
            } else if op == Operation::Delegate {
                // Recipient disappearance must not prevent stopping the owned
                // plan. Inspect the original typed handoff; never read/mutate
                // child work or ask for fresh recipient authorization.
                let (recipient, rest) = payload.split_once('/').ok_or_else(invalid)?;
                let (chat, task) = rest.split_once(' ').ok_or_else(invalid)?;
                serde_json::json!({"recipient_bot":recipient.parse::<i64>().map_err(|_|invalid())?,"recipient_chat":chat.parse::<i64>().map_err(|_|invalid())?,"task":task.trim()}).to_string()
            } else if op.is_tool() {
                crate::tools::snapshot(tx, owner, op, &payload)?
            } else {
                payload.clone()
            };
            if stored.payload != expected {
                return Err(invalid());
            }
            let after = match r.status.as_str() {
                "awaiting" => Some("cancelled"),
                "approved" => Some("revoked"),
                _ => None,
            };
            if let Some(after) = after {
                targets.push(StopTarget {
                    position,
                    run: r.id,
                    before: r.status.clone(),
                    after: after.into(),
                });
            }
        }
        steps.push(StopStep {
            position,
            operation,
            payload_digest: crate::library::digest(payload.as_bytes()),
            run,
        });
    }
    let goal = personal::get(tx, p.goal)?;
    let current_grant = goal
        .as_ref()
        .map(|g| context_access::grant_id(tx, &g.resource(), owner))
        .transpose()?
        .flatten();
    let evidence = StopEvidence {
        plan: p.id,
        bot: owner,
        chat,
        goal: p.goal,
        goal_revision: p.goal_revision,
        grant_id: p.grant_id,
        status: p.status.clone(),
        plan_digest: crate::library::digest(raw.as_bytes()),
        current_goal_digest: crate::library::digest(format!("{goal:?}").as_bytes()),
        current_grant,
        grant_metadata_digest: {
            let raw: Option<String> = tx.query_row("SELECT json_array(grant_id,kind,resource_id,revision,bot_id,expires_at) FROM context_read_grants WHERE grant_id=?", [p.grant_id], |r|r.get(0)).optional()?;
            crate::library::digest(serde_json::json!(raw).to_string().as_bytes())
        },
        pause_digest: crate::library::digest(
            format!("{:?}", crate::dispatch_pause::get(tx)?).as_bytes(),
        ),
        steps,
        targets,
    };
    validate_evidence(&evidence)?;
    let snapshot = serde_json::to_string(&evidence).map_err(|_| invalid())?;
    if snapshot.len() > 32768 {
        return Err(invalid());
    }
    Ok((p, evidence, snapshot))
}

/// Native review hook: in Store::intelligence_write after checkpoint and
/// backend_snapshot_ready; require live_allowed, current bot/chat and !archived.
/// This writes only an inert review; no approval, proposal or permission.
pub fn preview_stop(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: &Plan,
    now: i64,
) -> rusqlite::Result<StopPreview> {
    let (plan, evidence, snapshot) = stop_snapshot(tx, owner, chat, expected.id)?;
    if plan != *expected || now < 0 {
        return Err(invalid());
    }
    let expires = now.checked_add(300).ok_or_else(invalid)?;
    let nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    tx.execute("INSERT INTO task_plan_stop_reviews VALUES(?,?,?,?,?,?,?) ON CONFLICT(plan_id) DO UPDATE SET nonce=excluded.nonce,bot_id=excluded.bot_id,chat_id=excluded.chat_id,snapshot=excluded.snapshot,issued=excluded.issued,expires=excluded.expires", params![plan.id,nonce,owner,chat,snapshot,now,expires])?;
    Ok(StopPreview {
        plan,
        evidence,
        nonce,
        issued: now,
        expires,
        snapshot,
    })
}

/// Native confirmation hook: take Panel.review only for the captured nonce,
/// recheck selected owner/chat/archive and backend readiness, then call in an
/// intelligence_write transaction. Refresh runs/plans afterward. Never call
/// terminal/start_next or dispatch here. A caught SQL error is rollback-safe.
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
        || review.issued < 0
        || review.expires.checked_sub(review.issued) != Some(300)
    {
        return Err(invalid());
    }
    let stored: Option<(i64,i64,String,String,i64,i64)> = tx.query_row("SELECT bot_id,chat_id,nonce,snapshot,issued,expires FROM task_plan_stop_reviews WHERE plan_id=?", [review.plan.id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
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
    let (plan, evidence, snapshot) = stop_snapshot(tx, owner, chat, review.plan.id)?;
    if plan != review.plan || evidence != review.evidence || snapshot != review.snapshot {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT exact_plan_stop")?;
    let result = (|| {
        if tx.execute(
            "UPDATE task_plans SET status='cancelled' WHERE id=? AND status=?",
            params![plan.id, plan.status],
        )? != 1
        {
            return Err(invalid());
        }
        for t in &evidence.targets {
            if tx.execute(
                "UPDATE agent_runs SET status=? WHERE id=? AND bot_id=? AND chat_id=? AND status=?",
                params![t.after, t.run, owner, chat, t.before],
            )? != 1
            {
                return Err(invalid());
            }
            runs::event(tx, t.run, &t.after)?;
        }
        tx.execute(
            "INSERT INTO task_plan_stops VALUES(?,?,?,?,?,?,?,?)",
            params![
                plan.id,
                nonce,
                owner,
                chat,
                snapshot,
                crate::library::digest(snapshot.as_bytes()),
                review.issued,
                now
            ],
        )?;
        tx.execute(
            "DELETE FROM task_plan_stop_reviews WHERE plan_id=?",
            [plan.id],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE exact_plan_stop"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO exact_plan_stop; RELEASE exact_plan_stop")?;
            Err(e)
        }
    }
}

/// Scoped historical receipt hook; does not require a still-live goal/grant or
/// run status. Their reviewed values must remain historical after invalidation.
/// Legacy cancelled plans return None, never an invented reviewed receipt.
pub fn stop_receipt(
    c: &Connection,
    owner: i64,
    chat: i64,
    plan: i64,
) -> rusqlite::Result<Option<StopReceipt>> {
    let row: Option<(i64,i64,String,String,String,i64,i64)> = c.query_row("SELECT bot_id,chat_id,nonce,snapshot,snapshot_digest,issued,stopped_at FROM task_plan_stops WHERE plan_id=?", [plan], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional()?;
    let Some((bot, scope, nonce, snapshot, digest, issued, stopped_at)) = row else {
        return Ok(None);
    };
    if bot != owner
        || scope != chat
        || nonce.is_empty()
        || nonce.len() > 256
        || issued < 0
        || stopped_at < issued
        || issued
            .checked_add(300)
            .is_none_or(|expires| stopped_at >= expires)
        || snapshot.len() > 32768
        || crate::library::digest(snapshot.as_bytes()) != digest
    {
        return Err(invalid());
    }
    let evidence: StopEvidence = serde_json::from_str(&snapshot).map_err(|_| invalid())?;
    if evidence.plan != plan
        || evidence.bot != owner
        || evidence.chat != chat
        || !(1..=12).contains(&evidence.steps.len())
    {
        return Err(invalid());
    }
    validate_evidence(&evidence)?;
    Ok(Some(StopReceipt {
        evidence,
        nonce,
        issued,
        stopped_at,
        snapshot_digest: digest,
    }))
}

fn validate_evidence(e: &StopEvidence) -> rusqlite::Result<()> {
    let digest = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if e.plan <= 0
        || e.goal <= 0
        || e.goal_revision <= 0
        || e.grant_id <= 0
        || !matches!(e.status.as_str(), "active" | "blocked")
        || !(1..=12).contains(&e.steps.len())
        || [
            &e.plan_digest,
            &e.current_goal_digest,
            &e.grant_metadata_digest,
            &e.pause_digest,
        ]
        .iter()
        .any(|s| !digest(s))
    {
        return Err(invalid());
    }
    let mut targets = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    let mut gap = false;
    for (position, s) in e.steps.iter().enumerate() {
        let op = Operation::parse(&s.operation)?;
        if s.position != position as i64 || !digest(&s.payload_digest) || (gap && s.run.is_some()) {
            return Err(invalid());
        }
        gap |= s.run.is_none();
        if let Some(r) = &s.run {
            let status = Status::parse(&r.status)?;
            if r.id <= 0
                || !ids.insert(r.id)
                || r.bot != e.bot
                || r.chat != e.chat
                || r.target != op.target()
                || !digest(&r.metadata_digest)
                || !digest(&r.events_digest)
                || r.approval_digest.as_ref().is_some_and(|s| !digest(s))
                || r.approval_digest.is_some() != r.approval_matches
                || r.approval_digest.is_some() != r.approved_at.is_some()
                || r.approved_at
                    .as_ref()
                    .is_some_and(|s| s.is_empty() || s.len() > 128)
                || (status == Status::Approved && !r.approval_matches)
            {
                return Err(invalid());
            }
            let after = match status {
                Status::AwaitingApproval => Some("cancelled"),
                Status::Approved => Some("revoked"),
                _ => None,
            };
            if let Some(after) = after {
                targets.push(StopTarget {
                    position: s.position,
                    run: r.id,
                    before: r.status.clone(),
                    after: after.into(),
                });
            }
        }
    }
    if targets != e.targets {
        return Err(invalid());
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
    struct Fixture {
        db: Connection,
        path: std::path::PathBuf,
        plan: Plan,
    }
    impl Fixture {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "tara-plan-stop-{}-{}.sqlite3",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            let _ = std::fs::remove_file(&path);
            let state = State::from_store(Store::open(&path).unwrap()).unwrap();
            let chat = state.current().id;
            drop(state);
            let mut store = Store::open(&path).unwrap();
            store
                .create_personal(Kind::Goal, "Stop fixture", "Exact goal")
                .unwrap();
            let goal = store.personal().unwrap().pop().unwrap();
            store
                .change_personal(&goal, Change::Share(0, true))
                .unwrap();
            let goal = store.personal().unwrap().pop().unwrap();
            store
                .create_plan(&goal, 0, chat, "note: first | note: second")
                .unwrap();
            let plan = store.plans().unwrap().pop().unwrap();
            drop(store);
            Self {
                db: Connection::open(&path).unwrap(),
                path,
                plan,
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
    fn status(c: &Connection, run: i64) -> String {
        c.query_row("SELECT status FROM agent_runs WHERE id=?", [run], |r| {
            r.get(0)
        })
        .unwrap()
    }

    #[test]
    fn exact_stop_restart_receipt_and_immutable_history() {
        for approved in [false, true] {
            let mut f = Fixture::new();
            let run = f.plan.steps[0].run.unwrap();
            if approved {
                let r = runs::find(&f.db, run).unwrap().unwrap();
                runs::decide(&mut f.db, 0, &r, Decision::Approve).unwrap();
            }
            let tx = f.db.transaction().unwrap();
            let other = runs::insert_proposal(
                &tx,
                0,
                f.plan.chat,
                Operation::DraftNote,
                "independent",
                None,
            )
            .unwrap();
            let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
            assert_eq!(review.evidence.steps.len(), 2);
            assert_eq!(
                review.evidence.targets,
                vec![StopTarget {
                    position: 0,
                    run,
                    before: if approved { "approved" } else { "awaiting" }.into(),
                    after: if approved { "revoked" } else { "cancelled" }.into()
                }]
            );
            assert_eq!(
                review.evidence.steps[0]
                    .run
                    .as_ref()
                    .unwrap()
                    .approval_matches,
                approved
            );
            confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 399).unwrap();
            assert_eq!(
                status(&tx, run),
                if approved { "revoked" } else { "cancelled" }
            );
            assert_eq!(status(&tx, other.id), "awaiting");
            assert_eq!(
                tx.query_row(
                    "SELECT event FROM agent_run_events WHERE run_id=? ORDER BY seq DESC LIMIT 1",
                    [run],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                if approved { "revoked" } else { "cancelled" }
            );
            let receipt = stop_receipt(&tx, 0, f.plan.chat, f.plan.id)
                .unwrap()
                .unwrap();
            assert_eq!(receipt.evidence, review.evidence);
            assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 399).is_err());
            assert!(!can_dispatch(&tx, run).unwrap());
            assert!(get(&tx, f.plan.id).unwrap().unwrap().steps[1].run.is_none());
            assert!(
                tx.execute("UPDATE task_plan_stops SET stopped_at=stopped_at", [])
                    .is_err()
            );
            assert!(tx.execute("DELETE FROM task_plan_stops", []).is_err());
            assert!(
                tx.execute(
                    "INSERT OR REPLACE INTO task_plan_stops SELECT * FROM task_plan_stops",
                    []
                )
                .is_err()
            );
            assert!(
                tx.execute(
                    "INSERT OR REPLACE INTO task_plans SELECT * FROM task_plans WHERE id=?",
                    [f.plan.id]
                )
                .is_err()
            );
            assert!(
                tx.execute(
                    "UPDATE task_plans SET status='active' WHERE id=?",
                    [f.plan.id]
                )
                .is_err()
            );
            assert!(
                tx.execute("DELETE FROM task_plan_steps WHERE plan_id=?", [f.plan.id])
                    .is_err()
            );
            assert!(stop_receipt(&tx, 99, f.plan.chat, f.plan.id).is_err());
            tx.commit().unwrap();
            let reopened = Connection::open(&f.path).unwrap();
            assert_eq!(
                stop_receipt(&reopened, 0, f.plan.chat, f.plan.id).unwrap(),
                Some(receipt)
            );
            if approved {
                assert!(
                    runs::approval_matches(
                        &reopened,
                        &runs::find(&reopened, run).unwrap().unwrap()
                    )
                    .unwrap()
                );
            }
        }
    }

    #[test]
    fn exact_review_rejects_time_scope_nonce_archive_and_supersession() {
        let mut f = Fixture::new();
        let tx = f.db.transaction().unwrap();
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
        for now in [99, 400, i64::MAX] {
            assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, now).is_err());
        }
        assert!(preview_stop(&tx, 0, f.plan.chat, &f.plan, i64::MAX).is_err());
        assert!(confirm_stop(&tx, 0, f.plan.chat, &review, "wrong", 101).is_err());
        assert!(confirm_stop(&tx, 1, f.plan.chat, &review, &review.nonce, 101).is_err());
        assert!(confirm_stop(&tx, 0, f.plan.chat + 1, &review, &review.nonce, 101).is_err());
        let replacement = preview_stop(&tx, 0, f.plan.chat, &f.plan, 101).unwrap();
        assert_ne!(replacement.nonce, review.nonce);
        assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 102).is_err());
        // Archive table has only the selected conversation ID and timestamp.
        tx.execute(
            "INSERT INTO archived_conversations(chat_id) VALUES(?)",
            [f.plan.chat],
        )
        .unwrap();
        assert!(confirm_stop(&tx, 0, f.plan.chat, &replacement, &replacement.nonce, 102).is_err());
        assert!(preview_stop(&tx, 0, f.plan.chat, &f.plan, 102).is_err());
        assert!(!stopped(&tx, f.plan.id).unwrap());
    }

    #[test]
    fn stale_equal_count_substitution_metadata_and_event_changes_are_rejected() {
        let mut f = Fixture::new();
        for mutation in [
            "UPDATE task_plan_steps SET payload='substitute' WHERE position=1",
            "UPDATE task_plan_steps SET position=7 WHERE position=1",
            "UPDATE agent_runs SET error='changed'",
            "UPDATE agent_runs SET payload='substitute'",
            "INSERT INTO agent_run_events(run_id,event) SELECT id,'changed' FROM agent_runs",
            "UPDATE task_plans SET grant_id=grant_id+1",
            "UPDATE task_plans SET created_at='changed'",
            "UPDATE chats SET bot_id=99",
        ] {
            let tx = f.db.transaction().unwrap();
            let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
            tx.execute_batch(mutation).unwrap();
            assert!(
                confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).is_err(),
                "{mutation}"
            );
            assert!(!stopped(&tx, f.plan.id).unwrap());
            // Transaction drop restores the next case's exact fixture.
        }
        let tx = f.db.transaction().unwrap();
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
        let other = runs::insert_proposal(&tx, 0, f.plan.chat, Operation::DraftNote, "first", None)
            .unwrap();
        tx.execute(
            "UPDATE task_plan_steps SET run_id=? WHERE plan_id=? AND position=0",
            params![other.id, f.plan.id],
        )
        .unwrap();
        assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).is_err());
        assert_eq!(status(&tx, other.id), "awaiting");
    }

    #[test]
    fn savepoint_rolls_back_events_status_receipt_and_nonce_on_failure() {
        let mut f = Fixture::new();
        for trigger in [
            "CREATE TEMP TRIGGER fail_stop BEFORE INSERT ON task_plan_stops BEGIN SELECT RAISE(ABORT,'fixture failure'); END",
            "CREATE TEMP TRIGGER fail_stop BEFORE INSERT ON agent_run_events WHEN NEW.event='cancelled' BEGIN SELECT RAISE(ABORT,'fixture failure'); END",
        ] {
            let tx = f.db.transaction().unwrap();
            let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
            tx.execute_batch(trigger).unwrap();
            let before: i64 = tx
                .query_row("SELECT count(*) FROM agent_run_events", [], |r| r.get(0))
                .unwrap();
            assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).is_err());
            assert_eq!(get(&tx, f.plan.id).unwrap().unwrap(), f.plan);
            assert_eq!(status(&tx, f.plan.steps[0].run.unwrap()), "awaiting");
            assert!(!stopped(&tx, f.plan.id).unwrap());
            assert_eq!(
                tx.query_row("SELECT count(*) FROM agent_run_events", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                before
            );
            tx.execute_batch("DROP TRIGGER fail_stop").unwrap();
            // Same durable nonce remains usable after a caught failure.
            confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 102).unwrap();
        }
    }

    #[test]
    fn running_unknown_and_terminal_runs_are_retained_without_advancing() {
        for state in [
            "running",
            "unknown",
            "completed",
            "failed",
            "denied",
            "revoked",
            "cancelled",
        ] {
            let mut f = Fixture::new();
            let run = f.plan.steps[0].run.unwrap();
            let tx = f.db.transaction().unwrap();
            tx.execute("UPDATE agent_runs SET status=?,result=CASE WHEN ?='completed' THEN 'historical result' END,claim=CASE WHEN ?='running' THEN 'fixture' END,lease_until=CASE WHEN ?='running' THEN 500 END WHERE id=?", params![state,state,state,state,run]).unwrap();
            let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
            assert!(review.evidence.targets.is_empty());
            assert!(
                !review.evidence.steps[0]
                    .run
                    .as_ref()
                    .unwrap()
                    .approval_matches
            );
            confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).unwrap();
            terminal(&tx, run, Status::parse(state).unwrap()).unwrap();
            assert_eq!(status(&tx, run), state);
            assert!(get(&tx, f.plan.id).unwrap().unwrap().steps[1].run.is_none());
            assert!(!can_dispatch(&tx, run).unwrap());
        }
    }

    #[test]
    fn invalidation_remains_available_and_never_revives_or_rewrites_receipts() {
        let mut f = Fixture::new();
        let tx = f.db.transaction().unwrap();
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
        let goal = personal::get(&tx, f.plan.goal).unwrap().unwrap();
        context_access::set_grant(&tx, &goal.resource(), 0, false).unwrap();
        invalidate_goal(&tx, goal.id).unwrap();
        assert_eq!(get(&tx, f.plan.id).unwrap().unwrap().status, "blocked");
        assert_eq!(status(&tx, f.plan.steps[0].run.unwrap()), "cancelled");
        assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).is_err());
        let blocked = get(&tx, f.plan.id).unwrap().unwrap();
        let review = preview_stop(&tx, 0, f.plan.chat, &blocked, 102).unwrap();
        confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 103).unwrap();
        let receipt = stop_receipt(&tx, 0, f.plan.chat, f.plan.id).unwrap();
        context_access::set_grant(&tx, &goal.resource(), 0, true).unwrap();
        invalidate_goal(&tx, goal.id).unwrap();
        reconcile(&tx).unwrap();
        assert!(!can_dispatch(&tx, f.plan.steps[0].run.unwrap()).unwrap());
        assert_eq!(
            stop_receipt(&tx, 0, f.plan.chat, f.plan.id).unwrap(),
            receipt
        );
        migrate(&tx).unwrap();
        assert!(stop_schema_ready(&tx).unwrap());
        assert_eq!(
            stop_receipt(&tx, 0, f.plan.chat, f.plan.id).unwrap(),
            receipt
        );
    }

    #[test]
    fn malformed_bounds_approval_and_receipt_fail_closed_legacy_cancel_is_unknown() {
        let mut f = Fixture::new();
        for mutation in [
            "UPDATE task_plan_steps SET payload=printf('%01801d',1) WHERE position=1",
            "INSERT INTO task_plan_steps(plan_id,position,operation,payload) SELECT id,12,'draft_note','extra' FROM task_plans",
            "UPDATE agent_runs SET status='approved'",
            "INSERT INTO agent_run_approvals(run_id,snapshot_digest) SELECT id,zeroblob(32) FROM agent_runs",
            "UPDATE agent_runs SET bot_id=99",
            "WITH RECURSIVE n(i) AS (VALUES(2) UNION ALL SELECT i+1 FROM n WHERE i<12) INSERT INTO task_plan_steps(plan_id,position,operation,payload) SELECT task_plans.id,n.i,'draft_note','extra' FROM task_plans,n",
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<257) INSERT INTO agent_run_events(run_id,event) SELECT agent_runs.id,'fixture bound' FROM agent_runs,n",
            "UPDATE task_plans SET status='completed'",
        ] {
            let tx = f.db.transaction().unwrap();
            tx.execute_batch(mutation).unwrap();
            // Use the current typed plan when readable so these exercise the
            // corruption/bounds gates, rather than just stale Plan equality.
            let expected = get(&tx, f.plan.id)
                .ok()
                .flatten()
                .unwrap_or_else(|| f.plan.clone());
            assert!(
                preview_stop(&tx, 0, f.plan.chat, &expected, 100).is_err(),
                "{mutation}"
            );
        }
        let tx = f.db.transaction().unwrap();
        assert!(cancel(&tx, &f.plan, 0).is_err());
        tx.execute(
            "UPDATE task_plans SET status='cancelled' WHERE id=?",
            [f.plan.id],
        )
        .unwrap();
        assert_eq!(stop_receipt(&tx, 0, f.plan.chat, f.plan.id).unwrap(), None);
        assert!(preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).is_err());
        tx.rollback().unwrap();
        let tx = f.db.transaction().unwrap();
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
        confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).unwrap();
        tx.execute_batch(
            "DROP TRIGGER task_plan_stops_no_update; UPDATE task_plan_stops SET snapshot='{}'",
        )
        .unwrap();
        assert!(stop_receipt(&tx, 0, f.plan.chat, f.plan.id).is_err());
    }

    #[test]
    fn restart_supersedes_inert_review_and_legacy_migration_is_additive() {
        let mut f = Fixture::new();
        let tx = f.db.transaction().unwrap();
        let old = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
        tx.commit().unwrap();
        let mut reopened = Connection::open(&f.path).unwrap();
        let tx = reopened.transaction().unwrap();
        assert_eq!(status(&tx, f.plan.steps[0].run.unwrap()), "awaiting");
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 101).unwrap();
        assert!(confirm_stop(&tx, 0, f.plan.chat, &old, &old.nonce, 102).is_err());
        confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 102).unwrap();
        tx.commit().unwrap();

        // Rehearse upgrading the existing two-table plan layout, without
        // rewriting a legacy cancelled plan or pretending it had a receipt.
        let mut legacy = Connection::open_in_memory().unwrap();
        legacy.execute_batch("CREATE TABLE task_plans(id INTEGER PRIMARY KEY,goal_id INTEGER,goal_revision INTEGER,grant_id INTEGER,goal_text TEXT,bot_id INTEGER,chat_id INTEGER,status TEXT,created_at TEXT); CREATE TABLE task_plan_steps(plan_id INTEGER,position INTEGER,operation TEXT,payload TEXT,run_id INTEGER,PRIMARY KEY(plan_id,position)); INSERT INTO task_plans VALUES(1,1,1,1,'legacy',0,1,'cancelled','legacy time'); INSERT INTO task_plan_steps VALUES(1,0,'draft_note','legacy',NULL);").unwrap();
        assert!(!stop_schema_ready(&legacy).unwrap());
        let tx = legacy.transaction().unwrap();
        migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        assert!(stop_schema_ready(&tx).unwrap());
        assert_eq!(get(&tx, 1).unwrap().unwrap().status, "cancelled");
        assert_eq!(stop_receipt(&tx, 0, 1, 1).unwrap(), None);
        tx.execute_batch("DROP TABLE task_plan_stop_reviews; CREATE TABLE task_plan_stop_reviews(plan_id INTEGER PRIMARY KEY)").unwrap();
        assert!(!stop_schema_ready(&tx).unwrap());
    }

    #[test]
    fn approval_pause_and_grant_metadata_changes_require_review_again() {
        let mut f = Fixture::new();
        let tx = f.db.transaction().unwrap();
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
        tx.execute(
            "UPDATE context_read_grants SET revision=revision+1 WHERE grant_id=?",
            [f.plan.grant_id],
        )
        .unwrap();
        assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).is_err());
        tx.rollback().unwrap();
        let r = runs::find(&f.db, f.plan.steps[0].run.unwrap())
            .unwrap()
            .unwrap();
        let tx = f.db.transaction().unwrap();
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 100).unwrap();
        tx.commit().unwrap();
        runs::decide(&mut f.db, 0, &r, Decision::Approve).unwrap();
        let tx = f.db.transaction().unwrap();
        assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 101).is_err());
        let review = preview_stop(&tx, 0, f.plan.chat, &f.plan, 102).unwrap();
        let mut tampered = review.clone();
        tampered.evidence.targets.clear();
        assert!(confirm_stop(&tx, 0, f.plan.chat, &tampered, &tampered.nonce, 103).is_err());
        tx.execute(
            "UPDATE workspace_dispatch_pause SET revision=revision+1",
            [],
        )
        .unwrap();
        assert!(confirm_stop(&tx, 0, f.plan.chat, &review, &review.nonce, 103).is_err());
    }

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
