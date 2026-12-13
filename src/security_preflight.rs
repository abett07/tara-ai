//! Optional deny-only local preflight. Not an independent security agent,
//! external destination verification, or authorization to dispatch.
#[path = "independent_action_review.rs"]
pub mod independent_action_review;

use crate::{
    app::State,
    runs::{self, Run, Status},
    workspace::Section,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub bot: i64,
    pub revision: i64,
    pub required: bool,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    independent_action_review::migrate(tx)?;
    // Logical run identity + exact digest; no FK to the legacy renamed run table.
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_preflight_policy(bot_id INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),required INTEGER NOT NULL CHECK(required IN(0,1))); CREATE TABLE IF NOT EXISTS local_preflight_receipts(run_id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,policy_revision INTEGER NOT NULL,pause_revision INTEGER NOT NULL,digest BLOB NOT NULL CHECK(length(digest)=32),checked_at INTEGER NOT NULL,expires INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS local_preflight_transitions(bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),chat_id INTEGER NOT NULL,nonce TEXT NOT NULL UNIQUE CHECK(length(nonce)=32),record TEXT NOT NULL CHECK(length(CAST(record AS BLOB))<=262144),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(bot_id,revision));
    CREATE TRIGGER IF NOT EXISTS preflight_transitions_no_update BEFORE UPDATE ON local_preflight_transitions BEGIN SELECT RAISE(ABORT,'immutable preflight transition'); END;
    CREATE TRIGGER IF NOT EXISTS preflight_transitions_no_delete BEFORE DELETE ON local_preflight_transitions BEGIN SELECT RAISE(ABORT,'immutable preflight transition'); END;")
}
pub fn policy(c: &Connection, bot: i64) -> rusqlite::Result<Policy> {
    Ok(c.query_row(
        "SELECT revision,required FROM local_preflight_policy WHERE bot_id=?",
        [bot],
        |r| {
            let revision: i64 = r.get(0)?;
            let required: i64 = r.get(1)?;
            if revision <= 0 || !(0..=1).contains(&required) {
                return Err(invalid());
            }
            Ok(Policy {
                bot,
                revision,
                required: required == 1,
            })
        },
    )
    .optional()?
    .unwrap_or(Policy {
        bot,
        revision: 0,
        required: false,
    }))
}
fn valid_chat(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON chats.bot_id=bots.id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
pub(crate) fn toggle(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Policy,
) -> rusqlite::Result<usize> {
    if expected.bot != bot || policy(tx, bot)? != expected || !valid_chat(tx, bot, chat)? {
        return Err(invalid());
    }
    let next = expected.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_preflight_policy VALUES(?,?,?) ON CONFLICT(bot_id) DO UPDATE SET revision=excluded.revision,required=excluded.required",params![bot,next,!expected.required])?;
    // Both directions invalidate all queued registered tool decisions.
    let mut q=tx.prepare("SELECT id,status FROM agent_runs WHERE bot_id=? AND operation IN ('read_library','open_website','fetch_website','open_app','mcp_list','mcp_call','delegate') AND status IN ('awaiting','approved')")?;
    let rows = q
        .query_map([bot], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, status) in &rows {
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Preflight policy changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, *id, next.key())?;
        crate::plans::terminal(tx, *id, next)?;
    }
    Ok(rows.len())
}
// Metadata-only review of the exact affected queue. Approval digest binds the
// immutable proposed content without persisting payloads in this history.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueEntry {
    pub id: i64,
    pub chat: i64,
    pub operation: String,
    pub status: String,
    pub proposal_digest: String,
}
fn queued(c: &Connection, bot: i64) -> rusqlite::Result<Vec<QueueEntry>> {
    let mut q=c.prepare("SELECT id FROM agent_runs WHERE bot_id=? AND operation IN ('read_library','open_website','fetch_website','open_app','mcp_list','mcp_call','delegate') AND status IN ('awaiting','approved') ORDER BY id LIMIT 1025")?;
    let ids = q
        .query_map([bot], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > 1024 {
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
                id,
                chat: r.chat,
                operation: r.operation.key().into(),
                status: r.status.key().into(),
                proposal_digest: runs::approval_digest(&r)
                    .as_ref()
                    .iter()
                    .map(|v| format!("{v:02x}"))
                    .collect(),
            })
        })
        .collect()
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[derive(Clone, Debug)]
pub struct PolicyReview {
    pub chat: i64,
    pub policy: Policy,
    pub queue: Vec<QueueEntry>,
    pub nonce: String,
    until: Instant,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub bot: i64,
    pub chat: i64,
    pub revision: i64,
    pub required: bool,
    pub nonce: String,
    pub confirmed: u64,
    pub queue: Vec<QueueEntry>,
}
fn nonce_used(c: &Connection, nonce: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_preflight_transitions WHERE nonce=?)",
        [nonce],
        |r| r.get(0),
    )
}
pub fn preview_policy(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: Policy,
    nonce: &str,
) -> rusqlite::Result<PolicyReview> {
    if expected.bot != bot
        || policy(c, bot)? != expected
        || !valid_chat(c, bot, chat)?
        || !hex(nonce, 32)
        || nonce_used(c, nonce)?
    {
        return Err(invalid());
    }
    Ok(PolicyReview {
        chat,
        policy: expected,
        queue: queued(c, bot)?,
        nonce: nonce.into(),
        until: Instant::now() + Duration::from_secs(300),
    })
}
pub fn apply_policy(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &PolicyReview,
) -> rusqlite::Result<usize> {
    if chat != review.chat || Instant::now() >= review.until {
        return Err(invalid());
    }
    let fresh = preview_policy(tx, bot, chat, review.policy, &review.nonce)?;
    if fresh.queue != review.queue {
        return Err(invalid());
    }
    let receipt = Transition {
        bot,
        chat,
        revision: review.policy.revision.checked_add(1).ok_or_else(invalid)?,
        required: !review.policy.required,
        nonce: review.nonce.clone(),
        confirmed: runs::unix_now(),
        queue: fresh.queue,
    };
    let raw = serde_json::to_string(&receipt).map_err(|_| invalid())?;
    let digest = crate::library::digest(raw.as_bytes());
    tx.execute_batch("SAVEPOINT reviewed_preflight_transition")?;
    let result = (|| {
        let n = toggle(tx, bot, chat, review.policy)?;
        if n != receipt.queue.len() {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_preflight_transitions VALUES(?,?,?,?,?,?)",
            params![bot, receipt.revision, chat, receipt.nonce, raw, digest],
        )?;
        Ok(n)
    })();
    match result {
        Ok(n) => {
            tx.execute_batch("RELEASE reviewed_preflight_transition")?;
            Ok(n)
        }
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO reviewed_preflight_transition; RELEASE reviewed_preflight_transition",
            )?;
            Err(e)
        }
    }
}
pub fn history(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<Vec<Transition>> {
    if !valid_chat(c, bot, chat)? {
        return Err(invalid());
    }
    let current = policy(c, bot)?;
    let mut q=c.prepare("SELECT revision,chat_id,nonce,record,digest FROM local_preflight_transitions WHERE bot_id=? ORDER BY revision DESC LIMIT 32")?;
    let mut rows = q.query([bot])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let rev: i64 = r.get(0)?;
        let owner_chat: i64 = r.get(1)?;
        let nonce: String = r.get(2)?;
        let raw: String = r.get(3)?;
        let digest: String = r.get(4)?;
        if raw.len() > 262144
            || !hex(&digest, 64)
            || crate::library::digest(raw.as_bytes()) != digest
        {
            return Err(invalid());
        }
        let t: Transition = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if serde_json::to_string(&t).map_err(|_| invalid())? != raw
            || t.bot != bot
            || t.chat != owner_chat
            || t.revision != rev
            || rev <= 0
            || rev > current.revision
            || (current.revision - rev) % 2 == 0 && t.required != current.required
            || (current.revision - rev) % 2 != 0 && t.required == current.required
            || t.nonce != nonce
            || !hex(&nonce, 32)
            || t.queue.len() > 1024
            || t.queue.windows(2).any(|w| w[0].id >= w[1].id)
            || t.queue.iter().any(|x| {
                x.id <= 0
                    || !crate::connector_policy::RESTRICTABLE
                        .iter()
                        .any(|op| op.key() == x.operation)
                    || !matches!(x.status.as_str(), "awaiting" | "approved")
                    || !hex(&x.proposal_digest, 64)
            })
        {
            return Err(invalid());
        }
        if out
            .last()
            .is_some_and(|last: &Transition| last.revision != rev + 1)
        {
            return Err(invalid());
        }
        out.push(t);
    }
    if out.first().is_some_and(|t| t.revision != current.revision) {
        return Err(invalid());
    }
    Ok(out)
}
fn eligible(tx: &Transaction<'_>, run: &Run) -> rusqlite::Result<bool> {
    if !run.operation.is_tool()
        || !valid_chat(tx, run.bot, run.chat)?
        || !crate::connector_policy::permits_payload(tx, run.bot, run.operation, &run.payload)?
        || crate::dispatch_pause::get(tx)?.paused
    {
        return Ok(false);
    }
    let raw = if run.operation == runs::Operation::ReadLibrary {
        // Stored ReadLibrary payload is a pinned JSON snapshot, not the
        // original numeric command. Recheck the current local file identity.
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&run.payload) else {
            return Ok(false);
        };
        let Some(id) = v["id"].as_i64() else {
            return Ok(false);
        };
        id.to_string()
    } else if run.operation == runs::Operation::Delegate {
        // Stored handoffs are canonical JSON, not the original bot/chat command.
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&run.payload) else {
            return Ok(false);
        };
        let Some((bot, chat)) = crate::tools::delegate_identity(&run.payload) else {
            return Ok(false);
        };
        let Some(task) = v["task"].as_str() else {
            return Ok(false);
        };
        format!("{bot}/{chat} {task}")
    } else {
        run.payload.clone()
    };
    match crate::tools::snapshot(tx, run.bot, run.operation, &raw) {
        Ok(exact) => Ok(exact == run.payload),
        Err(rusqlite::Error::InvalidQuery | rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(e) => Err(e),
    }
}
pub fn record(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    run: &Run,
    now: u64,
) -> rusqlite::Result<()> {
    if run.operation.is_tool()
        && crate::custom_safety_rule_store::check(tx, bot, chat, run.operation, &run.payload)?
            != crate::custom_safety_rules::Restriction::NoAdditionalDenial
    {
        return Err(invalid());
    }
    let p = policy(tx, bot)?;
    if !p.required
        || run.bot != bot
        || run.chat != chat
        || run.status != Status::AwaitingApproval
        || runs::find(tx, run.id)?.as_ref() != Some(run)
        || !eligible(tx, run)?
    {
        return Err(invalid());
    }
    let pause = crate::dispatch_pause::get(tx)?;
    let digest = runs::approval_digest(run);
    tx.execute("INSERT INTO local_preflight_receipts VALUES(?,?,?,?,?,?,?) ON CONFLICT(run_id) DO UPDATE SET bot_id=excluded.bot_id,policy_revision=excluded.policy_revision,pause_revision=excluded.pause_revision,digest=excluded.digest,checked_at=excluded.checked_at,expires=excluded.expires",params![run.id,bot,p.revision,pause.revision,digest.as_ref(),now,now.checked_add(300).ok_or_else(invalid)?])?;
    runs::event(tx, run.id, "local_preflight_checked")?;
    Ok(())
}
pub fn permits(c: &Transaction<'_>, run: &Run, now: u64) -> rusqlite::Result<bool> {
    if !run.operation.is_tool() {
        return Ok(true);
    }
    if crate::custom_safety_rule_store::check(c, run.bot, run.chat, run.operation, &run.payload)?
        != crate::custom_safety_rules::Restriction::NoAdditionalDenial
        || !independent_action_review::permits(c, run, now)?
    {
        return Ok(false);
    }
    let p = policy(c, run.bot)?;
    if !p.required {
        return Ok(true);
    }
    if !eligible(c, run)? {
        return Ok(false);
    }
    let pause = crate::dispatch_pause::get(c)?;
    let digest = runs::approval_digest(run);
    c.query_row("SELECT EXISTS(SELECT 1 FROM local_preflight_receipts WHERE run_id=? AND bot_id=? AND policy_revision=? AND pause_revision=? AND digest=? AND checked_at<=? AND expires>? AND expires=checked_at+300)",params![run.id,run.bot,p.revision,pause.revision,digest.as_ref(),now,now],|r|r.get(0))
}
impl State {
    pub fn review_preflight_policy(&mut self, expected: Policy, chat: i64) {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != expected.bot
        {
            return;
        }
        let Ok(nonce) = crate::native_session_auth::nonce() else {
            return;
        };
        self.preflight_policy_review = self.store.as_ref().and_then(|s| {
            preview_policy(s.connection(), expected.bot, chat, expected, &nonce).ok()
        });
        self.preflight_history = None;
        if self.preflight_policy_review.is_none() {
            self.connector_policy_notice =
                Some("Preflight queue or policy unavailable; inspect current state.".into());
        }
    }
    pub fn confirm_preflight_policy(&mut self, nonce: &str) {
        if !self
            .preflight_policy_review
            .as_ref()
            .is_some_and(|r| r.nonce == nonce)
        {
            return;
        }
        let Some(review) = self.preflight_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != review.chat
            || self.active_bot_id() != review.policy.bot
            || Instant::now() >= review.until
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
            .intelligence_write(|tx| apply_policy(tx, review.policy.bot, review.chat, &review));
        self.preflight_history = None;
        self.connector_policy_notice = Some(match result {
            Ok(n) => format!(
                "Preflight policy changed; {n} exact queued tool runs cancelled or revoked. History recorded."
            ),
            Err(_) => "Policy or exact queue changed; review again.".into(),
        });
        self.refresh_runs();
    }
    pub fn inspect_preflight_history(&mut self, bot: i64, chat: i64) {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != bot
        {
            return;
        }
        self.preflight_policy_review = None;
        self.preflight_history = self
            .store
            .as_ref()
            .and_then(|s| history(s.connection(), bot, chat).ok())
            .map(|rows| (bot, chat, rows));
        if self.preflight_history.is_none() {
            self.connector_policy_notice =
                Some("Preflight transition history unavailable or invalid.".into());
        }
    }
    pub fn check_tool_preflight(&mut self, run: &Run) {
        if !self.live_allowed()
            || self.current().archived
            || run.bot != self.active_bot_id()
            || run.chat != self.current().id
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
            .intelligence_write(|tx| record(tx, run.bot, run.chat, run, runs::unix_now()));
        self.run_error=Some(if result.is_ok(){"Local preflight recorded for five minutes. Separate approval still required; no external check performed."}else{"Preflight rejected; check current scope, payload and restrictions."}.into());
        self.refresh_runs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        runs::{Decision, Execution, Operation},
        storage::Store,
    };
    #[test]
    fn reviewed_preflight_exact_queue_nonce_and_history_reopen() {
        let dir = std::env::temp_dir().join(format!(
            "tara-reviewed-preflight-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut state = State::from_store(Store::open(&dir).unwrap()).unwrap();
        let bot = state.active_bot_id();
        let chat = state.current().id;
        let st = state.store.as_mut().unwrap();
        let a = st
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    bot,
                    chat,
                    Operation::OpenWebsite,
                    "https://example.com/",
                    None,
                )
            })
            .unwrap();
        let p = policy(st.connection(), bot).unwrap();
        let nonce = "0123456789abcdef0123456789abcdef";
        let r = preview_policy(st.connection(), bot, chat, p, nonce).unwrap();
        assert_eq!(r.queue.len(), 1);
        assert_eq!(r.queue[0].id, a.id);
        let mut expired = r.clone();
        expired.until = Instant::now();
        assert!(
            st.intelligence_write(|tx| apply_policy(tx, bot, chat, &expired))
                .is_err()
        );
        assert!(
            st.intelligence_write(|tx| apply_policy(tx, bot, chat + 1, &r))
                .is_err()
        );
        // Same queue count, different exact proposal.
        st.decide_run(bot, &a, Decision::Deny).unwrap();
        let b = st
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    bot,
                    chat,
                    Operation::McpList,
                    "http://127.0.0.1:8765/mcp",
                    None,
                )
            })
            .unwrap();
        assert!(
            st.intelligence_write(|tx| apply_policy(tx, bot, chat, &r))
                .is_err()
        );
        assert_eq!(policy(st.connection(), bot).unwrap(), p);
        assert!(history(st.connection(), bot, chat).unwrap().is_empty());
        st.decide_run(bot, &b, Decision::Approve).unwrap();
        let r = preview_policy(st.connection(), bot, chat, p, nonce).unwrap();
        assert_eq!(r.queue[0].status, "approved");
        // An insert failure must not leave a changed policy or invalidated queue.
        st.intelligence_write(|tx|tx.execute_batch("CREATE TRIGGER reject_transition BEFORE INSERT ON local_preflight_transitions BEGIN SELECT RAISE(ABORT,'synthetic'); END;")).unwrap();
        st.intelligence_write(|tx| {
            assert!(apply_policy(tx, bot, chat, &r).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(policy(st.connection(), bot).unwrap(), p);
        assert_eq!(
            runs::find(st.connection(), b.id).unwrap().unwrap().status,
            Status::Approved
        );
        st.intelligence_write(|tx| tx.execute_batch("DROP TRIGGER reject_transition;"))
            .unwrap();
        assert_eq!(
            st.intelligence_write(|tx| apply_policy(tx, bot, chat, &r))
                .unwrap(),
            1
        );
        assert_eq!(
            runs::find(st.connection(), b.id).unwrap().unwrap().status,
            Status::Revoked
        );
        assert!(
            st.intelligence_write(|tx| apply_policy(tx, bot, chat, &r))
                .is_err()
        );
        assert!(
            preview_policy(
                st.connection(),
                bot,
                chat,
                policy(st.connection(), bot).unwrap(),
                nonce
            )
            .is_err()
        );
        let rows = history(st.connection(), bot, chat).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].required);
        assert_eq!(rows[0].queue, r.queue);
        assert!(history(st.connection(), bot + 1, chat).is_err());
        assert!(
            st.intelligence_write(
                |tx| tx.execute("UPDATE local_preflight_transitions SET digest='bad'", [])
            )
            .is_err()
        );
        assert!(
            st.intelligence_write(|tx| tx.execute("DELETE FROM local_preflight_transitions", []))
                .is_err()
        );
        drop(state);
        let mut state = State::from_store(Store::open(&dir).unwrap()).unwrap();
        let st = state.store.as_mut().unwrap();
        let p = policy(st.connection(), bot).unwrap();
        assert!(p.required);
        let r2 = preview_policy(
            st.connection(),
            bot,
            chat,
            p,
            "abcdef0123456789abcdef0123456789",
        )
        .unwrap();
        assert_eq!(
            st.intelligence_write(|tx| apply_policy(tx, bot, chat, &r2))
                .unwrap(),
            0
        );
        assert_eq!(history(st.connection(), bot, chat).unwrap().len(), 2);
        st.intelligence_write(|tx|tx.execute_batch("DROP TRIGGER preflight_transitions_no_update; UPDATE local_preflight_transitions SET digest=printf('%064d',0) WHERE revision=2;")).unwrap();
        assert!(history(st.connection(), bot, chat).is_err());
        drop(state);
        std::fs::remove_file(dir).unwrap();
    }

    #[test]
    fn security_preflight_exact_policy_approval_expiry_and_restart() {
        let path = std::env::temp_dir().join(format!(
            "tara-preflight-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        let old = store
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    bot,
                    chat,
                    Operation::OpenWebsite,
                    "https://example.com/",
                    None,
                )
            })
            .unwrap();
        store.decide_run(bot, &old, Decision::Approve).unwrap();
        let p = policy(store.connection(), bot).unwrap();
        assert_eq!(
            store
                .intelligence_write(|tx| toggle(tx, bot, chat, p))
                .unwrap(),
            1
        );
        assert_eq!(store.runs().unwrap()[0].status, Status::Revoked);
        let run = store
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    bot,
                    chat,
                    Operation::McpList,
                    "http://127.0.0.1:8765/mcp",
                    None,
                )
            })
            .unwrap();
        assert!(store.decide_run(bot, &run, Decision::Approve).is_err());
        let now = runs::unix_now();
        assert!(
            store
                .intelligence_write(|tx| record(tx, bot, chat + 1, &run, now))
                .is_err()
        );
        let mut changed = run.clone();
        changed.payload = "http://127.0.0.1:8766/mcp".into();
        assert!(
            store
                .intelligence_write(|tx| record(tx, bot, chat, &changed, now))
                .is_err()
        );
        store
            .intelligence_write(|tx| record(tx, bot, chat, &run, now))
            .unwrap();
        assert!(
            !store
                .intelligence_write(|tx| permits(tx, &run, now + 300))
                .unwrap()
        );
        assert!(
            !store
                .intelligence_write(|tx| permits(tx, &changed, now))
                .unwrap()
        );
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        store.decide_run(bot, &run, Decision::Approve).unwrap();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = s.store.as_mut().unwrap();
        assert!(policy(store.connection(), bot).unwrap().required);
        let approved = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| permits(tx, &approved, now))
                .unwrap()
        );
        let pause = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, pause, true))
            .unwrap();
        let pause = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, pause, false))
            .unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        let next = store
            .intelligence_write(|tx| {
                runs::insert_proposal(
                    tx,
                    bot,
                    chat,
                    Operation::OpenWebsite,
                    "https://example.com/",
                    None,
                )
            })
            .unwrap();
        let p = policy(store.connection(), bot).unwrap();
        assert_eq!(
            store
                .intelligence_write(|tx| toggle(tx, bot, chat, p))
                .unwrap(),
            1
        );
        assert!(store.decide_run(bot, &next, Decision::Approve).is_err());
        assert!(!policy(store.connection(), bot).unwrap().required);
        assert!(
            store
                .intelligence_write(|tx| toggle(tx, bot, chat, p))
                .is_err()
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn security_preflight_pinned_local_library_and_owner_isolation() {
        let path = std::env::temp_dir().join(format!(
            "tara-preflight-library-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        let file = path.with_extension("txt");
        std::fs::write(&file, "Synthetic local evidence").unwrap();
        store
            .import_library(bot, crate::library::read(&file, false).unwrap())
            .unwrap();
        let id = store.library(bot).unwrap()[0].id;
        let p = policy(store.connection(), bot).unwrap();
        store
            .intelligence_write(|tx| toggle(tx, bot, chat, p))
            .unwrap();
        assert!(!policy(store.connection(), bot + 1).unwrap().required);
        let run = store
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, bot, chat, Operation::ReadLibrary, &id.to_string(), None)
            })
            .unwrap();
        store
            .intelligence_write(|tx| record(tx, bot, chat, &run, runs::unix_now()))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| permits(tx, &run, runs::unix_now()))
                .unwrap()
        );
        store.decide_run(bot, &run, Decision::Approve).unwrap();
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE local_library SET body=? WHERE id=?",
                    params![b"changed".as_slice(), id],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        drop(s);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(file).unwrap();
    }
}
