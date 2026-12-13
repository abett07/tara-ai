//! SR-236 deny-only independent review lifecycle, separate from local preflight.
//!
//! Lead contract: expose preview/apply only through exact foreground owner review;
//! dispatch `Ticket::execute` OUTSIDE the write transaction through a trusted,
//! separately executed reviewer adapter. Its identity must come from authenticated
//! executor configuration, never proposal/model text. No provider implementation
//! or execution authorization is supplied here. A static label/closure is not an
//! independent reviewer. The trait is a trust boundary, not proof of isolation.
//!
//! Existing approval and one-use claim call the parent permits hook. A favorable
//! outcome only removes this additional denial; it never writes approvals, claims,
//! grants, or dispatches the proposed action. No retry per run, including failures.
//! Pending and favorable receipts from another process epoch fail closed. Shared
//! foreground/worker deployments require approval and claim in the same process
//! epoch as review. Cross-process review receipts are deliberately unsupported;
//! the lead must resolve authority ownership before activating such a worker.
//! Restart requires a new proposal, never replay of old review/approval.
use crate::runs::{self, Run, Status};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

const TTL: u64 = 300;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn epoch() -> rusqlite::Result<&'static str> {
    static EPOCH: OnceLock<Result<String, ()>> = OnceLock::new();
    EPOCH
        .get_or_init(crate::native_session_auth::nonce)
        .as_ref()
        .map(String::as_str)
        .map_err(|_| invalid())
}
fn encode<T: Serialize>(v: &T) -> rusqlite::Result<String> {
    let raw = serde_json::to_string(v).map_err(|_| invalid())?;
    if raw.len() > 262144 {
        return Err(invalid());
    }
    Ok(raw)
}
fn decode<T: for<'a> Deserialize<'a> + Serialize>(raw: &str, digest: &str) -> rusqlite::Result<T> {
    if raw.len() > 262144 || crate::library::digest(raw.as_bytes()) != digest {
        return Err(invalid());
    }
    let value = serde_json::from_str(raw).map_err(|_| invalid())?;
    if encode(&value)? != raw {
        return Err(invalid());
    }
    Ok(value)
}

pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS independent_review_policies(bot INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),record TEXT NOT NULL CHECK(length(CAST(record AS BLOB))<=262144),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(bot,revision));
    CREATE TABLE IF NOT EXISTS independent_review_requests(run_id INTEGER PRIMARY KEY,record TEXT NOT NULL CHECK(length(CAST(record AS BLOB))<=262144),digest TEXT NOT NULL CHECK(length(digest)=64));
    CREATE TABLE IF NOT EXISTS independent_review_outcomes(run_id INTEGER PRIMARY KEY,record TEXT NOT NULL CHECK(length(CAST(record AS BLOB))<=262144),digest TEXT NOT NULL CHECK(length(digest)=64));")?;
    for table in [
        "independent_review_policies",
        "independent_review_requests",
        "independent_review_outcomes",
    ] {
        tx.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS {table}_no_update BEFORE UPDATE ON {table} BEGIN SELECT RAISE(ABORT,'immutable independent review'); END;
        CREATE TRIGGER IF NOT EXISTS {table}_no_delete BEFORE DELETE ON {table} BEGIN SELECT RAISE(ABORT,'immutable independent review'); END;"))?;
        let key = if table == "independent_review_policies" {
            "bot=NEW.bot AND revision=NEW.revision"
        } else {
            "run_id=NEW.run_id"
        };
        tx.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS {table}_no_replace BEFORE INSERT ON {table} WHEN EXISTS(SELECT 1 FROM {table} WHERE {key}) BEGIN SELECT RAISE(ABORT,'immutable independent review'); END;"))?;
    }
    Ok(())
}

/// Shared workspace readiness hook for the lead. An older worker cannot enforce
/// this policy; matching app/worker binaries remain a deployment requirement.
pub fn ready(c: &Connection) -> rusqlite::Result<bool> {
    for sql in [
        "SELECT bot,revision,record,digest FROM independent_review_policies LIMIT 0",
        "SELECT run_id,record,digest FROM independent_review_requests LIMIT 0",
        "SELECT run_id,record,digest FROM independent_review_outcomes LIMIT 0",
    ] {
        if c.prepare(sql).is_err() {
            return Ok(false);
        }
    }
    c.query_row("SELECT count(*)=9 FROM sqlite_master WHERE type='trigger' AND name IN (
    'independent_review_policies_no_update','independent_review_policies_no_delete','independent_review_policies_no_replace',
    'independent_review_requests_no_update','independent_review_requests_no_delete','independent_review_requests_no_replace',
    'independent_review_outcomes_no_update','independent_review_outcomes_no_delete','independent_review_outcomes_no_replace')", [], |r| r.get(0))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub bot: i64,
    pub revision: i64,
    pub reviewer: i64,
    /// Exact independently applied reviewer instructions; no authority to tools.
    pub instructions: String,
    /// Sorted registered operation keys. Empty removes the additional requirement.
    pub operations: Vec<String>,
}
impl Policy {
    fn validate(&self) -> rusqlite::Result<()> {
        if self.bot < 0
            || self.reviewer < 0
            || self.bot == self.reviewer
            || self.revision <= 0
            || self.instructions.trim().is_empty()
            || self.instructions.len() > 8192
            || self.operations.len() > 7
            || self.operations.windows(2).any(|w| w[0] >= w[1])
            || self.operations.iter().any(|op| {
                !crate::connector_policy::RESTRICTABLE
                    .iter()
                    .any(|x| x.key() == op)
            })
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn covers(&self, run: &Run) -> bool {
        self.operations.iter().any(|op| op == run.operation.key())
    }
}
pub fn policy(c: &Connection, bot: i64) -> rusqlite::Result<Option<Policy>> {
    let row: Option<(i64, String, String)> = c.query_row("SELECT revision,substr(record,1,262145),substr(digest,1,65) FROM independent_review_policies WHERE bot=? ORDER BY revision DESC LIMIT 1", [bot], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    row.map(|(revision, raw, digest)| {
        let p: Policy = decode(&raw, &digest)?;
        p.validate()?;
        if p.bot != bot || p.revision != revision {
            return Err(invalid());
        }
        Ok(p)
    })
    .transpose()
}
fn reviewer_exists(c: &Connection, reviewer: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)",
        [reviewer],
        |r| r.get(0),
    )
}
/// Opaque five-minute owner review, including the exact queue to invalidate.
#[derive(Debug)]
pub struct PolicyReview {
    candidate: Policy,
    previous: Option<Policy>,
    chat: i64,
    queue: Vec<super::QueueEntry>,
    until: Instant,
}
impl PolicyReview {
    pub fn candidate(&self) -> &Policy {
        &self.candidate
    }
    pub fn affected_queue(&self) -> &[super::QueueEntry] {
        &self.queue
    }
}
pub fn preview_policy(
    c: &Connection,
    chat: i64,
    candidate: Policy,
) -> rusqlite::Result<PolicyReview> {
    if !ready(c)? {
        return Err(invalid());
    }
    candidate.validate()?;
    let previous = policy(c, candidate.bot)?;
    let next = previous
        .as_ref()
        .map_or(Ok(1), |p| p.revision.checked_add(1).ok_or_else(invalid))?;
    if candidate.revision != next
        || next > 256
        || !super::valid_chat(c, candidate.bot, chat)?
        || !reviewer_exists(c, candidate.reviewer)?
    {
        return Err(invalid());
    }
    Ok(PolicyReview {
        queue: super::queued(c, candidate.bot)?,
        candidate,
        previous,
        chat,
        until: Instant::now() + Duration::from_secs(TTL),
    })
}
/// Caller must confirm this exact opaque review through the existing owner UI.
/// Caller serializes workspace revisions; savepoint prevents partial invalidation.
pub fn apply_policy(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    review: &PolicyReview,
) -> rusqlite::Result<()> {
    if bot != review.candidate.bot || chat != review.chat || Instant::now() >= review.until {
        return Err(invalid());
    }
    let fresh = preview_policy(tx, chat, review.candidate.clone())?;
    if fresh.previous != review.previous || fresh.queue != review.queue {
        return Err(invalid());
    }
    let raw = encode(&review.candidate)?;
    tx.execute_batch("SAVEPOINT independent_policy")?;
    let result = (|| {
        tx.execute(
            "INSERT INTO independent_review_policies VALUES(?,?,?,?)",
            params![
                bot,
                review.candidate.revision,
                raw,
                crate::library::digest(raw.as_bytes())
            ],
        )?;
        for item in &review.queue {
            let status = if item.status == "approved" {
                Status::Revoked
            } else {
                Status::Cancelled
            };
            if tx.execute("UPDATE agent_runs SET status=?,error='Independent reviewer policy changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?", params![status.key(),item.id,bot,item.status])? != 1 { return Err(invalid()); }
            runs::event(tx, item.id, status.key())?;
            crate::plans::terminal(tx, item.id, status)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE independent_policy"),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO independent_policy; RELEASE independent_policy")?;
            Err(e)
        }
    }
}

/// Only exact proposed action and local evidence enter reviewer context. No chat,
/// memory, ambient credentials, reviewer history or recursive review authority is included.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub run: i64,
    pub bot: i64,
    pub chat: i64,
    pub operation: String,
    pub payload: String,
    pub proposal_digest: String,
    pub policy: Policy,
    /// Deterministic local evidence only: canonical payload/connector eligibility
    /// and B4 denial evaluation passed at capture. No external trust evidence.
    pub pause_revision: i64,
    pub safety_revision: i64,
    pub local_preflight_revision: i64,
    pub created: u64,
    pub expires: u64,
    epoch: String,
    nonce: String,
}
fn request(tx: &Transaction<'_>, run: &Run, p: Policy, now: u64) -> rusqlite::Result<Request> {
    if !matches!(run.status, Status::AwaitingApproval | Status::Approved)
        || runs::find(tx, run.id)?.as_ref() != Some(run)
        || !p.covers(run)
        || p.reviewer == run.bot
        || !reviewer_exists(tx, p.reviewer)?
        || !super::eligible(tx, run)?
        || crate::custom_safety_rule_store::check(
            tx,
            run.bot,
            run.chat,
            run.operation,
            &run.payload,
        )? != crate::custom_safety_rules::Restriction::NoAdditionalDenial
    {
        return Err(invalid());
    }
    Ok(Request {
        run: run.id,
        bot: run.bot,
        chat: run.chat,
        operation: run.operation.key().into(),
        payload: run.payload.clone(),
        proposal_digest: runs::approval_digest(run)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        policy: p,
        pause_revision: crate::dispatch_pause::get(tx)?.revision,
        safety_revision: crate::custom_safety_rule_store::policy(tx, run.bot)?.revision,
        local_preflight_revision: super::policy(tx, run.bot)?.revision,
        created: now,
        expires: now.checked_add(TTL).ok_or_else(invalid)?,
        epoch: epoch()?.into(),
        nonce: String::new(),
    })
}
// A ticket cannot be reconstructed from persisted/model-supplied JSON.
#[derive(Debug)]
pub struct Ticket {
    request: Request,
    until: Instant,
}
impl Ticket {
    pub fn request(&self) -> &Request {
        &self.request
    }
    /// Adapter must execute the reviewer separately; no default/static implementation.
    /// Adapter enforces cancellation/deadline during execution. Late results deny
    /// even if an adapter ignores that deadline. No DB transaction is held here.
    pub fn execute<R: IndependentReviewer + ?Sized>(self, reviewer: &mut R) -> ExecutedReview {
        let identity = reviewer.identity();
        let response = if identity != self.request.policy.reviewer || identity == self.request.bot {
            Err(Verdict::ForeignReviewer)
        } else if Instant::now() >= self.until {
            Err(Verdict::Timeout)
        } else {
            reviewer
                .review(&self.request, self.until)
                .map_err(|_| Verdict::Failed)
        };
        let response = if Instant::now() >= self.until {
            Err(Verdict::Timeout)
        } else if reviewer.identity() != identity {
            Err(Verdict::ForeignReviewer)
        } else {
            response.and_then(|r| {
                if r.reviewer != identity {
                    return Err(Verdict::ForeignReviewer);
                }
                if r.request_digest != self.request.digest().map_err(|_| Verdict::Failed)?
                    || !super::hex(&r.execution_id, 32)
                    || r.rationale.trim().is_empty()
                    || r.rationale.len() > 4096
                    || !matches!(r.verdict, Verdict::Favorable | Verdict::Denied)
                {
                    return Err(Verdict::Failed);
                }
                Ok(r)
            })
        };
        ExecutedReview {
            ticket: self,
            response,
        }
    }
}
impl Request {
    pub fn digest(&self) -> rusqlite::Result<String> {
        Ok(crate::library::digest(encode(self)?.as_bytes()))
    }
}
/// Identity is established by a trusted adapter, not a model-returned field.
/// Implementations must not execute the proposed action or import ambient context.
pub trait IndependentReviewer {
    fn identity(&self) -> i64;
    fn review(&mut self, request: &Request, deadline: Instant) -> Result<ReviewResponse, ()>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Favorable,
    Denied,
    Failed,
    Timeout,
    Stale,
    ForeignReviewer,
    Restarted,
}
/// Adapter response from one independently executed review, bound to all input.
/// Execution ID is audit correlation, not proof of independent execution by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewResponse {
    pub reviewer: i64,
    pub request_digest: String,
    pub execution_id: String,
    pub verdict: Verdict,
    /// Untrusted audit text; never a command, approval or reusable agent context.
    pub rationale: String,
}
pub struct ExecutedReview {
    ticket: Ticket,
    response: Result<ReviewResponse, Verdict>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub run: i64,
    pub request_digest: String,
    pub reviewer: i64,
    pub verdict: Verdict,
    pub recorded: u64,
    pub response: Option<ReviewResponse>,
}
/// Persist and commit the request before passing the ticket to the executor.
/// Unique run identity prevents retries after denial/timeout/unknown/restart.
pub fn begin(tx: &Transaction<'_>, run: &Run, now: u64) -> rusqlite::Result<Ticket> {
    if !ready(tx)? || run.status != Status::AwaitingApproval {
        return Err(invalid());
    }
    let p = policy(tx, run.bot)?.ok_or_else(invalid)?;
    let mut request = request(tx, run, p, now)?;
    request.nonce = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    let raw = encode(&request)?;
    tx.execute(
        "INSERT INTO independent_review_requests VALUES(?,?,?)",
        params![run.id, raw, crate::library::digest(raw.as_bytes())],
    )?;
    Ok(Ticket {
        request,
        until: Instant::now() + Duration::from_secs(TTL),
    })
}
fn load_request(c: &Connection, id: i64) -> rusqlite::Result<Option<Request>> {
    let row: Option<(String, String)> = c
        .query_row(
            "SELECT substr(record,1,262145),substr(digest,1,65) FROM independent_review_requests WHERE run_id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(raw, digest)| {
        let req: Request = decode(&raw, &digest)?;
        if req.run != id {
            return Err(invalid());
        }
        Ok(req)
    })
    .transpose()
}
fn outcome(c: &Connection, id: i64) -> rusqlite::Result<Option<Outcome>> {
    let row: Option<(String, String)> = c
        .query_row(
            "SELECT substr(record,1,262145),substr(digest,1,65) FROM independent_review_outcomes WHERE run_id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(raw, digest)| {
        let out: Outcome = decode(&raw, &digest)?;
        let req = load_request(c, id)?.ok_or_else(invalid)?;
        if out.run != id
            || out.reviewer != req.policy.reviewer
            || out.request_digest != req.digest()?
        {
            return Err(invalid());
        }
        if let Some(r) = &out.response {
            if r.reviewer != out.reviewer
                || r.request_digest != out.request_digest
                || !super::hex(&r.execution_id, 32)
                || r.rationale.trim().is_empty()
                || r.rationale.len() > 4096
                || !matches!(r.verdict, Verdict::Favorable | Verdict::Denied)
            {
                return Err(invalid());
            }
        }
        if matches!(out.verdict, Verdict::Favorable | Verdict::Denied)
            && out.response.as_ref().map(|r| r.verdict) != Some(out.verdict)
        {
            return Err(invalid());
        }
        Ok(out)
    })
    .transpose()
}
/// Owner-scoped inspection for existing Activity; absent outcome means pending.
pub fn inspect(
    c: &Connection,
    bot: i64,
    chat: i64,
    id: i64,
) -> rusqlite::Result<(Request, Option<Outcome>)> {
    if !super::valid_chat(c, bot, chat)? {
        return Err(invalid());
    }
    let req = load_request(c, id)?.ok_or_else(invalid)?;
    if req.bot != bot || req.chat != chat {
        return Err(invalid());
    }
    let out = outcome(c, id)?;
    Ok((req, out))
}

fn current(tx: &Transaction<'_>, run: &Run, req: &Request, now: u64) -> rusqlite::Result<bool> {
    if req.epoch != epoch()?
        || now < req.created
        || now >= req.expires
        || req.expires != req.created.checked_add(TTL).ok_or_else(invalid)?
    {
        return Ok(false);
    }
    if policy(tx, run.bot)?.as_ref() != Some(&req.policy) {
        return Ok(false);
    }
    let mut fresh = match request(tx, run, req.policy.clone(), req.created) {
        Ok(r) => r,
        Err(rusqlite::Error::InvalidQuery | rusqlite::Error::QueryReturnedNoRows) => {
            return Ok(false);
        }
        Err(e) => return Err(e),
    };
    fresh.nonce = req.nonce.clone();
    Ok(fresh == *req)
}
/// Record an executed result separately. Does not approve or change run state.
pub fn finish(
    tx: &Transaction<'_>,
    executed: ExecutedReview,
    now: u64,
) -> rusqlite::Result<Outcome> {
    let req = executed.ticket.request;
    if load_request(tx, req.run)?.as_ref() != Some(&req) {
        return Err(invalid());
    }
    let verdict = if req.epoch != epoch()? {
        Verdict::Restarted
    } else if now < req.created || now >= req.expires || Instant::now() >= executed.ticket.until {
        Verdict::Timeout
    } else if !runs::find(tx, req.run)?
        .filter(|r| r.status == Status::AwaitingApproval)
        .map(|r| current(tx, &r, &req, now))
        .transpose()?
        .unwrap_or(false)
    {
        Verdict::Stale
    } else {
        executed
            .response
            .as_ref()
            .map(|r| r.verdict)
            .unwrap_or_else(|v| *v)
    };
    let out = Outcome {
        run: req.run,
        request_digest: crate::library::digest(encode(&req)?.as_bytes()),
        reviewer: req.policy.reviewer,
        verdict,
        recorded: now,
        response: executed.response.ok(),
    };
    let raw = encode(&out)?;
    tx.execute(
        "INSERT INTO independent_review_outcomes VALUES(?,?,?)",
        params![req.run, raw, crate::library::digest(raw.as_bytes())],
    )?;
    Ok(out)
}
/// Transactional approval/claim restriction. Missing, pending, corrupt, foreign,
/// denied, stale, timed-out and old-process outcomes cannot authorize anything.
pub fn permits(tx: &Transaction<'_>, run: &Run, now: u64) -> rusqlite::Result<bool> {
    if !run.operation.is_tool() {
        return Ok(true);
    }
    if !ready(tx)? {
        return Ok(false);
    }
    let Some(p) = policy(tx, run.bot)? else {
        return Ok(true);
    };
    if !p.covers(run) {
        return Ok(true);
    }
    let Some(req) = load_request(tx, run.id)? else {
        return Ok(false);
    };
    let Some(out) = outcome(tx, run.id)? else {
        return Ok(false);
    };
    Ok(out.verdict == Verdict::Favorable
        && out.recorded >= req.created
        && out.recorded <= now
        && out.recorded < req.expires
        && current(tx, run, &req, now)?)
}

/// Bounded trusted-maintenance enumeration. This supplies IDs only; foreground
/// inspection remains owner/chat scoped. Reconcile old-process/expired attempts,
/// leave current unexpired requests pending, and never redispatch these IDs.
pub fn pending_ids(c: &Connection, limit: usize) -> rusqlite::Result<Vec<i64>> {
    if !(1..=128).contains(&limit) || !ready(c)? {
        return Err(invalid());
    }
    let mut q = c.prepare("SELECT q.run_id FROM independent_review_requests q WHERE NOT EXISTS(SELECT 1 FROM independent_review_outcomes o WHERE o.run_id=q.run_id) ORDER BY q.run_id LIMIT ?")?;
    let rows = q.query_map([limit as i64], |r| r.get(0))?;
    rows.collect()
}

/// Record a pending attempt lost at restart or timeout without replaying review.
/// Invoke on startup/maintenance for pending request IDs. Failure stays deny-only.
pub fn reconcile_pending(tx: &Transaction<'_>, id: i64, now: u64) -> rusqlite::Result<Outcome> {
    let req = load_request(tx, id)?.ok_or_else(invalid)?;
    if outcome(tx, id)?.is_some() {
        return Err(invalid());
    }
    let verdict = if req.epoch != epoch()? {
        Verdict::Restarted
    } else if now < req.created || now >= req.expires {
        Verdict::Timeout
    } else {
        return Err(invalid());
    };
    let out = Outcome {
        run: id,
        request_digest: req.digest()?,
        reviewer: req.policy.reviewer,
        verdict,
        recorded: now,
        response: None,
    };
    let raw = encode(&out)?;
    tx.execute(
        "INSERT INTO independent_review_outcomes VALUES(?,?,?)",
        params![id, raw, crate::library::digest(raw.as_bytes())],
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::State,
        runs::{Decision, Execution, Operation},
        storage::Store,
    };
    const REVIEWER: i64 = 900001;
    struct Fixture {
        path: std::path::PathBuf,
        state: State,
        bot: i64,
        chat: i64,
    }
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "tara-independent-review-{}.sqlite",
                crate::native_session_auth::nonce().unwrap()
            ));
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            let bot = state.active_bot_id();
            let chat = state.current().id;
            let st = state.store.as_mut().unwrap();
            st.intelligence_write(|tx| {
                tx.execute("INSERT INTO bots(id,name,avatar,instructions) SELECT ?, 'Synthetic reviewer', avatar, '' FROM bots WHERE id=?",params![REVIEWER,bot])?;
                Ok(())
            }).unwrap();
            let p = Policy {
                bot,
                revision: 1,
                reviewer: REVIEWER,
                instructions: "Review only supplied action. Deny unrecognized operations.".into(),
                operations: vec!["mcp_list".into()],
            };
            let r = preview_policy(st.connection(), chat, p).unwrap();
            st.intelligence_write(|tx| apply_policy(tx, bot, chat, &r))
                .unwrap();
            Self {
                path,
                state,
                bot,
                chat,
            }
        }
        fn store(&mut self) -> &mut Store {
            self.state.store.as_mut().unwrap()
        }
        fn proposal(&mut self) -> Run {
            let (bot, chat) = (self.bot, self.chat);
            self.store()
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
                .unwrap()
        }
        fn begin(&mut self, run: &Run, now: u64) -> Ticket {
            self.store()
                .intelligence_write(|tx| begin(tx, run, now))
                .unwrap()
        }
        fn permits(&mut self, run: &Run, now: u64) -> bool {
            self.store()
                .intelligence_write(|tx| permits(tx, run, now))
                .unwrap()
        }
        fn finish(&mut self, executed: ExecutedReview, now: u64) -> Outcome {
            self.store()
                .intelligence_write(|tx| finish(tx, executed, now))
                .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            drop(self.state.store.take());
            let _ = std::fs::remove_file(&self.path);
        }
    }
    // Synthetic fixture actually runs in a separate thread, uses only the exact
    // supplied request and returns bound evidence. This is NOT a provider/security
    // isolation acceptance or a production independent reviewer implementation.
    struct FixtureReviewer {
        identity: i64,
        deny: bool,
        calls: usize,
        fail: bool,
        wrong_digest: bool,
    }
    impl FixtureReviewer {
        fn new() -> Self {
            Self {
                identity: REVIEWER,
                deny: false,
                calls: 0,
                fail: false,
                wrong_digest: false,
            }
        }
    }
    impl IndependentReviewer for FixtureReviewer {
        fn identity(&self) -> i64 {
            self.identity
        }
        fn review(&mut self, req: &Request, deadline: Instant) -> Result<ReviewResponse, ()> {
            self.calls += 1;
            if self.fail {
                return Err(());
            }
            let req = req.clone();
            let (deny, wrong_digest) = (self.deny, self.wrong_digest);
            std::thread::spawn(move || {
                if Instant::now() >= deadline { return Err(()); }
                let recognized = req.operation == "mcp_list" && req.payload == "http://127.0.0.1:8765/mcp";
                Ok(ReviewResponse { reviewer:req.policy.reviewer,request_digest:if wrong_digest { "foreign".into() } else {req.digest().map_err(|_| ())?}, execution_id:crate::native_session_auth::nonce()?,verdict:if recognized && !deny {Verdict::Favorable} else {Verdict::Denied},rationale:"Synthetic exact MCP catalog request examined in fixture thread; no network or action executed.".into() })
            }).join().map_err(|_| ())?
        }
    }

    #[test]
    fn favorable_review_is_separate_from_approval_and_one_use_claim() {
        let mut f = Fixture::new();
        let r = f.proposal();
        let now = runs::unix_now();
        assert!(!f.permits(&r, now));
        assert!(f.store().decide_run(r.bot, &r, Decision::Approve).is_err());
        let ticket = f.begin(&r, now);
        assert!(inspect(f.store().connection(), r.bot + 1, r.chat, r.id).is_err());
        assert!(inspect(f.store().connection(), r.bot, r.chat + 1, r.id).is_err());
        assert!(
            inspect(f.store().connection(), r.bot, r.chat, r.id)
                .unwrap()
                .1
                .is_none()
        );
        assert_eq!(
            ticket.request().proposal_digest,
            runs::approval_digest(&r)
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        assert_eq!(ticket.request().payload, r.payload);
        assert!(!f.permits(&r, now)); // pending never grants
        let mut reviewer = FixtureReviewer::new();
        let executed = ticket.execute(&mut reviewer);
        assert_eq!(reviewer.calls, 1);
        let out = f.finish(executed, now);
        assert_eq!(out.verdict, Verdict::Favorable);
        assert!(out.response.is_some());
        assert_eq!(
            runs::find(f.store().connection(), r.id)
                .unwrap()
                .unwrap()
                .status,
            Status::AwaitingApproval
        );
        assert!(matches!(f.store().execute_run().unwrap(), Execution::Idle));
        assert!(f.permits(&r, now));
        assert!(!f.permits(&r, now + TTL));
        assert!(
            f.store()
                .intelligence_write(|tx| begin(tx, &r, now))
                .is_err()
        );
        f.store().decide_run(r.bot, &r, Decision::Approve).unwrap();
        let approved = runs::find(f.store().connection(), r.id).unwrap().unwrap();
        assert!(f.permits(&approved, now));
        // Only obtain the durable claim. Never dispatch transport or use claim.
        assert!(
            matches!(f.store().execute_run().unwrap(),Execution::Tool {run,..} if run.id == r.id)
        );
        assert!(!matches!(
            f.store().execute_run().unwrap(),
            Execution::Tool { .. }
        ));
        assert!(!f.permits(&approved, now)); // stale approved snapshot after claim
    }

    #[test]
    fn denied_failed_foreign_and_wrong_scope_outcomes_are_recorded_without_escalation() {
        let mut f = Fixture::new();
        for (case, expected) in [
            Verdict::Denied,
            Verdict::Failed,
            Verdict::ForeignReviewer,
            Verdict::Failed,
        ]
        .into_iter()
        .enumerate()
        {
            let r = f.proposal();
            let now = runs::unix_now();
            let ticket = f.begin(&r, now);
            let mut reviewer = FixtureReviewer::new();
            match expected {
                Verdict::Denied => reviewer.deny = true,
                Verdict::ForeignReviewer => reviewer.identity = r.bot, // self-review
                Verdict::Failed if case == 1 => reviewer.fail = true,
                _ => reviewer.wrong_digest = true,
            }
            let out = f.finish(ticket.execute(&mut reviewer), now);
            assert_eq!(out.verdict, expected);
            if expected == Verdict::ForeignReviewer {
                assert_eq!(reviewer.calls, 0);
            }
            assert_eq!(outcome(f.store().connection(), r.id).unwrap(), Some(out));
            assert!(!f.permits(&r, now));
            assert!(f.store().decide_run(r.bot, &r, Decision::Approve).is_err());
            assert!(
                f.store()
                    .intelligence_write(|tx| begin(tx, &r, now))
                    .is_err()
            );
            assert_eq!(
                runs::find(f.store().connection(), r.id)
                    .unwrap()
                    .unwrap()
                    .status,
                Status::AwaitingApproval
            );
            f.store().decide_run(r.bot, &r, Decision::Deny).unwrap();
        }
    }

    #[test]
    fn timeout_pending_reconciliation_and_late_completion_never_retry() {
        let mut f = Fixture::new();
        let r = f.proposal();
        let now = runs::unix_now();
        let mut ticket = f.begin(&r, now);
        assert_eq!(
            pending_ids(f.store().connection(), 128).unwrap(),
            vec![r.id]
        );
        assert!(pending_ids(f.store().connection(), 0).is_err());
        ticket.until = Instant::now();
        let mut reviewer = FixtureReviewer::new();
        let out = f.finish(ticket.execute(&mut reviewer), now);
        assert_eq!(out.verdict, Verdict::Timeout);
        assert_eq!(reviewer.calls, 0);
        assert!(!f.permits(&r, now));
        let other = f.proposal();
        let ticket = f.begin(&other, now);
        assert!(
            f.store()
                .intelligence_write(|tx| reconcile_pending(tx, other.id, now))
                .is_err()
        );
        let out = f
            .store()
            .intelligence_write(|tx| reconcile_pending(tx, other.id, now + TTL))
            .unwrap();
        assert_eq!(out.verdict, Verdict::Timeout);
        assert!(
            f.store()
                .intelligence_write(|tx| finish(tx, ticket.execute(&mut reviewer), now + TTL))
                .is_err()
        );
        assert!(!f.permits(&other, now + TTL));
    }

    #[test]
    fn policy_review_binds_owner_exact_queue_and_revokes_in_both_directions() {
        let mut f = Fixture::new();
        let bot = f.bot;
        let chat = f.chat;
        let r = f.proposal();
        let mut p = policy(f.store().connection(), bot).unwrap().unwrap();
        p.revision += 1;
        p.operations.clear();
        let review = preview_policy(f.store().connection(), chat, p.clone()).unwrap();
        assert_eq!(review.affected_queue().len(), 1);
        assert!(
            f.store()
                .intelligence_write(|tx| apply_policy(tx, bot + 1, chat, &review))
                .is_err()
        );
        assert!(
            f.store()
                .intelligence_write(|tx| apply_policy(tx, bot, chat + 1, &review))
                .is_err()
        );
        let another = f.proposal();
        assert!(
            f.store()
                .intelligence_write(|tx| apply_policy(tx, bot, chat, &review))
                .is_err()
        );
        let review = preview_policy(f.store().connection(), chat, p.clone()).unwrap();
        f.store()
            .intelligence_write(|tx| apply_policy(tx, bot, chat, &review))
            .unwrap();
        for id in [r.id, another.id] {
            assert_eq!(
                runs::find(f.store().connection(), id)
                    .unwrap()
                    .unwrap()
                    .status,
                Status::Cancelled
            );
        }
        assert!(
            f.store()
                .intelligence_write(|tx| apply_policy(tx, bot, chat, &review))
                .is_err()
        );
        let fresh = f.proposal(); // no additional independent requirement
        f.store()
            .decide_run(bot, &fresh, Decision::Approve)
            .unwrap();
        p.revision += 1;
        p.operations = vec!["mcp_list".into()];
        let review = preview_policy(f.store().connection(), chat, p.clone()).unwrap();
        f.store()
            .intelligence_write(|tx| apply_policy(tx, bot, chat, &review))
            .unwrap();
        assert_eq!(
            runs::find(f.store().connection(), fresh.id)
                .unwrap()
                .unwrap()
                .status,
            Status::Revoked
        );
        p.revision += 1;
        p.reviewer = bot;
        assert!(preview_policy(f.store().connection(), chat, p).is_err());
    }

    #[test]
    fn exact_payload_pause_and_safety_revision_changes_invalidate_review() {
        let mut f = Fixture::new();
        let r = f.proposal();
        let now = runs::unix_now();
        let ticket = f.begin(&r, now);
        let mut reviewer = FixtureReviewer::new();
        let executed = ticket.execute(&mut reviewer);
        f.store()
            .intelligence_write(|tx| {
                let pause = crate::dispatch_pause::get(tx)?;
                crate::dispatch_pause::set(tx, pause, true)?;
                let pause = crate::dispatch_pause::get(tx)?;
                crate::dispatch_pause::set(tx, pause, false)
            })
            .unwrap();
        assert_eq!(f.finish(executed, now).verdict, Verdict::Stale);
        let r = f.proposal();
        let ticket = f.begin(&r, now);
        f.finish(ticket.execute(&mut reviewer), now);
        let mut changed = r.clone();
        changed.payload = "http://127.0.0.1:8766/mcp".into();
        assert!(!f.permits(&changed, now));
        // Revise B4 restrictions through its actual reviewed policy API. An
        // unrelated denial is a new safety revision, never restoration of review.
        let p = crate::custom_safety_rule_store::policy(f.store().connection(), r.bot).unwrap();
        let review = crate::custom_safety_rule_store::preview(
            f.store().connection(),
            r.bot,
            r.chat,
            &p,
            vec![crate::custom_safety_rules::Rule {
                id: 1,
                action: crate::custom_safety_rules::Action::OpenApp,
                effect: crate::custom_safety_rules::Effect::Deny,
                resource: crate::custom_safety_rules::Resource::Launcher {
                    launcher: crate::custom_safety_rules::Launcher::Calculator,
                },
            }],
        )
        .unwrap();
        f.store()
            .intelligence_write(|tx| {
                crate::custom_safety_rule_store::apply_reviewed(
                    tx,
                    r.bot,
                    r.chat,
                    &review,
                    review.nonce(),
                )
            })
            .unwrap();
        assert!(!f.permits(&r, now));
    }

    #[test]
    fn foreign_process_pending_reopen_is_recorded_as_restart_failure() {
        let mut f = Fixture::new();
        let r = f.proposal();
        let now = runs::unix_now();
        let ticket = f.begin(&r, now);
        // Simulate a request written by a previous process; reopening a SQLite
        // connection alone is deliberately NOT called process-restart evidence.
        let mut req = ticket.request().clone();
        req.epoch = "previous-process-epoch".into();
        let raw = encode(&req).unwrap();
        f.store()
            .intelligence_write(|tx| {
                tx.execute_batch("DROP TRIGGER independent_review_requests_no_update")?;
                tx.execute(
                    "UPDATE independent_review_requests SET record=?,digest=? WHERE run_id=?",
                    params![raw, crate::library::digest(raw.as_bytes()), r.id],
                )?;
                migrate(tx)
            })
            .unwrap();
        drop(f.state.store.take());
        f.state = State::from_store(Store::open(&f.path).unwrap()).unwrap();
        assert!(!f.permits(&r, now));
        let out = f
            .store()
            .intelligence_write(|tx| reconcile_pending(tx, r.id, now))
            .unwrap();
        assert_eq!(out.verdict, Verdict::Restarted);
        assert_eq!(outcome(f.store().connection(), r.id).unwrap(), Some(out));
        assert!(
            f.store()
                .intelligence_write(|tx| begin(tx, &r, now))
                .is_err()
        );
        assert!(f.store().decide_run(r.bot, &r, Decision::Approve).is_err());
    }

    #[test]
    fn deterministic_local_receipt_never_substitutes_for_independent_execution() {
        let mut f = Fixture::new();
        let (bot, chat) = (f.bot, f.chat);
        let p = crate::security_preflight::policy(f.store().connection(), bot).unwrap();
        f.store()
            .intelligence_write(|tx| crate::security_preflight::toggle(tx, bot, chat, p))
            .unwrap();
        let r = f.proposal();
        let now = runs::unix_now();
        f.store()
            .intelligence_write(|tx| crate::security_preflight::record(tx, bot, chat, &r, now))
            .unwrap();
        // Local evidence is present, but the independent reviewer has not run.
        assert!(!f.permits(&r, now));
        assert!(f.store().decide_run(bot, &r, Decision::Approve).is_err());
        let ticket = f.begin(&r, now);
        f.finish(ticket.execute(&mut FixtureReviewer::new()), now);
        // Both additional restrictions now pass; mandatory human approval remains.
        assert_eq!(
            runs::find(f.store().connection(), r.id)
                .unwrap()
                .unwrap()
                .status,
            Status::AwaitingApproval
        );
        f.store().decide_run(bot, &r, Decision::Approve).unwrap();
    }

    #[test]
    fn immutable_records_and_corruption_fail_closed() {
        let mut f = Fixture::new();
        let r = f.proposal();
        let now = runs::unix_now();
        let ticket = f.begin(&r, now);
        f.finish(ticket.execute(&mut FixtureReviewer::new()), now);
        for table in [
            "independent_review_policies",
            "independent_review_requests",
            "independent_review_outcomes",
        ] {
            assert!(
                f.store()
                    .intelligence_write(
                        |tx| tx.execute(&format!("UPDATE {table} SET digest='bad'"), [])
                    )
                    .is_err()
            );
            assert!(
                f.store()
                    .intelligence_write(|tx| tx.execute(&format!("DELETE FROM {table}"), []))
                    .is_err()
            );
            assert!(
                f.store()
                    .intelligence_write(|tx| tx.execute(
                        &format!("INSERT OR REPLACE INTO {table} SELECT * FROM {table}"),
                        []
                    ))
                    .is_err()
            );
        }
        f.store()
            .intelligence_write(|tx| {
                tx.execute_batch("DROP TRIGGER independent_review_outcomes_no_update")?;
                tx.execute(
                    "UPDATE independent_review_outcomes SET digest=printf('%064d',0) WHERE run_id=?",
                    [r.id],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(
            !f.store()
                .intelligence_write(|tx| permits(tx, &r, now))
                .unwrap_or(false)
        );
        assert!(f.store().decide_run(r.bot, &r, Decision::Approve).is_err());
    }
}
