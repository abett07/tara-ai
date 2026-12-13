//! Optional deny-only local preflight. Not an independent security agent,
//! external destination verification, or authorization to dispatch.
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
    // Logical run identity + exact digest; no FK to the legacy renamed run table.
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_preflight_policy(bot_id INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),required INTEGER NOT NULL CHECK(required IN(0,1))); CREATE TABLE IF NOT EXISTS local_preflight_receipts(run_id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,policy_revision INTEGER NOT NULL,pause_revision INTEGER NOT NULL,digest BLOB NOT NULL CHECK(length(digest)=32),checked_at INTEGER NOT NULL,expires INTEGER NOT NULL);")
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
pub fn toggle(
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
    pub fn review_preflight_policy(&mut self) {
        self.preflight_policy_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
        {
            return;
        }
        if let Some(p) = self
            .store
            .as_ref()
            .and_then(|s| policy(s.connection(), self.active_bot_id()).ok())
        {
            self.preflight_policy_review = Some((
                self.current().id,
                p,
                Instant::now() + Duration::from_secs(300),
            ));
        }
    }
    pub fn confirm_preflight_policy(&mut self) {
        let Some((chat, p, expiry)) = self.preflight_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || chat != self.current().id
            || p.bot != self.active_bot_id()
            || Instant::now() >= expiry
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let r = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| toggle(tx, p.bot, chat, p));
        self.connector_policy_notice = Some(match r {
            Ok(n) => {
                format!("Preflight policy changed; {n} queued tool runs cancelled or revoked.")
            }
            Err(_) => "Policy changed; review again.".into(),
        });
        self.refresh_runs();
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
