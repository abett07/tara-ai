//! Opt-in generic local desktop notification. No private titles or remote I/O.
//! A successful notify-send exit is only local submission evidence, not proof
//! that a human saw the notification. Never replay an interrupted claim.
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS desktop_deadline_policies(owner INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),enabled INTEGER NOT NULL CHECK(enabled IN(0,1)),after_id INTEGER NOT NULL CHECK(after_id>=0),next_due INTEGER NOT NULL CHECK(next_due>=0));
    CREATE TABLE IF NOT EXISTS desktop_deadline_deliveries(item_id INTEGER PRIMARY KEY REFERENCES local_deadline_inbox(id),owner INTEGER NOT NULL,policy_revision INTEGER NOT NULL,pause_revision INTEGER NOT NULL,status TEXT NOT NULL CHECK(status IN('unknown','accepted')),claimed_at INTEGER NOT NULL);")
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
pub fn set(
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
fn claim(tx: &Transaction<'_>, now: i64) -> rusqlite::Result<Option<Claim>> {
    let pause = crate::dispatch_pause::get(tx)?;
    if pause.paused || now < 0 {
        return Ok(None);
    }
    let raw:Option<(i64,i64,i64)>=tx.query_row("SELECT i.id,p.owner,p.revision FROM desktop_deadline_policies p JOIN deadline_monitor_policies m ON m.bot_id=p.owner AND m.enabled=1 JOIN local_deadline_inbox i ON i.bot_id=p.owner AND i.id>p.after_id AND i.read=0 AND i.dismissed=0 WHERE p.enabled=1 AND p.next_due<=? AND EXISTS(SELECT 1 FROM bots WHERE id=p.owner) AND NOT EXISTS(SELECT 1 FROM desktop_deadline_deliveries d WHERE d.item_id=i.id) ORDER BY p.next_due,i.id LIMIT 1",[now],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    let Some((item, owner, policy)) = raw else {
        return Ok(None);
    };
    // Reserve as unknown before I/O, so process death cannot duplicate a popup.
    tx.execute(
        "INSERT INTO desktop_deadline_deliveries VALUES(?,?,?,?,'unknown',?)",
        params![item, owner, policy, pause.revision, now],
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
    }))
}
fn still_current(c: &Connection, r: Claim) -> rusqlite::Result<bool> {
    let p = crate::dispatch_pause::get(c)?;
    Ok(!p.paused&&p.revision==r.pause&&policy(c,r.owner)?.is_some_and(|p|p.enabled&&p.revision==r.policy)&&crate::deadline_inbox::monitor(c,r.owner)?.is_some_and(|m|m.enabled)&&c.query_row("SELECT EXISTS(SELECT 1 FROM local_deadline_inbox WHERE id=? AND bot_id=? AND read=0 AND dismissed=0)",params![r.item,r.owner],|r|r.get::<_,bool>(0))?)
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
    pub fn toggle_desktop_deadline_alert(&mut self) {
        if !self.live_allowed() {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let expected = self.desktop_alert_policy.filter(|p| p.owner == owner);
        let enable = !expected.is_some_and(|p| p.enabled);
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            set(
                tx,
                owner,
                chat,
                expected,
                enable,
                crate::runs::unix_now() as i64,
            )
        });
        self.deadline_notice = Some(
            if result.is_ok() {
                if enable {
                    "Generic desktop alerts enabled for future deadline snapshots only."
                } else {
                    "Desktop alerts disabled."
                }
            } else {
                "Enable persistent monitoring first, unpause, or refresh the changed policy."
            }
            .into(),
        );
        self.refresh_deadline_inbox();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
