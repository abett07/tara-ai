//! Workspace-local dispatch fence, not remote cancellation or permission revocation.
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workspace_dispatch_pause(id INTEGER PRIMARY KEY CHECK(id=1),paused INTEGER NOT NULL CHECK(paused IN(0,1)),revision INTEGER NOT NULL CHECK(revision>0));
    INSERT OR IGNORE INTO workspace_dispatch_pause VALUES(1,0,1);
    CREATE TABLE IF NOT EXISTS workspace_pause_receipts(revision INTEGER PRIMARY KEY CHECK(revision>1),payload TEXT NOT NULL CHECK(length(CAST(payload AS BLOB))<=262144),digest TEXT NOT NULL CHECK(length(digest)=64));
    CREATE TRIGGER IF NOT EXISTS workspace_pause_receipts_no_update BEFORE UPDATE ON workspace_pause_receipts BEGIN SELECT RAISE(ABORT,'immutable pause receipt'); END;
    CREATE TRIGGER IF NOT EXISTS workspace_pause_receipts_no_delete BEFORE DELETE ON workspace_pause_receipts BEGIN SELECT RAISE(ABORT,'immutable pause receipt'); END;
    CREATE TRIGGER IF NOT EXISTS workspace_pause_receipts_no_replace BEFORE INSERT ON workspace_pause_receipts WHEN EXISTS(SELECT 1 FROM workspace_pause_receipts WHERE revision=NEW.revision) BEGIN SELECT RAISE(ABORT,'immutable pause receipt'); END;")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pause {
    pub paused: bool,
    pub revision: i64,
}
pub fn get(c: &Connection) -> rusqlite::Result<Pause> {
    c.query_row(
        "SELECT paused,revision FROM workspace_dispatch_pause WHERE id=1",
        [],
        |r| {
            let value: i64 = r.get(0)?;
            let revision: i64 = r.get(1)?;
            if !(0..=1).contains(&value) || revision <= 0 {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(Pause {
                paused: value == 1,
                revision,
            })
        },
    )
}
pub fn set(tx: &Transaction<'_>, expected: Pause, paused: bool) -> rusqlite::Result<()> {
    if get(tx)? != expected || expected.paused == paused {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let revision = expected
        .revision
        .checked_add(1)
        .ok_or(rusqlite::Error::InvalidQuery)?;
    if tx.execute(
        "UPDATE workspace_dispatch_pause SET paused=?,revision=? WHERE id=1 AND revision=?",
        params![paused, revision, expected.revision],
    )? != 1
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn history_ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.prepare("SELECT revision,payload,digest FROM workspace_pause_receipts LIMIT 0").is_ok()&&c.query_row("SELECT count(*)=3 FROM sqlite_master WHERE type='trigger' AND name IN ('workspace_pause_receipts_no_update','workspace_pause_receipts_no_delete','workspace_pause_receipts_no_replace')",[],|r|r.get::<_,bool>(0))?)
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub family: String,
    pub count: usize,
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub previous: Pause,
    pub current: Pause,
    pub bot: i64,
    pub chat: i64,
    pub recorded: u64,
    pub nonce: Option<String>,
    pub inventory: Vec<Inventory>,
}
pub struct ResumeReview {
    pub expected: Pause,
    pub bot: i64,
    pub chat: i64,
    pub nonce: String,
    pub inventory: Vec<Inventory>,
    until: Instant,
    binding: String,
}
impl ResumeReview {
    pub fn expired(&self) -> bool {
        Instant::now() >= self.until
    }
}
fn scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats c JOIN bots b ON b.id=c.bot_id WHERE c.id=? AND b.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=c.id))",params![chat,bot],|r|r.get(0))
}
// The review exposes only bounded workspace-wide counts and hashes. The
// registered dispatchers continue to revalidate each actual claim independently.
fn inventory(c: &Connection) -> rusqlite::Result<Vec<Inventory>> {
    let families = [
        (
            "Pending and unresolved runs",
            "SELECT json_array(r.id,r.bot_id,r.chat_id,r.operation,r.target,r.payload,r.status,r.context,r.error,r.claim,r.lease_until,hex(a.snapshot_digest),a.approved_at,(SELECT max(seq) FROM agent_run_events WHERE run_id=r.id)) FROM agent_runs r LEFT JOIN agent_run_approvals a ON a.run_id=r.id WHERE r.status IN ('awaiting','approved','running','unknown') ORDER BY r.id LIMIT 1025",
        ),
        (
            "Pending scheduled proposals",
            "SELECT json_array(s.id,s.bot_id,s.chat_id,s.due,s.interval_secs,s.operation,s.payload,s.status,s.run_id,m.original_due,m.offset_minutes) FROM scheduled_proposals s LEFT JOIN calendar_occurrence_metadata m ON m.schedule_id=s.id WHERE s.status IN ('pending','paused','proposed') ORDER BY s.id LIMIT 1025",
        ),
        (
            "Active finite output routines",
            "SELECT json_array(r.id,r.owner,r.chat,r.spec,r.digest,r.pause_revision,r.next_index,r.status,h.held,h.revision) FROM local_output_routines r LEFT JOIN local_output_hold_state h ON h.routine=r.id WHERE r.status='active' ORDER BY r.id LIMIT 1025",
        ),
        (
            "Pending briefings",
            "SELECT json_array(id,bot_id,chat_id,due,offset_minutes,status) FROM local_scheduled_briefings WHERE status='pending' ORDER BY id LIMIT 1025",
        ),
        (
            "Active dashboard refresh policies",
            "SELECT json_array(widget_id,bot_id,chat_id,widget_revision,source_id,column_name,interval_secs,next_due,active) FROM local_dashboard_refresh WHERE active=1 ORDER BY widget_id LIMIT 1025",
        ),
        (
            "Armed and fired milestone triggers",
            "SELECT json_array(id,bot,chat,goal,goal_revision,grant_id,item,item_revision,pause_revision,expires,status,run_id) FROM local_milestone_triggers WHERE status IN ('armed','fired') ORDER BY id LIMIT 1025",
        ),
        (
            "Active synthetic event sources",
            "SELECT json_array(id,bot,chat,kind,key_digest,pause_revision,created,expires,active,review_until) FROM synthetic_event_sources WHERE active=1 ORDER BY id LIMIT 1025",
        ),
        (
            "Enabled coordinator policies",
            "SELECT json_array(b.id,b.bot_id,b.chat_id,b.spec,q.enabled,p.spec_hash,p.pause_revision,p.expires) FROM coordinator_batches b LEFT JOIN coordinator_auto_queue q ON q.batch_id=b.id LEFT JOIN coordinator_worker_policies p ON p.batch_id=b.id WHERE q.enabled=1 OR p.batch_id IS NOT NULL ORDER BY b.id LIMIT 1025",
        ),
    ];
    let mut out = Vec::new();
    for (family, sql) in families {
        let mut q = c.prepare(sql)?;
        let mut rows = q.query([])?;
        let mut hashes = Vec::new();
        let mut bytes = 0usize;
        while let Some(row) = rows.next()? {
            let raw: String = row.get(0)?;
            bytes = bytes.checked_add(raw.len()).ok_or_else(invalid)?;
            if hashes.len() >= 1024 || raw.len() > 262144 || bytes > 16 * 1024 * 1024 {
                return Err(invalid());
            }
            hashes.push(crate::library::digest(raw.as_bytes()));
        }
        out.push(Inventory {
            family: family.into(),
            count: hashes.len(),
            digest: crate::library::digest(
                serde_json::to_string(&hashes)
                    .map_err(|_| invalid())?
                    .as_bytes(),
            ),
        });
    }
    Ok(out)
}
fn binding(
    expected: Pause,
    bot: i64,
    chat: i64,
    nonce: &str,
    inventory: &[Inventory],
) -> rusqlite::Result<String> {
    Ok(crate::library::digest(
        serde_json::to_string(&(expected, bot, chat, nonce, inventory))
            .map_err(|_| invalid())?
            .as_bytes(),
    ))
}
fn record(tx: &Transaction<'_>, r: &Receipt) -> rusqlite::Result<()> {
    if !history_ready(tx)?
        || tx.query_row("SELECT count(*) FROM workspace_pause_receipts", [], |r| {
            r.get::<_, i64>(0)
        })? >= 4096
    {
        return Err(invalid());
    }
    let body = serde_json::to_string(r).map_err(|_| invalid())?;
    tx.execute(
        "INSERT INTO workspace_pause_receipts VALUES(?,?,?)",
        params![
            r.current.revision,
            body,
            crate::library::digest(body.as_bytes())
        ],
    )?;
    Ok(())
}
/// Emergency pause is never contingent on history availability or capacity.
/// A failure to write its supplemental receipt is reported explicitly.
pub fn pause_now(
    tx: &Transaction<'_>,
    expected: Pause,
    bot: i64,
    chat: i64,
) -> rusqlite::Result<bool> {
    if expected.paused {
        return Err(invalid());
    }
    set(tx, expected, true)?;
    tx.execute_batch("SAVEPOINT pause_receipt")?;
    let current = get(tx)?;
    let r = Receipt {
        previous: expected,
        current,
        bot,
        chat,
        recorded: crate::runs::unix_now(),
        nonce: None,
        inventory: vec![],
    };
    match record(tx, &r) {
        Ok(()) => {
            tx.execute_batch("RELEASE pause_receipt")?;
            Ok(true)
        }
        Err(_) => {
            tx.execute_batch("ROLLBACK TO pause_receipt; RELEASE pause_receipt")?;
            Ok(false)
        }
    }
}
pub fn preview_resume(
    c: &Connection,
    bot: i64,
    chat: i64,
    expected: Pause,
) -> rusqlite::Result<ResumeReview> {
    if !expected.paused || get(c)? != expected || !scope(c, bot, chat)? || !history_ready(c)? {
        return Err(invalid());
    }
    history(c)?;
    if c.query_row("SELECT count(*) FROM workspace_pause_receipts", [], |r| {
        r.get::<_, i64>(0)
    })? >= 4096
    {
        return Err(invalid());
    }
    let inventory = inventory(c)?;
    let nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    let binding = binding(expected, bot, chat, &nonce, &inventory)?;
    Ok(ResumeReview {
        expected,
        bot,
        chat,
        nonce,
        inventory,
        until: Instant::now() + Duration::from_secs(300),
        binding,
    })
}
pub fn resume_reviewed(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &ResumeReview,
    nonce: &str,
) -> rusqlite::Result<()> {
    if r.expired()
        || r.bot != bot
        || r.chat != chat
        || r.nonce != nonce
        || !r.expected.paused
        || get(tx)? != r.expected
        || !scope(tx, bot, chat)?
        || r.binding != binding(r.expected, bot, chat, nonce, &r.inventory)?
        || inventory(tx)? != r.inventory
    {
        return Err(invalid());
    }
    history(tx)?;
    tx.execute_batch("SAVEPOINT reviewed_resume")?;
    let result = (|| {
        set(tx, r.expected, false)?;
        record(
            tx,
            &Receipt {
                previous: r.expected,
                current: get(tx)?,
                bot,
                chat,
                recorded: crate::runs::unix_now(),
                nonce: Some(nonce.into()),
                inventory: r.inventory.clone(),
            },
        )
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE reviewed_resume"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO reviewed_resume; RELEASE reviewed_resume")?;
            Err(e)
        }
    }
}
pub fn history(c: &Connection) -> rusqlite::Result<Vec<Receipt>> {
    if !history_ready(c)? {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT revision,substr(payload,1,262145),digest FROM workspace_pause_receipts ORDER BY revision DESC LIMIT 32")?;
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let current = get(c)?;
    rows.into_iter()
        .map(|(rev, body, hash)| {
            let r: Receipt = serde_json::from_str(&body).map_err(|_| invalid())?;
            if rev > current.revision
                || r.current.revision != rev
                || r.previous.revision.checked_add(1) != Some(rev)
                || r.previous.paused == r.current.paused
                || r.recorded == 0
                || r.nonce.is_some() == r.current.paused
                || r.current.paused && !r.inventory.is_empty()
                || body.len() > 262144
                || serde_json::to_string(&r).map_err(|_| invalid())? != body
                || crate::library::digest(body.as_bytes()) != hash
            {
                return Err(invalid());
            }
            Ok(r)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        runs::{self, Decision, Operation},
        storage::Store,
    };
    fn fixture() -> (std::path::PathBuf, State, i64, i64) {
        let path = std::env::temp_dir().join(format!(
            "tara-dispatch-receipt-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        (path, s, bot, chat)
    }
    fn pause(st: &mut Store, bot: i64, chat: i64) -> Pause {
        let expected = get(st.connection()).unwrap();
        assert!(
            st.intelligence_write(|tx| pause_now(tx, expected, bot, chat))
                .unwrap()
        );
        get(st.connection()).unwrap()
    }
    #[test]
    fn dispatch_pause_review_exact_queue_replay_and_restart() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let run = st
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, bot, chat, Operation::DraftNote, "Synthetic note", None)
            })
            .unwrap();
        st.decide_run(bot, &run, Decision::Approve).unwrap();
        let p = pause(st, bot, chat);
        let r = preview_resume(st.connection(), bot, chat, p).unwrap();
        assert_eq!(r.inventory.len(), 8);
        assert_eq!(r.inventory[0].count, 1);
        assert!(
            st.intelligence_write(|tx| resume_reviewed(tx, bot, chat, &r, "wrong"))
                .is_err()
        );
        st.intelligence_write(|tx| resume_reviewed(tx, bot, chat, &r, &r.nonce))
            .unwrap();
        assert!(!get(st.connection()).unwrap().paused);
        assert!(
            st.intelligence_write(|tx| resume_reviewed(tx, bot, chat, &r, &r.nonce))
                .is_err()
        );
        assert_eq!(
            runs::find(st.connection(), run.id).unwrap().unwrap().status,
            runs::Status::Approved
        );
        let h = history(st.connection()).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].inventory, r.inventory);
        assert!(
            st.connection()
                .execute(
                    "UPDATE workspace_pause_receipts SET digest=?",
                    [String::from("0").repeat(64)]
                )
                .is_err()
        );
        let raw: String = st
            .connection()
            .query_row(
                "SELECT payload FROM workspace_pause_receipts ORDER BY revision DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!raw.contains("Synthetic note"));
        drop(s);
        let st = Store::open(&path).unwrap();
        assert_eq!(history(st.connection()).unwrap(), h);
        drop(st);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn dispatch_pause_scope_expiry_and_same_count_substitution() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        let a = st
            .intelligence_write(|tx| {
                runs::insert_proposal(tx, bot, chat, Operation::DraftNote, "First", None)
            })
            .unwrap();
        let p = pause(st, bot, chat);
        let mut r = preview_resume(st.connection(), bot, chat, p).unwrap();
        assert!(preview_resume(st.connection(), bot + 1, chat, p).is_err());
        assert!(
            st.intelligence_write(|tx| resume_reviewed(tx, bot, chat + 1, &r, &r.nonce))
                .is_err()
        );
        r.until = Instant::now() - Duration::from_secs(1);
        assert!(
            st.intelligence_write(|tx| resume_reviewed(tx, bot, chat, &r, &r.nonce))
                .is_err()
        );
        let r = preview_resume(st.connection(), bot, chat, p).unwrap();
        st.decide_run(bot, &a, Decision::Deny).unwrap();
        st.intelligence_write(|tx| {
            runs::insert_proposal(tx, bot, chat, Operation::DraftNote, "Replacement", None)
        })
        .unwrap();
        let fresh = preview_resume(st.connection(), bot, chat, p).unwrap();
        assert_eq!(fresh.inventory[0].count, r.inventory[0].count);
        assert_ne!(fresh.inventory[0].digest, r.inventory[0].digest);
        assert!(
            st.intelligence_write(|tx| resume_reviewed(tx, bot, chat, &r, &r.nonce))
                .is_err()
        );
        assert!(get(st.connection()).unwrap().paused);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn dispatch_pause_receipt_failure_never_prevents_pause_and_resume_is_atomic() {
        let (path, mut s, bot, chat) = fixture();
        let st = s.store.as_mut().unwrap();
        st.connection().execute_batch("CREATE TRIGGER fixture_receipt_failure BEFORE INSERT ON workspace_pause_receipts BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        let p = get(st.connection()).unwrap();
        assert!(
            !st.intelligence_write(|tx| pause_now(tx, p, bot, chat))
                .unwrap()
        );
        let p = get(st.connection()).unwrap();
        assert!(p.paused);
        assert!(history(st.connection()).unwrap().is_empty());
        let r = preview_resume(st.connection(), bot, chat, p).unwrap();
        st.intelligence_write(|tx| {
            assert!(resume_reviewed(tx, bot, chat, &r, &r.nonce).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(get(st.connection()).unwrap(), p);
        st.connection()
            .execute_batch("DROP TRIGGER fixture_receipt_failure")
            .unwrap();
        st.intelligence_write(|tx| resume_reviewed(tx, bot, chat, &r, &r.nonce))
            .unwrap();
        let p = get(st.connection()).unwrap();
        assert!(!p.paused);
        st.connection().execute_batch("DROP TRIGGER workspace_pause_receipts_no_update; UPDATE workspace_pause_receipts SET digest=printf('%064d',0);").unwrap();
        assert!(
            !st.intelligence_write(|tx| pause_now(tx, p, bot, chat))
                .unwrap()
        );
        let p = get(st.connection()).unwrap();
        assert!(p.paused);
        assert!(preview_resume(st.connection(), bot, chat, p).is_err());
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn dispatch_pause_native_callback_is_scoped_and_does_not_resume_without_review() {
        let (path, mut s, bot, chat) = fixture();
        s.show_activity = true;
        s.activity_tab = 1;
        s.section = None;
        s.toggle_dispatch_pause();
        assert!(s.dispatch_pause.unwrap().paused);
        s.toggle_dispatch_pause();
        let token = s.dispatch_resume_review.as_ref().unwrap().nonce.clone();
        assert!(s.dispatch_pause.unwrap().paused);
        s.confirm_dispatch_resume("stale");
        assert!(s.dispatch_pause.unwrap().paused);
        s.clear_dispatch_review();
        s.confirm_dispatch_resume(&token);
        assert!(s.dispatch_pause.unwrap().paused);
        s.toggle_dispatch_pause();
        let token = s.dispatch_resume_review.as_ref().unwrap().nonce.clone();
        s.confirm_dispatch_resume(&token);
        assert!(!s.dispatch_pause.unwrap().paused);
        assert_eq!(
            history(s.store.as_ref().unwrap().connection()).unwrap()[0].chat,
            chat
        );
        assert_eq!(
            history(s.store.as_ref().unwrap().connection()).unwrap()[0].bot,
            bot
        );
        drop(s);
        let _ = std::fs::remove_file(path);
    }
}
