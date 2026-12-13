//! One-shot reviewed local milestone completion trigger. Proposals, not effects.
use crate::{
    context_access::{self, Kind},
    goal_tracking::{self, Item, ItemKind},
    personal,
    runs::{self, Operation, Run, Status},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub const CHECKLIST: &str = "Review the completed milestone; Choose the next measurable step";
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_milestone_triggers(id INTEGER PRIMARY KEY AUTOINCREMENT,bot INTEGER NOT NULL,chat INTEGER NOT NULL,goal INTEGER NOT NULL,goal_revision INTEGER NOT NULL,grant_id INTEGER NOT NULL,item INTEGER NOT NULL,item_revision INTEGER NOT NULL,pause_revision INTEGER NOT NULL,expires INTEGER NOT NULL,status TEXT NOT NULL CHECK(status IN('armed','fired','stopped')),run_id INTEGER UNIQUE REFERENCES agent_runs(id),UNIQUE(bot,item,item_revision),CHECK(status!='fired' OR run_id IS NOT NULL));")?;
    migrate_stop(tx)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub goal: i64,
    pub goal_revision: i64,
    pub grant: i64,
    pub item: i64,
    pub item_revision: i64,
    pub pause: i64,
    pub expires: u64,
    pub status: String,
    pub run: Option<i64>,
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Trigger> {
    Ok(Trigger {
        id: r.get(0)?,
        bot: r.get(1)?,
        chat: r.get(2)?,
        goal: r.get(3)?,
        goal_revision: r.get(4)?,
        grant: r.get(5)?,
        item: r.get(6)?,
        item_revision: r.get(7)?,
        pause: r.get(8)?,
        expires: r.get(9)?,
        status: r.get(10)?,
        run: r.get(11)?,
    })
}
const COLS: &str = "id,bot,chat,goal,goal_revision,grant_id,item,item_revision,pause_revision,expires,status,run_id";
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Trigger>> {
    let mut q = c.prepare(&format!(
        "SELECT {COLS} FROM local_milestone_triggers WHERE bot=? ORDER BY id DESC LIMIT 65"
    ))?;
    let rows = q
        .query_map([bot], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Err(invalid());
    }
    Ok(rows)
}
fn scope(c: &Connection, t: &Trigger, now: u64) -> rusqlite::Result<bool> {
    let p = crate::dispatch_pause::get(c)?;
    if p.paused || p.revision != t.pause || now >= t.expires {
        return Ok(false);
    }
    let Some(g) = personal::get(c, t.goal)? else {
        return Ok(false);
    };
    Ok(g.kind==Kind::Goal&&!g.done&&!g.archived&&g.revision==t.goal_revision
        && context_access::grant_id(c,&g.resource(),t.bot)?==Some(t.grant)
        && c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![t.chat,t.bot],|r|r.get::<_,bool>(0))?)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub item: Item,
    pub goal: personal::Record,
    pub trigger: Trigger,
    until: u64,
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    item: &Item,
    now: u64,
) -> rusqlite::Result<Review> {
    if item.kind != ItemKind::Milestone || item.done || !goal_tracking::list(c)?.contains(item) {
        return Err(invalid());
    }
    let goal = personal::get(c, item.goal)?.ok_or_else(invalid)?;
    let grant = context_access::grant_id(c, &goal.resource(), bot)?.ok_or_else(invalid)?;
    let t = Trigger {
        id: 0,
        bot,
        chat,
        goal: goal.id,
        goal_revision: goal.revision,
        grant,
        item: item.id,
        item_revision: item.revision,
        pause: crate::dispatch_pause::get(c)?.revision,
        expires: now.checked_add(604800).ok_or_else(invalid)?,
        status: "armed".into(),
        run: None,
    };
    if !scope(c, &t, now)? || list(c, bot)?.len() >= 64 {
        return Err(invalid());
    }
    let waiting:i64=c.query_row("SELECT count(*) FROM local_milestone_triggers WHERE item=? AND item_revision=? AND status='armed'",params![item.id,item.revision],|r|r.get(0))?;
    if waiting >= 64 {
        return Err(invalid());
    }
    if c.query_row("SELECT EXISTS(SELECT 1 FROM local_milestone_triggers WHERE bot=? AND item=? AND item_revision=?)",params![bot,item.id,item.revision],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    Ok(Review {
        item: item.clone(),
        goal,
        trigger: t,
        until: now.checked_add(300).ok_or_else(invalid)?,
    })
}
pub fn deploy(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &Review,
    now: u64,
) -> rusqlite::Result<i64> {
    if now >= r.until
        || r.until > now.saturating_add(300)
        || r.trigger.bot != bot
        || r.trigger.chat != chat
    {
        return Err(invalid());
    }
    let created = r.until.checked_sub(300).ok_or_else(invalid)?;
    if preview(tx, bot, chat, &r.item, created)? != *r || !scope(tx, &r.trigger, now)? {
        return Err(invalid());
    }
    let t = &r.trigger;
    tx.execute("INSERT INTO local_milestone_triggers(bot,chat,goal,goal_revision,grant_id,item,item_revision,pause_revision,expires,status) VALUES(?,?,?,?,?,?,?,?,?,'armed')",params![bot,chat,t.goal,t.goal_revision,t.grant,t.item,t.item_revision,t.pause,t.expires])?;
    Ok(tx.last_insert_rowid())
}
/// Called within the trusted user tracking mutation transaction. No event body
/// or private milestone text is copied to the resulting agent proposal.
pub fn on_completion(tx: &Transaction<'_>, before: &Item, now: u64) -> rusqlite::Result<()> {
    if before.done || before.kind != ItemKind::Milestone {
        return Ok(());
    }
    let next = before.revision.checked_add(1).ok_or_else(invalid)?;
    if !goal_tracking::list(tx)?.iter().any(|i| {
        i.id == before.id
            && i.goal == before.goal
            && i.revision == next
            && i.done
            && i.kind == ItemKind::Milestone
    }) {
        return Err(invalid());
    }
    let mut q=tx.prepare(&format!("SELECT {COLS} FROM local_milestone_triggers WHERE item=? AND item_revision=? AND status='armed' ORDER BY id LIMIT 65"))?;
    let rows = q
        .query_map(params![before.id, before.revision], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Err(invalid());
    }
    for t in rows {
        if t.goal != before.goal || !scope(tx, &t, now)? {
            automatic_stop(tx, &t)?;
            continue;
        }
        let run = runs::insert_proposal(
            tx,
            t.bot,
            t.chat,
            Operation::DraftChecklist,
            CHECKLIST,
            None,
        )?;
        if tx.execute("UPDATE local_milestone_triggers SET status='fired',run_id=? WHERE id=? AND status='armed'",params![run.id,t.id])?!=1{return Err(invalid());}
    }
    Ok(())
}
pub fn can_dispatch(tx: &Transaction<'_>, run: &Run, now: u64) -> rusqlite::Result<bool> {
    let t = tx
        .query_row(
            &format!("SELECT {COLS} FROM local_milestone_triggers WHERE run_id=?"),
            [run.id],
            row,
        )
        .optional()?;
    let Some(t) = t else {
        return Ok(true);
    };
    Ok(t.status == "fired"
        && t.bot == run.bot
        && t.chat == run.chat
        && run.operation == Operation::DraftChecklist
        && run.payload == CHECKLIST
        && scope(tx, &t, now)?
        && goal_tracking::list(tx)?.iter().any(|i| {
            i.id == t.item
                && i.goal == t.goal
                && i.kind == ItemKind::Milestone
                && i.done
                && t.item_revision.checked_add(1) == Some(i.revision)
        }))
}
/// Disabled legacy one-click entry point. Safety invalidation uses automatic_stop;
/// user intent must pass preview_stop and confirm_stop with the rendered nonce.
pub fn stop(_tx: &Transaction<'_>, _bot: i64, _expected: &Trigger) -> rusqlite::Result<()> {
    Err(invalid())
}

fn migrate_stop(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let present: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('local_milestone_triggers') WHERE name='stop_origin')", [], |r| r.get(0))?;
    if !present {
        tx.execute_batch("ALTER TABLE local_milestone_triggers ADD COLUMN stop_origin TEXT CHECK(stop_origin IN ('automatic','reviewed'));")?;
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_milestone_stop_reviews(
        trigger_id INTEGER PRIMARY KEY REFERENCES local_milestone_triggers(id),
        bot INTEGER NOT NULL,chat INTEGER NOT NULL,nonce TEXT NOT NULL UNIQUE,
        snapshot TEXT NOT NULL CHECK(length(snapshot)<=32768),issued INTEGER NOT NULL CHECK(issued>=0),
        expires INTEGER NOT NULL CHECK(expires=issued+300));
      CREATE TABLE IF NOT EXISTS local_milestone_stops(
        trigger_id INTEGER PRIMARY KEY REFERENCES local_milestone_triggers(id),
        bot INTEGER NOT NULL,chat INTEGER NOT NULL,nonce TEXT NOT NULL UNIQUE,
        snapshot TEXT NOT NULL CHECK(length(snapshot)<=32768),digest TEXT NOT NULL,
        issued INTEGER NOT NULL,stopped_at INTEGER NOT NULL,
        CHECK(issued>=0 AND stopped_at>=issued AND stopped_at<issued+300));
      CREATE TRIGGER IF NOT EXISTS milestone_receipt_update BEFORE UPDATE ON local_milestone_stops
        BEGIN SELECT RAISE(ABORT,'immutable milestone stop'); END;
      CREATE TRIGGER IF NOT EXISTS milestone_receipt_delete BEFORE DELETE ON local_milestone_stops
        BEGIN SELECT RAISE(ABORT,'immutable milestone stop'); END;
      CREATE TRIGGER IF NOT EXISTS milestone_receipt_replace BEFORE INSERT ON local_milestone_stops
        WHEN EXISTS(SELECT 1 FROM local_milestone_stops WHERE trigger_id=NEW.trigger_id OR nonce=NEW.nonce)
        BEGIN SELECT RAISE(ABORT,'immutable milestone stop'); END;
      CREATE TRIGGER IF NOT EXISTS milestone_stopped_update BEFORE UPDATE ON local_milestone_triggers
        WHEN OLD.status='stopped' OR EXISTS(SELECT 1 FROM local_milestone_stops WHERE trigger_id=OLD.id)
          OR EXISTS(SELECT 1 FROM local_milestone_triggers WHERE status='stopped' AND (id=NEW.id OR (bot=NEW.bot AND item=NEW.item AND item_revision=NEW.item_revision)))
        BEGIN SELECT RAISE(ABORT,'permanent milestone stop'); END;
      CREATE TRIGGER IF NOT EXISTS milestone_stopped_delete BEFORE DELETE ON local_milestone_triggers
        WHEN OLD.status='stopped' OR EXISTS(SELECT 1 FROM local_milestone_stops WHERE trigger_id=OLD.id)
        BEGIN SELECT RAISE(ABORT,'permanent milestone stop'); END;
      CREATE TRIGGER IF NOT EXISTS milestone_stopped_replace BEFORE INSERT ON local_milestone_triggers
        WHEN EXISTS(SELECT 1 FROM local_milestone_triggers WHERE status='stopped' AND (id=NEW.id OR (bot=NEW.bot AND item=NEW.item AND item_revision=NEW.item_revision)))
          OR EXISTS(SELECT 1 FROM local_milestone_stops WHERE trigger_id=NEW.id)
        BEGIN SELECT RAISE(ABORT,'permanent milestone stop'); END;")
}

/// Lead: include these two tables, six triggers and the additive column in Store
/// migration readiness. Existing table-count readiness alone will skip upgrades.
pub fn stop_schema_ready(c: &Connection) -> rusqlite::Result<bool> {
    for sql in [
        "SELECT stop_origin FROM local_milestone_triggers LIMIT 0",
        "SELECT trigger_id,bot,chat,nonce,snapshot,issued,expires FROM local_milestone_stop_reviews LIMIT 0",
        "SELECT trigger_id,bot,chat,nonce,snapshot,digest,issued,stopped_at FROM local_milestone_stops LIMIT 0",
    ] {
        if c.prepare(sql).is_err() {
            return Ok(false);
        }
    }
    c.query_row("SELECT count(*)=6 FROM sqlite_master WHERE type='trigger' AND name IN ('milestone_receipt_update','milestone_receipt_delete','milestone_receipt_replace','milestone_stopped_update','milestone_stopped_delete','milestone_stopped_replace')", [], |r| r.get(0))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopRun {
    pub id: i64,
    pub status: String,
    pub metadata_digest: String,
    pub approval_digest: Option<String>,
    pub approved_at: Option<String>,
    pub approval_matches: bool,
    pub events_digest: String,
    pub after: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanFence {
    pub id: i64,
    pub status: String,
    pub digest: String,
}
/// Metadata only. Missing current sources/legacy approvals remain explicitly
/// unknown; private goal/item text, run context and results are never retained.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopEvidence {
    pub trigger: Trigger,
    pub goal_digest: String,
    pub current_goal_revision: Option<i64>,
    pub goal_done: Option<bool>,
    pub goal_archived: Option<bool>,
    pub item_digest: String,
    pub current_item_revision: Option<i64>,
    pub current_item_goal: Option<i64>,
    pub item_done: Option<bool>,
    pub grant_digest: String,
    pub current_grant_digest: String,
    pub current_grant: Option<i64>,
    pub pause_revision: i64,
    pub paused: bool,
    pub run: Option<StopRun>,
    pub plan: Option<PlanFence>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopPreview {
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
    pub digest: String,
}
/// Lead State hook: add `milestone_stop: local_event_trigger::Panel`. Clear it on
/// owner/chat/archive, reload, context/permission or pause changes. Existing Goals
/// trigger card invokes preview_stop in intelligence_write after checkpoint and
/// backend_snapshot_ready. Require live_allowed/current owner/chat/!archived.
/// Render all evidence fields, exact affected run transition, approval known or
/// unknown and full digests with wrap_anywhere. Show retained running/unknown/
/// completed work and no recall claim. Confirm captures THAT card's nonce and
/// calls confirm_stop after identical State guards. Refresh triggers/runs on
/// success. Receipt uses stop_receipt, legacy/automatic uses stop_origin only.
/// No new screen, authority, dispatch or automatic confirm.
#[derive(Default)]
pub struct Panel {
    pub review: Option<StopPreview>,
}

fn one(c: &Connection, id: i64) -> rusqlite::Result<Trigger> {
    c.query_row(
        &format!("SELECT {COLS} FROM local_milestone_triggers WHERE id=?"),
        [id],
        row,
    )
}
fn hash(s: &str) -> String {
    crate::library::digest(s.as_bytes())
}
fn metadata(c: &Connection, sql: &str, id: i64) -> rusqlite::Result<String> {
    let raw: Option<String> = c.query_row(sql, [id], |r| r.get(0)).optional()?;
    if raw.as_ref().is_some_and(|s| s.len() > 2 * 1024 * 1024) {
        return Err(invalid());
    }
    Ok(hash(&serde_json::to_string(&raw).map_err(|_| invalid())?))
}
fn stop_snapshot(c: &Connection, bot: i64, chat: i64, id: i64) -> rusqlite::Result<StopEvidence> {
    if !stop_schema_ready(c)?
        || !runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let t = one(c, id)?;
    if t.bot != bot
        || t.chat != chat
        || !matches!(t.status.as_str(), "armed" | "fired")
        || t.id <= 0
        || t.goal <= 0
        || t.goal_revision <= 0
        || t.grant <= 0
        || t.item <= 0
        || t.item_revision <= 0
        || (t.status == "armed" && t.run.is_some())
        || (t.status == "fired" && t.run.is_none())
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM local_milestone_stops WHERE trigger_id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let pause = crate::dispatch_pause::get(c)?;
    let goal = personal::get(c, t.goal)?;
    let current_grant = goal
        .as_ref()
        .map(|g| context_access::grant_id(c, &g.resource(), bot))
        .transpose()?
        .flatten();
    let item: Option<(i64, i64, bool)> = c
        .query_row(
            "SELECT revision,goal_id,done FROM personal_goal_tracking WHERE id=?",
            [t.item],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let mut e = StopEvidence {
        current_goal_revision: goal.as_ref().map(|g| g.revision),
        goal_done: goal.as_ref().map(|g| g.done),
        goal_archived: goal.as_ref().map(|g| g.archived),
        current_item_revision: item.map(|i| i.0),
        current_item_goal: item.map(|i| i.1),
        item_done: item.map(|i| i.2),
        current_grant_digest: metadata(
            c,
            "SELECT json_array(grant_id,kind,resource_id,revision,bot_id,expires_at) FROM context_read_grants WHERE grant_id=?",
            current_grant.unwrap_or(-1),
        )?,
        goal_digest: metadata(
            c,
            "SELECT json_array(id,kind,category,body,done,revision,archived,created_at,updated_at) FROM personal_context WHERE id=?",
            t.goal,
        )?,
        item_digest: metadata(
            c,
            "SELECT json_array(id,goal_id,kind,body,due,done,revision) FROM personal_goal_tracking WHERE id=?",
            t.item,
        )?,
        grant_digest: metadata(
            c,
            "SELECT json_array(grant_id,kind,resource_id,revision,bot_id,expires_at) FROM context_read_grants WHERE grant_id=?",
            t.grant,
        )?,
        current_grant,
        pause_revision: pause.revision,
        paused: pause.paused,
        trigger: t.clone(),
        run: None,
        plan: None,
    };
    if let Some(id) = t.run {
        let r = runs::find(c, id)?.ok_or_else(invalid)?;
        let target: String =
            c.query_row("SELECT target FROM agent_runs WHERE id=?", [id], |r| {
                r.get(0)
            })?;
        if r.bot != bot
            || r.chat != chat
            || r.operation != Operation::DraftChecklist
            || r.payload != CHECKLIST
            || target != Operation::DraftChecklist.target()
        {
            return Err(invalid());
        }
        let approval:Option<(String,String)>=c.query_row("SELECT lower(hex(snapshot_digest)),approved_at FROM agent_run_approvals WHERE run_id=?",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        let matches = runs::approval_matches(c, &r)?;
        if (approval.is_some() && !matches) || (r.status == Status::Approved && !matches) {
            return Err(invalid());
        }
        let mut q=c.prepare("SELECT json_array(seq,event,recorded_at) FROM agent_run_events WHERE run_id=? ORDER BY seq LIMIT 257")?;
        let events = q
            .query_map([id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if events.len() > 256 || events.iter().any(|s| s.len() > 4096) {
            return Err(invalid());
        }
        e.run = Some(StopRun {
            id,
            status: r.status.key().into(),
            metadata_digest: metadata(
                c,
                "SELECT json_array(id,bot_id,chat_id,operation,target,payload,status,result,submission_revision,context,error,claim,lease_until) FROM agent_runs WHERE id=?",
                id,
            )?,
            approval_digest: approval.as_ref().map(|a| a.0.clone()),
            approved_at: approval.map(|a| a.1),
            approval_matches: matches,
            events_digest: hash(&serde_json::to_string(&events).map_err(|_| invalid())?),
            after: match r.status {
                Status::AwaitingApproval => Some("cancelled".into()),
                Status::Approved => Some("revoked".into()),
                _ => None,
            },
        });
        let plan:Option<(i64,i64,i64,String,i64,i64,i64,String,String)>=c.query_row("SELECT p.id,p.bot_id,p.chat_id,p.status,p.goal_id,p.goal_revision,p.grant_id,s.operation,s.payload FROM task_plans p JOIN task_plan_steps s ON s.plan_id=p.id WHERE s.run_id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?))).optional()?;
        if let Some((pid, owner, scope, status, goal, revision, grant, op, payload)) = plan {
            if owner != bot
                || scope != chat
                || goal != t.goal
                || revision != t.goal_revision
                || grant != t.grant
                || op != "draft_checklist"
                || payload != CHECKLIST
            {
                return Err(invalid());
            }
            let mut q=c.prepare("SELECT json_array(position,operation,payload,run_id) FROM task_plan_steps WHERE plan_id=? ORDER BY position LIMIT 13")?;
            let steps = q
                .query_map([pid], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if steps.is_empty() || steps.len() > 12 || steps.iter().any(|s| s.len() > 8192) {
                return Err(invalid());
            }
            let plan_digest = metadata(
                c,
                "SELECT json_array(id,goal_id,goal_revision,grant_id,goal_text,bot_id,chat_id,status,created_at) FROM task_plans WHERE id=?",
                pid,
            )?;
            e.plan = Some(PlanFence {
                id: pid,
                status,
                digest: hash(&format!("{plan_digest}:{steps:?}")),
            });
        }
    }
    validate_evidence(&e)?;
    Ok(e)
}
fn snapshot(e: &StopEvidence) -> rusqlite::Result<String> {
    let s = serde_json::to_string(e).map_err(|_| invalid())?;
    if s.len() > 32768 {
        return Err(invalid());
    }
    Ok(s)
}
/// Writes an inert, replaceable review for this exact scope only. Removed,
/// expired or unshared source goals do not prevent stopping an owned policy.
pub fn preview_stop(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Trigger,
    now: i64,
) -> rusqlite::Result<StopPreview> {
    let evidence = stop_snapshot(tx, bot, chat, expected.id)?;
    if evidence.trigger != *expected || now < 0 {
        return Err(invalid());
    }
    let expires = now.checked_add(300).ok_or_else(invalid)?;
    let nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    let snapshot = snapshot(&evidence)?;
    tx.execute("INSERT INTO local_milestone_stop_reviews VALUES(?,?,?,?,?,?,?) ON CONFLICT(trigger_id) DO UPDATE SET bot=excluded.bot,chat=excluded.chat,nonce=excluded.nonce,snapshot=excluded.snapshot,issued=excluded.issued,expires=excluded.expires",params![expected.id,bot,chat,nonce,snapshot,now,expires])?;
    Ok(StopPreview {
        evidence,
        nonce,
        issued: now,
        expires,
        snapshot,
    })
}
/// Savepoint protects even callers which catch the error and commit the outer
/// transaction. Only the reviewed linked run can be changed; no dispatch/recall.
pub fn confirm_stop(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &StopPreview,
    nonce: &str,
    now: i64,
) -> rusqlite::Result<()> {
    if nonce != r.nonce
        || now < r.issued
        || now >= r.expires
        || r.issued < 0
        || r.expires.checked_sub(r.issued) != Some(300)
    {
        return Err(invalid());
    }
    let stored:Option<(i64,i64,String,String,i64,i64)>=tx.query_row("SELECT bot,chat,nonce,snapshot,issued,expires FROM local_milestone_stop_reviews WHERE trigger_id=?",[r.evidence.trigger.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
    if stored
        != Some((
            bot,
            chat,
            nonce.into(),
            r.snapshot.clone(),
            r.issued,
            r.expires,
        ))
        || stop_snapshot(tx, bot, chat, r.evidence.trigger.id)? != r.evidence
        || snapshot(&r.evidence)? != r.snapshot
    {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT exact_milestone_stop")?;
    let result = (|| {
        if tx.execute("UPDATE local_milestone_triggers SET status='stopped',stop_origin='reviewed' WHERE id=? AND bot=? AND chat=? AND status=?",params![r.evidence.trigger.id,bot,chat,r.evidence.trigger.status])?!=1 { return Err(invalid()); }
        if let Some(run) = &r.evidence.run {
            if let Some(after) = &run.after {
                if tx.execute("UPDATE agent_runs SET status=?,error='Reviewed local milestone trigger stop; no recall.' WHERE id=? AND bot_id=? AND chat_id=? AND status=?",params![after,run.id,bot,chat,run.status])?!=1 { return Err(invalid()); }
                runs::event(tx, run.id, after)?;
                // terminal on cancelled/revoked never advances or touches other runs.
                crate::plans::terminal(tx, run.id, Status::parse(after)?)?;
            }
        }
        tx.execute(
            "INSERT INTO local_milestone_stops VALUES(?,?,?,?,?,?,?,?)",
            params![
                r.evidence.trigger.id,
                bot,
                chat,
                nonce,
                r.snapshot,
                hash(&r.snapshot),
                r.issued,
                now
            ],
        )?;
        tx.execute(
            "DELETE FROM local_milestone_stop_reviews WHERE trigger_id=?",
            [r.evidence.trigger.id],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE exact_milestone_stop"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO exact_milestone_stop; RELEASE exact_milestone_stop")?;
            Err(e)
        }
    }
}
/// Historical scope is checked without requiring today's source/grant/run.
/// None is current-only legacy/automatic evidence, never a reviewed receipt.
pub fn stop_receipt(
    c: &Connection,
    bot: i64,
    chat: i64,
    id: i64,
) -> rusqlite::Result<Option<StopReceipt>> {
    let row:Option<(i64,i64,String,String,String,i64,i64)>=c.query_row("SELECT bot,chat,nonce,snapshot,digest,issued,stopped_at FROM local_milestone_stops WHERE trigger_id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional()?;
    let Some((owner, scope, nonce, snapshot, digest, issued, stopped_at)) = row else {
        return Ok(None);
    };
    if owner != bot
        || scope != chat
        || nonce.len() != 32
        || !nonce.bytes().all(|b| b.is_ascii_hexdigit())
        || snapshot.len() > 32768
        || hash(&snapshot) != digest
        || issued < 0
        || stopped_at < issued
        || issued.checked_add(300).is_none_or(|end| stopped_at >= end)
    {
        return Err(invalid());
    }
    let evidence: StopEvidence = serde_json::from_str(&snapshot).map_err(|_| invalid())?;
    validate_evidence(&evidence)?;
    if evidence.trigger.id != id
        || evidence.trigger.bot != bot
        || evidence.trigger.chat != chat
        || self::snapshot(&evidence)? != snapshot
    {
        return Err(invalid());
    }
    Ok(Some(StopReceipt {
        evidence,
        nonce,
        issued,
        stopped_at,
        digest,
    }))
}
fn validate_evidence(e: &StopEvidence) -> rusqlite::Result<()> {
    fn digest(s: &str) -> bool {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }
    let t = &e.trigger;
    if t.id <= 0
        || t.goal <= 0
        || t.goal_revision <= 0
        || t.grant <= 0
        || t.item <= 0
        || t.item_revision <= 0
        || t.pause <= 0
        || t.expires == 0
        || e.pause_revision <= 0
        || e.current_grant.is_some_and(|g| g <= 0)
        || !matches!(t.status.as_str(), "armed" | "fired")
        || (t.status == "fired") != e.run.is_some()
        || t.run != e.run.as_ref().map(|r| r.id)
        || e.current_goal_revision.is_some_and(|r| r <= 0)
        || e.current_item_revision.is_some_and(|r| r <= 0)
        || e.current_item_goal.is_some_and(|g| g <= 0)
        || e.current_goal_revision.is_some() != e.goal_done.is_some()
        || e.current_goal_revision.is_some() != e.goal_archived.is_some()
        || e.current_item_revision.is_some() != e.current_item_goal.is_some()
        || e.current_item_revision.is_some() != e.item_done.is_some()
        || ![
            &e.goal_digest,
            &e.item_digest,
            &e.grant_digest,
            &e.current_grant_digest,
        ]
        .iter()
        .all(|s| digest(s))
    {
        return Err(invalid());
    }
    if let Some(r) = &e.run {
        let status = Status::parse(&r.status)?;
        let after = match status {
            Status::AwaitingApproval => Some("cancelled"),
            Status::Approved => Some("revoked"),
            _ => None,
        };
        if r.id <= 0
            || !digest(&r.metadata_digest)
            || !digest(&r.events_digest)
            || r.after.as_deref() != after
            || r.approval_digest.as_ref().is_some_and(|s| !digest(s))
            || r.approval_digest.is_some() != r.approval_matches
            || r.approval_digest.is_some() != r.approved_at.is_some()
            || r.approved_at
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 128 || s.chars().any(char::is_control))
            || (status == Status::Approved && !r.approval_matches)
        {
            return Err(invalid());
        }
    }
    if e.plan.as_ref().is_some_and(|p| {
        p.id <= 0
            || !digest(&p.digest)
            || !matches!(
                p.status.as_str(),
                "active" | "blocked" | "completed" | "cancelled"
            )
    }) || (e.plan.is_some() && e.run.is_none())
    {
        return Err(invalid());
    }
    Ok(())
}
/// Emergency fail-closed path intentionally does NOT read bounded/corrupt review,
/// receipt, approval or event history. It never manufactures user review evidence.
/// Unowned/malformed linked work is retained; the trigger is still disabled.
pub fn automatic_stop(tx: &Transaction<'_>, expected: &Trigger) -> rusqlite::Result<()> {
    if one(tx, expected.id)? != *expected || !matches!(expected.status.as_str(), "armed" | "fired")
    {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT automatic_milestone_stop")?;
    let result = (|| {
        tx.execute("UPDATE local_milestone_triggers SET status='stopped',stop_origin='automatic' WHERE id=?",[expected.id])?;
        if let Some(id) = expected.run {
            let n=tx.execute("UPDATE agent_runs SET status=CASE status WHEN 'awaiting' THEN 'cancelled' ELSE 'revoked' END,error='Automatic milestone safety invalidation; no recall.' WHERE id=? AND bot_id=? AND chat_id=? AND operation='draft_checklist' AND target=? AND payload=? AND status IN ('awaiting','approved')",params![id,expected.bot,expected.chat,Operation::DraftChecklist.target(),CHECKLIST])?;
            if n == 1 {
                let status: String =
                    tx.query_row("SELECT status FROM agent_runs WHERE id=?", [id], |r| {
                        r.get(0)
                    })?;
                runs::event(tx, id, &status)?;
                // Avoid decoding bounded/corrupt plan history on the safety path.
                tx.execute("UPDATE task_plans SET status='blocked' WHERE status='active' AND bot_id=? AND chat_id=? AND goal_id=? AND goal_revision=? AND grant_id=? AND id IN (SELECT plan_id FROM task_plan_steps WHERE run_id=? AND operation='draft_checklist' AND payload=?)",params![expected.bot,expected.chat,expected.goal,expected.goal_revision,expected.grant,id,CHECKLIST])?;
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE automatic_milestone_stop"),
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO automatic_milestone_stop; RELEASE automatic_milestone_stop",
            )?;
            Err(e)
        }
    }
}
/// Current-only provenance for rows without a receipt: NULL means legacy unknown.
pub fn stop_origin(
    c: &Connection,
    bot: i64,
    chat: i64,
    id: i64,
) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT stop_origin FROM local_milestone_triggers WHERE id=? AND bot=? AND chat=? AND status='stopped'",params![id,bot,chat],|r|r.get(0))
}
impl crate::app::State {
    pub fn refresh_milestone_triggers(&mut self) {
        self.milestone_triggers = self
            .store
            .as_ref()
            .and_then(|s| list(s.connection(), self.active_bot_id()).ok())
            .unwrap_or_default();
    }
    pub fn review_milestone_trigger(&mut self, item: &Item) {
        self.milestone_trigger_review = None;
        if !self.live_allowed()
            || self.section != Some(crate::workspace::Section::Goals)
            || self.current().archived
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        self.milestone_trigger_review = preview(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            item,
            runs::unix_now(),
        )
        .ok();
        if self.milestone_trigger_review.is_none() {
            self.personal_error=Some("Trigger unavailable: share the current goal, select an unfinished milestone, and check existing trigger or capacity.".into());
        }
    }
    pub fn confirm_milestone_trigger(&mut self) {
        let Some(r) = self.milestone_trigger_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(crate::workspace::Section::Goals)
            || self.current().archived
            || r.trigger.bot != self.active_bot_id()
            || r.trigger.chat != self.current().id
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            deploy(tx, r.trigger.bot, r.trigger.chat, &r, runs::unix_now())
        });
        self.personal_error = Some(
            if result.is_ok() {
                "One-shot local trigger armed; no proposal until completion."
            } else {
                "Trigger review expired or changed."
            }
            .into(),
        );
        self.refresh_milestone_triggers();
    }
    /// Lead must replace the old button with the Panel hooks above. This callback
    /// cannot mint and consume its own review or perform an unreviewed stop.
    pub fn stop_milestone_trigger(&mut self, _t: &Trigger) {
        self.personal_error = Some("Exact milestone stop review is required. Review and confirmation controls are pending native integration; no trigger was changed.".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, runs::Decision, storage::Store};
    fn fixture() -> (std::path::PathBuf, Box<State>, i64) {
        let p = std::env::temp_dir().join(format!(
            "tara-event-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = Box::new(State::from_store(Store::open(&p).unwrap()).unwrap());
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        store
            .intelligence_write(|tx| {
                personal::create(tx, Kind::Goal, "Synthetic", "Synthetic shared goal")
            })
            .unwrap();
        let g = store.personal().unwrap().remove(0);
        store
            .create_tracking(
                &g,
                ItemKind::Milestone,
                "Private synthetic milestone text",
                None,
            )
            .unwrap();
        (p, s, chat)
    }
    fn arm(store: &mut Store, chat: i64, item: &Item) -> Trigger {
        let now = runs::unix_now();
        let r = preview(store.connection(), 0, chat, item, now).unwrap();
        store
            .intelligence_write(|tx| deploy(tx, 0, chat, &r, now))
            .unwrap();
        list(store.connection(), 0).unwrap().remove(0)
    }
    #[test]
    fn milestone_event_exact_once_restart_and_stop() {
        let (p, mut s, chat) = fixture();
        let store = s.store.as_mut().unwrap();
        let item = store.goal_tracking().unwrap().remove(0);
        let now = runs::unix_now();
        assert!(preview(store.connection(), 0, chat, &item, now).is_err());
        let g = store.personal().unwrap().remove(0);
        store
            .change_personal(&g, personal::Change::Share(0, true))
            .unwrap();
        let t = arm(store, chat, &item);
        assert!(preview(store.connection(), 0, chat, &item, now).is_err());
        assert!(store.runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&p).unwrap()).unwrap();
        let store = s.store.as_mut().unwrap();
        store.change_tracking(&item, false).unwrap();
        assert!(store.change_tracking(&item, false).is_err());
        let fired = list(store.connection(), 0).unwrap().remove(0);
        assert_eq!(fired.id, t.id);
        assert_eq!(fired.status, "fired");
        let run = store.runs().unwrap().remove(0);
        assert_eq!(run.id, fired.run.unwrap());
        assert_eq!(run.payload, CHECKLIST);
        assert!(run.context.is_none());
        assert_eq!(run.status, Status::AwaitingApproval);
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Idle
        ));
        assert!(store.decide_run(1, &run, Decision::Approve).is_err());
        store.decide_run(0, &run, Decision::Approve).unwrap();
        let review = store
            .intelligence_write(|tx| preview_stop(tx, 0, chat, &fired, runs::unix_now() as i64))
            .unwrap();
        store
            .intelligence_write(|tx| {
                confirm_stop(tx, 0, chat, &review, &review.nonce, runs::unix_now() as i64)
            })
            .unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Revoked);
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Idle
        ));
        let done = store.goal_tracking().unwrap().remove(0);
        store.change_tracking(&done, false).unwrap();
        let open = store.goal_tracking().unwrap().remove(0);
        store.change_tracking(&open, false).unwrap();
        assert_eq!(store.runs().unwrap().len(), 1);
        drop(s);
        let s = State::from_store(Store::open(&p).unwrap()).unwrap();
        assert_eq!(
            list(s.store.as_ref().unwrap().connection(), 0).unwrap()[0].status,
            "stopped"
        );
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn milestone_event_grant_pause_expiry_and_revision_fences() {
        let (p, mut s, chat) = fixture();
        let store = s.store.as_mut().unwrap();
        let g = store.personal().unwrap().remove(0);
        store
            .change_personal(&g, personal::Change::Share(0, true))
            .unwrap();
        let item = store.goal_tracking().unwrap().remove(0);
        let r = preview(store.connection(), 0, chat, &item, runs::unix_now()).unwrap();
        assert!(
            store
                .intelligence_write(|tx| deploy(tx, 0, chat, &r, r.until))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| deploy(tx, 1, chat, &r, r.until - 1))
                .is_err()
        );
        let t = arm(store, chat, &item);
        let g = store.personal().unwrap().remove(0);
        store
            .change_personal(&g, personal::Change::Share(0, false))
            .unwrap();
        let g = store.personal().unwrap().remove(0);
        store
            .change_personal(&g, personal::Change::Share(0, true))
            .unwrap();
        store.change_tracking(&item, false).unwrap();
        assert!(store.runs().unwrap().is_empty());
        assert_eq!(
            list(store.connection(), 0)
                .unwrap()
                .into_iter()
                .find(|r| r.id == t.id)
                .unwrap()
                .status,
            "stopped"
        );
        assert_eq!(
            stop_origin(store.connection(), 0, chat, t.id)
                .unwrap()
                .as_deref(),
            Some("automatic")
        );
        assert!(
            stop_receipt(store.connection(), 0, chat, t.id)
                .unwrap()
                .is_none()
        );
        let done = store.goal_tracking().unwrap().remove(0);
        store.change_tracking(&done, false).unwrap();
        let open = store.goal_tracking().unwrap().remove(0);
        let t = arm(store, chat, &open);
        store.change_tracking(&open, false).unwrap();
        let run = store.runs().unwrap().remove(0);
        assert!(
            !store
                .intelligence_write(|tx| can_dispatch(tx, &run, t.expires))
                .unwrap()
        );
        store.decide_run(0, &run, Decision::Approve).unwrap();
        let pause = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, pause, true))
            .unwrap();
        let pause = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, pause, false))
            .unwrap();
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Changed
        ));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    fn armed_fixture() -> (std::path::PathBuf, Box<State>, i64, Trigger) {
        let (p, mut s, chat) = fixture();
        let store = s.store.as_mut().unwrap();
        let g = store.personal().unwrap().remove(0);
        store
            .change_personal(&g, personal::Change::Share(0, true))
            .unwrap();
        let item = store.goal_tracking().unwrap().remove(0);
        let t = arm(store, chat, &item);
        (p, s, chat, t)
    }
    fn fired_fixture() -> (std::path::PathBuf, Box<State>, i64, Trigger) {
        let (p, mut s, chat, _) = armed_fixture();
        let store = s.store.as_mut().unwrap();
        let item = store.goal_tracking().unwrap().remove(0);
        store.change_tracking(&item, false).unwrap();
        let t = list(store.connection(), 0).unwrap().remove(0);
        (p, s, chat, t)
    }
    fn review(store: &mut Store, chat: i64, t: &Trigger) -> StopPreview {
        store
            .intelligence_write(|tx| preview_stop(tx, 0, chat, t, 1000))
            .unwrap()
    }
    fn confirm(store: &mut Store, chat: i64, r: &StopPreview) -> rusqlite::Result<()> {
        store.intelligence_write(|tx| confirm_stop(tx, 0, chat, r, &r.nonce, 1001))
    }
    #[test]
    fn reviewed_armed_stop_receipt_restart_replay_and_immutable_sql_fences() {
        let (p, mut s, chat, t) = armed_fixture();
        let store = s.store.as_mut().unwrap();
        assert!(stop_schema_ready(store.connection()).unwrap());
        let r = review(store, chat, &t);
        assert!(store.intelligence_write(|tx| stop(tx, 0, &t)).is_err());
        confirm(store, chat, &r).unwrap();
        let receipt = stop_receipt(store.connection(), 0, chat, t.id)
            .unwrap()
            .unwrap();
        assert_eq!(receipt.evidence, r.evidence);
        assert!(!r.snapshot.contains("Private synthetic milestone text"));
        assert!(!r.snapshot.contains("Synthetic shared goal"));
        assert_eq!(
            stop_origin(store.connection(), 0, chat, t.id)
                .unwrap()
                .as_deref(),
            Some("reviewed")
        );
        assert!(confirm(store, chat, &r).is_err());
        assert!(stop_receipt(store.connection(), 1, chat, t.id).is_err());
        for sql in [
            "UPDATE local_milestone_stops SET digest='bad'",
            "DELETE FROM local_milestone_stops",
            "INSERT OR REPLACE INTO local_milestone_stops SELECT * FROM local_milestone_stops",
            "UPDATE local_milestone_triggers SET status='armed'",
            "DELETE FROM local_milestone_triggers",
            "INSERT OR REPLACE INTO local_milestone_triggers SELECT * FROM local_milestone_triggers",
            // REPLACE through the unique scope key must also be fenced even
            // with SQLite recursive_triggers off and an implicit new row ID.
            "INSERT OR REPLACE INTO local_milestone_triggers(bot,chat,goal,goal_revision,grant_id,item,item_revision,pause_revision,expires,status) SELECT bot,chat,goal,goal_revision,grant_id,item,item_revision,pause_revision,expires,'armed' FROM local_milestone_triggers",
        ] {
            assert!(store.connection().execute(sql, []).is_err(), "{sql}");
        }
        drop(s);
        let mut s = State::from_store(Store::open(&p).unwrap()).unwrap();
        let store = s.store.as_mut().unwrap();
        assert_eq!(
            stop_receipt(store.connection(), 0, chat, t.id).unwrap(),
            Some(receipt)
        );
        assert!(confirm(store, chat, &r).is_err());
        assert!(store.runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn stop_nonce_expiry_scope_archive_and_replacement_review() {
        let (p, mut s, chat, t) = armed_fixture();
        let store = s.store.as_mut().unwrap();
        let old = review(store, chat, &t);
        let r = review(store, chat, &t);
        assert_ne!(old.nonce, r.nonce);
        assert!(confirm(store, chat, &old).is_err());
        for now in [999, 1300, i64::MAX] {
            assert!(
                store
                    .intelligence_write(|tx| confirm_stop(tx, 0, chat, &r, &r.nonce, now))
                    .is_err()
            );
        }
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &r, "wrong", 1001))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 1, chat, &r, &r.nonce, 1001))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat + 999, &r, &r.nonce, 1001))
                .is_err()
        );
        store
            .connection()
            .execute("INSERT INTO archived_conversations VALUES(?)", [chat])
            .unwrap();
        assert!(confirm(store, chat, &r).is_err());
        assert!(
            store
                .intelligence_write(|tx| preview_stop(tx, 0, chat, &t, 1001))
                .is_err()
        );
        store
            .connection()
            .execute("DELETE FROM archived_conversations WHERE chat_id=?", [chat])
            .unwrap();
        assert_eq!(one(store.connection(), t.id).unwrap(), t);
        confirm(store, chat, &r).unwrap();
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn exact_metadata_substitution_and_pause_generation_invalidate_review() {
        let (p, mut s, chat, t) = fired_fixture();
        let store = s.store.as_mut().unwrap();
        // Each edit preserves counts. A fresh review accepts the new snapshot;
        // an earlier card can never silently authorize it.
        for sql in [
            "UPDATE context_read_grants SET revision=revision+1",
            "UPDATE personal_context SET body=body||' changed'",
            "UPDATE personal_context SET archived=1",
            "UPDATE personal_context SET revision=revision+1",
            "UPDATE personal_goal_tracking SET revision=revision+1",
            "UPDATE personal_goal_tracking SET body=body||' changed'",
            "UPDATE workspace_dispatch_pause SET revision=revision+2",
            "UPDATE agent_runs SET error='changed metadata'",
            "UPDATE agent_run_events SET event='changed event' WHERE seq=(SELECT min(seq) FROM agent_run_events)",
            "UPDATE local_milestone_triggers SET expires=expires+1",
        ] {
            let current = one(store.connection(), t.id).unwrap();
            let r = review(store, chat, &current);
            store.connection().execute(sql, []).unwrap();
            assert!(confirm(store, chat, &r).is_err(), "{sql}");
            assert_eq!(one(store.connection(), t.id).unwrap().status, "fired");
        }
        // Equal-count substitution of the linked run by an otherwise identical
        // owned proposal must invalidate both identity and event evidence.
        let current = one(store.connection(), t.id).unwrap();
        let r = review(store, chat, &current);
        let other = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, 0, chat, Operation::DraftChecklist, CHECKLIST, None)
            })
            .unwrap();
        let count: i64 = store
            .connection()
            .query_row("SELECT count(*) FROM agent_runs", [], |r| r.get(0))
            .unwrap();
        store
            .connection()
            .execute(
                "UPDATE local_milestone_triggers SET run_id=? WHERE id=?",
                params![other.id, t.id],
            )
            .unwrap();
        assert!(confirm(store, chat, &r).is_err());
        assert_eq!(
            store
                .connection()
                .query_row("SELECT count(*) FROM agent_runs", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            count
        );
        assert_eq!(
            runs::find(store.connection(), other.id)
                .unwrap()
                .unwrap()
                .status,
            Status::AwaitingApproval
        );
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn linked_pending_and_approved_only_cancel_or_revoke_with_events() {
        for approved in [false, true] {
            let (p, mut s, chat, t) = fired_fixture();
            let store = s.store.as_mut().unwrap();
            let run = runs::find(store.connection(), t.run.unwrap())
                .unwrap()
                .unwrap();
            let r = review(store, chat, &t);
            if approved {
                store.decide_run(0, &run, Decision::Approve).unwrap();
                assert!(confirm(store, chat, &r).is_err());
            }
            let unrelated = store
                .intelligence_write(|tx| {
                    runs::insert_proposal(tx, 0, chat, Operation::DraftChecklist, CHECKLIST, None)
                })
                .unwrap();
            let r = review(store, chat, &t);
            assert_eq!(r.evidence.run.as_ref().unwrap().approval_matches, approved);
            confirm(store, chat, &r).unwrap();
            let after = if approved {
                Status::Revoked
            } else {
                Status::Cancelled
            };
            assert_eq!(
                runs::find(store.connection(), run.id)
                    .unwrap()
                    .unwrap()
                    .status,
                after
            );
            assert_eq!(
                runs::find(store.connection(), unrelated.id)
                    .unwrap()
                    .unwrap(),
                unrelated
            );
            let event: String = store
                .connection()
                .query_row(
                    "SELECT event FROM agent_run_events WHERE run_id=? ORDER BY seq DESC LIMIT 1",
                    [run.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(event, after.key());
            assert!(
                !store
                    .intelligence_write(|tx| can_dispatch(tx, &run, runs::unix_now()))
                    .unwrap()
            );
            drop(s);
            std::fs::remove_file(p).unwrap();
        }
    }
    #[test]
    fn running_unknown_completed_and_terminal_work_is_retained_exactly() {
        for status in [
            "running",
            "unknown",
            "completed",
            "cancelled",
            "failed",
            "denied",
            "revoked",
        ] {
            let (p, mut s, chat, t) = fired_fixture();
            let store = s.store.as_mut().unwrap();
            store.connection().execute("UPDATE agent_runs SET status=?1,result=CASE WHEN ?1='completed' THEN 'synthetic result' END,claim=CASE WHEN ?1='running' THEN 'fixture' END,lease_until=CASE WHEN ?1='running' THEN 9999999999 END WHERE id=?2",params![status,t.run]).unwrap();
            let r = review(store, chat, &t);
            let before = runs::find(store.connection(), t.run.unwrap())
                .unwrap()
                .unwrap();
            assert!(r.evidence.run.as_ref().unwrap().after.is_none());
            confirm(store, chat, &r).unwrap();
            assert_eq!(
                runs::find(store.connection(), t.run.unwrap())
                    .unwrap()
                    .unwrap(),
                before
            );
            let receipt = stop_receipt(store.connection(), 0, chat, t.id)
                .unwrap()
                .unwrap();
            assert_eq!(receipt.evidence.run.as_ref().unwrap().status, status);
            drop(s);
            std::fs::remove_file(p).unwrap();
        }
    }
    #[test]
    fn stop_savepoint_rolls_back_caught_failure_and_outer_rollback() {
        let (p, mut s, chat, t) = fired_fixture();
        let store = s.store.as_mut().unwrap();
        let r = review(store, chat, &t);
        store.connection().execute_batch("CREATE TRIGGER fail_milestone_receipt BEFORE INSERT ON local_milestone_stops BEGIN SELECT RAISE(ABORT,'fixture failure after transitions'); END;").unwrap();
        store
            .intelligence_write(|tx| {
                assert!(confirm_stop(tx, 0, chat, &r, &r.nonce, 1001).is_err());
                // Catching the error must not commit partial trigger/run/events.
                assert_eq!(one(tx, t.id)?, t);
                assert_eq!(stop_snapshot(tx, 0, chat, t.id)?, r.evidence);
                Ok(())
            })
            .unwrap();
        store
            .connection()
            .execute_batch("DROP TRIGGER fail_milestone_receipt")
            .unwrap();
        let result: rusqlite::Result<()> = store.intelligence_write(|tx| {
            confirm_stop(tx, 0, chat, &r, &r.nonce, 1001)?;
            Err(invalid())
        });
        assert!(result.is_err());
        assert_eq!(one(store.connection(), t.id).unwrap(), t);
        assert!(
            stop_receipt(store.connection(), 0, chat, t.id)
                .unwrap()
                .is_none()
        );
        confirm(store, chat, &r).unwrap();
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn safety_invalidation_survives_corrupt_bounded_history_without_review_claim() {
        let (p, mut s, chat, t) = fired_fixture();
        let store = s.store.as_mut().unwrap();
        store
            .connection()
            .execute(
                "INSERT INTO agent_run_approvals(run_id,snapshot_digest) VALUES(?,zeroblob(32))",
                [t.run],
            )
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| preview_stop(tx, 0, chat, &t, 1000))
                .is_err()
        );
        store.intelligence_write(|tx| {
            for _ in 0..257 { runs::event(tx,t.run.unwrap(),"fixture")?; }
            // A malformed stored review must not participate in safety stop.
            tx.execute("INSERT INTO local_milestone_stop_reviews VALUES(?,0,?,'bad','not json',1000,1300)",params![t.id,chat])?;
            // Even without the malformed approval, excessive event history
            // denies reviewed evidence; emergency invalidation remains usable.
            tx.execute("DELETE FROM agent_run_approvals WHERE run_id=?",[t.run])?;
            assert!(preview_stop(tx,0,chat,&t,1000).is_err());
            automatic_stop(tx,&t)
        }).unwrap();
        assert_eq!(one(store.connection(), t.id).unwrap().status, "stopped");
        assert_eq!(
            stop_origin(store.connection(), 0, chat, t.id)
                .unwrap()
                .as_deref(),
            Some("automatic")
        );
        assert!(
            stop_receipt(store.connection(), 0, chat, t.id)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            runs::find(store.connection(), t.run.unwrap())
                .unwrap()
                .unwrap()
                .status,
            Status::Cancelled
        );
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn capacity_does_not_hide_exact_stop_and_removed_scope_can_be_stopped() {
        let (p, mut s, chat, t) = armed_fixture();
        let store = s.store.as_mut().unwrap();
        store.intelligence_write(|tx| {
            for n in 0..65 {
                tx.execute("INSERT INTO local_milestone_triggers(bot,chat,goal,goal_revision,grant_id,item,item_revision,pause_revision,expires,status) VALUES(0,?,1,1,1,?,1,1,9999999999,'armed')",params![chat,9000+n])?;
            }
            tx.execute("DELETE FROM context_read_grants WHERE grant_id=?",[t.grant])?;
            tx.execute("DELETE FROM personal_goal_tracking WHERE id=?",[t.item])?;
            tx.execute("DELETE FROM personal_context WHERE id=?",[t.goal])?;
            Ok(())
        }).unwrap();
        assert!(list(store.connection(), 0).is_err());
        let r = review(store, chat, &t);
        assert!(r.evidence.current_grant.is_none());
        confirm(store, chat, &r).unwrap();
        assert_eq!(one(store.connection(), t.id).unwrap().status, "stopped");
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn linked_plan_is_terminally_fenced_without_next_proposal() {
        let (p, mut s, chat, t) = fired_fixture();
        let store = s.store.as_mut().unwrap();
        let plan=store.intelligence_write(|tx| {
            tx.execute("INSERT INTO task_plans(goal_id,goal_revision,grant_id,goal_text,bot_id,chat_id,status) VALUES(?,?,?,'synthetic plan',0,?,'active')",params![t.goal,t.goal_revision,t.grant,chat])?;
            let id=tx.last_insert_rowid();
            tx.execute("INSERT INTO task_plan_steps VALUES(?,0,'draft_checklist',?,?)",params![id,CHECKLIST,t.run])?;
            tx.execute("INSERT INTO task_plan_steps VALUES(?,1,'draft_checklist',?,NULL)",params![id,CHECKLIST])?;
            Ok(id)
        }).unwrap();
        let r = review(store, chat, &t);
        assert_eq!(r.evidence.plan.as_ref().unwrap().id, plan);
        confirm(store, chat, &r).unwrap();
        assert_eq!(
            store
                .connection()
                .query_row("SELECT status FROM task_plans WHERE id=?", [plan], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
            "blocked"
        );
        assert_eq!(store.runs().unwrap().len(), 1);
        store
            .intelligence_write(|tx| crate::plans::terminal(tx, t.run.unwrap(), Status::Cancelled))
            .unwrap();
        assert_eq!(store.runs().unwrap().len(), 1);
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn additive_migration_readiness_legacy_unknown_and_corrupt_receipt() {
        let (p, mut s, chat, t) = armed_fixture();
        let store = s.store.as_mut().unwrap();
        store
            .intelligence_write(|tx| {
                migrate(tx)?;
                migrate(tx)
            })
            .unwrap();
        let r = review(store, chat, &t);
        confirm(store, chat, &r).unwrap();
        store.connection().execute_batch("DROP TRIGGER milestone_receipt_update; UPDATE local_milestone_stops SET snapshot='{}';").unwrap();
        assert!(!stop_schema_ready(store.connection()).unwrap());
        assert!(stop_receipt(store.connection(), 0, chat, t.id).is_err());
        store.intelligence_write(migrate).unwrap();
        assert!(stop_schema_ready(store.connection()).unwrap());
        // Simulate a genuinely old stopped row: no invented historical review.
        store.connection().execute("INSERT INTO local_milestone_triggers(bot,chat,goal,goal_revision,grant_id,item,item_revision,pause_revision,expires,status) VALUES(0,?,1,1,1,99999,1,1,9999999999,'stopped')",[chat]).unwrap();
        let legacy = store.connection().last_insert_rowid();
        assert_eq!(
            stop_origin(store.connection(), 0, chat, legacy).unwrap(),
            None
        );
        assert!(
            stop_receipt(store.connection(), 0, chat, legacy)
                .unwrap()
                .is_none()
        );
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn unconsumed_review_restart_and_real_additive_legacy_upgrade() {
        let (p, mut s, chat, t) = armed_fixture();
        let r = review(s.store.as_mut().unwrap(), chat, &t);
        drop(s);
        let mut s = State::from_store(Store::open(&p).unwrap()).unwrap();
        confirm(s.store.as_mut().unwrap(), chat, &r).unwrap();
        drop(s);
        std::fs::remove_file(p).unwrap();

        // The prior schema has no provenance column or review/receipt tables.
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE agent_runs(id INTEGER PRIMARY KEY);
          CREATE TABLE local_milestone_triggers(id INTEGER PRIMARY KEY AUTOINCREMENT,bot INTEGER NOT NULL,chat INTEGER NOT NULL,goal INTEGER NOT NULL,goal_revision INTEGER NOT NULL,grant_id INTEGER NOT NULL,item INTEGER NOT NULL,item_revision INTEGER NOT NULL,pause_revision INTEGER NOT NULL,expires INTEGER NOT NULL,status TEXT NOT NULL,run_id INTEGER UNIQUE REFERENCES agent_runs(id),UNIQUE(bot,item,item_revision));
          INSERT INTO local_milestone_triggers VALUES(1,0,10,1,1,1,1,1,1,9999,'stopped',NULL);").unwrap();
        assert!(!stop_schema_ready(&c).unwrap());
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(stop_schema_ready(&c).unwrap());
        assert_eq!(stop_origin(&c, 0, 10, 1).unwrap(), None);
        assert!(stop_receipt(&c, 0, 10, 1).unwrap().is_none());
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert!(stop_schema_ready(&c).unwrap());
    }
    #[test]
    fn mismatched_link_and_tampered_card_deny_without_changes_history_stays_historical() {
        let (p, mut s, chat, t) = fired_fixture();
        let store = s.store.as_mut().unwrap();
        let r = review(store, chat, &t);
        let mut tampered = r.clone();
        tampered.evidence.trigger.item_revision += 1;
        assert!(confirm(store, chat, &tampered).is_err());
        store
            .connection()
            .execute(
                "UPDATE agent_runs SET payload='Other checklist' WHERE id=?",
                [t.run],
            )
            .unwrap();
        assert!(confirm(store, chat, &r).is_err());
        assert!(
            store
                .intelligence_write(|tx| preview_stop(tx, 0, chat, &t, 1000))
                .is_err()
        );
        assert_eq!(one(store.connection(), t.id).unwrap(), t);
        assert_eq!(
            runs::find(store.connection(), t.run.unwrap())
                .unwrap()
                .unwrap()
                .status,
            Status::AwaitingApproval
        );
        store
            .connection()
            .execute(
                "UPDATE agent_runs SET payload=? WHERE id=?",
                params![CHECKLIST, t.run],
            )
            .unwrap();
        let r = review(store, chat, &t);
        confirm(store, chat, &r).unwrap();
        let receipt = stop_receipt(store.connection(), 0, chat, t.id)
            .unwrap()
            .unwrap();
        store.intelligence_write(|tx| {
            tx.execute("DELETE FROM context_read_grants WHERE grant_id=?",[t.grant])?;
            tx.execute("DELETE FROM personal_goal_tracking WHERE id=?",[t.item])?;
            tx.execute("DELETE FROM personal_context WHERE id=?",[t.goal])?;
            tx.execute("UPDATE agent_runs SET status='unknown',error='later local metadata' WHERE id=?",[t.run])?;
            Ok(())
        }).unwrap();
        assert_eq!(
            stop_receipt(store.connection(), 0, chat, t.id).unwrap(),
            Some(receipt)
        );
        drop(s);
        std::fs::remove_file(p).unwrap();
    }
}
