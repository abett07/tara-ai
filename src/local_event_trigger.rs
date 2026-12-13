//! One-shot reviewed local milestone completion trigger. Proposals, not effects.
use crate::{
    context_access::{self, Kind},
    goal_tracking::{self, Item, ItemKind},
    personal,
    runs::{self, Operation, Run, Status},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub const CHECKLIST: &str = "Review the completed milestone; Choose the next measurable step";
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_milestone_triggers(id INTEGER PRIMARY KEY AUTOINCREMENT,bot INTEGER NOT NULL,chat INTEGER NOT NULL,goal INTEGER NOT NULL,goal_revision INTEGER NOT NULL,grant_id INTEGER NOT NULL,item INTEGER NOT NULL,item_revision INTEGER NOT NULL,pause_revision INTEGER NOT NULL,expires INTEGER NOT NULL,status TEXT NOT NULL CHECK(status IN('armed','fired','stopped')),run_id INTEGER UNIQUE REFERENCES agent_runs(id),UNIQUE(bot,item,item_revision),CHECK(status!='fired' OR run_id IS NOT NULL));")
}
#[derive(Clone, Debug, PartialEq, Eq)]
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
    Ok(g.kind==Kind::Goal&&!g.done&&g.revision==t.goal_revision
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
            tx.execute("UPDATE local_milestone_triggers SET status='stopped' WHERE id=? AND status='armed'",[t.id])?;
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
pub fn stop(tx: &Transaction<'_>, bot: i64, expected: &Trigger) -> rusqlite::Result<()> {
    if expected.bot != bot || expected.status == "stopped" || !list(tx, bot)?.contains(expected) {
        return Err(invalid());
    }
    if tx.execute(
        "UPDATE local_milestone_triggers SET status='stopped' WHERE id=? AND bot=? AND status=?",
        params![expected.id, bot, expected.status],
    )? != 1
    {
        return Err(invalid());
    }
    if let Some(id) = expected.run {
        let run = runs::find(tx, id)?.ok_or_else(invalid)?;
        if run.bot != bot
            || run.chat != expected.chat
            || run.operation != Operation::DraftChecklist
            || run.payload != CHECKLIST
        {
            return Err(invalid());
        }
        let next = match run.status {
            Status::AwaitingApproval => Some(Status::Cancelled),
            Status::Approved => Some(Status::Revoked),
            _ => None,
        };
        if let Some(next) = next {
            tx.execute("UPDATE agent_runs SET status=?,error='Local milestone trigger stopped.' WHERE id=? AND status=?",params![next.key(),id,run.status.key()])?;
            runs::event(tx, id, next.key())?;
        }
    }
    Ok(())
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
    pub fn stop_milestone_trigger(&mut self, t: &Trigger) {
        if !self.live_allowed()
            || self.section != Some(crate::workspace::Section::Goals)
            || t.bot != self.active_bot_id()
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
            .intelligence_write(|tx| stop(tx, t.bot, t))
            .is_ok();
        self.personal_error = Some(
            if ok {
                "Trigger stopped; queued proposal cancelled or revoked. History retained."
            } else {
                "Trigger changed; refresh and review."
            }
            .into(),
        );
        self.refresh_milestone_triggers();
        self.refresh_runs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, runs::Decision, storage::Store};
    fn fixture() -> (std::path::PathBuf, State, i64) {
        let p = std::env::temp_dir().join(format!(
            "tara-event-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&p).unwrap()).unwrap();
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
        store.intelligence_write(|tx| stop(tx, 0, &fired)).unwrap();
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
}
