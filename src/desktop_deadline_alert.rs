//! Opt-in generic local desktop notification. No private titles or remote I/O.
//! A successful notify-send exit is only local submission evidence, not proof
//! that a human saw the notification. Never replay an interrupted claim.
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub owner: i64,
    pub revision: i64,
    pub enabled: bool,
    pub after_id: i64,
    pub next_due: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Claim {
    item: i64,
    owner: i64,
    policy: i64,
    pause: i64,
    monitor: i64,
    monitor_chat: i64,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS desktop_deadline_policies(owner INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),enabled INTEGER NOT NULL CHECK(enabled IN(0,1)),after_id INTEGER NOT NULL CHECK(after_id>=0),next_due INTEGER NOT NULL CHECK(next_due>=0));
    CREATE TABLE IF NOT EXISTS desktop_deadline_deliveries(item_id INTEGER PRIMARY KEY REFERENCES local_deadline_inbox(id),owner INTEGER NOT NULL,policy_revision INTEGER NOT NULL,pause_revision INTEGER NOT NULL,status TEXT NOT NULL CHECK(status IN('unknown','accepted')),claimed_at INTEGER NOT NULL);")?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS desktop_alert_policy_history(owner INTEGER NOT NULL,revision INTEGER NOT NULL,chat INTEGER NOT NULL,action TEXT NOT NULL CHECK(action IN('enable','disable')),nonce TEXT NOT NULL UNIQUE,recorded INTEGER NOT NULL,evidence TEXT NOT NULL CHECK(length(evidence)<=16384),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(owner,revision));
    CREATE TABLE IF NOT EXISTS desktop_alert_claim_context(item_id INTEGER PRIMARY KEY REFERENCES desktop_deadline_deliveries(item_id),owner INTEGER NOT NULL,monitor_revision INTEGER NOT NULL,monitor_chat INTEGER NOT NULL,item_digest TEXT NOT NULL CHECK(length(item_digest)=64));
    CREATE TRIGGER IF NOT EXISTS desktop_alert_history_no_update BEFORE UPDATE ON desktop_alert_policy_history BEGIN SELECT RAISE(ABORT,'immutable alert policy evidence'); END;
    CREATE TRIGGER IF NOT EXISTS desktop_alert_history_no_delete BEFORE DELETE ON desktop_alert_policy_history BEGIN SELECT RAISE(ABORT,'immutable alert policy evidence'); END;
    CREATE TRIGGER IF NOT EXISTS desktop_alert_context_no_update BEFORE UPDATE ON desktop_alert_claim_context BEGIN SELECT RAISE(ABORT,'immutable claim context'); END;
    CREATE TRIGGER IF NOT EXISTS desktop_alert_context_no_delete BEFORE DELETE ON desktop_alert_claim_context BEGIN SELECT RAISE(ABORT,'immutable claim context'); END;
    CREATE TRIGGER IF NOT EXISTS desktop_alert_delivery_no_delete BEFORE DELETE ON desktop_deadline_deliveries BEGIN SELECT RAISE(ABORT,'non-replay claim'); END;
    CREATE TRIGGER IF NOT EXISTS desktop_alert_delivery_update BEFORE UPDATE ON desktop_deadline_deliveries WHEN NEW.item_id!=OLD.item_id OR NEW.owner!=OLD.owner OR NEW.policy_revision!=OLD.policy_revision OR NEW.pause_revision!=OLD.pause_revision OR NEW.claimed_at!=OLD.claimed_at OR OLD.status!='unknown' OR NEW.status!='accepted' BEGIN SELECT RAISE(ABORT,'claim evidence immutable'); END;")
}
pub fn history_ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.prepare("SELECT owner,revision,chat,action,nonce,recorded,evidence,digest FROM desktop_alert_policy_history LIMIT 0").is_ok()&&c.prepare("SELECT item_id,owner,monitor_revision,monitor_chat,item_digest FROM desktop_alert_claim_context LIMIT 0").is_ok()&&c.query_row("SELECT count(*)=6 FROM sqlite_master WHERE type='trigger' AND name IN ('desktop_alert_history_no_update','desktop_alert_history_no_delete','desktop_alert_context_no_update','desktop_alert_context_no_delete','desktop_alert_delivery_no_delete','desktop_alert_delivery_update')",[],|r|r.get::<_,bool>(0))?)
}
pub fn policy(c: &Connection, owner: i64) -> rusqlite::Result<Option<Policy>> {
    c.query_row(
        "SELECT revision,enabled,after_id,next_due FROM desktop_deadline_policies WHERE owner=?",
        [owner],
        |r| {
            Ok(Policy {
                owner,
                revision: r.get(0)?,
                enabled: r.get(1)?,
                after_id: r.get(2)?,
                next_due: r.get(3)?,
            })
        },
    )
    .optional()
}
fn set(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: Option<Policy>,
    enabled: bool,
    now: i64,
) -> rusqlite::Result<()> {
    if now < 0
        || !crate::runs::owner_exists(tx, owner, chat)?
        || policy(tx, owner)? != expected
        || expected.is_some_and(|p| p.enabled == enabled)
        || (!enabled && expected.is_none())
    {
        return Err(invalid());
    }
    if enabled
        && (crate::dispatch_pause::get(tx)?.paused
            || !crate::deadline_inbox::monitor(tx, owner)?.is_some_and(|m| m.enabled))
    {
        return Err(invalid());
    }
    let rev = expected
        .map_or(Some(1), |p| p.revision.checked_add(1))
        .ok_or_else(invalid)?;
    let after: i64 = tx.query_row(
        "SELECT coalesce(max(id),0) FROM local_deadline_inbox WHERE bot_id=?",
        [owner],
        |r| r.get(0),
    )?;
    tx.execute("INSERT INTO desktop_deadline_policies VALUES(?,?,?,?,?) ON CONFLICT(owner) DO UPDATE SET revision=excluded.revision,enabled=excluded.enabled,after_id=excluded.after_id,next_due=excluded.next_due",params![owner,rev,enabled,after,now])?;
    Ok(())
}
fn live_chat(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<bool> {
    Ok(crate::runs::owner_exists(c, owner, chat)?
        && !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?)
}
fn hash(raw: &str) -> String {
    crate::library::digest(raw.as_bytes())
}
fn bounded_digest(c: &Connection, sql: &str, owner: i64) -> rusqlite::Result<String> {
    let mut q = c.prepare(sql)?;
    let rows = q
        .query_map([owner], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 4096 || rows.iter().any(|v| v.len() > 4096) {
        return Err(invalid());
    }
    Ok(hash(&serde_json::to_string(&rows).map_err(|_| invalid())?))
}
fn item_digest(c: &Connection, item: i64, owner: i64) -> rusqlite::Result<String> {
    let raw:String=c.query_row("SELECT json_array(id,bot_id,kind,source_id,source_revision,due,title,recorded) FROM local_deadline_inbox WHERE id=? AND bot_id=?",params![item,owner],|r|r.get(0))?;
    if raw.len() > 4096 {
        return Err(invalid());
    }
    Ok(hash(&raw))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyEvidence {
    pub owner: i64,
    pub chat: i64,
    pub before: Option<Policy>,
    pub after: Policy,
    pub monitor_revision: Option<i64>,
    pub monitor_chat: Option<i64>,
    pub monitor_digest: Option<String>,
    pub pause_revision: i64,
    pub paused: bool,
    pub occurrence_digest: String,
    pub delivery_digest: String,
    pub action: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnableReview {
    pub evidence: PolicyEvidence,
    pub nonce: String,
    issued: u64,
    expires: u64,
}
fn evidence(
    c: &Connection,
    owner: i64,
    chat: i64,
    before: Option<Policy>,
    enabled: bool,
    now: i64,
) -> rusqlite::Result<PolicyEvidence> {
    if now < 0
        || policy(c, owner)? != before
        || !live_chat(c, owner, chat)?
        || before.is_some_and(|p| p.enabled == enabled)
        || (!enabled && before.is_none())
    {
        return Err(invalid());
    }
    let monitor = crate::deadline_inbox::monitor(c, owner)?;
    let pause = crate::dispatch_pause::get(c)?;
    if enabled
        && (pause.paused
            || !monitor.is_some_and(|m| m.enabled)
            || !live_chat(c, owner, monitor.ok_or_else(invalid)?.chat)?)
    {
        return Err(invalid());
    }
    let after_id: i64 = c.query_row(
        "SELECT coalesce(max(id),0) FROM local_deadline_inbox WHERE bot_id=?",
        [owner],
        |r| r.get(0),
    )?;
    let revision = before
        .map_or(Some(1), |p| p.revision.checked_add(1))
        .ok_or_else(invalid)?;
    let monitor_digest = monitor.map(|m| hash(&format!("{m:?}")));
    Ok(PolicyEvidence {
        owner,
        chat,
        before,
        after: Policy {
            owner,
            revision,
            enabled,
            after_id,
            next_due: now,
        },
        monitor_revision: monitor.map(|m| m.revision),
        monitor_chat: monitor.map(|m| m.chat),
        monitor_digest,
        pause_revision: pause.revision,
        paused: pause.paused,
        occurrence_digest: bounded_digest(
            c,
            "SELECT json_array(id,kind,source_id,source_revision,due,title,recorded,read,dismissed) FROM local_deadline_inbox WHERE bot_id=? ORDER BY id LIMIT 4097",
            owner,
        )?,
        delivery_digest: bounded_digest(
            c,
            "SELECT json_array(d.item_id,d.policy_revision,d.pause_revision,d.status,d.claimed_at,x.monitor_revision,x.monitor_chat,x.item_digest) FROM desktop_deadline_deliveries d LEFT JOIN desktop_alert_claim_context x ON x.item_id=d.item_id WHERE d.owner=? ORDER BY d.item_id LIMIT 4097",
            owner,
        )?,
        action: if enabled { "enable" } else { "disable" }.into(),
    })
}
fn preview_enable(
    c: &Connection,
    owner: i64,
    chat: i64,
    before: Option<Policy>,
    now: u64,
) -> rusqlite::Result<EnableReview> {
    let time = i64::try_from(now).map_err(|_| invalid())?;
    if !history_ready(c)?
        || c.query_row(
            "SELECT count(*) FROM desktop_alert_policy_history WHERE owner=?",
            [owner],
            |r| r.get::<_, i64>(0),
        )? >= 256
        || c.query_row(
            "SELECT count(*) FROM desktop_alert_policy_history",
            [],
            |r| r.get::<_, i64>(0),
        )? >= 16384
    {
        return Err(invalid());
    }
    Ok(EnableReview {
        evidence: evidence(c, owner, chat, before, true, time)?,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: now,
        expires: now.checked_add(300).ok_or_else(invalid)?,
    })
}
fn write_receipt(
    tx: &Transaction<'_>,
    e: &PolicyEvidence,
    nonce: &str,
    at: i64,
) -> rusqlite::Result<()> {
    if tx.query_row(
        "SELECT count(*) FROM desktop_alert_policy_history WHERE owner=?",
        [e.owner],
        |r| r.get::<_, i64>(0),
    )? >= 256
        || tx.query_row(
            "SELECT count(*) FROM desktop_alert_policy_history",
            [],
            |r| r.get::<_, i64>(0),
        )? >= 16384
    {
        return Err(invalid());
    }
    let raw = serde_json::to_string(e).map_err(|_| invalid())?;
    if tx.execute(
        "INSERT INTO desktop_alert_policy_history VALUES(?,?,?,?,?,?,?,?)",
        params![
            e.owner,
            e.after.revision,
            e.chat,
            e.action,
            nonce,
            at,
            raw,
            hash(&raw)
        ],
    )? != 1
    {
        return Err(invalid());
    }
    Ok(())
}
fn confirm_enable(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &EnableReview,
    nonce: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if nonce != r.nonce
        || now < r.issued
        || now >= r.expires
        || r.expires - r.issued != 300
        || r.evidence.owner != owner
        || r.evidence.chat != chat
    {
        return Err(invalid());
    }
    let fresh = preview_enable(tx, owner, chat, r.evidence.before, r.issued)?;
    if fresh.evidence != r.evidence {
        return Err(invalid());
    }
    let now = i64::try_from(now).map_err(|_| invalid())?;
    tx.execute_batch("SAVEPOINT desktop_alert_enable")?;
    let result = (|| {
        set(tx, owner, chat, r.evidence.before, true, now)?;
        let after = policy(tx, owner)?.ok_or_else(invalid)?;
        let mut e = r.evidence.clone();
        e.after = after;
        write_receipt(tx, &e, nonce, now)
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE desktop_alert_enable"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO desktop_alert_enable; RELEASE desktop_alert_enable")?;
            Err(e)
        }
    }
}
/// Safety disable never depends on receipt integrity/capacity. The policy transition remains exact.
fn disable(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    before: Policy,
    now: i64,
) -> rusqlite::Result<bool> {
    if !live_chat(tx, owner, chat)? || !before.enabled {
        return Err(invalid());
    }
    let e = evidence(tx, owner, chat, Some(before), false, now).ok();
    set(tx, owner, chat, Some(before), false, now)?;
    if let Some(e) = e {
        if let Ok(nonce) = crate::native_session_auth::nonce() {
            tx.execute_batch("SAVEPOINT desktop_alert_disable_receipt")?;
            match write_receipt(tx,&e,&nonce,now){
                Ok(())=>{tx.execute_batch("RELEASE desktop_alert_disable_receipt")?;return Ok(true);}
                Err(_)=>tx.execute_batch("ROLLBACK TO desktop_alert_disable_receipt; RELEASE desktop_alert_disable_receipt")?,
            }
        }
    }
    Ok(false)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyReceipt {
    pub evidence: PolicyEvidence,
    pub at: i64,
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryRow {
    pub item: i64,
    pub policy_revision: i64,
    pub pause_revision: i64,
    pub claimed_at: i64,
    pub status: String,
    pub monitor_revision: Option<i64>,
    pub monitor_chat: Option<i64>,
    pub digest: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub policy: Vec<PolicyReceipt>,
    pub deliveries: Vec<DeliveryRow>,
    pub current: Option<Policy>,
    pub delivery_count: usize,
}
fn inspect(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<History> {
    if !live_chat(c, owner, chat)? || !history_ready(c)? {
        return Err(invalid());
    }
    let current = policy(c, owner)?;
    let mut q=c.prepare("SELECT revision,chat,action,recorded,evidence,digest FROM desktop_alert_policy_history WHERE owner=? ORDER BY revision DESC LIMIT 257")?;
    let mut rows = q.query([owner])?;
    let mut receipts = vec![];
    while let Some(r) = rows.next()? {
        let raw: String = r.get(4)?;
        let digest: String = r.get(5)?;
        let at: i64 = r.get(3)?;
        let e: PolicyEvidence = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if receipts.len() >= 256
            || raw.len() > 16384
            || hash(&raw) != digest
            || e.owner != owner
            || e.chat != r.get::<_, i64>(1)?
            || e.after.owner != owner
            || e.after.revision != r.get::<_, i64>(0)?
            || e.action != r.get::<_, String>(2)?
            || e.after.enabled != (e.action == "enable")
            || e.after.next_due != at
            || e.before.map_or(Some(1), |p| p.revision.checked_add(1)) != Some(e.after.revision)
            || current.is_none_or(|p| p.revision < e.after.revision)
        {
            return Err(invalid());
        }
        receipts.push(PolicyReceipt {
            evidence: e,
            at,
            digest,
        });
    }
    let delivery_count: usize = c.query_row(
        "SELECT count(*) FROM desktop_deadline_deliveries WHERE owner=?",
        [owner],
        |r| r.get(0),
    )?;
    if delivery_count > 4096 {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT d.item_id,d.policy_revision,d.pause_revision,d.claimed_at,d.status,x.monitor_revision,x.monitor_chat,x.item_digest,x.owner FROM desktop_deadline_deliveries d LEFT JOIN desktop_alert_claim_context x ON x.item_id=d.item_id WHERE d.owner=? ORDER BY d.item_id DESC LIMIT 200")?;
    let mut rows = q.query([owner])?;
    let mut deliveries = vec![];
    while let Some(r) = rows.next()? {
        let d = DeliveryRow {
            item: r.get(0)?,
            policy_revision: r.get(1)?,
            pause_revision: r.get(2)?,
            claimed_at: r.get(3)?,
            status: r.get(4)?,
            monitor_revision: r.get(5)?,
            monitor_chat: r.get(6)?,
            digest: r.get(7)?,
        };
        let context_owner: Option<i64> = r.get(8)?;
        if d.item <= 0
            || d.policy_revision <= 0
            || d.pause_revision <= 0
            || d.claimed_at < 0
            || !matches!(d.status.as_str(), "unknown" | "accepted")
        {
            return Err(invalid());
        }
        let exact = item_digest(c, d.item, owner)?;
        if let Some(digest) = &d.digest {
            if *digest != exact
                || context_owner != Some(owner)
                || d.monitor_revision.is_none_or(|x| x <= 0)
                || d.monitor_chat.is_none_or(|x| x < 0)
            {
                return Err(invalid());
            }
        } else if context_owner.is_some()
            || d.monitor_revision.is_some()
            || d.monitor_chat.is_some()
        {
            return Err(invalid());
        }
        deliveries.push(d);
    }
    Ok(History {
        policy: receipts,
        deliveries,
        current,
        delivery_count,
    })
}
fn claim(tx: &Transaction<'_>, now: i64) -> rusqlite::Result<Option<Claim>> {
    let pause = crate::dispatch_pause::get(tx)?;
    if pause.paused || now < 0 {
        return Ok(None);
    }
    let raw:Option<(i64,i64,i64)>=tx.query_row("SELECT i.id,p.owner,p.revision FROM desktop_deadline_policies p JOIN deadline_monitor_policies m ON m.bot_id=p.owner AND m.enabled=1 JOIN local_deadline_inbox i ON i.bot_id=p.owner AND i.id>p.after_id AND i.read=0 AND i.dismissed=0 WHERE p.enabled=1 AND p.next_due<=? AND EXISTS(SELECT 1 FROM chats WHERE id=m.chat_id AND bot_id=p.owner AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id)) AND NOT EXISTS(SELECT 1 FROM desktop_deadline_deliveries d WHERE d.item_id=i.id) ORDER BY p.next_due,i.id LIMIT 1",[now],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    let Some((item, owner, policy)) = raw else {
        return Ok(None);
    };
    let monitor = crate::deadline_inbox::monitor(tx, owner)?.ok_or_else(invalid)?;
    if !monitor.enabled || !live_chat(tx, owner, monitor.chat)? {
        return Ok(None);
    }
    let digest = item_digest(tx, item, owner)?;
    // Reserve as unknown before I/O, so process death cannot duplicate a popup.
    tx.execute(
        "INSERT INTO desktop_deadline_deliveries VALUES(?,?,?,?,'unknown',?)",
        params![item, owner, policy, pause.revision, now],
    )?;
    tx.execute(
        "INSERT INTO desktop_alert_claim_context VALUES(?,?,?,?,?)",
        params![item, owner, monitor.revision, monitor.chat, digest],
    )?;
    tx.execute(
        "UPDATE desktop_deadline_policies SET next_due=? WHERE owner=? AND revision=?",
        params![now.checked_add(60).ok_or_else(invalid)?, owner, policy],
    )?;
    Ok(Some(Claim {
        item,
        owner,
        policy,
        pause: pause.revision,
        monitor: monitor.revision,
        monitor_chat: monitor.chat,
    }))
}
fn still_current(c: &Connection, r: Claim) -> rusqlite::Result<bool> {
    let p = crate::dispatch_pause::get(c)?;
    Ok(!p.paused&&p.revision==r.pause&&policy(c,r.owner)?.is_some_and(|p|p.enabled&&p.revision==r.policy)&&crate::deadline_inbox::monitor(c,r.owner)?.is_some_and(|m|m.enabled&&m.revision==r.monitor&&m.chat==r.monitor_chat)&&live_chat(c,r.owner,r.monitor_chat)?&&c.query_row("SELECT EXISTS(SELECT 1 FROM desktop_alert_claim_context WHERE item_id=? AND owner=? AND monitor_revision=? AND monitor_chat=? AND item_digest=? AND EXISTS(SELECT 1 FROM desktop_deadline_deliveries d WHERE d.item_id=desktop_alert_claim_context.item_id AND d.owner=? AND d.policy_revision=? AND d.pause_revision=? AND d.status='unknown'))",params![r.item,r.owner,r.monitor,r.monitor_chat,item_digest(c,r.item,r.owner)?,r.owner,r.policy,r.pause],|v|v.get::<_,bool>(0))?&&c.query_row("SELECT EXISTS(SELECT 1 FROM local_deadline_inbox WHERE id=? AND bot_id=? AND read=0 AND dismissed=0)",params![r.item,r.owner],|r|r.get::<_,bool>(0))?)
}
fn finish(tx: &Transaction<'_>, r: Claim, accepted: bool) -> rusqlite::Result<()> {
    if accepted && still_current(tx, r)? {
        tx.execute("UPDATE desktop_deadline_deliveries SET status='accepted' WHERE item_id=? AND owner=? AND policy_revision=? AND pause_revision=? AND status='unknown'",params![r.item,r.owner,r.policy,r.pause])?;
    }
    Ok(())
}
fn submit() -> bool {
    // Constant message only; no private content is sent to the desktop daemon.
    let Ok(mut child) = Command::new("/usr/bin/notify-send")
        .args([
            "--app-name=T.A.R.A.",
            "--expire-time=5000",
            "T.A.R.A. reminder",
            "A reviewed local deadline is due. Open Activity to see details.",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}
pub fn tick(c: &mut Connection, now: i64) -> rusqlite::Result<bool> {
    tick_with(c, now, submit)
}
fn tick_with(c: &mut Connection, now: i64, send: impl FnOnce() -> bool) -> rusqlite::Result<bool> {
    // Avoid a write transaction on idle polls.
    let due:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM desktop_deadline_policies p JOIN local_deadline_inbox i ON i.bot_id=p.owner AND i.id>p.after_id JOIN deadline_monitor_policies m ON m.bot_id=p.owner AND m.enabled=1 WHERE p.enabled=1 AND p.next_due<=? AND i.read=0 AND i.dismissed=0 AND NOT EXISTS(SELECT 1 FROM desktop_deadline_deliveries d WHERE d.item_id=i.id))",[now],|r|r.get(0))?;
    if !due {
        return Ok(false);
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let r = claim(&tx, now)?;
    tx.commit()?;
    let Some(r) = r else {
        return Ok(false);
    };
    let accepted = still_current(c, r)? && send();
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    finish(&tx, r, accepted)?;
    tx.commit()?;
    Ok(true)
}
pub fn counts(c: &Connection, owner: i64) -> rusqlite::Result<(i64, i64)> {
    c.query_row("SELECT coalesce(sum(status='accepted'),0),coalesce(sum(status='unknown'),0) FROM desktop_deadline_deliveries WHERE owner=?",[owner],|r|Ok((r.get(0)?,r.get(1)?)))
}
impl crate::app::State {
    pub fn clear_desktop_alert_review(&mut self) {
        self.desktop_alert_review = None;
        self.desktop_alert_history = None;
    }
    fn desktop_scope(&self, owner: i64, chat: i64) -> bool {
        self.live_allowed()
            && self.active_bot_id() == owner
            && self.current().id == chat
            && !self.current().archived
            && self.activity_tab == 3
            && (self.show_activity || self.mobile_pane == crate::app::MobilePane::Activity)
    }
    pub fn toggle_desktop_deadline_alert(&mut self) {
        self.clear_desktop_alert_review();
        let owner = self.active_bot_id();
        let chat = self.current().id;
        if !self.desktop_scope(owner, chat) {
            return;
        }
        let expected = self.desktop_alert_policy.filter(|p| p.owner == owner);
        if let Some(before) = expected.filter(|p| p.enabled) {
            self.checkpoint();
            if !self.backend_snapshot_ready() {
                return;
            }
            let res = self.store.as_mut().unwrap().intelligence_write(|tx| {
                disable(tx, owner, chat, before, crate::runs::unix_now() as i64)
            });
            self.refresh_deadline_inbox();
            self.deadline_notice = Some(
                match res {
                    Ok(true) => "Desktop alerts disabled; transition recorded.",
                    Ok(false) => "Desktop alerts disabled; supplementary history unavailable.",
                    Err(_) => "Policy changed or unavailable; refresh.",
                }
                .into(),
            );
        } else {
            match preview_enable(self.store.as_ref().unwrap().connection(),owner,chat,expected,crate::runs::unix_now()){
                Ok(r)=>self.desktop_alert_review=Some((r,Instant::now()+Duration::from_secs(300))),
                Err(_)=>self.deadline_notice=Some("Exact enable review unavailable; check monitoring, pause and history capacity.".into()),
            }
        }
    }
    pub fn confirm_desktop_alert_enable(&mut self, nonce: &str) {
        if !self
            .desktop_alert_review
            .as_ref()
            .is_some_and(|(r, _)| r.nonce == nonce)
        {
            return;
        }
        let (r, until) = self.desktop_alert_review.take().unwrap();
        let owner = r.evidence.owner;
        let chat = r.evidence.chat;
        if !self.desktop_scope(owner, chat) || Instant::now() >= until {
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
            .intelligence_write(|tx| {
                confirm_enable(tx, owner, chat, &r, nonce, crate::runs::unix_now())
            })
            .is_ok();
        self.refresh_deadline_inbox();
        self.deadline_notice = Some(
            if ok {
                "Reviewed generic local desktop alerts enabled for future snapshots only."
            } else {
                "Exact monitor/policy/pause/occurrence evidence changed or expired."
            }
            .into(),
        );
    }
    pub fn inspect_desktop_alert_history(&mut self) {
        self.desktop_alert_history = None;
        let owner = self.active_bot_id();
        let chat = self.current().id;
        if !self.desktop_scope(owner, chat) {
            return;
        }
        match inspect(self.store.as_ref().unwrap().connection(), owner, chat) {
            Ok(h) => self.desktop_alert_history = Some((owner, chat, h)),
            Err(_) => {
                self.deadline_notice = Some("Desktop alert history unavailable or invalid.".into())
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (std::path::PathBuf, crate::storage::Store, i64) {
        let path = std::env::temp_dir().join(format!(
            "tara-alert-review-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        store
            .intelligence_write(|tx| {
                crate::deadline_inbox::set_monitor(tx, 0, chat, None, true, 100)
            })
            .unwrap();
        (path, store, chat)
    }
    #[test]
    fn reviewed_enable_exact_scope_pause_cursor_expiry_and_restart() {
        let (path, mut store, chat) = fixture();
        let r = preview_enable(store.connection(), 0, chat, None, 100).unwrap();
        for (owner, scope, nonce, at) in [
            (1, chat, r.nonce.as_str(), 101),
            (0, chat + 1, r.nonce.as_str(), 101),
            (0, chat, "wrong", 101),
            (0, chat, r.nonce.as_str(), 400),
        ] {
            assert!(
                store
                    .intelligence_write(|tx| confirm_enable(tx, owner, scope, &r, nonce, at))
                    .is_err()
            );
        }
        store.connection().execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(0,'project',1,1,99,'Old private fixture',100)",[]).unwrap();
        assert!(
            store
                .intelligence_write(|tx| confirm_enable(tx, 0, chat, &r, &r.nonce, 101))
                .is_err()
        );
        let r = preview_enable(store.connection(), 0, chat, None, 101).unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, true).unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, false).unwrap();
        assert!(
            store
                .intelligence_write(|tx| confirm_enable(tx, 0, chat, &r, &r.nonce, 102))
                .is_err()
        );
        let r = preview_enable(store.connection(), 0, chat, None, 102).unwrap();
        store
            .intelligence_write(|tx| confirm_enable(tx, 0, chat, &r, &r.nonce, 103))
            .unwrap();
        assert_eq!(policy(store.connection(), 0).unwrap().unwrap().after_id, 1);
        assert!(
            store
                .intelligence_write(|tx| confirm_enable(tx, 0, chat, &r, &r.nonce, 104))
                .is_err()
        );
        let h = inspect(store.connection(), 0, chat).unwrap();
        assert_eq!(h.policy.len(), 1);
        assert_eq!(h.policy[0].evidence.action, "enable");
        assert!(inspect(store.connection(), 1, chat).is_err());
        drop(store);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = state.store.unwrap();
        assert_eq!(inspect(store.connection(), 0, chat).unwrap(), h);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn reviewed_enable_receipt_failure_atomic_disable_still_safe() {
        let (path, mut store, chat) = fixture();
        let r = preview_enable(store.connection(), 0, chat, None, 100).unwrap();
        store.connection().execute_batch("CREATE TRIGGER fixture_policy_failure BEFORE INSERT ON desktop_alert_policy_history BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        store
            .intelligence_write(|tx| {
                assert!(confirm_enable(tx, 0, chat, &r, &r.nonce, 101).is_err());
                Ok(())
            })
            .unwrap();
        assert_eq!(policy(store.connection(), 0).unwrap(), None);
        store
            .connection()
            .execute_batch("DROP TRIGGER fixture_policy_failure")
            .unwrap();
        store
            .intelligence_write(|tx| confirm_enable(tx, 0, chat, &r, &r.nonce, 101))
            .unwrap();
        let p = policy(store.connection(), 0).unwrap().unwrap();
        store.connection().execute_batch("CREATE TRIGGER fixture_policy_failure BEFORE INSERT ON desktop_alert_policy_history BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        assert!(
            !store
                .intelligence_write(|tx| disable(tx, 0, chat, p, 102))
                .unwrap()
        );
        assert!(!policy(store.connection(), 0).unwrap().unwrap().enabled);
        assert_eq!(
            inspect(store.connection(), 0, chat).unwrap().policy.len(),
            1
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn delivery_history_context_nonreplay_and_generation_fence() {
        let (path, mut store, chat) = fixture();
        let r = preview_enable(store.connection(), 0, chat, None, 100).unwrap();
        store
            .intelligence_write(|tx| confirm_enable(tx, 0, chat, &r, &r.nonce, 100))
            .unwrap();
        store.connection().execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(0,'project',1,1,99,'Synthetic deadline',100),(0,'project',2,1,100,'Other',100)",[]).unwrap();
        drop(store);
        let mut c = Connection::open(&path).unwrap();
        assert!(tick_with(&mut c, 100, || true).unwrap());
        let tx = c.transaction().unwrap();
        let r = claim(&tx, 160).unwrap().unwrap();
        tx.commit().unwrap();
        let tx = c.transaction().unwrap();
        let m = crate::deadline_inbox::monitor(&tx, 0).unwrap();
        crate::deadline_inbox::set_monitor(&tx, 0, chat, m, false, 160).unwrap();
        let m = crate::deadline_inbox::monitor(&tx, 0).unwrap();
        crate::deadline_inbox::set_monitor(&tx, 0, chat, m, true, 161).unwrap();
        assert!(!still_current(&tx, r).unwrap());
        finish(&tx, r, true).unwrap();
        tx.commit().unwrap();
        let h = inspect(&c, 0, chat).unwrap();
        assert_eq!(h.delivery_count, 2);
        assert_eq!(h.deliveries[0].status, "unknown");
        assert_eq!(h.deliveries[1].status, "accepted");
        assert!(
            h.deliveries
                .iter()
                .all(|d| d.digest.is_some() && d.monitor_revision == Some(1))
        );
        assert!(!tick_with(&mut c, 300, || panic!("replay")).unwrap());
        assert!(
            c.execute(
                "DELETE FROM desktop_deadline_deliveries WHERE item_id=?",
                [r.item]
            )
            .is_err()
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn opt_in_new_only_no_duplicate_and_unknown_not_replayed() {
        let path = std::env::temp_dir().join(format!(
            "tara-alert-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        store.intelligence_write(|tx|{
        crate::deadline_inbox::set_monitor(tx,0,chat,None,true,100)?;
        tx.execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(0,'project',1,1,99,'Old synthetic',100)",[])?;
        set(tx,0,chat,None,true,100)?;
        tx.execute("INSERT INTO local_deadline_inbox(bot_id,kind,source_id,source_revision,due,title,recorded) VALUES(0,'project',2,1,100,'New synthetic',100),(0,'project',3,1,100,'Other synthetic',100)",[])?;Ok(())
    }).unwrap();
        drop(store);
        let mut c = Connection::open(&path).unwrap();
        assert!(tick_with(&mut c, 100, || true).unwrap());
        assert_eq!(counts(&c, 0).unwrap(), (1, 0));
        assert!(!tick_with(&mut c, 100, || panic!()).unwrap());
        assert!(tick_with(&mut c, 160, || false).unwrap());
        assert_eq!(counts(&c, 0).unwrap(), (1, 1));
        assert!(!tick_with(&mut c, 220, || panic!()).unwrap());
        let tx = c.transaction().unwrap();
        let p = policy(&tx, 0).unwrap();
        set(&tx, 0, chat, p, false, 220).unwrap();
        tx.commit().unwrap();
        assert_eq!(counts(&c, 1).unwrap(), (0, 0));
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
}
