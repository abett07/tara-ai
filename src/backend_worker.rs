//! Bounded worker bookkeeping over existing approved run claims.
//! This module never creates approvals, calls providers, or schedules external actions.
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    pub run: i64,
    pub worker: String,
    pub token: String,
    pub until: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Failed,
    Unknown,
}
impl Outcome {
    fn key(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }
}

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn valid_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn time(now: i64) -> rusqlite::Result<()> {
    if !(1..=253_402_300_000).contains(&now) {
        return Err(invalid());
    }
    Ok(())
}

/// Additive tables only. The lead calls this after its existing agent_runs migration.
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS backend_worker_leases(
        run_id INTEGER PRIMARY KEY REFERENCES agent_runs(id),
        worker TEXT NOT NULL, token TEXT NOT NULL UNIQUE, run_claim TEXT NOT NULL,
        lease_until INTEGER NOT NULL, hard_until INTEGER NOT NULL,
        status TEXT NOT NULL CHECK(status IN ('running','cancel_requested','completed','failed','unknown')),
        last_at INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS backend_worker_reconciliations(
        run_id INTEGER PRIMARY KEY REFERENCES backend_worker_leases(run_id),
        owner INTEGER NOT NULL,evidence TEXT NOT NULL,at INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS backend_worker_events(
        id INTEGER PRIMARY KEY,run_id INTEGER NOT NULL REFERENCES backend_worker_leases(run_id),
        event TEXT NOT NULL,at INTEGER NOT NULL
    );
    CREATE UNIQUE INDEX IF NOT EXISTS backend_worker_dispatch_once
        ON backend_worker_events(run_id,event) WHERE event='dispatched';")
}

/// Attach only AFTER runs::execute_with_capacity returned this exact live claim.
/// The run claim is checked transactionally; never infer permission from a queue row.
pub fn attach(
    c: &mut Connection,
    run: i64,
    run_claim: &str,
    worker: &str,
    now: i64,
) -> rusqlite::Result<Lease> {
    time(now)?;
    if run <= 0 || !valid_id(run_claim) || !valid_id(worker) {
        return Err(invalid());
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let hard: Option<i64> = tx.query_row(
        "SELECT lease_until FROM agent_runs WHERE id=? AND status='running' AND claim=? AND lease_until>?",
        params![run,run_claim,now], |r|r.get(0)
    ).optional()?;
    let hard = hard.filter(|v| *v <= now + 3600).ok_or_else(invalid)?;
    // Unknown or cancellation retains a slot: the external work may still be alive.
    let occupied: i64 = tx.query_row(
        "SELECT count(*) FROM backend_worker_leases w WHERE status IN ('running','cancel_requested','unknown') AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=w.run_id)",
        [], |r|r.get(0)
    )?;
    if occupied >= 2 {
        return Err(invalid());
    }
    let token: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    let until = (now + 30).min(hard);
    tx.execute(
        "INSERT INTO backend_worker_leases VALUES(?,?,?,?,?,?,'running',?)",
        params![run, worker, token, run_claim, until, hard, now],
    )?;
    tx.execute(
        "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,'attached',?)",
        params![run, now],
    )?;
    tx.commit()?;
    Ok(Lease {
        run,
        worker: worker.into(),
        token,
        until,
    })
}

/// Returns false on stale/revoked/cancelled authority. Cannot extend the original run lease.
pub fn heartbeat(c: &mut Connection, lease: &mut Lease, now: i64) -> rusqlite::Result<bool> {
    time(now)?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let n=tx.execute("UPDATE backend_worker_leases SET lease_until=min(?+30,hard_until),last_at=?
        WHERE run_id=? AND worker=? AND token=? AND status='running' AND lease_until>? AND last_at<=?
        AND EXISTS(SELECT 1 FROM agent_runs r WHERE r.id=run_id AND r.status='running'
            AND r.claim=run_claim AND r.lease_until>?)",
        params![now,now,lease.run,lease.worker,lease.token,now,now,now])?;
    if n == 1 {
        lease.until = tx.query_row(
            "SELECT lease_until FROM backend_worker_leases WHERE run_id=?",
            [lease.run],
            |r| r.get(0),
        )?;
    }
    tx.commit()?;
    Ok(n == 1)
}

/// Owner cancellation is an instruction to stop, never proof that the side effect did not happen.
pub fn request_cancel(
    c: &mut Connection,
    run: i64,
    owner: i64,
    now: i64,
) -> rusqlite::Result<bool> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let changed = request_cancel_in(&tx, run, owner, now)?;
    tx.commit()?;
    Ok(changed)
}
pub(crate) fn request_cancel_in(
    tx: &rusqlite::Transaction<'_>,
    run: i64,
    owner: i64,
    now: i64,
) -> rusqlite::Result<bool> {
    time(now)?;
    let n = tx.execute(
        "UPDATE backend_worker_leases SET status='cancel_requested',last_at=?
        WHERE run_id=? AND status='running' AND last_at<=?
        AND EXISTS(SELECT 1 FROM agent_runs r WHERE r.id=run_id AND r.bot_id=?)",
        params![now, run, now, owner],
    )?;
    if n == 1 {
        use crate::team_batches::specialist_execution as specialist;
        if specialist::has_claim(&tx, run)? {
            let (batch_owner, batch) = specialist::target(&tx, run)?.ok_or_else(invalid)?;
            let claim: String = tx.query_row(
                "SELECT run_claim FROM backend_worker_leases WHERE run_id=?",
                [run],
                |r| r.get(0),
            )?;
            specialist::request_cancel(&tx, batch_owner, batch, run, &claim, now)?;
        }
        tx.execute(
            "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,'cancel_requested',?)",
            params![run, now],
        )?;
    }
    Ok(n == 1)
}

/// Recovery quarantines leases and returns run IDs for the lead's existing unknown/plan transition.
/// It never requeues anything. A quarantined slot stays occupied until human reconciliation.
pub fn recover(c: &mut Connection, now: i64) -> rusqlite::Result<Vec<i64>> {
    time(now)?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let ids = {
        let mut q=tx.prepare("SELECT run_id FROM backend_worker_leases WHERE status IN ('running','cancel_requested') AND lease_until<=? ORDER BY run_id LIMIT 2")?;
        q.query_map([now], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?
    };
    for run in &ids {
        tx.execute(
            "UPDATE backend_worker_leases SET status='unknown',last_at=? WHERE run_id=?",
            params![now, run],
        )?;
        tx.execute(
            "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,'unknown',?)",
            params![run, now],
        )?;
    }
    tx.commit()?;
    Ok(ids)
}

/// Fence a completion before lead runs::finish_reason. No late or cancelled success is accepted.
/// The caller still must use the original run claim to atomically persist the authoritative result.
pub fn finish(
    c: &mut Connection,
    lease: &Lease,
    outcome: Outcome,
    now: i64,
) -> rusqlite::Result<bool> {
    time(now)?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let n=tx.execute("UPDATE backend_worker_leases SET status=?,last_at=?
        WHERE run_id=? AND worker=? AND token=? AND status='running' AND lease_until>? AND last_at<=?
        AND EXISTS(SELECT 1 FROM agent_runs r WHERE r.id=run_id AND r.status='running'
            AND r.claim=run_claim AND r.lease_until>?)",
        params![outcome.key(),now,lease.run,lease.worker,lease.token,now,now,now])?;
    if n == 1 {
        tx.execute(
            "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,?,?)",
            params![lease.run, outcome.key(), now],
        )?;
    }
    tx.commit()?;
    Ok(n == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE agent_runs(id INTEGER PRIMARY KEY,bot_id INTEGER,status TEXT,claim TEXT,lease_until INTEGER);").unwrap();
        migrate(&c).unwrap();
        {
            let tx = c.transaction().unwrap();
            crate::team_batches::migrate(&tx).unwrap();
            tx.commit().unwrap();
        }
        for n in 1..=4 {
            c.execute(
                "INSERT INTO agent_runs VALUES(?,?,'running',?,500)",
                params![n, n, format!("{n:032x}")],
            )
            .unwrap();
        }
        c
    }
    #[test]
    fn exact_claim_capacity_and_no_replay() {
        let mut c = db();
        assert!(attach(&mut c, 1, &"f".repeat(32), &"a".repeat(32), 100).is_err());
        let a = attach(&mut c, 1, &format!("{:032x}", 1), &"a".repeat(32), 100).unwrap();
        assert!(attach(&mut c, 1, &format!("{:032x}", 1), &"b".repeat(32), 100).is_err());
        let _b = attach(&mut c, 2, &format!("{:032x}", 2), &"b".repeat(32), 100).unwrap();
        assert!(attach(&mut c, 3, &format!("{:032x}", 3), &"c".repeat(32), 100).is_err());
        assert!(finish(&mut c, &a, Outcome::Completed, 110).unwrap());
        assert!(!finish(&mut c, &a, Outcome::Completed, 111).unwrap());
        assert!(attach(&mut c, 1, &format!("{:032x}", 1), &"c".repeat(32), 111).is_err());
        assert!(attach(&mut c, 3, &format!("{:032x}", 3), &"c".repeat(32), 111).is_ok());
    }
    #[test]
    fn dispatch_is_fenced_once_and_terminal_results_are_bounded() {
        let mut c = db();
        let a = attach(&mut c, 1, &format!("{:032x}", 1), &"a".repeat(32), 100).unwrap();
        let task = dispatch(&mut c, &a, 101, std::time::Duration::from_secs(1), |_| {
            Ok("synthetic completed output".into())
        })
        .unwrap();
        assert!(
            dispatch(
                &mut c,
                &a,
                102,
                std::time::Duration::from_secs(1),
                |_| panic!("must not dispatch")
            )
            .is_err()
        );
        let start = std::time::Instant::now();
        loop {
            match task.poll() {
                Poll::Pending if start.elapsed() < std::time::Duration::from_secs(1) => {
                    std::thread::yield_now()
                }
                Poll::Finished(Ok(value)) => {
                    assert_eq!(value, "synthetic completed output");
                    break;
                }
                _ => panic!("expected completed local callback"),
            }
        }
        assert!(finish(&mut c, &a, Outcome::Unknown, 103).unwrap());
    }

    #[test]
    fn concurrent_connections_cannot_attach_the_same_run_and_restart_cannot_replay() {
        use std::sync::{Arc, Barrier};
        let path = std::env::temp_dir().join(format!(
            "tara-worker-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let c = Connection::open(&path).unwrap();
        c.execute_batch("CREATE TABLE agent_runs(id INTEGER PRIMARY KEY,bot_id INTEGER,status TEXT,claim TEXT,lease_until INTEGER);").unwrap();
        migrate(&c).unwrap();
        c.execute(
            "INSERT INTO agent_runs VALUES(1,1,'running',?,500)",
            [format!("{:032x}", 1)],
        )
        .unwrap();
        drop(c);
        let gate = Arc::new(Barrier::new(2));
        let threads: Vec<_> = (0..2)
            .map(|i| {
                let path = path.clone();
                let gate = gate.clone();
                std::thread::spawn(move || {
                    let mut c = Connection::open(path).unwrap();
                    c.busy_timeout(std::time::Duration::from_secs(2)).unwrap();
                    gate.wait();
                    attach(
                        &mut c,
                        1,
                        &format!("{:032x}", 1),
                        &format!("{:032x}", i + 10),
                        100,
                    )
                    .is_ok()
                })
            })
            .collect();
        assert_eq!(
            threads
                .into_iter()
                .map(|t| usize::from(t.join().unwrap()))
                .sum::<usize>(),
            1
        );
        let mut c = Connection::open(&path).unwrap();
        assert_eq!(recover(&mut c, 130).unwrap(), vec![1]);
        assert!(attach(&mut c, 1, &format!("{:032x}", 1), &"c".repeat(32), 131).is_err());
        drop(c);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn cancellation_recovery_and_heartbeat_fence() {
        let mut c = db();
        let mut a = attach(&mut c, 1, &format!("{:032x}", 1), &"a".repeat(32), 100).unwrap();
        assert!(!request_cancel(&mut c, 1, 2, 101).unwrap());
        assert!(heartbeat(&mut c, &mut a, 120).unwrap());
        assert_eq!(a.until, 150);
        assert!(!heartbeat(&mut c, &mut a, 119).unwrap());
        assert!(request_cancel(&mut c, 1, 1, 121).unwrap());
        assert!(!heartbeat(&mut c, &mut a, 122).unwrap());
        assert!(!finish(&mut c, &a, Outcome::Completed, 122).unwrap());
        assert_eq!(recover(&mut c, 150).unwrap(), vec![1]);
        assert_eq!(recover(&mut c, 151).unwrap(), Vec::<i64>::new());
        assert!(!finish(&mut c, &a, Outcome::Failed, 151).unwrap());
        assert_eq!(
            c.query_row("SELECT status FROM agent_runs WHERE id=1", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "running"
        );
    }
}

/// One explicitly dispatched callback. Cancellation is cooperative; unknown work is
/// quarantined rather than freed/replayed. No daemon, provider, or arbitrary shell launcher.
pub struct Task {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    result: std::sync::mpsc::Receiver<Result<String, String>>,
    deadline: std::time::Instant,
}
pub enum Poll {
    Pending,
    Finished(Result<String, String>),
    Unknown,
}
impl Drop for Task {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
    }
}
/// Dispatch at most once for an attached claim. Registration/selection remains lead-owned.
pub fn dispatch(
    c: &mut Connection,
    lease: &Lease,
    now: i64,
    budget: std::time::Duration,
    execute: impl FnOnce(std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<String, String>
    + Send
    + 'static,
) -> rusqlite::Result<Task> {
    time(now)?;
    if budget.is_zero() || budget > std::time::Duration::from_secs(300) {
        return Err(invalid());
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let allowed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM backend_worker_leases w
        JOIN agent_runs r ON r.id=w.run_id WHERE w.run_id=? AND w.worker=? AND w.token=?
        AND w.status='running' AND w.lease_until>? AND w.last_at<=? AND w.hard_until>=?
        AND r.status='running' AND r.claim=w.run_claim AND r.lease_until>?)",
        params![
            lease.run,
            lease.worker,
            lease.token,
            now,
            now,
            now + budget.as_secs() as i64 + 1,
            now
        ],
        |r| r.get(0),
    )?;
    if !allowed {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,'dispatched',?)",
        params![lease.run, now],
    )?;
    tx.commit()?;
    Task::spawn(budget, execute).map_err(|_| invalid())
}

impl Task {
    /// Call only after attach/heartbeat succeeds and the lead authorizes this registered executor.
    fn spawn(
        budget: std::time::Duration,
        execute: impl FnOnce(std::sync::Arc<std::sync::atomic::AtomicBool>) -> Result<String, String>
        + Send
        + 'static,
    ) -> Result<Self, &'static str> {
        if budget.is_zero() || budget > std::time::Duration::from_secs(300) {
            return Err("invalid worker budget");
        }
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let (sender, result) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("tara-authorized-worker".into())
            .spawn(move || {
                // Panics drop the sender and become Unknown. Do not interpret a partial result as success.
                let value = execute(flag);
                let bounded = match value {
                    Ok(text) if text.len() <= 2 * 1024 * 1024 && !text.trim().is_empty() => {
                        Ok(text)
                    }
                    Ok(_) => Err("Worker returned an invalid bounded result.".into()),
                    Err(_) => Err("Registered worker reported a known failure.".into()),
                };
                let _ = sender.send(bounded);
            })
            .map_err(|_| "worker unavailable")?;
        Ok(Self {
            stop,
            result,
            deadline: std::time::Instant::now() + budget,
        })
    }
    pub fn cancel(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn poll(&self) -> Poll {
        // A result racing cancellation or timeout is not completion authority.
        if self.stop.load(std::sync::atomic::Ordering::Acquire)
            || std::time::Instant::now() >= self.deadline
        {
            self.cancel();
            return Poll::Unknown;
        }
        match self.result.try_recv() {
            Ok(value) => Poll::Finished(value),
            Err(std::sync::mpsc::TryRecvError::Empty) => Poll::Pending,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Poll::Unknown,
        }
    }
}

#[cfg(test)]
mod executor_tests {
    use super::*;
    #[test]
    fn callback_cancellation_is_observable_and_late_result_is_unknown() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let exited = Arc::new(AtomicBool::new(false));
        let ended = exited.clone();
        let task = Task::spawn(std::time::Duration::from_secs(1), move |stop| {
            while !stop.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            ended.store(true, Ordering::Release);
            Ok("Late result".into())
        })
        .unwrap();
        task.cancel();
        assert!(matches!(task.poll(), Poll::Unknown));
        let start = std::time::Instant::now();
        while !exited.load(Ordering::Acquire) && start.elapsed() < std::time::Duration::from_secs(1)
        {
            std::thread::yield_now();
        }
        assert!(exited.load(Ordering::Acquire));
        assert!(Task::spawn(std::time::Duration::ZERO, |_| Ok("x".into())).is_err());
    }
}

// Shared-runtime integration. Called only inside the authoritative run transaction.
fn process_worker() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| crate::native_session_auth::nonce().expect("OS random unavailable"))
}
pub(crate) fn attach_claim(
    c: &Connection,
    run: i64,
    claim: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if crate::dispatch_pause::get(c)?.paused {
        return Err(invalid());
    }
    let occupied:i64=c.query_row("SELECT count(*) FROM backend_worker_leases w WHERE status IN ('running','cancel_requested','unknown') AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=w.run_id)",[],|r|r.get(0))?;
    if occupied >= 2 {
        return Err(invalid());
    }
    c.execute("INSERT INTO backend_worker_leases SELECT id,?,lower(hex(randomblob(16))),claim,min(?+30,lease_until),lease_until,'running',? FROM agent_runs WHERE id=? AND status='running' AND claim=? AND lease_until>?",
        params![process_worker(),now,now,run,claim,now])?;
    c.execute(
        "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,'dispatched',?)",
        params![run, now],
    )?;
    Ok(())
}
pub(crate) fn capacity(c: &Connection) -> rusqlite::Result<bool> {
    c.query_row("SELECT count(*)<2 FROM backend_worker_leases w WHERE status IN ('running','cancel_requested','unknown') AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=w.run_id)",[],|r|r.get(0))
}
pub(crate) fn pulse(c: &mut Connection, run: i64, claim: &str, now: u64) -> rusqlite::Result<bool> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if crate::dispatch_pause::get(&tx)?.paused {
        return Ok(false);
    }
    if crate::runs::find(&tx, run)?.is_some_and(|r| {
        !crate::memory_skill::can_dispatch(&tx, &r).unwrap_or(false)
            || (crate::team_ai::isolated_batch(&tx, &r).unwrap_or(true)
                && !crate::team_ai::can_dispatch(&tx, &r).unwrap_or(false))
    }) {
        return Ok(false);
    }
    let changed=tx.execute("UPDATE backend_worker_leases SET lease_until=min(?+30,hard_until),last_at=? WHERE run_id=? AND worker=? AND run_claim=? AND status='running' AND lease_until>? AND last_at<=? AND EXISTS(SELECT 1 FROM agent_runs r WHERE r.id=run_id AND r.status='running' AND r.claim=run_claim AND r.lease_until>?)",params![now,now,run,process_worker(),claim,now,now,now])?;
    tx.commit()?;
    Ok(changed == 1)
}
pub(crate) fn terminal(
    c: &Connection,
    run: i64,
    claim: &str,
    status: &str,
    now: u64,
) -> rusqlite::Result<bool> {
    let changed=c.execute("UPDATE backend_worker_leases SET status=?,last_at=? WHERE run_id=? AND worker=? AND run_claim=? AND status='running' AND lease_until>? AND last_at<=?",params![status,now,run,process_worker(),claim,now,now])?;
    if changed == 1 {
        c.execute(
            "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,?,?)",
            params![run, status, now],
        )?;
    }
    Ok(changed == 1)
}
pub(crate) fn expired(c: &Connection, now: u64) -> rusqlite::Result<Vec<i64>> {
    let mut q=c.prepare("SELECT run_id FROM backend_worker_leases WHERE status IN ('running','cancel_requested') AND (lease_until<=? OR status='cancel_requested') ORDER BY run_id")?;
    let ids = q
        .query_map([now], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for id in &ids {
        c.execute(
            "UPDATE backend_worker_leases SET status='unknown',last_at=? WHERE run_id=?",
            params![now, id],
        )?;
        c.execute(
            "INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,'unknown',?)",
            params![id, now],
        )?;
    }
    Ok(ids)
}

/// Explicit owner reconciliation frees capacity only; it never changes/replays the unknown run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quarantine {
    pub run: i64,
    pub owner: i64,
    pub last_at: i64,
}
pub(crate) fn quarantines(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Quarantine>> {
    let mut q=c.prepare("SELECT w.run_id,r.bot_id,w.last_at FROM backend_worker_leases w JOIN agent_runs r ON r.id=w.run_id WHERE w.status='unknown' AND r.status='unknown' AND r.bot_id=? AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=w.run_id) ORDER BY w.run_id LIMIT 100")?;
    q.query_map([owner], |r| {
        Ok(Quarantine {
            run: r.get(0)?,
            owner: r.get(1)?,
            last_at: r.get(2)?,
        })
    })?
    .collect()
}
pub(crate) fn reconcile(
    tx: &rusqlite::Transaction<'_>,
    owner: i64,
    expected: &Quarantine,
    confirmed_stopped: bool,
    evidence: &str,
) -> rusqlite::Result<()> {
    if !confirmed_stopped
        || owner != expected.owner
        || evidence.trim().is_empty()
        || evidence.len() > 512
        || evidence.chars().any(char::is_control)
        || !quarantines(tx, owner)?.contains(expected)
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO backend_worker_reconciliations VALUES(?,?,?,?)",
        params![expected.run, owner, evidence, crate::runs::unix_now()],
    )?;
    tx.execute("INSERT INTO backend_worker_events(run_id,event,at) VALUES(?,'owner_reconciled_capacity',?)",params![expected.run,crate::runs::unix_now()])?;
    Ok(())
}
