//! Durable SR-238 restrictions and one-use exact policy/approval bindings.
//!
//! `migrate` is additive; `ready` MUST participate in shared workspace readiness.
//! `preview`/`apply_reviewed` are foreground user review, never agent commands.
//! Policy replacement (including removing denials) invalidates ALL queued
//! registered tools of that agent atomically with immutable history. It cannot
//! revive a run. The conservative whole-agent invalidation is review-visible.
//! Errors mean deny; do not use `unwrap_or(default)` on policy or claim loads.
//! The caller must serialize with the workspace revision and use the same write
//! transaction for approval + binding and claim consumption + state transition.
//! Consuming a binding is not a claim token or dispatch authorization. Never
//! commit consumption separately from the existing durable claim transition.
//!
//! UI/migration/shared dispatch wiring is intentionally reserved for the lead.
//! Receipt expiry uses local wall time (300 seconds); UI review uses Instant.
//! History is bounded to 256 revisions per agent, 64 rules, 1024 queued runs per
//! review. Capacity/corruption denies changes and dispatch; no history pruning.
//! This is local SQLite integrity, not protection against a malicious DB owner.

use crate::{
    custom_safety_rules::{Policy, Resource, Restriction, Rule, invalid, scope},
    runs::{self, Operation, Run, Status},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const MAX_REVISIONS: usize = 256;
const MAX_QUEUE: usize = 1024;
const MAX_RECORD: usize = 262144;
const TTL: u64 = 300;

pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS custom_safety_rule_revisions(
         bot INTEGER NOT NULL CHECK(bot>=0), revision INTEGER NOT NULL CHECK(revision>0),
         body TEXT NOT NULL CHECK(length(CAST(body AS BLOB))<=262144),
         digest TEXT NOT NULL CHECK(length(digest)=64), nonce TEXT NOT NULL UNIQUE,
         PRIMARY KEY(bot,revision));
         CREATE TABLE IF NOT EXISTS custom_safety_approval_bindings(
         run_id INTEGER PRIMARY KEY, bot INTEGER NOT NULL, chat INTEGER NOT NULL,
         revision INTEGER NOT NULL CHECK(revision>=0), policy_digest TEXT NOT NULL,
         pause_revision INTEGER NOT NULL CHECK(pause_revision>0),
         run_digest BLOB NOT NULL CHECK(length(run_digest)=32),
         issued INTEGER NOT NULL CHECK(issued>0), expires INTEGER NOT NULL,
         consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN(0,1)),
         CHECK(expires>issued AND expires-issued=300));",
    )?;
    for (name, table, event, condition) in [
        (
            "custom_safety_revisions_no_update",
            "custom_safety_rule_revisions",
            "UPDATE",
            "",
        ),
        (
            "custom_safety_revisions_no_delete",
            "custom_safety_rule_revisions",
            "DELETE",
            "",
        ),
        (
            "custom_safety_revisions_no_replace",
            "custom_safety_rule_revisions",
            "INSERT",
            "WHEN EXISTS(SELECT 1 FROM custom_safety_rule_revisions WHERE (bot=NEW.bot AND revision=NEW.revision) OR nonce=NEW.nonce)",
        ),
        (
            "custom_safety_bindings_no_delete",
            "custom_safety_approval_bindings",
            "DELETE",
            "",
        ),
        (
            "custom_safety_bindings_no_replace",
            "custom_safety_approval_bindings",
            "INSERT",
            "WHEN EXISTS(SELECT 1 FROM custom_safety_approval_bindings WHERE run_id=NEW.run_id)",
        ),
        (
            "custom_safety_bindings_only_consume",
            "custom_safety_approval_bindings",
            "UPDATE",
            "WHEN NOT(OLD.consumed=0 AND NEW.consumed=1 AND NEW.run_id=OLD.run_id AND NEW.bot=OLD.bot AND NEW.chat=OLD.chat AND NEW.revision=OLD.revision AND NEW.policy_digest=OLD.policy_digest AND NEW.pause_revision=OLD.pause_revision AND NEW.run_digest=OLD.run_digest AND NEW.issued=OLD.issued AND NEW.expires=OLD.expires)",
        ),
    ] {
        tx.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS {name} BEFORE {event} ON {table} {condition} BEGIN SELECT RAISE(ABORT,'immutable custom safety evidence'); END;"))?;
    }
    Ok(())
}

/// Missing tables/triggers cannot silently become an empty permissive policy.
pub fn ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.prepare("SELECT bot,revision,body,digest,nonce FROM custom_safety_rule_revisions LIMIT 0").is_ok()
        && c.prepare("SELECT run_id,bot,chat,revision,policy_digest,pause_revision,run_digest,issued,expires,consumed FROM custom_safety_approval_bindings LIMIT 0").is_ok()
        && c.query_row("SELECT count(*)=6 FROM sqlite_master WHERE type='trigger' AND name IN ('custom_safety_revisions_no_update','custom_safety_revisions_no_delete','custom_safety_revisions_no_replace','custom_safety_bindings_no_delete','custom_safety_bindings_no_replace','custom_safety_bindings_only_consume')",[],|r|r.get::<_,bool>(0))?)
}
fn digest(raw: &[u8]) -> String {
    crate::library::digest(raw)
}
fn encode<T: Serialize>(value: &T) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|_| invalid())
}
fn is_digest(raw: &str) -> bool {
    raw.len() == 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn is_nonce(raw: &str) -> bool {
    raw.len() == 32
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueEntry {
    pub run: i64,
    pub chat: i64,
    pub operation: String,
    pub status: String,
    pub digest: String,
}
fn queue(c: &Connection, bot: i64) -> rusqlite::Result<Vec<QueueEntry>> {
    let mut q=c.prepare("SELECT id FROM agent_runs WHERE bot_id=? AND operation IN ('read_library','open_website','fetch_website','open_app','mcp_list','mcp_call','delegate') AND status IN ('awaiting','approved') ORDER BY id LIMIT 1025")?;
    let ids = q
        .query_map([bot], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > MAX_QUEUE {
        return Err(invalid());
    }
    ids.into_iter()
        .map(|id| {
            let r = runs::find(c, id)?.ok_or_else(invalid)?;
            if r.bot != bot
                || !r.operation.is_tool()
                || !matches!(r.status, Status::AwaitingApproval | Status::Approved)
            {
                return Err(invalid());
            }
            Ok(QueueEntry {
                run: id,
                chat: r.chat,
                operation: r.operation.key().into(),
                status: r.status.key().into(),
                digest: digest(runs::approval_digest(&r).as_ref()),
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub policy: Policy,
    pub previous_digest: String,
    pub chat: i64,
    pub nonce: String,
    pub recorded: u64,
    pub pause_revision: i64,
    pub invalidated: Vec<QueueEntry>,
}

pub fn history(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Revision>> {
    if bot < 0 || !ready(c)? {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT revision,substr(body,1,262145),digest,nonce FROM custom_safety_rule_revisions WHERE bot=? ORDER BY revision LIMIT 257")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > MAX_REVISIONS {
        return Err(invalid());
    }
    let mut previous = String::new();
    let mut out = Vec::new();
    for (index, (revision, body, hash, nonce)) in rows.into_iter().enumerate() {
        if body.len() > MAX_RECORD || !is_digest(&hash) || digest(body.as_bytes()) != hash {
            return Err(invalid());
        }
        let r: Revision = serde_json::from_str(&body).map_err(|_| invalid())?;
        r.policy.validate()?;
        if revision != index as i64 + 1
            || r.policy.bot != bot
            || r.policy.revision != revision
            || r.previous_digest != previous
            || r.chat < 0
            || !is_nonce(&nonce)
            || r.nonce != nonce
            || r.recorded == 0
            || r.pause_revision <= 0
            || r.invalidated.len() > MAX_QUEUE
            || r.invalidated.windows(2).any(|w| w[0].run >= w[1].run)
            || encode(&r)? != body
        {
            return Err(invalid());
        }
        for e in &r.invalidated {
            if e.run <= 0
                || e.chat < 0
                || !is_digest(&e.digest)
                || !Operation::parse(&e.operation)?.is_tool()
                || !matches!(e.status.as_str(), "awaiting" | "approved")
            {
                return Err(invalid());
            }
        }
        previous = hash;
        out.push(r);
    }
    Ok(out)
}
pub fn policy(c: &Connection, bot: i64) -> rusqlite::Result<Policy> {
    Ok(history(c, bot)?
        .last()
        .map(|r| r.policy.clone())
        .unwrap_or(Policy {
            bot,
            revision: 0,
            rules: vec![],
        }))
}

/// Additional rule evaluation only. Mandatory gates remain separate AND terms.
pub fn check(
    c: &Connection,
    bot: i64,
    chat: i64,
    op: Operation,
    raw: &str,
) -> rusqlite::Result<Restriction> {
    crate::custom_safety_rules::evaluate(c, &policy(c, bot)?, bot, chat, op, raw)
}

/// Opaque, expiring exact-input review. Getters expose the complete review data;
/// callers cannot mutate the reviewed candidate, scope, pause or queue snapshot.
pub struct Review {
    expected: Policy,
    candidate: Policy,
    chat: i64,
    nonce: String,
    pause_revision: i64,
    queue: Vec<QueueEntry>,
    until: Instant,
}
impl Review {
    pub fn expected(&self) -> &Policy {
        &self.expected
    }
    pub fn candidate(&self) -> &Policy {
        &self.candidate
    }
    pub fn chat(&self) -> i64 {
        self.chat
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    pub fn pause_revision(&self) -> i64 {
        self.pause_revision
    }
    pub fn invalidated(&self) -> &[QueueEntry] {
        &self.queue
    }
    pub fn expired(&self) -> bool {
        Instant::now() >= self.until
    }
}
fn owned_selectors(c: &Connection, p: &Policy) -> rusqlite::Result<()> {
    for r in &p.rules {
        let owned = match &r.resource {
            Resource::Library { id } => c.query_row("SELECT EXISTS(SELECT 1 FROM local_library WHERE id=? AND bot_id=? AND kind='text')",params![id,p.bot],|r|r.get::<_,bool>(0))?,
            Resource::Recipient { bot,chat } => *bot!=p.bot && scope(c,*bot,*chat)?,
            _ => true,
        };
        if !owned {
            return Err(invalid());
        }
    }
    Ok(())
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: &Policy,
    rules: Vec<Rule>,
) -> rusqlite::Result<Review> {
    if !scope(c, bot, chat)?
        || expected.bot != bot
        || policy(c, bot)? != *expected
        || expected.revision >= MAX_REVISIONS as i64
        || expected.rules == rules
    {
        return Err(invalid());
    }
    let candidate = Policy {
        bot,
        revision: expected.revision.checked_add(1).ok_or_else(invalid)?,
        rules,
    };
    candidate.validate()?;
    owned_selectors(c, &candidate)?;
    Ok(Review {
        expected: expected.clone(),
        candidate,
        chat,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        pause_revision: crate::dispatch_pause::get(c)?.revision,
        queue: queue(c, bot)?,
        until: Instant::now() + Duration::from_secs(TTL),
    })
}

pub fn apply_reviewed(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &Review,
    nonce: &str,
) -> rusqlite::Result<Revision> {
    if r.expired()
        || r.candidate.bot != bot
        || r.expected.bot != bot
        || r.chat != chat
        || r.nonce != nonce
        || !is_nonce(nonce)
        || !scope(tx, bot, chat)?
        || policy(tx, bot)? != r.expected
        || crate::dispatch_pause::get(tx)?.revision != r.pause_revision
        || queue(tx, bot)? != r.queue
    {
        return Err(invalid());
    }
    r.candidate.validate()?;
    owned_selectors(tx, &r.candidate)?;
    let h = history(tx, bot)?;
    let previous_digest = h
        .last()
        .map(|r| encode(r).map(|s| digest(s.as_bytes())))
        .transpose()?
        .unwrap_or_default();
    let receipt = Revision {
        policy: r.candidate.clone(),
        previous_digest,
        chat,
        nonce: nonce.into(),
        recorded: runs::unix_now(),
        pause_revision: r.pause_revision,
        invalidated: r.queue.clone(),
    };
    let body = encode(&receipt)?;
    if body.len() > MAX_RECORD || h.len() >= MAX_REVISIONS || receipt.recorded == 0 {
        return Err(invalid());
    }
    // Savepoint protects even callers that catch our error and commit their tx.
    tx.execute_batch("SAVEPOINT custom_safety_apply")?;
    let result = (|| {
        tx.execute(
            "INSERT INTO custom_safety_rule_revisions VALUES(?,?,?,?,?)",
            params![
                bot,
                receipt.policy.revision,
                body,
                digest(body.as_bytes()),
                nonce
            ],
        )?;
        for e in &r.queue {
            let next = if e.status == "approved" {
                Status::Revoked
            } else {
                Status::Cancelled
            };
            if tx.execute("UPDATE agent_runs SET status=?,error='Custom safety rule revision changed; fresh proposal and approval required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),e.run,bot,e.status])?!=1 { return Err(invalid()); }
            runs::event(tx, e.run, next.key())?;
            crate::plans::terminal(tx, e.run, next)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            tx.execute_batch("RELEASE custom_safety_apply")?;
            Ok(receipt)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO custom_safety_apply; RELEASE custom_safety_apply")?;
            Err(e)
        }
    }
}

fn exact_approved(
    tx: &Transaction<'_>,
    snapshot: &Run,
    at: u64,
) -> rusqlite::Result<(Policy, i64)> {
    let current = runs::find(tx, snapshot.id)?.ok_or_else(invalid)?;
    let p = policy(tx, current.bot)?;
    let pause = crate::dispatch_pause::get(tx)?;
    if at == 0
        || at > i64::MAX as u64
        || current != *snapshot
        || current.status != Status::Approved
        || pause.paused
        || !runs::approval_matches(tx, &current)?
        || check(
            tx,
            current.bot,
            current.chat,
            current.operation,
            &current.payload,
        )? != Restriction::NoAdditionalDenial
        || !crate::connector_policy::permits_payload(
            tx,
            current.bot,
            current.operation,
            &current.payload,
        )?
        || !crate::security_preflight::permits(tx, &current, at)?
    {
        return Err(invalid());
    }
    Ok((p, pause.revision))
}

/// Call only after trusted human approval insertion and Approved state update,
/// before committing that SAME transaction. Never bind legacy approvals later.
pub fn bind_approval(tx: &Transaction<'_>, snapshot: &Run, at: u64) -> rusqlite::Result<()> {
    let (p, pause) = exact_approved(tx, snapshot, at)?;
    let expires = at
        .checked_add(TTL)
        .filter(|v| *v <= i64::MAX as u64)
        .ok_or_else(invalid)?;
    tx.execute("INSERT INTO custom_safety_approval_bindings(run_id,bot,chat,revision,policy_digest,pause_revision,run_digest,issued,expires) VALUES(?,?,?,?,?,?,?,?,?)",params![snapshot.id,snapshot.bot,snapshot.chat,p.revision,digest(encode(&p)?.as_bytes()),pause,runs::approval_digest(snapshot).as_ref(),at,expires])?;
    Ok(())
}

/// One-use fence, before cached/local/external effects, in the existing claim
/// transaction. Missing, corrupt, expired, future, used or stale bindings deny.
/// Caller must retain every other shared eligibility/claim check and terminalize
/// a rejected queued run; no automatic renewal, retry, or binding backfill.
pub fn consume_for_claim(tx: &Transaction<'_>, snapshot: &Run, at: u64) -> rusqlite::Result<()> {
    let (p, pause) = exact_approved(tx, snapshot, at)?;
    let row=tx.query_row("SELECT bot,chat,revision,policy_digest,pause_revision,run_digest,issued,expires,consumed FROM custom_safety_approval_bindings WHERE run_id=?",[snapshot.id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?,r.get::<_,Vec<u8>>(5)?,r.get::<_,i64>(6)?,r.get::<_,i64>(7)?,r.get::<_,i64>(8)?))).optional()?.ok_or_else(invalid)?;
    let (bot, chat, rev, hash, pause_rev, run_hash, issued, expires, used) = row;
    if bot != snapshot.bot
        || chat != snapshot.chat
        || rev != p.revision
        || hash != digest(encode(&p)?.as_bytes())
        || pause_rev != pause
        || run_hash.as_slice() != runs::approval_digest(snapshot).as_ref()
        || issued <= 0
        || issued > at as i64
        || issued.checked_add(TTL as i64) != Some(expires)
        || expires <= at as i64
        || used != 0
    {
        return Err(invalid());
    }
    if tx.execute(
        "UPDATE custom_safety_approval_bindings SET consumed=1 WHERE run_id=? AND consumed=0",
        [snapshot.id],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        custom_safety_rules::{Action, Effect},
        storage::Store,
    };
    fn fixture() -> (std::path::PathBuf, State, i64, i64) {
        let path = std::env::temp_dir().join(format!(
            "tara-custom-safety-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(migrate)
            .unwrap();
        (path, s, bot, chat)
    }
    fn rule(id: u32) -> Rule {
        Rule {
            id,
            action: Action::OpenApp,
            effect: Effect::Deny,
            resource: Resource::Launcher {
                launcher: crate::custom_safety_rules::Launcher::Calculator,
            },
        }
    }
    fn proposal(st: &mut Store, bot: i64, chat: i64) -> Run {
        st.intelligence_write(|tx| {
            runs::insert_proposal(tx, bot, chat, Operation::OpenApp, "files", None)
        })
        .unwrap()
    }
    // Exercise the integration hook at the exact approval boundary without
    // editing shared runs code. No dispatch or OS effects occur in these tests.
    fn approved(st: &mut Store, r: &Run) -> Run {
        st.intelligence_write(|tx| {
            tx.execute(
                "INSERT INTO agent_run_approvals(run_id,snapshot_digest) VALUES(?,?)",
                params![r.id, runs::approval_digest(r).as_ref()],
            )?;
            tx.execute("UPDATE agent_runs SET status='approved' WHERE id=?", [r.id])?;
            let current = runs::find(tx, r.id)?.ok_or_else(invalid)?;
            bind_approval(tx, &current, 1000)?;
            Ok(current)
        })
        .unwrap()
    }
    #[test]
    fn exact_review_replay_removal_queue_invalidation_and_reopen() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let a = proposal(st, bot, chat);
        let b = proposal(st, bot, chat);
        let b = approved(st, &b);
        let p = policy(st.connection(), bot).unwrap();
        let r = preview(st.connection(), bot, chat, &p, vec![rule(1)]).unwrap();
        assert_eq!(r.invalidated().len(), 2);
        assert!(
            st.intelligence_write(|tx| apply_reviewed(tx, bot + 1, chat, &r, r.nonce()))
                .is_err()
        );
        assert!(
            st.intelligence_write(|tx| apply_reviewed(tx, bot, chat + 1, &r, r.nonce()))
                .is_err()
        );
        assert!(
            st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &r, "wrong"))
                .is_err()
        );
        st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &r, r.nonce()))
            .unwrap();
        assert!(
            st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &r, r.nonce()))
                .is_err()
        );
        assert_eq!(
            runs::find(st.connection(), a.id).unwrap().unwrap().status,
            Status::Cancelled
        );
        assert_eq!(
            runs::find(st.connection(), b.id).unwrap().unwrap().status,
            Status::Revoked
        );
        let p = policy(st.connection(), bot).unwrap();
        assert!(matches!(
            check(st.connection(), bot, chat, Operation::OpenApp, "calculator").unwrap(),
            Restriction::Denied { .. }
        ));
        let remove = preview(st.connection(), bot, chat, &p, vec![]).unwrap();
        st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &remove, remove.nonce()))
            .unwrap();
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &b, 1001))
                .is_err()
        );
        assert_eq!(
            runs::find(st.connection(), b.id).unwrap().unwrap().status,
            Status::Revoked
        );
        let h = history(st.connection(), bot).unwrap();
        drop(s);
        let st = Store::open(&path).unwrap();
        assert_eq!(history(st.connection(), bot).unwrap(), h);
        assert_eq!(policy(st.connection(), bot).unwrap().revision, 2);
        drop(st);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn claims_bind_exact_approval_pause_revision_expiry_and_one_use() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let a = proposal(st, bot, chat);
        assert!(
            st.intelligence_write(|tx| bind_approval(tx, &a, 1000))
                .is_err()
        );
        let a = approved(st, &a);
        assert!(
            st.intelligence_write(|tx| bind_approval(tx, &a, 1001))
                .is_err()
        );
        let mut changed = a.clone();
        changed.payload = "calculator".into();
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &changed, 1001))
                .is_err()
        );
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &a, 999))
                .is_err()
        );
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &a, 1300))
                .is_err()
        );
        st.intelligence_write(|tx| consume_for_claim(tx, &a, 1001))
            .unwrap();
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &a, 1001))
                .is_err()
        );
        let b = proposal(st, bot, chat);
        let b = approved(st, &b);
        st.intelligence_write(|tx| {
            let p = crate::dispatch_pause::get(tx)?;
            crate::dispatch_pause::set(tx, p, true)?;
            assert!(consume_for_claim(tx, &b, 1001).is_err());
            let p = crate::dispatch_pause::get(tx)?;
            crate::dispatch_pause::set(tx, p, false)
        })
        .unwrap();
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &b, 1001))
                .is_err()
        );
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn atomic_policy_receipt_queue_failure_expired_review_and_corruption() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let a = proposal(st, bot, chat);
        let p = policy(st.connection(), bot).unwrap();
        let mut expired = preview(st.connection(), bot, chat, &p, vec![rule(1)]).unwrap();
        expired.until = Instant::now() - Duration::from_secs(1);
        assert!(
            st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &expired, expired.nonce()))
                .is_err()
        );
        let r = preview(st.connection(), bot, chat, &p, vec![rule(1)]).unwrap();
        st.connection().execute_batch("CREATE TRIGGER custom_safety_fixture_failure BEFORE UPDATE ON agent_runs BEGIN SELECT RAISE(ABORT,'fixture queue failure'); END;").unwrap();
        st.intelligence_write(|tx| {
            assert!(apply_reviewed(tx, bot, chat, &r, r.nonce()).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(policy(st.connection(), bot).unwrap(), p);
        assert!(history(st.connection(), bot).unwrap().is_empty());
        assert_eq!(
            runs::find(st.connection(), a.id).unwrap().unwrap().status,
            Status::AwaitingApproval
        );
        st.connection()
            .execute_batch("DROP TRIGGER custom_safety_fixture_failure")
            .unwrap();
        st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &r, r.nonce()))
            .unwrap();
        assert!(
            st.connection()
                .execute("DELETE FROM custom_safety_rule_revisions", [])
                .is_err()
        );
        st.connection().execute_batch("DROP TRIGGER custom_safety_revisions_no_update; UPDATE custom_safety_rule_revisions SET digest=printf('%064d',0)").unwrap();
        assert!(policy(st.connection(), bot).is_err());
        assert!(check(st.connection(), bot, chat, Operation::OpenApp, "files").is_err());
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn changed_queue_policy_and_ownership_cannot_expand_authority() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let p = policy(st.connection(), bot).unwrap();
        let r = preview(st.connection(), bot, chat, &p, vec![rule(1)]).unwrap();
        let a = proposal(st, bot, chat);
        assert!(
            st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &r, r.nonce()))
                .is_err()
        );
        // No additional denial is not enough: absent human approval/binding denies.
        assert_eq!(
            check(st.connection(), bot, chat, Operation::OpenApp, "files").unwrap(),
            Restriction::NoAdditionalDenial
        );
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &a, 1000))
                .is_err()
        );
        let bad = Rule {
            id: 1,
            action: Action::ReadLibrary,
            effect: Effect::Deny,
            resource: Resource::Library { id: i64::MAX },
        };
        assert!(preview(st.connection(), bot, chat, &p, vec![bad]).is_err());
        let a = approved(st, &a);
        let r = preview(st.connection(), bot, chat, &p, vec![rule(1)]).unwrap();
        st.intelligence_write(|tx| apply_reviewed(tx, bot, chat, &r, r.nonce()))
            .unwrap();
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &a, 1001))
                .is_err()
        );
        // Corrupt revision inventory remains denied even after readiness is restored.
        st.connection().execute_batch("DROP TRIGGER custom_safety_revisions_no_update; UPDATE custom_safety_rule_revisions SET body='{}'").unwrap();
        st.intelligence_write(migrate).unwrap();
        assert!(ready(st.connection()).unwrap());
        assert!(policy(st.connection(), bot).is_err());
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn claim_rechecks_revision_even_if_queue_invalidation_was_bypassed() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let a = proposal(st, bot, chat);
        let a = approved(st, &a);
        // Inject a syntactically valid policy revision without the normal queue
        // invalidation to isolate the independent exact-revision claim fence.
        let receipt = Revision {
            policy: Policy {
                bot,
                revision: 1,
                rules: vec![rule(1)],
            },
            previous_digest: String::new(),
            chat,
            nonce: crate::native_session_auth::nonce().unwrap(),
            recorded: 1001,
            pause_revision: crate::dispatch_pause::get(st.connection())
                .unwrap()
                .revision,
            invalidated: vec![],
        };
        let body = encode(&receipt).unwrap();
        st.intelligence_write(|tx| {
            tx.execute(
                "INSERT INTO custom_safety_rule_revisions VALUES(?,?,?,?,?)",
                params![bot, 1, body, digest(body.as_bytes()), receipt.nonce],
            )?;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            runs::find(st.connection(), a.id).unwrap().unwrap().status,
            Status::Approved
        );
        // Files has no matching DENY, but the old policy revision is still stale.
        assert_eq!(
            check(st.connection(), bot, chat, Operation::OpenApp, "files").unwrap(),
            Restriction::NoAdditionalDenial
        );
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &a, 1001))
                .is_err()
        );
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn missing_binding_existing_restrictions_preflight_and_claim_rollback_deny() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let a = proposal(st, bot, chat);
        // Legacy approval deliberately has no custom binding. Never backfill it.
        st.intelligence_write(|tx| {
            tx.execute(
                "INSERT INTO agent_run_approvals(run_id,snapshot_digest) VALUES(?,?)",
                params![a.id, runs::approval_digest(&a).as_ref()],
            )?;
            tx.execute("UPDATE agent_runs SET status='approved' WHERE id=?", [a.id])?;
            Ok(())
        })
        .unwrap();
        let a = runs::find(st.connection(), a.id).unwrap().unwrap();
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &a, 1001))
                .is_err()
        );
        let b = proposal(st, bot, chat);
        let b = approved(st, &b);
        let aborted: rusqlite::Result<()> = st.intelligence_write(|tx| {
            consume_for_claim(tx, &b, 1001)?;
            Err(invalid())
        });
        assert!(aborted.is_err());
        // The rolled-back claim did not consume authority; the next transaction
        // may make its first actual claim. No new approval was manufactured.
        st.intelligence_write(|tx| consume_for_claim(tx, &b, 1001))
            .unwrap();
        let c = proposal(st, bot, chat);
        let c = approved(st, &c);
        st.intelligence_write(|tx| {
            tx.execute(
                "INSERT INTO local_operation_policy VALUES(?,?,1,1)",
                params![bot, "open_app"],
            )?;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            check(st.connection(), bot, chat, Operation::OpenApp, "files").unwrap(),
            Restriction::NoAdditionalDenial
        );
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &c, 1001))
                .is_err()
        );
        st.intelligence_write(|tx| {
            tx.execute(
                "UPDATE local_operation_policy SET blocked=0,revision=revision+1 WHERE bot_id=?",
                [bot],
            )?;
            tx.execute("INSERT INTO local_preflight_policy VALUES(?,1,1)", [bot])?;
            Ok(())
        })
        .unwrap();
        assert!(
            st.intelligence_write(|tx| consume_for_claim(tx, &c, 1001))
                .is_err()
        );
        drop(s);
        let _ = std::fs::remove_file(path);
    }
}
