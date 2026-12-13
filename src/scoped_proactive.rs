//! Deterministic local suggestions from exact currently shared goal revisions.
use crate::{
    context_access::{self, Kind},
    personal, plans,
};
use rusqlite::{Connection, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
const STEPS: &str = "checklist: Define one measurable next milestone; Identify missing information; Choose a review date";
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub bot: i64,
    pub chat: i64,
    pub goal: personal::Record,
    pub grant: i64,
}
impl Suggestion {
    pub fn steps(&self) -> &'static str {
        STEPS
    }
}
pub fn suggestions(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<Vec<Suggestion>> {
    if !c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON chats.bot_id=bots.id WHERE bots.id=? AND chats.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![bot,chat],|r|r.get::<_,bool>(0))?{return Ok(vec![]);}
    let mut result = Vec::new();
    for goal in personal::list(c)?
        .into_iter()
        .filter(|g| g.kind == Kind::Goal && !g.done)
    {
        let Some(grant) = context_access::grant_id(c, &goal.resource(), bot)? else {
            continue;
        };
        if !crate::intelligence::safe_identity(&goal.body) {
            continue;
        }
        let occupied:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM task_plans WHERE bot_id=?1 AND goal_id=?2 AND (goal_revision=?3 OR status='active')) OR EXISTS(SELECT 1 FROM coordinator_requests q JOIN agent_runs r ON r.id=q.run_id WHERE r.bot_id=?1 AND q.goal_id=?2 AND q.dismissed=0 AND q.accepted_plan IS NULL AND r.status IN('awaiting','approved','running','completed'))",params![bot,goal.id,goal.revision],|r|r.get(0))?;
        if !occupied {
            result.push(Suggestion {
                bot,
                chat,
                goal,
                grant,
            });
        }
        if result.len() >= 5 {
            break;
        }
    }
    Ok(result)
}
pub fn accept(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Suggestion,
) -> rusqlite::Result<()> {
    if expected.bot != bot
        || expected.chat != chat
        || !suggestions(tx, bot, chat)?.contains(expected)
    {
        return Err(invalid());
    }
    // Existing plan gate rechecks this exact goal and binds grant to proposal.
    plans::create(tx, &expected.goal, bot, chat, STEPS)
}
impl crate::app::State {
    pub fn review_scoped_suggestion(&mut self, expected: &Suggestion) {
        self.scoped_suggestion_review = None;
        if self.section != Some(crate::workspace::Section::Goals)
            || !self.live_allowed()
            || self.current().archived
            || expected.bot != self.active_bot_id()
            || expected.chat != self.current().id
        {
            return;
        }
        self.refresh_personal();
        if self.scoped_suggestions.contains(expected) {
            self.scoped_suggestion_review = Some((
                expected.clone(),
                std::time::Instant::now() + std::time::Duration::from_secs(300),
            ));
        }
    }
    pub fn accept_scoped_suggestion(&mut self) {
        let Some((review, expiry)) = self.scoped_suggestion_review.take() else {
            return;
        };
        if self.section != Some(crate::workspace::Section::Goals)
            || !self.live_allowed()
            || self.current().archived
            || review.bot != self.active_bot_id()
            || review.chat != self.current().id
            || std::time::Instant::now() >= expiry
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| accept(tx, review.bot, review.chat, &review));
        self.refresh_personal();
        self.refresh_runs();
        self.personal_error = Some(
            if result.is_ok() {
                "Reviewed local plan prepared; its checklist still requires separate approval."
            } else {
                "Suggestion is no longer current; no plan created."
            }
            .into(),
        );
        if result.is_ok() {
            self.show_chat();
            self.show_activity = true;
            self.activity_tab = 1;
            self.mobile_pane = crate::app::MobilePane::Activity;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, context_access::Owner, intelligence, storage::Store};
    #[test]
    fn proactive_shared_goal_exact_grant_and_one_use() {
        let path = std::env::temp_dir().join(format!(
            "tara-scoped-proactive-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        store
            .intelligence_write(|tx| {
                personal::create(tx, Kind::Goal, "Career", "Synthetic shared goal")?;
                personal::create(tx, Kind::Goal, "Private", "Synthetic private goal")?;
                Ok(())
            })
            .unwrap();
        let goal = store.personal().unwrap().remove(0);
        assert!(
            suggestions(store.connection(), bot, chat)
                .unwrap()
                .is_empty()
        );
        store
            .change_personal(&goal, personal::Change::Share(bot, true))
            .unwrap();
        let before = suggestions(store.connection(), bot, chat).unwrap();
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].goal.id, goal.id);
        assert!(!before[0].steps().contains("private"));
        assert!(
            suggestions(store.connection(), bot + 1, chat)
                .unwrap()
                .is_empty()
        );
        let current = personal::get(store.connection(), goal.id).unwrap().unwrap();
        store
            .change_personal(&current, personal::Change::Share(bot, false))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| accept(tx, bot, chat, &before[0]))
                .is_err()
        );
        let current = personal::get(store.connection(), goal.id).unwrap().unwrap();
        store
            .change_personal(&current, personal::Change::Share(bot, true))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| accept(tx, bot, chat, &before[0]))
                .is_err()
        );
        let fresh = suggestions(store.connection(), bot, chat)
            .unwrap()
            .remove(0);
        assert_ne!(fresh.grant, before[0].grant);
        store
            .intelligence_write(|tx| accept(tx, bot, chat, &fresh))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| accept(tx, bot, chat, &fresh))
                .is_err()
        );
        assert_eq!(store.runs().unwrap().len(), 1);
        assert_eq!(
            store.runs().unwrap()[0].status,
            crate::runs::Status::AwaitingApproval
        );
        assert_eq!(
            store.runs().unwrap()[0].operation,
            crate::runs::Operation::DraftChecklist
        );
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = s.store.as_ref().unwrap();
        assert!(
            suggestions(store.connection(), bot, chat)
                .unwrap()
                .is_empty()
        );
        assert_eq!(store.plans().unwrap().len(), 1);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn memory_grant_limit_rotates_identity_denies_expired_context_and_reopen() {
        let path = std::env::temp_dir().join(format!(
            "tara-memory-limit-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        let id = store
            .intelligence_write(|tx| {
                let id =
                    intelligence::create(tx, Owner::User, "Garden", "Synthetic garden fact", None)?;
                intelligence::set_share(tx, id, 1, bot, true)?;
                Ok(id)
            })
            .unwrap();
        let old = intelligence::memory_grants(store.connection(), Owner::User)
            .unwrap()
            .remove(0);
        let before = intelligence::retrieve(store.connection(), bot, "garden", 4096).unwrap();
        assert!(before.0.contains("Synthetic garden fact"));
        let deadline = crate::runs::unix_now() + 3600;
        store
            .intelligence_write(|tx| intelligence::limit_exact_memory_grant(tx, &old, deadline))
            .unwrap();
        let new = intelligence::memory_grants(store.connection(), Owner::User)
            .unwrap()
            .remove(0);
        assert_ne!(old.id, new.id);
        assert_eq!(new.expires_at, Some(deadline));
        assert_eq!(
            before.0,
            intelligence::retrieve(store.connection(), bot, "garden", 4096)
                .unwrap()
                .0
        );
        assert_ne!(
            before.1,
            intelligence::retrieve(store.connection(), bot, "garden", 4096)
                .unwrap()
                .1
        );
        assert!(
            store
                .intelligence_write(|tx| intelligence::revoke_exact_memory_grant(tx, &old))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| intelligence::limit_exact_memory_grant(
                    tx,
                    &new,
                    deadline + 1
                ))
                .is_err()
        );
        s.draft_for(chat).replace_text("/reason garden");
        // Use the registered Reason proposal API via chat, then expire the
        // synthetic grant before execution. No actual provider call.
        assert!(s.send_draft());
        let run = s
            .runs
            .iter()
            .find(|r| {
                r.operation == crate::runs::Operation::Reason
                    && r.status == crate::runs::Status::AwaitingApproval
            })
            .unwrap()
            .clone();
        s.decide_run(&run, crate::runs::Decision::Approve);
        let store = s.store.as_mut().unwrap();
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE context_read_grants SET expires_at=1 WHERE grant_id=?",
                    [new.id],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(
            intelligence::retrieve(store.connection(), bot, "garden", 4096)
                .unwrap()
                .0
                .is_empty()
        );
        assert!(matches!(
            store.execute_run().unwrap(),
            crate::runs::Execution::Changed
        ));
        assert_eq!(
            crate::runs::find(store.connection(), run.id)
                .unwrap()
                .unwrap()
                .status,
            crate::runs::Status::Cancelled
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = s.store.as_mut().unwrap();
        assert!(
            intelligence::retrieve(store.connection(), bot, "garden", 4096)
                .unwrap()
                .0
                .is_empty()
        );
        let expired = intelligence::memory_grants(store.connection(), Owner::User)
            .unwrap()
            .remove(0);
        assert_eq!(expired.memory, id);
        store
            .intelligence_write(|tx| intelligence::revoke_exact_memory_grant(tx, &expired))
            .unwrap();
        assert!(
            intelligence::memory_grants(store.connection(), Owner::User)
                .unwrap()
                .is_empty()
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn memory_grant_inventory_and_stale_revoke_never_target_new_grant() {
        let path = std::env::temp_dir().join(format!(
            "tara-memory-grant-inventory-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let store = s.store.as_mut().unwrap();
        let memory = store
            .intelligence_write(|tx| {
                let id = intelligence::create(
                    tx,
                    Owner::User,
                    "Synthetic preference",
                    "Synthetic context",
                    None,
                )?;
                let m = intelligence::get(tx, id)?;
                intelligence::set_share(tx, id, m.revision, bot, true)?;
                Ok(m)
            })
            .unwrap();
        let old = intelligence::memory_grants(store.connection(), Owner::User)
            .unwrap()
            .remove(0);
        assert_eq!(old.memory, memory.id);
        assert!(
            intelligence::memory_grants(store.connection(), Owner::Agent(bot))
                .unwrap()
                .is_empty()
        );
        store
            .intelligence_write(|tx| intelligence::revoke_exact_memory_grant(tx, &old))
            .unwrap();
        assert!(
            intelligence::memory_grants(store.connection(), Owner::User)
                .unwrap()
                .is_empty()
        );
        store
            .intelligence_write(|tx| {
                intelligence::set_share(tx, memory.id, memory.revision, bot, true)
            })
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| intelligence::revoke_exact_memory_grant(tx, &old))
                .is_err()
        );
        let fresh = intelligence::memory_grants(store.connection(), Owner::User)
            .unwrap()
            .remove(0);
        assert_ne!(old.id, fresh.id);
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = s.store.as_mut().unwrap();
        assert_eq!(
            intelligence::memory_grants(store.connection(), Owner::User).unwrap(),
            vec![fresh.clone()]
        );
        store
            .intelligence_write(|tx| intelligence::revoke_exact_memory_grant(tx, &fresh))
            .unwrap();
        assert!(
            intelligence::memory_grants(store.connection(), Owner::User)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            intelligence::get(store.connection(), memory.id).unwrap(),
            memory
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
