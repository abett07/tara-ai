//! Reviewed revocation of exactly the selected agent's current shared work.
//! No global pause, new execution authority, future-policy stop or remote-stop claim.
use crate::runs;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_agent_stop_reviews(bot_id INTEGER PRIMARY KEY,chat_id INTEGER NOT NULL,nonce TEXT NOT NULL UNIQUE,record TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS local_agent_stop_receipts(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,nonce TEXT NOT NULL UNIQUE,record TEXT NOT NULL);
 CREATE TRIGGER IF NOT EXISTS agent_stop_receipt_no_update BEFORE UPDATE ON local_agent_stop_receipts BEGIN SELECT RAISE(ABORT,'immutable agent stop'); END;
 CREATE TRIGGER IF NOT EXISTS agent_stop_receipt_no_delete BEFORE DELETE ON local_agent_stop_receipts BEGIN SELECT RAISE(ABORT,'immutable agent stop'); END;
 CREATE TRIGGER IF NOT EXISTS agent_stop_receipt_no_replace BEFORE INSERT ON local_agent_stop_receipts WHEN EXISTS(SELECT 1 FROM local_agent_stop_receipts WHERE nonce=NEW.nonce OR id=NEW.id) BEGIN SELECT RAISE(ABORT,'immutable agent stop'); END;")
}
pub fn ready(c: &Connection) -> rusqlite::Result<bool> {
    c.query_row("SELECT count(*)=5 FROM sqlite_master WHERE name IN('local_agent_stop_reviews','local_agent_stop_receipts','agent_stop_receipt_no_update','agent_stop_receipt_no_delete','agent_stop_receipt_no_replace')",[],|r|r.get(0))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub id: i64,
    pub chat: i64,
    pub operation: String,
    pub before: String,
    pub after: String,
    digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub owner: i64,
    pub chat: i64,
    pub nonce: String,
    pub issued: u64,
    pub expires: u64,
    pub targets: Vec<Target>,
    pub stream: Option<String>,
    pause_revision: i64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub review: Review,
    pub confirmed: u64,
}
#[derive(Default)]
pub struct Panel {
    pub owner: Option<i64>,
    pub chat: Option<i64>,
    pub review: Option<Review>,
    pub history: Vec<Receipt>,
    pub notice: Option<String>,
}
impl Panel {
    /// A review is only visible/confirmable in its exact owner+chat scope
    /// and only inside its issued..expires window; anything else is stale.
    pub fn visible_review(&self, owner: i64, chat: i64, now: u64) -> Option<&Review> {
        self.review
            .as_ref()
            .filter(|r| r.owner == owner && r.chat == chat && r.issued <= now && now < r.expires)
    }
}
fn scope(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<bool> {
    Ok(owner>=0&&chat>0&&c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=? AND chats.bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations a WHERE a.chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?)
}
fn targets(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Target>> {
    let mut q=c.prepare("SELECT r.id,r.chat_id,r.operation,r.status,r.payload,r.context,r.claim,r.lease_until,a.snapshot_digest,(SELECT status FROM backend_worker_leases w WHERE w.run_id=r.id),r.target FROM agent_runs r LEFT JOIN agent_run_approvals a ON a.run_id=r.id WHERE r.bot_id=? AND r.status IN('awaiting','approved','running') ORDER BY r.id LIMIT 129")?;
    let rows = q
        .query_map([owner], |r| {
            let id: i64 = r.get(0)?;
            let chat: i64 = r.get(1)?;
            let op: String = r.get(2)?;
            let status: String = r.get(3)?;
            let metadata = (
                id,
                owner,
                chat,
                &op,
                &status,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<u64>>(7)?,
                r.get::<_, Option<Vec<u8>>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, String>(10)?,
            );
            let digest =
                crate::library::digest(&serde_json::to_vec(&metadata).map_err(|_| invalid())?);
            let after = match status.as_str() {
                "awaiting" => "cancelled",
                "approved" => "revoked",
                "running" => "unknown",
                _ => return Err(invalid()),
            };
            Ok(Target {
                id,
                chat,
                operation: op,
                before: status,
                after: after.into(),
                digest,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 128 {
        return Err(invalid());
    }
    Ok(rows)
}
fn snapshot(
    c: &Connection,
    owner: i64,
    chat: i64,
    stream: Option<String>,
    now: u64,
) -> rusqlite::Result<Review> {
    if !scope(c, owner, chat)?
        || now == 0
        || now > 253402299700
        || stream.as_ref().is_some_and(|s| {
            s.len() != 64
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
    {
        return Err(invalid());
    }
    Ok(Review {
        owner,
        chat,
        nonce: String::new(),
        issued: now,
        expires: now + 300,
        targets: targets(c, owner)?,
        stream,
        pause_revision: crate::dispatch_pause::get(c)?.revision,
    })
}
pub fn prepare(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    stream: Option<String>,
    now: u64,
) -> rusqlite::Result<Review> {
    let mut r = snapshot(tx, owner, chat, stream, now)?;
    if r.targets.is_empty() && r.stream.is_none() {
        return Err(invalid());
    }
    r.nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    let raw = serde_json::to_string(&r).map_err(|_| invalid())?;
    tx.execute("INSERT INTO local_agent_stop_reviews VALUES(?,?,?,?) ON CONFLICT(bot_id) DO UPDATE SET chat_id=excluded.chat_id,nonce=excluded.nonce,record=excluded.record",params![owner,chat,r.nonce,raw])?;
    Ok(r)
}
pub fn load(
    c: &Connection,
    owner: i64,
    chat: i64,
    stream: Option<String>,
    now: u64,
) -> rusqlite::Result<Review> {
    let raw: String = c.query_row(
        "SELECT record FROM local_agent_stop_reviews WHERE bot_id=? AND chat_id=?",
        params![owner, chat],
        |r| r.get(0),
    )?;
    let r: Review = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if r.owner != owner
        || r.chat != chat
        || now < r.issued
        || now >= r.expires
        || r.expires.checked_sub(r.issued) != Some(300)
    {
        return Err(invalid());
    }
    let current = snapshot(c, owner, chat, stream, r.issued)?;
    if current.targets != r.targets
        || current.stream != r.stream
        || current.pause_revision != r.pause_revision
    {
        return Err(invalid());
    }
    Ok(r)
}
/// Discard deletes the persisted review so it cannot be resurrected after
/// restart. Foreign owner/nonce pairs delete nothing.
pub fn discard(tx: &Transaction<'_>, owner: i64, nonce: &str) -> rusqlite::Result<bool> {
    Ok(tx.execute(
        "DELETE FROM local_agent_stop_reviews WHERE bot_id=? AND nonce=?",
        params![owner, nonce],
    )? == 1)
}
pub fn confirm(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &Review,
    nonce: &str,
    stream: Option<String>,
    now: u64,
) -> rusqlite::Result<Receipt> {
    if nonce != r.nonce || load(tx, owner, chat, stream, now)? != *r {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT agent_stop_exact")?;
    let result = (|| {
        for t in &r.targets {
            if t.before == "running" {
                if !crate::backend_worker::request_cancel_in(tx, t.id, owner, now as i64)? {
                    return Err(invalid());
                }
            }
            if tx.execute("UPDATE agent_runs SET status=?,claim=NULL,lease_until=NULL,error=CASE WHEN status='running' THEN 'Agent stop requested; external outcome unknown; reconcile before new work.' ELSE error END WHERE id=? AND bot_id=? AND chat_id=? AND status=?",params![t.after,t.id,owner,t.chat,t.before])?!=1{return Err(invalid());}
            runs::event(tx, t.id, &t.after)?;
            crate::plans::terminal(tx, t.id, runs::Status::parse(&t.after)?)?;
        }
        let receipt = Receipt {
            review: r.clone(),
            confirmed: now,
        };
        tx.execute(
            "INSERT INTO local_agent_stop_receipts(bot_id,chat_id,nonce,record) VALUES(?,?,?,?)",
            params![
                owner,
                chat,
                nonce,
                serde_json::to_string(&receipt).map_err(|_| invalid())?
            ],
        )?;
        if tx.execute(
            "DELETE FROM local_agent_stop_reviews WHERE bot_id=? AND nonce=?",
            params![owner, nonce],
        )? != 1
        {
            return Err(invalid());
        }
        Ok(receipt)
    })();
    match result {
        Ok(r) => {
            tx.execute_batch("RELEASE agent_stop_exact")?;
            Ok(r)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO agent_stop_exact; RELEASE agent_stop_exact")?;
            Err(e)
        }
    }
}
pub fn history(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Receipt>> {
    let mut q = c.prepare(
        "SELECT record FROM local_agent_stop_receipts WHERE bot_id=? ORDER BY id DESC LIMIT 32",
    )?;
    q.query_map([owner], |r| {
        let raw: String = r.get(0)?;
        let v: Receipt = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if v.review.owner != owner {
            return Err(invalid());
        }
        Ok(v)
    })?
    .collect()
}
pub fn card(s: &crate::app::State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let mut out=col().key("agent-stop-card").role("group").label("Selected agent stop review").w_full().gap(6.).child(text("Selected agent · stop reviewed current work").font(k.ty.ui_medium).color(k.c.text_base)).child(text("Cancels this agent’s queued work and requests stop of its running work. Other agents, future schedules and connector grants are outside this finite review. Dispatched outcomes remain unknown.").font(k.ty.small).color(k.c.text_base).wrap_anywhere());
    out = out.child(
        Button::new("Review selected agent stop")
            .variant(ButtonVariant::Outline)
            .press_on_return(true)
            .on_press(|s: &mut crate::app::State, tx: &mut rune::Tx| {
                s.review_agent_stop();
                tx.focus_when_shown(
                    if s.agent_stop.review.is_some() {
                        "agent-stop-discard"
                    } else {
                        "agent-stop-review"
                    },
                    true,
                );
            })
            .build(k)
            .label("Review selected agent stop")
            .key("agent-stop-review")
            .h(crate::theme::TOUCH_TARGET),
    );
    if let Some(r) =
        s.agent_stop
            .visible_review(s.active_bot_id(), s.current().id, runs::unix_now())
    {
        let nonce = r.nonce.clone();
        let detail = r
            .targets
            .iter()
            .map(|t| {
                format!(
                    "Run #{} · chat #{} · {} · {} → {}",
                    t.id, t.chat, t.operation, t.before, t.after
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        out=out.child(text(format!("Agent #{} · exact current stream: {}\n{}\nReview expires at UTC {}. Unknown outcomes are never replayed.",r.owner,r.stream.is_some(),detail,r.expires)).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
   .child(Button::new("Confirm exact agent stop").variant(ButtonVariant::Submit).press_on_return(true).on_press(move|s:&mut crate::app::State,tx:&mut rune::Tx|{s.confirm_agent_stop(&nonce);if s.agent_stop.review.is_none(){tx.focus_when_shown("agent-stop-review",true);}}).build(k).label("Confirm exact agent stop").key("agent-stop-confirm").h(crate::theme::TOUCH_TARGET))
   .child(Button::new("Discard stop review").press_on_return(true).on_press(|s:&mut crate::app::State,tx:&mut rune::Tx|{s.discard_agent_stop();tx.focus_when_shown("agent-stop-review",true);}).build(k).label("Discard stop review").key("agent-stop-discard").h(crate::theme::TOUCH_TARGET));
    }
    if s.agent_stop.owner == Some(s.active_bot_id()) && s.agent_stop.chat == Some(s.current().id) {
        if let Some(n) = &s.agent_stop.notice {
            out = out.child(
                text(n)
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
            );
        }
    }
    for r in s
        .agent_stop
        .history
        .iter()
        .filter(|r| r.review.owner == s.active_bot_id())
    {
        out=out.child(text(format!("Reviewed agent #{} stop · {} exact run(s), current stream {} · UTC {} · receipt {}",r.review.owner,r.review.targets.len(),r.review.stream.is_some(),r.confirmed,r.review.nonce)).font(k.ty.small).color(k.c.text_base).wrap_anywhere());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution, Operation, Status},
        storage::Store,
    };
    struct Fixture {
        path: std::path::PathBuf,
        c: Connection,
        chats: Vec<i64>,
        now: u64,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
    fn fixture() -> Fixture {
        let path = std::env::temp_dir().join(format!(
            "tara-agent-stop-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut chats = vec![s.current().id];
        for name in ["Synthetic agent B", "Synthetic agent C"] {
            s.start_bot();
            s.bot_name.replace_text(name);
            s.create_bot();
            chats.push(s.current().id);
        }
        s.checkpoint();
        drop(s);
        let c = Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        Fixture {
            path,
            c,
            chats,
            now: runs::unix_now(),
        }
    }
    fn put(f: &mut Fixture, owner: i64, op: Operation, approved: bool) -> runs::Run {
        let tx = f.c.transaction().unwrap();
        let r = runs::insert_proposal(
            &tx,
            owner,
            f.chats[owner as usize],
            op,
            "Synthetic reviewed work",
            None,
        )
        .unwrap();
        tx.commit().unwrap();
        if approved {
            runs::decide(&mut f.c, owner, &r, Decision::Approve).unwrap();
        }
        runs::find(&f.c, r.id).unwrap().unwrap()
    }
    fn review(f: &mut Fixture, owner: i64) -> Review {
        let tx = f.c.transaction().unwrap();
        let r = prepare(&tx, owner, f.chats[owner as usize], None, f.now).unwrap();
        tx.commit().unwrap();
        r
    }
    fn apply(f: &mut Fixture, r: &Review, now: u64) -> rusqlite::Result<Receipt> {
        let tx = f.c.transaction().unwrap();
        let result = confirm(&tx, r.owner, r.chat, r, &r.nonce, None, now);
        tx.commit().unwrap();
        result
    }
    #[test]
    fn selected_agent_stop_preserves_other_queued_approved_running_and_unknown() {
        let mut f = fixture();
        let a = put(&mut f, 0, Operation::Reason, true);
        let b = put(&mut f, 1, Operation::Reason, true);
        let Execution::Reason { claim: claim_a, .. } =
            runs::execute_with_capacity(&mut f.c, f.now, true, 2).unwrap()
        else {
            panic!()
        };
        let Execution::Reason { claim: claim_b, .. } =
            runs::execute_with_capacity(&mut f.c, f.now, true, 2).unwrap()
        else {
            panic!()
        };
        let waiting = put(&mut f, 0, Operation::DraftNote, false);
        let approved = put(&mut f, 0, Operation::DraftNote, true);
        let other_waiting = put(&mut f, 1, Operation::DraftNote, false);
        let other_approved = put(&mut f, 1, Operation::DraftNote, true);
        let before_other = [b.id, other_waiting.id, other_approved.id]
            .map(|id| runs::find(&f.c, id).unwrap().unwrap());
        let pause = crate::dispatch_pause::get(&f.c).unwrap();
        let r = review(&mut f, 0);
        let now = f.now + 1;
        apply(&mut f, &r, now).unwrap();
        for (id, status) in [
            (a.id, Status::OutcomeUnknown),
            (waiting.id, Status::Cancelled),
            (approved.id, Status::Revoked),
        ] {
            assert_eq!(runs::find(&f.c, id).unwrap().unwrap().status, status);
        }
        for other in before_other {
            assert_eq!(runs::find(&f.c, other.id).unwrap().unwrap(), other);
        }
        assert_eq!(crate::dispatch_pause::get(&f.c).unwrap(), pause);
        assert!(
            !runs::finish_reason(&mut f.c, a.id, &claim_a, &Ok("late".into()), now, false).unwrap()
        );
        assert!(
            runs::finish_reason(
                &mut f.c,
                b.id,
                &claim_b,
                &Ok("Other agent exact result".into()),
                now,
                false
            )
            .unwrap()
        );
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, now + 1, true, 2).unwrap(),
            Execution::Changed
        ));
        assert_eq!(
            runs::find(&f.c, other_approved.id).unwrap().unwrap().status,
            Status::Approved
        );
        assert_eq!(
            runs::find(&f.c, a.id).unwrap().unwrap().status,
            Status::OutcomeUnknown
        );
        assert_eq!(history(&f.c, 0).unwrap().len(), 1);
        assert!(history(&f.c, 1).unwrap().is_empty());
    }
    #[test]
    fn missing_worker_ack_fails_atomically() {
        let mut f = fixture();
        let run = put(&mut f, 0, Operation::Reason, true);
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, f.now, true, 2).unwrap(),
            Execution::Reason { .. }
        ));
        let waiting = put(&mut f, 0, Operation::DraftNote, false);
        f.c.execute(
            "UPDATE backend_worker_leases SET last_at=? WHERE run_id=?",
            params![f.now + 10, run.id],
        )
        .unwrap();
        let r = review(&mut f, 0);
        let now = f.now + 1;
        assert!(apply(&mut f, &r, now).is_err());
        assert_eq!(
            runs::find(&f.c, run.id).unwrap().unwrap().status,
            Status::Running
        );
        assert_eq!(runs::find(&f.c, waiting.id).unwrap().unwrap(), waiting);
        assert!(history(&f.c, 0).unwrap().is_empty());
    }
    #[test]
    fn stale_foreign_expired_and_replayed_reviews_are_denied_after_restart() {
        let mut f = fixture();
        let run = put(&mut f, 0, Operation::DraftNote, false);
        let r = review(&mut f, 0);
        {
            let tx = f.c.transaction().unwrap();
            assert!(confirm(&tx, 1, f.chats[1], &r, &r.nonce, None, f.now + 1).is_err());
            assert!(confirm(&tx, 0, r.chat, &r, "wrong", None, f.now + 1).is_err());
        }
        let now = f.now + 300;
        assert!(apply(&mut f, &r, now).is_err());
        f.c.execute(
            "UPDATE agent_runs SET payload='Changed exact work' WHERE id=?",
            [run.id],
        )
        .unwrap();
        let now = f.now + 1;
        assert!(apply(&mut f, &r, now).is_err());
        let r = review(&mut f, 0);
        let reopened = Connection::open(&f.path).unwrap();
        assert_eq!(load(&reopened, 0, r.chat, None, f.now + 1).unwrap(), r);
        drop(reopened);
        let now = f.now + 1;
        apply(&mut f, &r, now).unwrap();
        assert!(apply(&mut f, &r, now).is_err());
        let reopened = Connection::open(&f.path).unwrap();
        assert_eq!(history(&reopened, 0).unwrap()[0].review, r);
    }
    #[test]
    fn new_own_work_invalidates_review_but_unrelated_work_does_not() {
        let mut f = fixture();
        put(&mut f, 0, Operation::DraftNote, false);
        let r = review(&mut f, 0);
        put(&mut f, 1, Operation::DraftNote, true);
        let now = f.now + 1;
        apply(&mut f, &r, now).unwrap();
        put(&mut f, 0, Operation::DraftNote, false);
        let r = review(&mut f, 0);
        put(&mut f, 0, Operation::DraftNote, false);
        assert!(apply(&mut f, &r, now).is_err());
    }
    #[test]
    fn receipt_failure_rolls_back_all_mutations_and_preserves_review() {
        let mut f = fixture();
        let run = put(&mut f, 0, Operation::DraftNote, true);
        let r = review(&mut f, 0);
        f.c.execute_batch("CREATE TRIGGER synthetic_stop_failure BEFORE INSERT ON local_agent_stop_receipts BEGIN SELECT RAISE(ABORT,'synthetic storage failure'); END;").unwrap();
        let now = f.now + 1;
        assert!(apply(&mut f, &r, now).is_err());
        assert_eq!(runs::find(&f.c, run.id).unwrap().unwrap(), run);
        assert_eq!(load(&f.c, 0, r.chat, None, now).unwrap(), r);
        assert!(history(&f.c, 0).unwrap().is_empty());
    }
    #[test]
    fn stream_generation_binding_and_pause_revision_prevent_stale_stop() {
        let mut f = fixture();
        let tx = f.c.transaction().unwrap();
        let r = prepare(&tx, 0, f.chats[0], Some("a".repeat(64)), f.now).unwrap();
        tx.commit().unwrap();
        {
            let tx = f.c.transaction().unwrap();
            assert!(
                confirm(
                    &tx,
                    0,
                    r.chat,
                    &r,
                    &r.nonce,
                    Some("b".repeat(64)),
                    f.now + 1
                )
                .is_err()
            );
            assert!(confirm(&tx, 0, r.chat, &r, &r.nonce, None, f.now + 1).is_err());
        }
        let tx = f.c.transaction().unwrap();
        let p = crate::dispatch_pause::get(&tx).unwrap();
        crate::dispatch_pause::set(&tx, p, true).unwrap();
        tx.commit().unwrap();
        assert!(load(&f.c, 0, r.chat, Some("a".repeat(64)), f.now + 1).is_err());
    }
    #[test]
    fn discard_deletes_persisted_review_and_foreign_discard_is_denied() {
        let mut f = fixture();
        put(&mut f, 0, Operation::DraftNote, false);
        let r = review(&mut f, 0);
        {
            let tx = f.c.transaction().unwrap();
            assert!(!discard(&tx, 1, &r.nonce).unwrap());
            assert!(!discard(&tx, 0, "wrong-nonce").unwrap());
            tx.commit().unwrap();
        }
        assert_eq!(load(&f.c, 0, r.chat, None, f.now + 1).unwrap(), r);
        {
            let tx = f.c.transaction().unwrap();
            assert!(discard(&tx, 0, &r.nonce).unwrap());
            tx.commit().unwrap();
        }
        let reopened = Connection::open(&f.path).unwrap();
        assert!(load(&reopened, 0, r.chat, None, f.now + 1).is_err());
        assert!(history(&reopened, 0).unwrap().is_empty());
    }
    #[test]
    fn visible_review_hides_expired_and_foreign_scope() {
        let mut f = fixture();
        put(&mut f, 0, Operation::DraftNote, false);
        let r = review(&mut f, 0);
        let panel = Panel {
            owner: Some(0),
            chat: Some(r.chat),
            review: Some(r.clone()),
            ..Default::default()
        };
        assert_eq!(panel.visible_review(0, r.chat, f.now), Some(&r));
        assert!(panel.visible_review(1, r.chat, f.now).is_none());
        assert!(panel.visible_review(0, f.chats[1], f.now).is_none());
        assert!(panel.visible_review(0, r.chat, r.expires).is_none());
        assert!(panel.visible_review(0, r.chat, r.issued - 1).is_none());
    }
    #[test]
    fn additive_ready_guard_upgrades_existing_complete_schema_without_data_loss() {
        let mut f = fixture();
        let r = put(&mut f, 0, Operation::DraftNote, false);
        f.c.execute_batch("DROP TRIGGER agent_stop_receipt_no_update;DROP TRIGGER agent_stop_receipt_no_delete;DROP TRIGGER agent_stop_receipt_no_replace;DROP TABLE local_agent_stop_reviews;DROP TABLE local_agent_stop_receipts;").unwrap();
        assert!(!ready(&f.c).unwrap());
        let s = State::from_store(Store::open(&f.path).unwrap()).unwrap();
        assert!(ready(s.store.as_ref().unwrap().connection()).unwrap());
        assert_eq!(runs::find(&f.c, r.id).unwrap().unwrap(), r);
    }
}
