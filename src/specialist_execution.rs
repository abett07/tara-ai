//! SR-029: restrictive transaction hooks for the existing shared dispatcher.
//!
//! Integration contract (not a second dispatcher): inside the shared IMMEDIATE
//! claim transaction apply `permits_shared_claim` to EVERY candidate (including
//! non-team runs), use `target` and `prepare_claim` for team recipients, then
//! perform ALL normal run authorization,
//! context, quota and claim checks, then `record_claim` before commit and I/O.
//! A failure must roll back the whole transaction. Call `record_terminal` in the
//! shared finish transaction, after its exact-claim conditional update; use
//! `completion_allowed` first to downgrade lost authority to unknown. Call
//! `recover_expired` on startup/ticks, including while paused. Never dispatch a
//! run from these receipts or from a readiness snapshot alone.
//!
//! No approvals, grants, retries, provider calls or context sharing originate
//! here. Unknown claims retain capacity across restart; this contract deliberately
//! has no unknown-release API. Lead-owned worker reconciliation must establish
//! quiescence separately before designing any release. Runtime integration and
//! real overlapping authorized execution remain acceptance gates.
//! Each run is admitted once. A new attempt requires the existing explicit reviewed
//! retry lineage after a known terminal failure and independent fresh approvals.
//! Unknown outcomes and replay never inherit admission.
use super::{Batch, invalid};
use crate::runs::{self, Operation, Status};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

pub const MAX_CONCURRENCY: i64 = 2;

pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS specialist_execution_claims(
        run_id INTEGER PRIMARY KEY REFERENCES agent_runs(id),
        batch_id INTEGER NOT NULL REFERENCES coordinator_batches(id), task_id INTEGER NOT NULL,
        bot_id INTEGER NOT NULL, chat_id INTEGER NOT NULL,
        claim_digest TEXT NOT NULL UNIQUE, binding TEXT NOT NULL,
        pause_revision INTEGER NOT NULL, claimed_at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS specialist_execution_receipts(
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        run_id INTEGER NOT NULL REFERENCES specialist_execution_claims(run_id),
        kind TEXT NOT NULL CHECK(kind IN ('claimed','cancel_requested','completed','failed','unknown')),
        recorded_at INTEGER NOT NULL, payload TEXT NOT NULL, digest TEXT NOT NULL,
        UNIQUE(run_id,kind));
    CREATE TRIGGER IF NOT EXISTS specialist_claim_no_update BEFORE UPDATE ON specialist_execution_claims
      BEGIN SELECT RAISE(ABORT,'immutable specialist claim'); END;
    CREATE TRIGGER IF NOT EXISTS specialist_claim_no_delete BEFORE DELETE ON specialist_execution_claims
      BEGIN SELECT RAISE(ABORT,'immutable specialist claim'); END;
    CREATE TRIGGER IF NOT EXISTS specialist_claim_no_replace BEFORE INSERT ON specialist_execution_claims
      WHEN EXISTS(SELECT 1 FROM specialist_execution_claims WHERE run_id=NEW.run_id OR claim_digest=NEW.claim_digest)
      OR EXISTS(SELECT 1 FROM specialist_execution_claims s WHERE s.batch_id=NEW.batch_id AND s.task_id=NEW.task_id AND NOT EXISTS(
        SELECT 1 FROM coordinator_failed_attempts f JOIN coordinator_handoffs h ON h.parent_run=f.parent_run AND h.child_run=f.child_run
        JOIN agent_runs r ON r.id=f.child_run WHERE f.batch_id=s.batch_id AND f.task_id=s.task_id AND f.child_run=s.run_id AND r.status='failed'
        AND (SELECT kind FROM specialist_execution_receipts WHERE run_id=s.run_id ORDER BY seq DESC LIMIT 1)='failed'))
      BEGIN SELECT RAISE(ABORT,'one-use specialist claim'); END;
    CREATE TRIGGER IF NOT EXISTS specialist_receipt_no_update BEFORE UPDATE ON specialist_execution_receipts
      BEGIN SELECT RAISE(ABORT,'immutable specialist receipt'); END;
    CREATE TRIGGER IF NOT EXISTS specialist_receipt_no_delete BEFORE DELETE ON specialist_execution_receipts
      BEGIN SELECT RAISE(ABORT,'immutable specialist receipt'); END;
    CREATE TRIGGER IF NOT EXISTS specialist_receipt_no_replace BEFORE INSERT ON specialist_execution_receipts
      WHEN EXISTS(SELECT 1 FROM specialist_execution_receipts WHERE run_id=NEW.run_id AND kind=NEW.kind)
      BEGIN SELECT RAISE(ABORT,'one-use specialist receipt'); END;")
}

/// Check the complete expected schema before the workspace is declared ready.
pub fn ready(c: &Connection) -> rusqlite::Result<bool> {
    for q in [
        "SELECT run_id,batch_id,task_id,bot_id,chat_id,claim_digest,binding,pause_revision,claimed_at FROM specialist_execution_claims LIMIT 0",
        "SELECT seq,run_id,kind,recorded_at,payload,digest FROM specialist_execution_receipts LIMIT 0",
    ] {
        if c.prepare(q).is_err() {
            return Ok(false);
        }
    }
    c.query_row("SELECT count(*)=6 FROM sqlite_master WHERE type='trigger' AND name IN ('specialist_claim_no_update','specialist_claim_no_delete','specialist_claim_no_replace','specialist_receipt_no_update','specialist_receipt_no_delete','specialist_receipt_no_replace')",[],|r|r.get(0))
}
pub fn has_claim(c: &Connection, run: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM specialist_execution_claims WHERE run_id=?)",
        [run],
        |r| r.get(0),
    )
}
/// Opaque, short-lived binding; cannot authorize dispatch or survive review edits.
pub struct ClaimReview {
    run: i64,
    batch: i64,
    task: i64,
    owner: i64,
    binding: String,
    pause_revision: i64,
}

fn binding(c: &Connection, run: i64) -> rusqlite::Result<String> {
    // Deliberately exclude mutable claim/status/result/lease. Bind exact approved
    // input, provenance and context without copying private contents to receipts.
    let raw: String = c.query_row("SELECT json_array(r.id,r.bot_id,r.chat_id,r.operation,r.target,r.payload,r.submission_revision,r.context,hex(a.snapshot_digest),a.approved_at) FROM agent_runs r JOIN agent_run_approvals a ON a.run_id=r.id WHERE r.id=?", [run], |r| r.get(0))?;
    Ok(crate::library::digest(raw.as_bytes()))
}

fn phase(c: &Connection, run: i64) -> rusqlite::Result<Option<String>> {
    c.query_row(
        "SELECT kind FROM specialist_execution_receipts WHERE run_id=? ORDER BY seq DESC LIMIT 1",
        [run],
        |r| r.get(0),
    )
    .optional()
}

/// Discover membership before choosing the existing dispatcher candidate. An
/// absent ledger table is an integration/migration error, never permission.
pub fn target(c: &Connection, run: i64) -> rusqlite::Result<Option<(i64, i64)>> {
    c.prepare("SELECT run_id FROM specialist_execution_claims LIMIT 0")?;
    c.query_row("SELECT b.bot_id,b.id FROM coordinator_batches b JOIN coordinator_batch_runs t ON t.batch_id=b.id JOIN coordinator_handoffs h ON h.parent_run=t.parent_run WHERE h.child_run=?", [run], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

fn execution_binding(c: &Connection, batch: i64, task: i64, run: i64) -> rusqlite::Result<String> {
    let (raw, parent): (String, i64) = c.query_row("SELECT json_array(b.id,b.bot_id,b.chat_id,b.spec,t.task_id,t.parent_run,h.child_run),t.parent_run FROM coordinator_batches b JOIN coordinator_batch_runs t ON t.batch_id=b.id JOIN coordinator_handoffs h ON h.parent_run=t.parent_run WHERE b.id=? AND t.task_id=? AND h.child_run=?", params![batch,task,run], |r| Ok((r.get(0)?,r.get(1)?)))?;
    let canonical =
        serde_json::to_vec(&(raw, binding(c, parent)?, binding(c, run)?)).map_err(|_| invalid())?;
    Ok(crate::library::digest(&canonical))
}

fn occupied(c: &Connection) -> rusqlite::Result<Vec<(i64, i64, String)>> {
    // Union with ALL shared work, not just this batch or this subsystem. Include
    // backend unknown/cancel quarantine, avoiding a second allowance of two.
    let mut q = c.prepare("SELECT r.id,r.bot_id,r.operation FROM agent_runs r WHERE r.status='running'
      OR EXISTS(SELECT 1 FROM specialist_execution_claims s WHERE s.run_id=r.id AND
        COALESCE((SELECT kind FROM specialist_execution_receipts e WHERE e.run_id=s.run_id ORDER BY seq DESC LIMIT 1),'unknown') IN ('claimed','cancel_requested','unknown'))
      OR EXISTS(SELECT 1 FROM backend_worker_leases w WHERE w.run_id=r.id AND w.status IN ('unknown','cancel_requested') AND NOT EXISTS(SELECT 1 FROM backend_worker_reconciliations x WHERE x.run_id=w.run_id))")?;
    q.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?
    .collect::<rusqlite::Result<Vec<_>>>()
}

/// Shared pre-claim restriction, including non-team Reason and tool candidates.
/// The caller's existing lower limit is preserved. Never count this allowance
/// independently of foreground runs, backend leases, or quota enforcement.
pub fn permits_shared_claim(c: &Connection, r: &runs::Run, limit: usize) -> rusqlite::Result<bool> {
    if !(1..=MAX_CONCURRENCY as usize).contains(&limit) {
        return Err(invalid());
    }
    let rows = occupied(c)?;
    Ok(r.status == Status::Approved
        && rows.len() < limit
        && rows.iter().all(|(_, bot, op)| {
            r.operation == Operation::Reason && *bot != r.bot && op == "reason"
        }))
}

fn capacity(c: &Connection, bot: i64, run: i64) -> rusqlite::Result<bool> {
    let rows = occupied(c)?;
    Ok(rows.len() <= MAX_CONCURRENCY as usize
        && rows
            .iter()
            .all(|(id, other, op)| *id == run || (*other != bot && op == "reason")))
}

fn eligible(
    tx: &Transaction<'_>,
    owner: i64,
    batch: i64,
    run: i64,
) -> rusqlite::Result<(Batch, i64)> {
    let (b, links, _) = super::stop_snapshot(tx, owner, batch_chat(tx, owner, batch)?, batch)?;
    let link = links
        .iter()
        .find(|l| l.child.as_ref().is_some_and(|c| c.id == run))
        .ok_or_else(invalid)?;
    let task = b
        .tasks
        .iter()
        .find(|t| t.id == link.task)
        .ok_or_else(invalid)?;
    if !task.dependencies.iter().all(|dep| {
        // Check exact immutable parent/child linkage, not a completed handoff or
        // caller-provided node state. stop_snapshot verifies every linked input.
        links
            .iter()
            .any(|l| l.task == *dep && l.child.as_ref().is_some_and(|r| r.status == "completed"))
    }) {
        return Err(invalid());
    }
    let task_id = task.id;
    Ok((b, task_id))
}

fn batch_chat(c: &Connection, owner: i64, batch: i64) -> rusqlite::Result<i64> {
    c.query_row(
        "SELECT chat_id FROM coordinator_batches WHERE id=? AND bot_id=?",
        params![batch, owner],
        |r| r.get(0),
    )
}

fn owners_current(c: &Connection, batch: i64, r: &runs::Run) -> rusqlite::Result<bool> {
    let (owner, chat): (i64, i64) = c.query_row(
        "SELECT bot_id,chat_id FROM coordinator_batches WHERE id=?",
        [batch],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // A completed Delegate transferred a specific task to an independent recipient.
    // Sender policy still gates every new delegation; it is not retroactive authority
    // over the recipient's separate approval. Exact parent and child receipts bind both.
    Ok(runs::owner_exists(c, owner, chat)? && runs::owner_exists(c, r.bot, r.chat)?)
}

/// A retry is a fresh recipient run, never a replay of a prior claim. Each
/// earlier admitted attempt must be an explicitly reviewed known failure.
fn fresh_attempt(c: &Connection, batch: i64, task: i64, run: i64) -> rusqlite::Result<bool> {
    if has_claim(c, run)? {
        return Ok(false);
    }
    let mut q=c.prepare("SELECT s.run_id,f.parent_run FROM specialist_execution_claims s LEFT JOIN coordinator_failed_attempts f ON f.batch_id=s.batch_id AND f.task_id=s.task_id AND f.child_run=s.run_id WHERE s.batch_id=? AND s.task_id=? ORDER BY s.run_id")?;
    let previous = q
        .query_map(params![batch, task], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if previous.len() > 2 {
        return Ok(false);
    }
    for (child, parent) in previous {
        let Some(parent) = parent else {
            return Ok(false);
        };
        let p = runs::find(c, parent)?.ok_or_else(invalid)?;
        let r = runs::find(c, child)?.ok_or_else(invalid)?;
        let linked: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM coordinator_handoffs WHERE parent_run=? AND child_run=?)",
            params![parent, child],
            |r| r.get(0),
        )?;
        if !linked
            || p.status != Status::Completed
            || p.operation != Operation::Delegate
            || r.status != Status::Failed
            || r.operation != Operation::Reason
            || phase(c, child)?.as_deref() != Some("failed")
            || !runs::approval_matches(c, &p)?
            || !runs::approval_matches(c, &r)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Call only for the exact reviewed recipient run, before its shared claim.
/// This is a restriction, not a new approval or a quota reservation.
pub fn prepare_claim(
    tx: &Transaction<'_>,
    owner: i64,
    batch: i64,
    run: i64,
) -> rusqlite::Result<ClaimReview> {
    let (_, task) = eligible(tx, owner, batch, run)?;
    let r = runs::find(tx, run)?.ok_or_else(invalid)?;
    let pause = crate::dispatch_pause::get(tx)?;
    if !fresh_attempt(tx, batch, task, run)?
        || pause.paused
        || r.operation != Operation::Reason
        || r.status != Status::Approved
        || !runs::approval_matches(tx, &r)?
        || !permits_shared_claim(tx, &r, MAX_CONCURRENCY as usize)?
    {
        return Err(invalid());
    }
    Ok(ClaimReview {
        run,
        batch,
        task,
        owner,
        binding: execution_binding(tx, batch, task, run)?,
        pause_revision: pause.revision,
    })
}

/// After shared claim validation/update, in the SAME transaction and before I/O.
/// The existing run claim is consumed once; no alternate claim is minted here.
pub fn record_claim(
    tx: &Transaction<'_>,
    review: ClaimReview,
    claim: &str,
    now: i64,
) -> rusqlite::Result<Receipt> {
    let (_, task) = eligible(tx, review.owner, review.batch, review.run)?;
    let r = runs::find(tx, review.run)?.ok_or_else(invalid)?;
    let pause = crate::dispatch_pause::get(tx)?;
    let stored: String = tx.query_row("SELECT claim FROM agent_runs WHERE id=?", [r.id], |r| {
        r.get(0)
    })?;
    if now <= 0
        || claim.len() != 32
        || !claim.bytes().all(|b| b.is_ascii_hexdigit())
        || stored != claim
        || r.status != Status::Running
        || r.operation != Operation::Reason
        || r.lease_until.is_none_or(|until| until <= now as u64)
        || task != review.task
        || !fresh_attempt(tx, review.batch, task, r.id)?
        || execution_binding(tx, review.batch, task, r.id)? != review.binding
        || pause.paused
        || pause.revision != review.pause_revision
        || !runs::approval_matches(tx, &r)?
        || !capacity(tx, r.bot, r.id)?
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO specialist_execution_claims VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            r.id,
            review.batch,
            task,
            r.bot,
            r.chat,
            crate::library::digest(claim.as_bytes()),
            review.binding,
            pause.revision,
            now
        ],
    )?;
    append(tx, r.id, "claimed", now)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub run: i64,
    pub batch: i64,
    pub task: i64,
    pub bot: i64,
    pub chat: i64,
    pub claim_digest: String,
    pub input_digest: String,
    pub pause_revision: i64,
    pub claimed_at: i64,
    pub recorded_at: i64,
    pub kind: String,
    /// Exact current canonical run state, result and approval; never result text.
    pub run_digest: String,
}

fn append(tx: &Transaction<'_>, run: i64, kind: &str, now: i64) -> rusqlite::Result<Receipt> {
    let mut receipt = tx.query_row("SELECT batch_id,task_id,bot_id,chat_id,claim_digest,binding,pause_revision,claimed_at FROM specialist_execution_claims WHERE run_id=?", [run], |r| Ok(Receipt {
        run, batch:r.get(0)?, task:r.get(1)?, bot:r.get(2)?, chat:r.get(3)?, claim_digest:r.get(4)?, input_digest:r.get(5)?, pause_revision:r.get(6)?, claimed_at:r.get(7)?, recorded_at:now, kind:kind.into(), run_digest:String::new()
    }))?;
    let last: Option<i64> = tx.query_row("SELECT recorded_at FROM specialist_execution_receipts WHERE run_id=? ORDER BY seq DESC LIMIT 1", [run], |r| r.get(0)).optional()?;
    if now < receipt.claimed_at || last.is_some_and(|at| now < at) {
        return Err(invalid());
    }
    let raw: String = tx.query_row("SELECT json_array(id,bot_id,chat_id,operation,target,payload,status,result,submission_revision,context,error,claim,lease_until,(SELECT hex(snapshot_digest) FROM agent_run_approvals WHERE run_id=agent_runs.id)) FROM agent_runs WHERE id=?", [run], |r| r.get(0))?;
    receipt.run_digest = crate::library::digest(raw.as_bytes());
    let payload = serde_json::to_string(&receipt).map_err(|_| invalid())?;
    tx.execute("INSERT INTO specialist_execution_receipts(run_id,kind,recorded_at,payload,digest) VALUES(?,?,?,?,?)", params![run,kind,now,payload,crate::library::digest(payload.as_bytes())])?;
    Ok(receipt)
}

/// Scoped cancellation request. Does not assert remote cancellation, free a slot
/// or change the shared run; the lead must signal its exact run/claim stream.
pub fn request_cancel(
    tx: &Transaction<'_>,
    owner: i64,
    batch: i64,
    run: i64,
    claim: &str,
    now: i64,
) -> rusqlite::Result<Receipt> {
    let matches: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM specialist_execution_claims s JOIN coordinator_batches b ON b.id=s.batch_id WHERE s.run_id=? AND s.batch_id=? AND b.bot_id=? AND s.claim_digest=?)", params![run,batch,owner,crate::library::digest(claim.as_bytes())], |r| r.get(0))?;
    if !matches || phase(tx, run)?.as_deref() != Some("claimed") {
        return Err(invalid());
    }
    append(tx, run, "cancel_requested", now)
}

/// Call before the shared finalizer changes a running row. False means its
/// outcome must be recorded as unknown, even if a late stream says success.
/// All normal shared context/grant checks remain required in addition to this.
pub fn completion_allowed(
    tx: &Transaction<'_>,
    run: i64,
    claim: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    let (batch, task, digest, expected, revision): (i64,i64,String,String,i64) = tx.query_row("SELECT batch_id,task_id,claim_digest,binding,pause_revision FROM specialist_execution_claims WHERE run_id=?", [run], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    let r = runs::find(tx, run)?.ok_or_else(invalid)?;
    let pause = crate::dispatch_pause::get(tx)?;
    let token: Option<String> =
        tx.query_row("SELECT claim FROM agent_runs WHERE id=?", [run], |r| {
            r.get(0)
        })?;
    Ok(now > 0
        && phase(tx, run)?.as_deref() == Some("claimed")
        && !pause.paused
        && pause.revision == revision
        && r.status == Status::Running
        && r.lease_until.is_some_and(|until| until > now as u64)
        && token.as_deref() == Some(claim)
        && digest == crate::library::digest(claim.as_bytes())
        && execution_binding(tx, batch, task, run)? == expected
        && owners_current(tx, batch, &r)?
        && runs::approval_matches(tx, &r)?)
}

/// Mirror an authoritative shared terminal transition atomically. A cancellation,
/// lost authority or uncertain result can only produce UNKNOWN and retain the
/// slot. A failed/unknown/denied/cancelled dependency never becomes ready.
pub fn record_terminal(
    tx: &Transaction<'_>,
    run: i64,
    claim: &str,
    now: i64,
) -> rusqlite::Result<Receipt> {
    let prior = phase(tx, run)?.ok_or_else(invalid)?;
    if !matches!(prior.as_str(), "claimed" | "cancel_requested") {
        return Err(invalid());
    }
    let (batch, task, digest, expected, revision): (i64,i64,String,String,i64) = tx.query_row("SELECT batch_id,task_id,claim_digest,binding,pause_revision FROM specialist_execution_claims WHERE run_id=?", [run], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    if digest != crate::library::digest(claim.as_bytes()) {
        return Err(invalid());
    }
    let r = runs::find(tx, run)?.ok_or_else(invalid)?;
    let pause = crate::dispatch_pause::get(tx)?;
    let kind = match r.status {
        Status::OutcomeUnknown | Status::Cancelled => "unknown",
        Status::Completed | Status::Failed => {
            // If authority changed, the shared finalizer must mark unknown too;
            // do not commit a successful shared result with an unknown receipt.
            if prior != "claimed"
                || pause.paused
                || pause.revision != revision
                || execution_binding(tx, batch, task, run)? != expected
                || !owners_current(tx, batch, &r)?
                || !runs::approval_matches(tx, &r)?
            {
                return Err(invalid());
            }
            if r.status == Status::Completed {
                "completed"
            } else {
                "failed"
            }
        }
        _ => return Err(invalid()),
    };
    append(tx, run, kind, now)
}

/// Run after shared expiry recovery, even while paused. Never replay a claim.
/// If shared recovery has not run yet, this hook still quarantines capacity;
/// it never fabricates a shared terminal result or allows a late receipt.
pub fn recover_expired(tx: &Transaction<'_>, now: i64) -> rusqlite::Result<usize> {
    if now <= 0 {
        return Err(invalid());
    }
    let mut q = tx.prepare("SELECT s.run_id FROM specialist_execution_claims s JOIN agent_runs r ON r.id=s.run_id WHERE (SELECT kind FROM specialist_execution_receipts e WHERE e.run_id=s.run_id ORDER BY seq DESC LIMIT 1) IN ('claimed','cancel_requested') AND (r.status IN ('unknown','cancelled') OR (r.status='running' AND (r.lease_until IS NULL OR r.lease_until<=?))) ORDER BY s.run_id")?;
    let ids = q
        .query_map([now], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in &ids {
        append(tx, *id, "unknown", now)?;
    }
    Ok(ids.len())
}

/// Historical, source-bound evidence for an authorized owner. No provider
/// output or private recipient context is exposed. Not proof of live overlap.
pub fn receipts(c: &Connection, owner: i64, batch: i64) -> rusqlite::Result<Vec<Receipt>> {
    batch_chat(c, owner, batch)?;
    let mut q = c.prepare("SELECT e.run_id,e.kind,e.recorded_at,e.payload,e.digest FROM specialist_execution_receipts e JOIN specialist_execution_claims s ON s.run_id=e.run_id WHERE s.batch_id=? ORDER BY e.seq LIMIT 61")?;
    let rows = q
        .query_map([batch], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 60 {
        return Err(invalid());
    }
    rows.into_iter()
        .map(|(run, kind, at, payload, digest)| {
            let value: Receipt = serde_json::from_str(&payload).map_err(|_| invalid())?;
            if crate::library::digest(payload.as_bytes()) != digest
                || value.run != run
                || value.batch != batch
                || value.kind != kind
                || value.recorded_at != at
            {
                return Err(invalid());
            }
            let matches: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM specialist_execution_claims WHERE run_id=? AND batch_id=? AND task_id=? AND bot_id=? AND chat_id=? AND claim_digest=? AND binding=? AND pause_revision=? AND claimed_at=?)", params![value.run,value.batch,value.task,value.bot,value.chat,value.claim_digest,value.input_digest,value.pause_revision,value.claimed_at], |r| r.get(0))?;
            if !matches || value.recorded_at < value.claimed_at { return Err(invalid()); }
            Ok(value)
        })
        .collect()
}
