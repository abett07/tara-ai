//! Finite, explicitly deployed deterministic local output policies.
//! No agent-run approval, provider call, external I/O or tool dispatch.
use crate::{
    app::State,
    runs::{self, Operation},
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_output_routines(id INTEGER PRIMARY KEY AUTOINCREMENT,owner INTEGER NOT NULL,chat INTEGER NOT NULL,spec TEXT NOT NULL,digest TEXT NOT NULL CHECK(length(digest)=64),pause_revision INTEGER NOT NULL,next_index INTEGER NOT NULL DEFAULT 0,status TEXT NOT NULL CHECK(status IN('active','completed','stopped','expired')));
    CREATE TABLE IF NOT EXISTS local_output_occurrences(routine INTEGER NOT NULL REFERENCES local_output_routines(id),ordinal INTEGER NOT NULL,due INTEGER NOT NULL,generated INTEGER NOT NULL,body TEXT NOT NULL,PRIMARY KEY(routine,ordinal),UNIQUE(routine,due));
    CREATE TABLE IF NOT EXISTS local_output_replacements(parent INTEGER PRIMARY KEY REFERENCES local_output_routines(id),successor INTEGER NOT NULL UNIQUE REFERENCES local_output_routines(id),confirmed INTEGER NOT NULL CHECK(confirmed>=0),CHECK(successor>parent));
    CREATE TABLE IF NOT EXISTS local_output_hold_state(routine INTEGER PRIMARY KEY REFERENCES local_output_routines(id),held INTEGER NOT NULL CHECK(held IN(0,1)),revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 64));
    CREATE TABLE IF NOT EXISTS local_output_hold_receipts(routine INTEGER NOT NULL REFERENCES local_output_routines(id),revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 64),held INTEGER NOT NULL CHECK(held IN(0,1)),nonce TEXT NOT NULL UNIQUE CHECK(length(nonce)=32),reviewed INTEGER NOT NULL,confirmed INTEGER NOT NULL,PRIMARY KEY(routine,revision),CHECK(reviewed>=0 AND confirmed>=reviewed AND confirmed<reviewed+300));
    CREATE TABLE IF NOT EXISTS local_output_held_slots(routine INTEGER NOT NULL REFERENCES local_output_routines(id),ordinal INTEGER NOT NULL,due INTEGER NOT NULL,skipped INTEGER NOT NULL,revision INTEGER NOT NULL,PRIMARY KEY(routine,ordinal),FOREIGN KEY(routine,revision) REFERENCES local_output_hold_receipts(routine,revision));")
}
/// Only schema version 1 is accepted. Unknown versions and unknown fields are
/// rejected at decode time, so a newer writer cannot be silently downgraded.
pub const SCHEMA_VERSION: u32 = 1;
fn default_version() -> u32 {
    SCHEMA_VERSION
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    #[serde(default = "default_version")]
    pub version: u32,
    pub owner: i64,
    pub chat: i64,
    pub operation: String,
    pub payload: String,
    pub first: u64,
    pub interval: u64,
    pub count: u64,
    pub expires: u64,
}
impl Spec {
    /// Strict decode: rejected when the version is unsupported or the stored
    /// document has unknown fields.
    pub fn decode(raw: &str) -> rusqlite::Result<Self> {
        let spec: Spec = serde_json::from_str(raw).map_err(|_| invalid())?;
        if spec.version != SCHEMA_VERSION {
            return Err(invalid());
        }
        Ok(spec)
    }
    fn output(&self) -> rusqlite::Result<String> {
        if self.version != SCHEMA_VERSION {
            return Err(invalid());
        }
        let op = Operation::parse(&self.operation)?;
        if !matches!(op, Operation::DraftNote | Operation::DraftChecklist)
            || self.owner < 0
            || self.chat <= 0
            || !(1..=10).contains(&self.count)
            || self.interval < 60
            || self
                .interval
                .checked_mul(self.count)
                .is_none_or(|v| v > 604800)
            || self
                .first
                .checked_add(self.interval.checked_mul(self.count).ok_or_else(invalid)?)
                != Some(self.expires)
            || self.payload.len() > 2000
            || !crate::intelligence::safe_text(&self.payload)
        {
            return Err(invalid());
        }
        op.execute(&self.payload).ok_or_else(invalid)
    }
    fn due(&self, n: u64) -> rusqlite::Result<u64> {
        self.first
            .checked_add(n.checked_mul(self.interval).ok_or_else(invalid)?)
            .ok_or_else(invalid)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub spec: Spec,
    pub output: String,
    pause: i64,
    review_until: u64,
}

/// Deterministic, side-effect-free slot preview for the reviewed spec. It only
/// derives timestamps and repeats the already-reviewed output; it never reads
/// or writes routine state.
pub fn preview_slots(spec: &Spec, limit: usize) -> rusqlite::Result<Vec<(u64, String)>> {
    if spec.version != SCHEMA_VERSION || !(1..=10).contains(&limit) {
        return Err(invalid());
    }
    let body = spec.output()?;
    (0..limit.min(spec.count as usize))
        .map(|n| Ok((spec.due(n as u64)?, body.clone())))
        .collect()
}
pub fn preview(
    c: &Transaction<'_>,
    owner: i64,
    chat: i64,
    raw: &str,
    count: u64,
    now: u64,
) -> rusqlite::Result<Preview> {
    let pause = crate::dispatch_pause::get(c)?;
    if pause.paused || !runs::owner_exists(c, owner, chat)? {
        return Err(invalid());
    }
    let (interval, op, payload) = crate::schedule::parse(raw)?;
    let first = now.checked_add(interval).ok_or_else(invalid)?;
    let spec = Spec {
        version: SCHEMA_VERSION,
        owner,
        chat,
        operation: op.key().into(),
        payload: payload.into(),
        first,
        interval,
        count,
        expires: first
            .checked_add(interval.checked_mul(count).ok_or_else(invalid)?)
            .ok_or_else(invalid)?,
    };
    let output = spec.output()?;
    // Entire deployment from approval to expiry at most seven days.
    if spec.expires - now > 604800 {
        return Err(invalid());
    }
    Ok(Preview {
        spec,
        output,
        pause: pause.revision,
        review_until: first.min(now.checked_add(300).ok_or_else(invalid)?),
    })
}
pub fn deploy(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &Preview,
    now: u64,
) -> rusqlite::Result<i64> {
    let p = crate::dispatch_pause::get(tx)?;
    if p.paused
        || p.revision != r.pause
        || now >= r.review_until
        || r.review_until > now.checked_add(300).ok_or_else(invalid)?
        || r.spec.first <= now
        || r.spec.expires - now > 604800
        || r.spec.owner != owner
        || r.spec.chat != chat
        || !runs::owner_exists(tx, owner, chat)?
        || r.spec.output()? != r.output
    {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM local_output_routines WHERE owner=?",
        [owner],
        |r| r.get(0),
    )?;
    let active: i64 = tx.query_row(
        "SELECT count(*) FROM local_output_routines WHERE status='active'",
        [],
        |r| r.get(0),
    )?;
    if count >= 16 || active >= 64 {
        return Err(invalid());
    }
    let spec = serde_json::to_string(&r.spec).map_err(|_| invalid())?;
    let digest = crate::library::digest(spec.as_bytes());
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_output_routines WHERE owner=? AND digest=?)",
        params![owner, digest],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid());
    }
    tx.execute("INSERT INTO local_output_routines(owner,chat,spec,digest,pause_revision,status) VALUES(?,?,?,?,?,'active')",params![owner,chat,spec,digest,r.pause])?;
    Ok(tx.last_insert_rowid())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub ordinal: u64,
    pub due: u64,
    pub generated: u64,
    pub body: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldReceipt {
    pub revision: u64,
    pub held: bool,
    pub nonce: String,
    pub reviewed: u64,
    pub confirmed: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldSlot {
    pub ordinal: u64,
    pub due: u64,
    pub skipped: u64,
    pub revision: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routine {
    pub id: i64,
    pub digest: String,
    pub spec: Spec,
    pub status: String,
    pub next: u64,
    pub pause_revision: i64,
    pub outputs: Vec<Occurrence>,
    pub held: bool,
    pub hold_revision: u64,
    pub hold_receipts: Vec<HoldReceipt>,
    pub held_slots: Vec<HeldSlot>,
    /// Linked routine ID and confirmation UTC epoch, retained in exact reviews.
    pub predecessor: Option<(i64, u64)>,
    pub successor: Option<(i64, u64)>,
}
pub fn list(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Routine>> {
    let mut q=c.prepare("SELECT id,chat,spec,digest,next_index,status,pause_revision FROM local_output_routines WHERE owner=? ORDER BY id DESC LIMIT 17")?;
    let rows = q
        .query_map([owner], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, u64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 16 {
        return Err(invalid());
    }
    let mut out = Vec::new();
    for (id, chat, raw, digest, next, status, pause_revision) in rows {
        let spec = Spec::decode(&raw)?;
        if spec.owner != owner
            || spec.chat != chat
            || crate::library::digest(raw.as_bytes()) != digest
            || pause_revision <= 0
            || next > spec.count
            || (status == "completed") != (next == spec.count)
            || !matches!(
                status.as_str(),
                "active" | "completed" | "stopped" | "expired"
            )
        {
            return Err(invalid());
        }
        let body = spec.output()?;
        let mut q=c.prepare("SELECT ordinal,due,generated,body FROM local_output_occurrences WHERE routine=? ORDER BY ordinal LIMIT 11")?;
        let outputs = q
            .query_map([id], |r| {
                Ok(Occurrence {
                    ordinal: r.get(0)?,
                    due: r.get(1)?,
                    generated: r.get(2)?,
                    body: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (held, hold_revision, hold_receipts, held_slots) = hold_inventory(c, id, &spec, next)?;
        if outputs.len() > 10
            || outputs
                .iter()
                .map(|o| o.ordinal + 1)
                .chain(held_slots.iter().map(|o| o.ordinal + 1))
                .max()
                .unwrap_or(0)
                != next
            || held_slots
                .iter()
                .any(|h| outputs.iter().any(|o| o.ordinal == h.ordinal))
            || outputs.iter().any(|o| {
                o.ordinal >= next
                    || spec.due(o.ordinal) != Ok(o.due)
                    || o.body != body
                    || o.generated < o.due
                    || hold_receipts
                        .iter()
                        .filter(|h| h.confirmed < o.generated)
                        .next_back()
                        .is_some_and(|h| h.held)
                    || spec.due(o.ordinal + 1).is_ok_and(|end| o.generated >= end)
            })
        {
            return Err(invalid());
        }
        out.push(Routine {
            id,
            digest,
            spec,
            status,
            next,
            pause_revision,
            outputs,
            held,
            hold_revision,
            hold_receipts,
            held_slots,
            predecessor: None,
            successor: None,
        });
    }
    // Include dangling and cross-owner links touching this inventory; never silently
    // present corrupt lineage as an unlinked, replaceable routine.
    let mut q = c.prepare("SELECT parent,successor,confirmed FROM local_output_replacements WHERE parent IN (SELECT id FROM local_output_routines WHERE owner=?) OR successor IN (SELECT id FROM local_output_routines WHERE owner=?) LIMIT 17")?;
    let links = q
        .query_map(params![owner, owner], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, u64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if links.len() > 15 {
        return Err(invalid());
    }
    for (parent, successor, confirmed) in links {
        let a = out
            .iter()
            .position(|r| r.id == parent)
            .ok_or_else(invalid)?;
        let b = out
            .iter()
            .position(|r| r.id == successor)
            .ok_or_else(invalid)?;
        if successor <= parent
            || out[a].status != "stopped"
            || out[a].spec.chat != out[b].spec.chat
            || out[a].pause_revision != out[b].pause_revision
            || out[b].spec.first <= confirmed
            || confirmed >= out[a].spec.expires
            || out[a].outputs.iter().any(|o| o.generated > confirmed)
            || out[a].successor.is_some()
            || out[b].predecessor.is_some()
        {
            return Err(invalid());
        }
        out[a].successor = Some((successor, confirmed));
        out[b].predecessor = Some((parent, confirmed));
    }
    if out.iter().any(|r| match (r.predecessor, r.successor) {
        (Some((_, created)), Some((_, replaced))) => replaced < created,
        _ => false,
    }) {
        return Err(invalid());
    }
    Ok(out)
}

// Additive tables leave legacy routine/occurrence layouts and recorded outputs intact.
// Lead readiness must require all three tables/columns before any worker is started;
// older workers must never share a workspace using hold state.
fn hold_inventory(
    c: &Connection,
    id: i64,
    spec: &Spec,
    next: u64,
) -> rusqlite::Result<(bool, u64, Vec<HoldReceipt>, Vec<HeldSlot>)> {
    use rusqlite::OptionalExtension;
    let state = c
        .query_row(
            "SELECT held,revision FROM local_output_hold_state WHERE routine=?",
            [id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u64>(1)?)),
        )
        .optional()?;
    let mut q = c.prepare("SELECT revision,held,nonce,reviewed,confirmed FROM local_output_hold_receipts WHERE routine=? ORDER BY revision LIMIT 65")?;
    let receipts = q
        .query_map([id], |r| {
            let held: i64 = r.get(1)?;
            if !(0..=1).contains(&held) {
                return Err(invalid());
            }
            Ok(HoldReceipt {
                revision: r.get(0)?,
                held: held == 1,
                nonce: r.get(2)?,
                reviewed: r.get(3)?,
                confirmed: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if receipts.len() > 64
        || receipts.iter().enumerate().any(|(i, r)| {
            r.revision != i as u64 + 1
                || r.held != (i % 2 == 0)
                || r.nonce.len() != 32
                || !r.nonce.bytes().all(|b| b.is_ascii_hexdigit())
                || r.confirmed < r.reviewed
                || r.reviewed
                    .checked_add(300)
                    .is_none_or(|end| r.confirmed >= end)
                || r.confirmed >= spec.expires
                || (i > 0 && r.reviewed < receipts[i - 1].confirmed)
        })
    {
        return Err(invalid());
    }
    let expected = receipts.last().map(|r| (i64::from(r.held), r.revision));
    if state != expected {
        return Err(invalid());
    }
    let (held, revision) = state.unwrap_or((0, 0));
    let mut q = c.prepare("SELECT ordinal,due,skipped,revision FROM local_output_held_slots WHERE routine=? ORDER BY ordinal LIMIT 11")?;
    let slots = q
        .query_map([id], |r| {
            Ok(HeldSlot {
                ordinal: r.get(0)?,
                due: r.get(1)?,
                skipped: r.get(2)?,
                revision: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if slots.len() > 10
        || slots.iter().any(|s| {
            let receipt = receipts.iter().find(|r| r.revision == s.revision);
            s.ordinal >= next
                || spec.due(s.ordinal) != Ok(s.due)
                || s.skipped < s.due
                || s.skipped >= spec.expires
                || receipt.is_none_or(|r| !r.held || r.confirmed > s.skipped)
                || receipts
                    .iter()
                    .any(|r| r.revision > s.revision && r.confirmed < s.skipped)
        })
    {
        return Err(invalid());
    }
    Ok((held == 1, revision, receipts, slots))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct HoldReview {
    routine: Routine,
    history: History,
    held: bool,
    nonce: String,
    reviewed: u64,
    until: u64,
}
fn hold_eligible(
    c: &Connection,
    owner: i64,
    chat: i64,
    r: &Routine,
    held: bool,
    now: u64,
) -> rusqlite::Result<()> {
    let pause = crate::dispatch_pause::get(c)?;
    if pause.paused
        || pause.revision != r.pause_revision
        || r.spec.owner != owner
        || r.spec.chat != chat
        || !open_scope(c, owner, chat)?
        || r.status != "active"
        || r.successor.is_some()
        || r.held == held
        || r.hold_revision >= 64
        || r.next >= r.spec.count
        || now >= r.spec.expires
        || r.outputs.iter().any(|o| o.generated > now)
        || r.held_slots.iter().any(|s| s.skipped > now)
        || r.hold_receipts.last().is_some_and(|h| h.confirmed > now)
        || r.predecessor.is_some_and(|(_, at)| at > now)
        || (!held && r.spec.due(r.spec.count - 1)? <= now)
        || !list(c, owner)?.contains(r)
    {
        return Err(invalid());
    }
    Ok(())
}
fn hold_preview(
    c: &Connection,
    owner: i64,
    chat: i64,
    r: &Routine,
    held: bool,
    now: u64,
) -> rusqlite::Result<HoldReview> {
    hold_eligible(c, owner, chat, r, held, now)?;
    Ok(HoldReview {
        routine: r.clone(),
        history: history(c, r, now)?,
        held,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        reviewed: now,
        until: now.checked_add(300).ok_or_else(invalid)?,
    })
}
// Advance only elapsed slots, without an output receipt. Resume calls this while
// still held, then clears the hold; equality with 'now' is deliberately skipped.
fn skip_held_slots(tx: &Transaction<'_>, r: &Routine, now: u64) -> rusqlite::Result<bool> {
    if !r.held || r.status != "active" || now >= r.spec.expires {
        return Err(invalid());
    }
    let mut next = r.next;
    while next < r.spec.count && r.spec.due(next)? <= now {
        tx.execute(
            "INSERT INTO local_output_held_slots VALUES(?,?,?,?,?)",
            params![r.id, next, r.spec.due(next)?, now, r.hold_revision],
        )?;
        next += 1;
    }
    if next == r.next {
        return Ok(false);
    }
    tx.execute(
        "UPDATE local_output_routines SET next_index=?,status=? WHERE id=?",
        params![
            next,
            if next == r.spec.count {
                "completed"
            } else {
                "active"
            },
            r.id
        ],
    )?;
    Ok(true)
}
fn hold_reviewed(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &HoldReview,
    now: u64,
) -> rusqlite::Result<()> {
    if now < review.reviewed
        || now >= review.until
        || review.reviewed.checked_add(300) != Some(review.until)
        || review.nonce.len() != 32
        || !review.nonce.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid());
    }
    hold_eligible(tx, owner, chat, &review.routine, review.held, now)?;
    if history(tx, &review.routine, review.reviewed)? != review.history {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT local_output_hold")?;
    let result = (|| {
        let r = &review.routine;
        if !review.held {
            skip_held_slots(tx, r, now)?;
        }
        let revision = r.hold_revision + 1;
        tx.execute(
            "INSERT INTO local_output_hold_receipts VALUES(?,?,?,?,?,?)",
            params![
                r.id,
                revision,
                review.held,
                review.nonce,
                review.reviewed,
                now
            ],
        )?;
        tx.execute("INSERT INTO local_output_hold_state VALUES(?,?,?) ON CONFLICT(routine) DO UPDATE SET held=excluded.held,revision=excluded.revision",
            params![r.id, review.held, revision])?;
        if review.held {
            let mut held = r.clone();
            held.held = true;
            held.hold_revision = revision;
            skip_held_slots(tx, &held, now)?;
        }
        list(tx, owner)?;
        tx.execute_batch("RELEASE local_output_hold")?;
        Ok(())
    })();
    if result.is_err() {
        tx.execute_batch("ROLLBACK TO local_output_hold; RELEASE local_output_hold")?;
    }
    result
}

fn open_scope(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<bool> {
    Ok(runs::owner_exists(c, owner, chat)?
        && !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplacementReview {
    pub original: History,
    pub replacement: Preview,
    pub reviewed_at: u64,
}
fn replacement_preview(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    original: &Routine,
    raw: &str,
    count: u64,
    now: u64,
) -> rusqlite::Result<ReplacementReview> {
    let replacement = preview(tx, owner, chat, raw, count, now)?;
    if !open_scope(tx, owner, chat)?
        || original.spec.chat != chat
        || original.spec.owner != owner
        || original.status != "active"
        || original.held
        || original.successor.is_some()
        || original.pause_revision != replacement.pause
        || now >= original.spec.expires
        || original.outputs.iter().any(|o| o.generated > now)
        || original.predecessor.is_some_and(|(_, at)| at > now)
        || !list(tx, owner)?.contains(original)
    {
        return Err(invalid());
    }
    Ok(ReplacementReview {
        original: history(tx, original, now)?,
        replacement,
        reviewed_at: now,
    })
}
fn replace_reviewed(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &ReplacementReview,
    now: u64,
) -> rusqlite::Result<i64> {
    let old = &review.original.routine;
    let new = &review.replacement;
    let pause = crate::dispatch_pause::get(tx)?;
    if now < review.reviewed_at
        || now >= new.review_until
        || new.review_until
            != new
                .spec
                .first
                .min(review.reviewed_at.checked_add(300).ok_or_else(invalid)?)
        || pause.paused
        || pause.revision != new.pause
        || old.pause_revision != pause.revision
        || old.spec.owner != owner
        || old.spec.chat != chat
        || old.status != "active"
        || old.held
        || old.successor.is_some()
        || now >= old.spec.expires
        || !open_scope(tx, owner, chat)?
        || !list(tx, owner)?.contains(old)
        || history(tx, old, review.reviewed_at)? != review.original
    {
        return Err(invalid());
    }
    // Protect both mutations even if a caller catches this error and commits its
    // outer transaction. No old occurrence or spec is rewritten.
    tx.execute_batch("SAVEPOINT local_output_replace")?;
    let result = (|| {
        stop(tx, owner, old)?;
        let id = deploy(tx, owner, chat, new, now)?;
        tx.execute(
            "INSERT INTO local_output_replacements(parent,successor,confirmed) VALUES(?,?,?)",
            params![old.id, id, now],
        )?;
        list(tx, owner)?;
        tx.execute_batch("RELEASE local_output_replace")?;
        Ok(id)
    })();
    match result {
        Ok(id) => Ok(id),
        Err(e) => {
            tx.execute_batch("ROLLBACK TO local_output_replace; RELEASE local_output_replace")?;
            Err(e)
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextSlot {
    Waiting { ordinal: u64, due: u64 },
    Eligible { ordinal: u64, due: u64 },
    None(&'static str),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotState {
    Recorded(u64),
    MissingPast,
    HeldSkipped(u64),
    Held,
    Pending,
    Due,
    CoalescingCandidate,
    NotEligible,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub routine: Routine,
    pub next: NextSlot,
    pub slots: Vec<(u64, u64, SlotState)>,
}
fn history(c: &Connection, r: &Routine, now: u64) -> rusqlite::Result<History> {
    let pause = crate::dispatch_pause::get(c)?;
    let next = if r.status != "active" {
        NextSlot::None(match r.status.as_str() {
            "completed" => "Finite policy completed",
            "stopped" => "Stopped; reason not separately recorded",
            "expired" => "Expired without backfill",
            _ => "Unknown status",
        })
    } else if !runs::owner_exists(c, r.spec.owner, r.spec.chat)? {
        NextSlot::None("Originating scope unavailable")
    } else if pause.paused {
        NextSlot::None("Workspace paused; future outputs held")
    } else if pause.revision != r.pause_revision {
        NextSlot::None("Pause revision changed; worker will stop this policy")
    } else if now >= r.spec.expires {
        NextSlot::None("Past expiry; worker will mark expired")
    } else if r.held {
        NextSlot::None("Routine held; elapsed slots skipped, no output or extension")
    } else if now < r.spec.due(r.next)? {
        NextSlot::Waiting {
            ordinal: r.next,
            due: r.spec.due(r.next)?,
        }
    } else {
        let ordinal = ((now - r.spec.first) / r.spec.interval).min(r.spec.count - 1);
        NextSlot::Eligible {
            ordinal,
            due: r.spec.due(ordinal)?,
        }
    };
    let mut slots = Vec::new();
    for ordinal in 0..r.spec.count {
        let due = r.spec.due(ordinal)?;
        let state = if let Some(o) = r.outputs.iter().find(|o| o.ordinal == ordinal) {
            SlotState::Recorded(o.generated)
        } else if let Some(h) = r.held_slots.iter().find(|h| h.ordinal == ordinal) {
            SlotState::HeldSkipped(h.skipped)
        } else if r.status == "active"
            && r.held
            && ordinal >= r.next
            && due <= now
            && now < r.spec.expires
        {
            SlotState::Held
        } else if ordinal < r.next {
            SlotState::MissingPast
        } else {
            match next {
                NextSlot::None(_) => SlotState::NotEligible,
                NextSlot::Eligible { ordinal: n, .. } if ordinal == n => SlotState::Due,
                NextSlot::Eligible { ordinal: n, .. } if ordinal < n => {
                    SlotState::CoalescingCandidate
                }
                _ => SlotState::Pending,
            }
        };
        slots.push((ordinal, due, state));
    }
    Ok(History {
        routine: r.clone(),
        next,
        slots,
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopReview {
    pub chat: i64,
    pub routine: Routine,
}
fn stop_preview(
    c: &Connection,
    owner: i64,
    chat: i64,
    r: &Routine,
) -> rusqlite::Result<StopReview> {
    if r.spec.owner!=owner||r.spec.chat!=chat||r.status!="active"||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?||!list(c,owner)?.contains(r){return Err(invalid());}
    Ok(StopReview {
        chat,
        routine: r.clone(),
    })
}
fn stop_reviewed(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &StopReview,
) -> rusqlite::Result<()> {
    if stop_preview(tx, owner, chat, &r.routine)? != *r {
        return Err(invalid());
    }
    stop(tx, owner, &r.routine)
}
pub fn stop(tx: &Transaction<'_>, owner: i64, r: &Routine) -> rusqlite::Result<()> {
    if r.status != "active" || !list(tx, owner)?.contains(r) {
        return Err(invalid());
    }
    tx.execute(
        "UPDATE local_output_routines SET status='stopped' WHERE id=? AND owner=?",
        params![r.id, owner],
    )?;
    Ok(())
}
pub fn tick(tx: &Transaction<'_>, now: u64) -> rusqlite::Result<bool> {
    let p = crate::dispatch_pause::get(tx)?;
    let mut q=tx.prepare("SELECT id,owner,chat,spec,digest,pause_revision,next_index FROM local_output_routines WHERE status='active' ORDER BY id LIMIT 64")?;
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, u64>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut changed = false;
    for (id, owner, chat, raw, digest, revision, next) in rows {
        // Lineage is part of the worker's authority, too. Corruption fails the
        // transaction before any output can be recorded for this owner.
        let routine = list(tx, owner)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(invalid)?;
        let spec = Spec::decode(&raw).ok().filter(|s| {
            s.owner == owner
                && s.chat == chat
                && crate::library::digest(raw.as_bytes()) == digest
                && s.output().is_ok()
                && next < s.count
        });
        if p.paused
            || p.revision != revision
            || spec.is_none()
            || !runs::owner_exists(tx, owner, chat)?
        {
            tx.execute(
                "UPDATE local_output_routines SET status='stopped' WHERE id=?",
                [id],
            )?;
            changed = true;
            continue;
        }
        let s = spec.unwrap();
        if now >= s.expires {
            tx.execute(
                "UPDATE local_output_routines SET status='expired' WHERE id=?",
                [id],
            )?;
            changed = true;
            continue;
        }
        if routine.held {
            changed |= skip_held_slots(tx, &routine, now)?;
            continue;
        }
        if now < s.due(next)? {
            continue;
        }
        let ordinal = ((now - s.first) / s.interval).min(s.count - 1);
        // Deterministic output and occurrence identity commit together.
        tx.execute(
            "INSERT INTO local_output_occurrences VALUES(?,?,?,?,?)",
            params![id, ordinal, s.due(ordinal)?, now, s.output()?],
        )?;
        tx.execute(
            "UPDATE local_output_routines SET next_index=?,status=? WHERE id=?",
            params![
                ordinal + 1,
                if ordinal + 1 == s.count {
                    "completed"
                } else {
                    "active"
                },
                id
            ],
        )?;
        return Ok(true);
    }
    Ok(changed)
}
#[derive(Default)]
pub struct Panel {
    pub raw: TextEdit,
    pub count: TextEdit,
    pub preview: Option<Preview>,
    pub rows: Vec<Routine>,
    pub history: Option<History>,
    history_scope: Option<(i64, i64, i64)>,
    pub stop_review: Option<(StopReview, Instant)>,
    replacement_target: Option<Routine>,
    replacement_review: Option<(ReplacementReview, Instant)>,
    hold_review: Option<(HoldReview, Instant)>,
    pub notice: String,
}
impl Panel {
    /// Navigation handlers clear replacement AND hold/resume reviews here before leaving the view.
    /// Current-scope checks and polling are additional fences, not a navigation log.
    pub fn clear_replacement(&mut self) {
        self.hold_review = None;
        self.replacement_target = None;
        self.replacement_review = None;
    }
}
impl State {
    fn routine_replacement_context(&self) -> bool {
        self.live_allowed()
            && !self.current().archived
            && self.section.is_none()
            && self.activity_tab == 1
            && (self.show_activity || self.mobile_pane == crate::app::MobilePane::Activity)
    }
    pub fn refresh_local_routines(&mut self) {
        let owner = self.active_bot_id();
        match self.store.as_ref().map(|s| list(s.connection(), owner)) {
            Some(Ok(rows)) => self.local_routines.rows = rows,
            _ => {
                self.local_routines.rows.clear();
                self.local_routines.notice =
                    "Routine inventory unavailable; no history or next slot asserted.".into();
            }
        }
        self.local_routines.history =
            self.local_routines
                .history_scope
                .and_then(|(bot, chat, id)| {
                    if bot != owner || chat != self.current().id {
                        return None;
                    }
                    let r = self.local_routines.rows.iter().find(|r| r.id == id)?;
                    history(self.store.as_ref()?.connection(), r, runs::unix_now()).ok()
                });
        if self.local_routines.history.is_none() {
            self.local_routines.history_scope = None;
        }
        if !self.routine_replacement_context() {
            self.local_routines.clear_replacement();
        }
        if self
            .local_routines
            .hold_review
            .as_ref()
            .is_some_and(|(r, until)| {
                Instant::now() >= *until
                    || runs::unix_now() >= r.until
                    || r.routine.spec.owner != owner
                    || r.routine.spec.chat != self.current().id
                    || !self.local_routines.rows.contains(&r.routine)
            })
        {
            self.local_routines.hold_review = None;
        }
        if self
            .local_routines
            .replacement_target
            .as_ref()
            .is_some_and(|r| {
                r.spec.owner != owner
                    || r.spec.chat != self.current().id
                    || self.current().archived
                    || !self.local_routines.rows.contains(r)
            })
        {
            self.local_routines.replacement_target = None;
            self.local_routines.replacement_review = None;
        }
        if self
            .local_routines
            .replacement_review
            .as_ref()
            .is_some_and(|(r, until)| {
                Instant::now() >= *until
                    || runs::unix_now() >= r.replacement.review_until
                    || self.local_routines.replacement_target.as_ref() != Some(&r.original.routine)
            })
        {
            self.local_routines.replacement_review = None;
        }
        if self
            .local_routines
            .stop_review
            .as_ref()
            .is_some_and(|(r, until)| {
                r.chat != self.current().id
                    || r.routine.spec.owner != owner
                    || !self.local_routines.rows.contains(&r.routine)
                    || Instant::now() >= *until
            })
        {
            self.local_routines.stop_review = None;
        }
        if self
            .local_routines
            .preview
            .as_ref()
            .is_some_and(|p| p.spec.owner != owner || p.spec.chat != self.current().id)
        {
            self.local_routines.preview = None;
        }
    }
    pub fn preview_local_routine(&mut self) {
        self.local_routines.preview = None;
        self.local_routines.replacement_target = None;
        self.local_routines.replacement_review = None;
        if !self.live_allowed() || self.current().archived {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let raw = self.local_routines.raw.text.clone();
        let r = self
            .local_routines
            .count
            .text
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|count| {
                self.store
                    .as_mut()?
                    .intelligence_write(|tx| {
                        preview(tx, owner, chat, &raw, count, runs::unix_now())
                    })
                    .ok()
            });
        self.local_routines.notice = if r.is_some() {
            "Review exact local output and deployment bounds. No execution yet."
        } else {
            "Use seconds + note: or checklist:, 1–10 occurrences, total <=7 days."
        }
        .into();
        self.local_routines.preview = r;
    }
    pub fn deploy_local_routine(&mut self) {
        if !self.live_allowed() || self.current().archived {
            return;
        }
        let Some(r) = self.local_routines.preview.take() else {
            return;
        };
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let exact = crate::schedule::parse(&self.local_routines.raw.text).is_ok_and(|(i, o, p)| {
            i == r.spec.interval && o.key() == r.spec.operation && p == r.spec.payload
        }) && self.local_routines.count.text.trim().parse::<u64>().ok()
            == Some(r.spec.count);
        let ok = exact
            && self
                .store
                .as_mut()
                .unwrap()
                .intelligence_write(|tx| deploy(tx, owner, chat, &r, runs::unix_now()))
                .is_ok();
        self.local_routines.notice = if ok {
            "Finite local output routine deployed. No tools, provider or external actions."
        } else {
            "Review changed or expired; no deployment."
        }
        .into();
        self.refresh_local_routines();
    }
    pub fn inspect_local_routine(&mut self, r: &Routine) {
        if !self.live_allowed() || r.spec.owner != self.active_bot_id() {
            return;
        }
        self.local_routines.history_scope = Some((self.active_bot_id(), self.current().id, r.id));
        self.refresh_local_routines();
    }
    pub fn close_routine_history(&mut self) {
        self.local_routines.history_scope = None;
        self.local_routines.history = None;
    }
    pub fn select_routine_replacement(&mut self, r: &Routine) {
        self.local_routines.replacement_target = None;
        self.local_routines.replacement_review = None;
        if !self.routine_replacement_context()
            || r.status != "active"
            || r.spec.owner != self.active_bot_id()
            || r.spec.chat != self.current().id
        {
            return;
        }
        self.refresh_local_routines();
        if self.local_routines.rows.contains(r) {
            self.local_routines.replacement_target = Some(r.clone());
            self.local_routines.preview = None;
            self.local_routines.notice = format!(
                "Selected routine #{}. Enter replacement seconds, note/checklist and count above, then review replacement.",
                r.id
            );
        }
    }
    pub fn review_routine_replacement(&mut self) {
        self.local_routines.replacement_review = None;
        if !self.routine_replacement_context() {
            return;
        }
        let Some(old) = self.local_routines.replacement_target.clone() else {
            return;
        };
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let raw = self.local_routines.raw.text.clone();
        let count = self.local_routines.count.text.trim().parse::<u64>().ok();
        let review = count.and_then(|count| {
            self.store
                .as_mut()?
                .intelligence_write(|tx| {
                    replacement_preview(tx, owner, chat, &old, &raw, count, runs::unix_now())
                })
                .ok()
        });
        self.local_routines.notice = if review.is_some() {
            "Review the complete original snapshot and exact future replacement. Confirmation is one use, within five minutes and before first due."
        } else { "Replacement unavailable or selection changed; select current active routine and review again." }.into();
        self.local_routines.replacement_review =
            review.map(|r| (r, Instant::now() + Duration::from_secs(300)));
    }
    pub fn confirm_routine_replacement(&mut self, reviewed_until: Instant) {
        if self
            .local_routines
            .replacement_review
            .as_ref()
            .map(|(_, until)| *until)
            != Some(reviewed_until)
        {
            return;
        }
        let Some((r, until)) = self.local_routines.replacement_review.take() else {
            return;
        };
        if !self.routine_replacement_context()
            || Instant::now() >= until
            || self.local_routines.replacement_target.as_ref() != Some(&r.original.routine)
        {
            return;
        }
        let exact = crate::schedule::parse(&self.local_routines.raw.text).is_ok_and(|(i, o, p)| {
            i == r.replacement.spec.interval
                && o.key() == r.replacement.spec.operation
                && p == r.replacement.spec.payload
        }) && self.local_routines.count.text.trim().parse::<u64>().ok()
            == Some(r.replacement.spec.count);
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let ok = exact
            && self.store.as_mut().is_some_and(|s| {
                s.intelligence_write(|tx| replace_reviewed(tx, owner, chat, &r, runs::unix_now()))
                    .is_ok()
            });
        self.local_routines.notice = if ok {
            "Original stopped and distinct future routine deployed atomically; linked history retained. No backfill or replay."
        } else { "Replacement rejected; no replacement changes saved. Select and review the current routine again." }.into();
        self.local_routines.replacement_target = None;
        self.refresh_local_routines();
    }
    pub fn review_local_routine_hold(&mut self, r: &Routine) {
        self.local_routines.hold_review = None;
        if !self.routine_replacement_context() {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let review = self.store.as_ref().and_then(|s| {
            hold_preview(s.connection(), owner, chat, r, !r.held, runs::unix_now()).ok()
        });
        self.local_routines.hold_review =
            review.map(|r| (r, Instant::now() + Duration::from_secs(300)));
        self.local_routines.notice = "Hold/resume review is separate from stop and replacement; confirm within five minutes. Resume uses strictly future original slots only.".into();
    }
    pub fn confirm_local_routine_hold(&mut self, nonce: &str) {
        if self
            .local_routines
            .hold_review
            .as_ref()
            .is_none_or(|(r, _)| r.nonce != nonce)
        {
            return;
        }
        let Some((r, until)) = self.local_routines.hold_review.take() else {
            return;
        };
        if !self.routine_replacement_context() || Instant::now() >= until {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let ok = self.store.as_mut().is_some_and(|s| {
            s.intelligence_write(|tx| hold_reviewed(tx, owner, chat, &r, runs::unix_now()))
                .is_ok()
        });
        self.local_routines.notice = if ok { "Routine transition saved. Elapsed held slots skipped; original schedule, expiry and generated outputs retained." }
            else { "Hold/resume review stale, expired or ineligible; nothing saved. Review current routine again." }.into();
        self.refresh_local_routines();
    }
    pub fn review_local_routine_stop(&mut self, r: &Routine) {
        self.local_routines.stop_review = None;
        if !self.live_allowed() || self.current().archived || r.spec.owner != self.active_bot_id() {
            return;
        }
        match stop_preview(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            r,
        ) {
            Ok(v) => {
                self.local_routines.stop_review =
                    Some((v, Instant::now() + Duration::from_secs(300)))
            }
            Err(_) => self.local_routines.notice = "Routine changed; review current record.".into(),
        }
    }
    pub fn confirm_local_routine_stop(&mut self) {
        let Some((r, until)) = self.local_routines.stop_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.current().archived
            || r.routine.spec.owner != self.active_bot_id()
            || r.chat != self.current().id
            || Instant::now() >= until
        {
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
            .intelligence_write(|tx| stop_reviewed(tx, r.routine.spec.owner, r.chat, &r))
            .is_ok();
        self.local_routines.notice = if ok {
            "Future local outputs stopped; history retained."
        } else {
            "Routine changed; review current record."
        }
        .into();
        self.refresh_local_routines();
    }
}
fn routine_metadata(r: &Routine) -> String {
    let mut text = format!(
        "Routine #{} · status {} · next index {} · stored pause revision {}\nPredecessor (ID, confirmed UTC epoch) {:?} · successor (ID, confirmed UTC epoch) {:?}\nExact spec: {:?}\nSpec digest: {}\nRecorded output receipts: {}",
        r.id,
        r.status,
        r.next,
        r.pause_revision,
        r.predecessor,
        r.successor,
        r.spec,
        r.digest,
        r.outputs.len()
    );
    text.push_str(&format!("\nPer-routine held {} · hold revision {}\nTransition receipts: {:?}\nHeld/skipped slots: {:?}", r.held, r.hold_revision, r.hold_receipts, r.held_slots));
    for o in &r.outputs {
        text.push_str(&format!(
            "\nOrdinal {} · due UTC epoch {} · generated UTC epoch {}\n{}",
            o.ordinal, o.due, o.generated, o.body
        ));
    }
    text
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut out=col().gap(6.).child(text("Finite local output routines").font(k.ty.ui_medium).color(k.c.text_base))
        .child(text("Explicit standing permission for deterministic note/checklist snapshots only. Worker must be active. Max 10 scheduled slots / 7 days; missed slots coalesce. Per-routine hold skips elapsed slots; resume keeps only future slots. Workspace pause stops policies permanently. Max 64 reviewed hold/resume transitions per routine. No provider, tool or file action.").font(k.ty.small).color(k.c.text_base).wrap_anywhere())
        .child(TextInput::new(&s.local_routines.raw).label("Seconds + note: or checklist:").width(None).on_edit(|s:&mut State|{s.local_routines.preview=None;s.local_routines.replacement_review=None;&mut s.local_routines.raw}).height(crate::theme::TOUCH_TARGET).build(k).key("local-routine-raw"))
        .child(TextInput::new(&s.local_routines.count).label("Occurrence count (1–10)").width(None).on_edit(|s:&mut State|{s.local_routines.preview=None;s.local_routines.replacement_review=None;&mut s.local_routines.count}).height(crate::theme::TOUCH_TARGET).build(k).key("local-routine-count"))
        .child(Button::new("Preview local routine").variant(ButtonVariant::Outline).on_press(State::preview_local_routine).build(k).key("local-routine-preview"))
        .child(text(&s.local_routines.notice).font(k.ty.small).color(k.c.text_base).wrap_anywhere());
    if let Some(p) = s
        .local_routines
        .preview
        .as_ref()
        .filter(|p| p.spec.owner == s.active_bot_id() && p.spec.chat == s.current().id)
    {
        let slots = preview_slots(&p.spec, 3).unwrap_or_default();
        let schedule = slots
            .iter()
            .map(|(due, _)| due.to_string())
            .collect::<Vec<_>>()
            .join(" · ");
        out=out.child(text(format!("Routine schema v{} · reviewed once, deterministic\nFirst UTC epoch {} · every {} seconds · {} slots · expires {}\nUpcoming slots (bounded preview): {}\nExact output:\n{}",p.spec.version,p.spec.first,p.spec.interval,p.spec.count,p.spec.expires,schedule,p.output)).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
        .child(Button::new("Deploy exact finite local output policy").on_press(State::deploy_local_routine).build(k).key("local-routine-deploy"));
    }
    if let Some(target) = s.local_routines.replacement_target.as_ref().filter(|r| {
        r.spec.owner == s.active_bot_id() && r.spec.chat == s.current().id && !s.current().archived
    }) {
        out = out
            .child(
                text(format!("Replacement selected: routine #{}", target.id))
                    .font(k.ty.small)
                    .color(k.c.text_base),
            )
            .child(
                Button::new("Review future replacement using inputs above")
                    .on_press(State::review_routine_replacement)
                    .build(k)
                    .key("routine-replacement-review"),
            )
            .child(
                Button::new("Cancel replacement")
                    .on_press(|s: &mut State| {
                        s.local_routines.replacement_target = None;
                        s.local_routines.replacement_review = None;
                    })
                    .build(k)
                    .key("routine-replacement-cancel"),
            );
        if let Some((review, until)) = s
            .local_routines
            .replacement_review
            .as_ref()
            .filter(|(r, _)| &r.original.routine == target)
        {
            let reviewed_until = *until;
            let p = &review.replacement;
            out = out.child(text(format!("Original exact snapshot:\n{}\nReviewed next slot: {:?}\nSlot inventory: {:?}\nReplacement exact spec: {:?}\nWorkspace pause revision {} · reviewed UTC epoch {} · confirm strictly before {}\nExact replacement output:\n{}\nStop original and create a distinct linked routine. No past slot changes, backfill, replay, provider, tool or external action.",
                routine_metadata(&review.original.routine), review.original.next, review.original.slots,
                p.spec, p.pause, review.reviewed_at, p.review_until, p.output)).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
                .child(Button::new("Confirm exact future replacement once").variant(ButtonVariant::Submit).on_press(move |s: &mut State| s.confirm_routine_replacement(reviewed_until)).build(k).key("routine-replacement-confirm"));
        }
    }
    for r in s
        .local_routines
        .rows
        .iter()
        .filter(|r| r.spec.owner == s.active_bot_id())
    {
        out = out.child(
            text(format!(
                "Routine #{} · {} · {} outputs / {} slots · schema v{}",
                r.id,
                r.status,
                r.outputs.len(),
                r.spec.count,
                r.spec.version
            ))
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap_anywhere(),
        );
        out = out.child(
            text(routine_metadata(r))
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
        if let Some(o) = r.outputs.last() {
            out = out.child(
                text(format!(
                    "Latest slot {} (UTC epoch {}):\n{}",
                    o.ordinal + 1,
                    o.due,
                    o.body
                ))
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
            );
        }
        let snap = r.clone();
        out = out.child(
            Button::new("Inspect all routine slots")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.inspect_local_routine(&snap))
                .build(k)
                .key(format!("routine-history-{}", r.id)),
        );
        if let Some(h) = s
            .local_routines
            .history
            .as_ref()
            .filter(|h| h.routine == *r)
        {
            let label = match h.next {
                NextSlot::Waiting { ordinal, due } => {
                    format!("Next scheduled slot {} · UTC epoch {due}", ordinal + 1)
                }
                NextSlot::Eligible { ordinal, due } => format!(
                    "Next eligible on worker tick: slot {} · UTC epoch {due} (not a completion promise)",
                    ordinal + 1
                ),
                NextSlot::None(reason) => format!("No eligible next slot: {reason}"),
            };
            out = out.child(
                text(label)
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
            );
            for (ordinal, due, state) in &h.slots {
                let status = match state {
                    SlotState::Recorded(at) => {
                        format!("Recorded local output · generated UTC epoch {at}")
                    }
                    SlotState::HeldSkipped(at) => {
                        format!("Held/skipped without output · recorded UTC epoch {at}")
                    }
                    SlotState::Held => "Held; elapsed slot will be skipped, never generated".into(),
                    SlotState::MissingPast => {
                        "No output receipt; consistent with coalescing, not proof of generation"
                            .into()
                    }
                    SlotState::Pending => "Not yet eligible".into(),
                    SlotState::Due => "Eligible now; no output receipt yet".into(),
                    SlotState::CoalescingCandidate => {
                        "Overdue; may coalesce on next tick, no receipt".into()
                    }
                    SlotState::NotEligible => "No receipt; future output ineligible".into(),
                };
                out = out.child(
                    text(format!(
                        "Slot {} · due UTC epoch {} · {}",
                        ordinal + 1,
                        due,
                        status
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
                );
            }
            out = out.child(
                Button::new("Close slot inspection")
                    .on_press(State::close_routine_history)
                    .build(k)
                    .key("routine-history-close"),
            );
        }
        if r.status == "active" {
            if r.spec.chat == s.current().id && !s.current().archived {
                let snap = r.clone();
                out = out.child(
                    Button::new(if r.held {
                        "Review resume of future slots"
                    } else {
                        "Review routine hold"
                    })
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_local_routine_hold(&snap))
                    .build(k)
                    .key(format!("routine-hold-{}", r.id)),
                );
                if let Some((review, _)) = s
                    .local_routines
                    .hold_review
                    .as_ref()
                    .filter(|(v, _)| v.routine == *r)
                {
                    let nonce = review.nonce.clone();
                    out = out.child(text(format!("Exact {} review for owner {} / current chat {}\n{}\nReviewed UTC epoch {} · confirm strictly before {} · nonce {}\nResume skips every elapsed slot, preserves generated outputs, adds no slots and extends no expiry. Workspace pause revisions and terminal states remain terminal. Held routines must be resumed before replacement.\nReviewed next slot: {:?}\nReviewed slot inventory: {:?}",
                        if review.held { "hold" } else { "resume" }, r.spec.owner, r.spec.chat,
                        routine_metadata(&review.routine), review.reviewed, review.until, review.nonce, review.history.next, review.history.slots)).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
                        .child(Button::new("Confirm exact routine hold/resume once").variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| s.confirm_local_routine_hold(&nonce)).build(k).key("routine-hold-confirm"))
                        .child(Button::new("Cancel hold/resume review").on_press(|s: &mut State| s.local_routines.hold_review = None).build(k));
                }
            }
            if !r.held && r.spec.chat == s.current().id && !s.current().archived {
                let snap = r.clone();
                out = out.child(
                    Button::new("Select for future replacement")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.select_routine_replacement(&snap))
                        .build(k)
                        .key(format!("routine-replace-{}", r.id)),
                );
            }
            let snap = r.clone();
            out = out.child(
                Button::new("Review stop of future local outputs")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_local_routine_stop(&snap))
                    .build(k)
                    .key(format!("routine-stop-{}", r.id)),
            );
            if let Some((v, _)) = s
                .local_routines
                .stop_review
                .as_ref()
                .filter(|(v, _)| v.routine == *r && v.chat == s.current().id)
            {
                out=out.child(text(format!("Stop exact routine #{} at next index {}. Retain {} recorded output(s), no retry or remote action.",v.routine.id,v.routine.next,v.routine.outputs.len())).font(k.ty.small).color(k.c.text_base).wrap_anywhere())
                    .child(Button::new("Confirm reviewed local stop").variant(ButtonVariant::Submit).on_press(State::confirm_local_routine_stop).build(k).key("routine-stop-confirm"))
                    .child(Button::new("Keep routine").on_press(|s:&mut State|s.local_routines.stop_review=None).build(k));
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(c: &mut Connection) {
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(
            "CREATE TABLE bots(id INTEGER PRIMARY KEY);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
            INSERT INTO bots VALUES(0),(1);
            INSERT INTO chats VALUES(1,0),(2,1),(3,0);",
        )
        .unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
    }
    fn seeded(c: &mut Connection) -> Routine {
        let tx = c.transaction().unwrap();
        let p = preview(&tx, 0, 1, "60 note: Synthetic original", 10, 100).unwrap();
        deploy(&tx, 0, 1, &p, 101).unwrap();
        tick(&tx, 221).unwrap();
        tx.commit().unwrap();
        list(c, 0).unwrap().remove(0)
    }
    fn finite(c: &mut Connection, count: u64) -> Routine {
        let tx = c.transaction().unwrap();
        let p = preview(&tx, 0, 1, "60 checklist: Local A; Local B", count, 100).unwrap();
        deploy(&tx, 0, 1, &p, 101).unwrap();
        tx.commit().unwrap();
        list(c, 0).unwrap().remove(0)
    }
    fn transition(c: &mut Connection, r: &Routine, held: bool, now: u64) -> HoldReview {
        let review = hold_preview(c, 0, 1, r, held, now).unwrap();
        let tx = c.transaction().unwrap();
        hold_reviewed(&tx, 0, 1, &review, now).unwrap();
        tx.commit().unwrap();
        review
    }
    #[test]
    fn hold_before_due_tick_skips_resume_only_future_and_no_duplicate_outputs() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let original = finite(&mut c, 6);
        transition(&mut c, &original, true, 102);
        let held = list(&c, 0).unwrap().remove(0);
        assert!(held.held);
        assert_eq!(held.next, 0);
        assert!(hold_preview(&c, 0, 1, &held, true, 103).is_err());
        assert!(held.outputs.is_empty());
        let tx = c.transaction().unwrap();
        assert!(!tick(&tx, 159).unwrap());
        assert!(tick(&tx, 160).unwrap());
        assert!(!tick(&tx, 160).unwrap());
        assert!(tick(&tx, 221).unwrap());
        tx.commit().unwrap();
        let held = list(&c, 0).unwrap().remove(0);
        assert_eq!(held.next, 2);
        assert!(held.outputs.is_empty());
        assert_eq!(held.held_slots.len(), 2);
        assert_eq!(
            history(&c, &held, 221).unwrap().slots[0].2,
            SlotState::HeldSkipped(160)
        );
        transition(&mut c, &held, false, 222);
        let resumed = list(&c, 0).unwrap().remove(0);
        assert!(!resumed.held);
        assert_eq!(resumed.hold_revision, 2);
        assert!(hold_preview(&c, 0, 1, &resumed, false, 223).is_err());
        assert_eq!(resumed.spec, original.spec);
        assert_eq!(resumed.digest, original.digest);
        assert_eq!(
            history(&c, &resumed, 222).unwrap().next,
            NextSlot::Waiting {
                ordinal: 2,
                due: 280
            }
        );
        let tx = c.transaction().unwrap();
        assert!(!tick(&tx, 222).unwrap());
        assert!(tick(&tx, 280).unwrap());
        assert!(!tick(&tx, 280).unwrap());
        tx.commit().unwrap();
        let generated = list(&c, 0).unwrap().remove(0);
        assert_eq!(generated.outputs.len(), 1);
        assert_eq!(generated.outputs[0].ordinal, 2);
        transition(&mut c, &generated, true, 281);
        let held = list(&c, 0).unwrap().remove(0);
        // No intervening tick: confirmation itself skips all elapsed slots,
        // including a slot exactly equal to confirmation time.
        transition(&mut c, &held, false, 400);
        let resumed = list(&c, 0).unwrap().remove(0);
        assert_eq!(resumed.next, 5);
        assert_eq!(resumed.outputs, generated.outputs);
        assert_eq!(
            resumed
                .held_slots
                .iter()
                .map(|s| s.ordinal)
                .collect::<Vec<_>>(),
            vec![0, 1, 3, 4]
        );
        let tx = c.transaction().unwrap();
        assert!(!tick(&tx, 400).unwrap());
        assert!(tick(&tx, 460).unwrap());
        assert!(!tick(&tx, 460).unwrap());
        tx.commit().unwrap();
        let completed = list(&c, 0).unwrap().remove(0);
        assert_eq!(completed.status, "completed");
        assert_eq!(completed.outputs.len(), 2);
        assert!(hold_preview(&c, 0, 1, &completed, true, 461).is_err());
    }
    #[test]
    fn hold_reviews_deny_cross_scope_archive_stale_time_and_replay() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let original = finite(&mut c, 10);
        let review = hold_preview(&c, 0, 1, &original, true, 102).unwrap();
        assert_eq!(review.until, 402);
        let tx = c.transaction().unwrap();
        for (owner, chat, now) in [
            (1, 1, 103),
            (0, 2, 103),
            (0, 3, 103),
            (0, 1, 101),
            (0, 1, 402),
        ] {
            assert!(hold_reviewed(&tx, owner, chat, &review, now).is_err());
        }
        assert!(hold_preview(&tx, 0, 3, &original, true, 103).is_err());
        tx.execute("INSERT INTO archived_conversations VALUES(1)", [])
            .unwrap();
        assert!(hold_reviewed(&tx, 0, 1, &review, 103).is_err());
        tx.execute("DELETE FROM archived_conversations", [])
            .unwrap();
        assert!(tick(&tx, 160).unwrap());
        assert!(hold_reviewed(&tx, 0, 1, &review, 161).is_err());
        tx.commit().unwrap();
        let generated = list(&c, 0).unwrap().remove(0);
        let consumed = transition(&mut c, &generated, true, 162);
        let held = list(&c, 0).unwrap().remove(0);
        let resume = hold_preview(&c, 0, 1, &held, false, 163).unwrap();
        let tx = c.transaction().unwrap();
        assert!(tick(&tx, 220).unwrap());
        assert!(hold_reviewed(&tx, 0, 1, &resume, 221).is_err());
        assert!(hold_reviewed(&tx, 0, 1, &consumed, 221).is_err());
        tx.commit().unwrap();
        let held = list(&c, 0).unwrap().remove(0);
        transition(&mut c, &held, false, 222);
        let resumed = list(&c, 0).unwrap().remove(0);
        let tx = c.transaction().unwrap();
        assert!(hold_reviewed(&tx, 0, 1, &consumed, 223).is_err());
        assert!(hold_reviewed(&tx, 0, 1, &resume, 223).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![resumed]);
    }
    #[test]
    fn held_expiry_completion_and_workspace_pause_cycle_are_terminal() {
        for mode in 0..4 {
            let mut c = Connection::open_in_memory().unwrap();
            fixture(&mut c);
            let original = finite(&mut c, 3);
            transition(&mut c, &original, true, 102);
            let held = list(&c, 0).unwrap().remove(0);
            let resume = hold_preview(&c, 0, 1, &held, false, 103).unwrap();
            let tx = c.transaction().unwrap();
            let (now, status) = match mode {
                0 => (original.spec.expires, "expired"),
                1 => (280, "completed"),
                _ => {
                    crate::dispatch_pause::set(&tx, crate::dispatch_pause::get(&tx).unwrap(), true)
                        .unwrap();
                    if mode == 3 {
                        crate::dispatch_pause::set(
                            &tx,
                            crate::dispatch_pause::get(&tx).unwrap(),
                            false,
                        )
                        .unwrap();
                    }
                    assert!(hold_reviewed(&tx, 0, 1, &resume, 104).is_err());
                    (104, "stopped")
                }
            };
            assert!(tick(&tx, now).unwrap());
            assert!(!tick(&tx, now).unwrap());
            assert!(hold_reviewed(&tx, 0, 1, &resume, now).is_err());
            tx.commit().unwrap();
            let terminal = list(&c, 0).unwrap().remove(0);
            assert_eq!(terminal.status, status);
            assert!(terminal.outputs.is_empty());
            assert!(hold_preview(&c, 0, 1, &terminal, false, now).is_err());
            assert_eq!(terminal.spec.expires, original.spec.expires);
        }
    }
    #[test]
    fn held_stop_allowed_replacement_requires_resume_and_never_revives_parent() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let original = seeded(&mut c);
        let replace = replacement(&mut c, &original, 222);
        transition(&mut c, &original, true, 223);
        let held = list(&c, 0).unwrap().remove(0);
        let resume = hold_preview(&c, 0, 1, &held, false, 224).unwrap();
        let tx = c.transaction().unwrap();
        assert!(replace_reviewed(&tx, 0, 1, &replace, 224).is_err());
        assert!(replacement_preview(&tx, 0, 1, &held, "60 note: Next", 2, 224).is_err());
        let stop_review = stop_preview(&tx, 0, 1, &held).unwrap();
        stop_reviewed(&tx, 0, 1, &stop_review).unwrap();
        assert!(hold_reviewed(&tx, 0, 1, &resume, 225).is_err());
        assert!(!tick(&tx, 280).unwrap());
        tx.commit().unwrap();
        let stopped = list(&c, 0).unwrap().remove(0);
        assert_eq!(stopped.outputs, original.outputs);
        assert_eq!(stopped.status, "stopped");

        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let original = seeded(&mut c);
        transition(&mut c, &original, true, 222);
        let held = list(&c, 0).unwrap().remove(0);
        let consumed = transition(&mut c, &held, false, 223);
        let resumed = list(&c, 0).unwrap().remove(0);
        let review = replacement(&mut c, &resumed, 224);
        let tx = c.transaction().unwrap();
        let id = replace_reviewed(&tx, 0, 1, &review, 225).unwrap();
        assert!(hold_reviewed(&tx, 0, 1, &consumed, 226).is_err());
        let parent = list(&tx, 0)
            .unwrap()
            .into_iter()
            .find(|r| r.id == original.id)
            .unwrap();
        assert_eq!(parent.successor, Some((id, 225)));
        assert_eq!(parent.outputs, original.outputs);
        assert!(hold_preview(&tx, 0, 1, &parent, true, 226).is_err());
        tx.commit().unwrap();
    }
    #[test]
    fn hold_reopens_migrates_additively_and_preserves_exact_receipts() {
        let path = std::env::temp_dir().join(format!(
            "tara-hold-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut c = Connection::open(&path).unwrap();
        fixture(&mut c);
        let original = seeded(&mut c);
        // Rehearse an existing routine/occurrence workspace without the new tables.
        c.execute_batch("DROP TABLE local_output_held_slots; DROP TABLE local_output_hold_state; DROP TABLE local_output_hold_receipts;").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![original.clone()]);
        let consumed = transition(&mut c, &original, true, 222);
        let tx = c.transaction().unwrap();
        assert!(tick(&tx, 281).unwrap());
        tx.commit().unwrap();
        let before = list(&c, 0).unwrap().remove(0);
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![before.clone()]);
        let tx = c.transaction().unwrap();
        assert!(!tick(&tx, 281).unwrap());
        assert!(hold_reviewed(&tx, 0, 1, &consumed, 282).is_err());
        tx.commit().unwrap();
        transition(&mut c, &before, false, 282);
        let resumed = list(&c, 0).unwrap().remove(0);
        assert_eq!(resumed.outputs, original.outputs);
        assert_eq!(resumed.hold_receipts.len(), 2);
        assert_eq!(resumed.hold_receipts[0].nonce, consumed.nonce);
        assert_eq!(resumed.next, 3);
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn hold_failure_rolls_back_receipt_state_and_skips_even_if_caller_commits() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let original = finite(&mut c, 6);
        let review = hold_preview(&c, 0, 1, &original, true, 102).unwrap();
        for table in [
            "local_output_hold_receipts",
            "local_output_hold_state",
            "local_output_held_slots",
        ] {
            let tx = c.transaction().unwrap();
            tx.execute_batch(&format!("CREATE TEMP TRIGGER fail_hold BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;")).unwrap();
            assert!(hold_reviewed(&tx, 0, 1, &review, 221).is_err());
            tx.execute_batch("DROP TRIGGER fail_hold").unwrap();
            tx.commit().unwrap();
            assert_eq!(list(&c, 0).unwrap(), vec![original.clone()]);
        }
        transition(&mut c, &original, true, 222);
        let held = list(&c, 0).unwrap().remove(0);
        let mut resume = hold_preview(&c, 0, 1, &held, false, 223).unwrap();
        // Use a genuinely consumed nonce to exercise the durable UNIQUE fence.
        resume.nonce = held.hold_receipts[0].nonce.clone();
        let tx = c.transaction().unwrap();
        assert!(hold_reviewed(&tx, 0, 1, &resume, 281).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![held]);
    }
    #[test]
    fn hold_transition_cap_retains_stop_and_same_second_generated_output() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let original = seeded(&mut c);
        for _ in 0..64 {
            let r = list(&c, 0).unwrap().remove(0);
            // The worker receipt and hold may share the same wall-clock second.
            transition(&mut c, &r, !r.held, 221);
        }
        let r = list(&c, 0).unwrap().remove(0);
        assert_eq!(r.hold_revision, 64);
        assert_eq!(r.outputs, original.outputs);
        assert!(hold_preview(&c, 0, 1, &r, true, 222).is_err());
        let review = stop_preview(&c, 0, 1, &r).unwrap();
        let tx = c.transaction().unwrap();
        stop_reviewed(&tx, 0, 1, &review).unwrap();
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0].status, "stopped");
    }
    #[test]
    fn hold_inventory_corruption_and_navigation_fail_closed() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let original = finite(&mut c, 6);
        transition(&mut c, &original, true, 102);
        let held = list(&c, 0).unwrap().remove(0);
        let review = hold_preview(&c, 0, 1, &held, false, 103).unwrap();
        let mut panel = Panel::default();
        panel.hold_review = Some((review, Instant::now() + Duration::from_secs(300)));
        panel.clear_replacement();
        assert!(panel.hold_review.is_none());
        let tx = c.transaction().unwrap();
        tx.execute(
            "UPDATE local_output_hold_state SET held=0 WHERE routine=?",
            [held.id],
        )
        .unwrap();
        assert!(list(&tx, 0).is_err());
        assert!(tick(&tx, 160).is_err());
        assert_eq!(
            tx.query_row("SELECT count(*) FROM local_output_occurrences", [], |r| r
                .get::<_, u64>(
                0
            ))
            .unwrap(),
            0
        );
        tx.rollback().unwrap();
    }

    fn replacement(c: &mut Connection, old: &Routine, now: u64) -> ReplacementReview {
        let tx = c.transaction().unwrap();
        replacement_preview(
            &tx,
            0,
            1,
            old,
            "120 checklist: Synthetic A; Synthetic B",
            3,
            now,
        )
        .unwrap()
    }
    #[test]
    fn replacement_retains_recorded_history_and_reopens_without_backfill_or_replay() {
        let path = std::env::temp_dir().join(format!(
            "tara-replacement-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut c = Connection::open(&path).unwrap();
        fixture(&mut c);
        let old = seeded(&mut c);
        assert_eq!(old.outputs[0].ordinal, 1);
        let review = replacement(&mut c, &old, 222);
        let tx = c.transaction().unwrap();
        let id = replace_reviewed(&tx, 0, 1, &review, 223).unwrap();
        assert_ne!(id, old.id);
        assert!(replace_reviewed(&tx, 0, 1, &review, 223).is_err());
        assert!(!tick(&tx, 341).unwrap());
        tx.commit().unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let rows = list(&c, 0).unwrap();
        let prior = rows.iter().find(|r| r.id == old.id).unwrap();
        assert_eq!(prior.status, "stopped");
        assert_eq!(prior.spec, old.spec);
        assert_eq!(prior.digest, old.digest);
        assert_eq!(prior.next, old.next);
        assert_eq!(prior.outputs, old.outputs);
        assert_eq!(prior.successor, Some((id, 223)));
        let next = rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!(next.predecessor, Some((old.id, 223)));
        assert_eq!(next.next, 0);
        assert!(next.outputs.is_empty());
        assert_eq!(next.spec.first, 342);
        let tx = c.transaction().unwrap();
        assert!(replace_reviewed(&tx, 0, 1, &review, 224).is_err());
        assert!(tick(&tx, 583).unwrap());
        assert!(!tick(&tx, 583).unwrap());
        tx.commit().unwrap();
        let rows = list(&c, 0).unwrap();
        let next = rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!(next.next, 3);
        assert_eq!(next.outputs.len(), 1);
        assert_eq!(next.outputs[0].ordinal, 2);
        assert_eq!(next.outputs[0].due, 582);
        assert_eq!(next.outputs[0].body, review.replacement.output);
        assert_eq!(
            rows.iter().find(|r| r.id == old.id).unwrap().outputs,
            old.outputs
        );
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn replacement_fences_stale_tick_owner_scope_archive_pause_and_expiry() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let old = seeded(&mut c);
        let review = replacement(&mut c, &old, 222);
        let tx = c.transaction().unwrap();
        for (owner, chat, now) in [
            (1, 1, 223),
            (0, 2, 223),
            (0, 3, 223),
            (0, 1, 221),
            (0, 1, 342),
        ] {
            assert!(replace_reviewed(&tx, owner, chat, &review, now).is_err());
        }
        tx.execute("INSERT INTO archived_conversations VALUES(1)", [])
            .unwrap();
        assert!(replace_reviewed(&tx, 0, 1, &review, 223).is_err());
        assert!(replacement_preview(&tx, 0, 1, &old, "60 note: Replacement", 2, 223).is_err());
        tx.execute("DELETE FROM archived_conversations", [])
            .unwrap();
        let pause = crate::dispatch_pause::get(&tx).unwrap();
        crate::dispatch_pause::set(&tx, pause, true).unwrap();
        assert!(replace_reviewed(&tx, 0, 1, &review, 223).is_err());
        crate::dispatch_pause::set(&tx, crate::dispatch_pause::get(&tx).unwrap(), false).unwrap();
        assert!(replace_reviewed(&tx, 0, 1, &review, 223).is_err());
        tx.rollback().unwrap();
        let tx = c.transaction().unwrap();
        tick(&tx, 281).unwrap();
        assert!(replace_reviewed(&tx, 0, 1, &review, 282).is_err());
        tx.commit().unwrap();
        let current = list(&c, 0).unwrap().remove(0);
        let review = replacement(&mut c, &current, 282);
        let tx = c.transaction().unwrap();
        let mut expired = review.clone();
        expired.replacement.review_until = 283;
        assert!(replace_reviewed(&tx, 0, 1, &expired, 283).is_err());
        assert!(replacement_preview(&tx, 0, 1, &current, "60 note: Replacement", 0, 283).is_err());
        assert!(replacement_preview(&tx, 0, 1, &current, "60 reason: Forbidden", 2, 283).is_err());
        assert!(
            replacement_preview(
                &tx,
                0,
                1,
                &current,
                "60 note: Replacement",
                2,
                current.spec.expires
            )
            .is_err()
        );
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![current]);

        let old = list(&c, 0).unwrap().remove(0);
        let tx = c.transaction().unwrap();
        let review =
            replacement_preview(&tx, 0, 1, &old, "600 note: Five minute bound", 1, 282).unwrap();
        assert_eq!(review.replacement.review_until, 582);
        assert!(replace_reviewed(&tx, 0, 1, &review, 582).is_err());
        assert!(replacement_preview(&tx, 0, 1, &old, "60 note: Too many", 11, 282).is_err());
        assert!(replacement_preview(&tx, 0, 1, &old, "604800 note: Too long", 1, 282).is_err());
        tx.rollback().unwrap();
    }
    #[test]
    fn replacement_at_global_cap_and_duplicate_spec_are_atomic() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let old = seeded(&mut c);
        let review = replacement(&mut c, &old, 222);
        let tx = c.transaction().unwrap();
        tx.execute_batch(
            "INSERT INTO bots VALUES(2),(3),(4); INSERT INTO chats VALUES(4,2),(5,3),(6,4);",
        )
        .unwrap();
        for n in 0..63 {
            let owner = 1 + n / 16;
            let chat = if owner == 1 { 2 } else { owner + 2 };
            let p = preview(
                &tx,
                owner,
                chat,
                &format!("60 note: Synthetic global cap {n}"),
                1,
                222,
            )
            .unwrap();
            deploy(&tx, owner, chat, &p, 223).unwrap();
        }
        let id = replace_reviewed(&tx, 0, 1, &review, 223).unwrap();
        assert_eq!(
            tx.query_row(
                "SELECT count(*) FROM local_output_routines WHERE status='active'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            64
        );
        assert_eq!(
            list(&tx, 0)
                .unwrap()
                .iter()
                .find(|r| r.id == old.id)
                .unwrap()
                .successor,
            Some((id, 223))
        );
        tx.rollback().unwrap();

        let tx = c.transaction().unwrap();
        // Identical replacement already retained: stopping the original must be
        // undone when the normal deploy replay fence rejects the duplicate.
        deploy(&tx, 0, 1, &review.replacement, 223).unwrap();
        assert!(replace_reviewed(&tx, 0, 1, &review, 223).is_err());
        assert_eq!(
            list(&tx, 0)
                .unwrap()
                .iter()
                .find(|r| r.id == old.id)
                .unwrap(),
            &old
        );
        assert_eq!(
            tx.query_row("SELECT count(*) FROM local_output_replacements", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap(),
            0
        );
        tx.rollback().unwrap();
    }
    #[test]
    fn replacement_savepoint_rolls_back_insert_link_and_outer_transaction_failures() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let old = seeded(&mut c);
        let review = replacement(&mut c, &old, 222);
        for table in ["local_output_routines", "local_output_replacements"] {
            let tx = c.transaction().unwrap();
            tx.execute_batch(&format!("CREATE TEMP TRIGGER fail_replacement BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;")).unwrap();
            assert!(replace_reviewed(&tx, 0, 1, &review, 223).is_err());
            // Commit after the caught error: the inner savepoint must still undo
            // the stop, the new row and its sequence allocation.
            tx.execute_batch("DROP TRIGGER fail_replacement").unwrap();
            tx.commit().unwrap();
            assert_eq!(list(&c, 0).unwrap(), vec![old.clone()]);
            assert_eq!(
                c.query_row("SELECT count(*) FROM local_output_replacements", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap(),
                0
            );
        }
        let tx = c.transaction().unwrap();
        replace_reviewed(&tx, 0, 1, &review, 223).unwrap();
        tx.rollback().unwrap();
        assert_eq!(list(&c, 0).unwrap(), vec![old]);
    }
    #[test]
    fn replacement_caps_and_malformed_lineage_fail_closed() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let old = seeded(&mut c);
        let review = replacement(&mut c, &old, 222);
        let tx = c.transaction().unwrap();
        for n in 0..15 {
            let p = preview(&tx, 0, 1, &format!("60 note: Synthetic cap {n}"), 1, 222).unwrap();
            deploy(&tx, 0, 1, &p, 223).unwrap();
        }
        assert!(replace_reviewed(&tx, 0, 1, &review, 223).is_err());
        assert_eq!(
            list(&tx, 0)
                .unwrap()
                .iter()
                .find(|r| r.id == old.id)
                .unwrap(),
            &old
        );
        tx.rollback().unwrap();
        let tx = c.transaction().unwrap();
        let id = replace_reviewed(&tx, 0, 1, &review, 223).unwrap();
        tx.execute(
            "UPDATE local_output_replacements SET confirmed=? WHERE parent=?",
            params![review.replacement.spec.first, old.id],
        )
        .unwrap();
        assert!(list(&tx, 0).is_err());
        assert!(tick(&tx, 342).is_err());
        assert_eq!(
            tx.query_row(
                "SELECT count(*) FROM local_output_occurrences WHERE routine=?",
                [id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        tx.rollback().unwrap();
        let tx = c.transaction().unwrap();
        replace_reviewed(&tx, 0, 1, &review, 223).unwrap();
        let foreign = preview(&tx, 1, 2, "120 note: Synthetic foreign lineage", 1, 222).unwrap();
        let foreign_id = deploy(&tx, 1, 2, &foreign, 223).unwrap();
        tx.execute(
            "UPDATE local_output_replacements SET successor=? WHERE parent=?",
            params![foreign_id, old.id],
        )
        .unwrap();
        assert!(list(&tx, 0).is_err());
        assert!(list(&tx, 1).is_err());
        assert!(tick(&tx, 342).is_err());
        tx.rollback().unwrap();
    }
    #[test]
    fn finite_local_outputs_coalesce_and_stop_without_agent_run() {
        let path = std::env::temp_dir().join(format!(
            "tara-local-output-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let r = store
            .intelligence_write(|tx| preview(tx, 0, chat, "60 checklist: First; Second", 4, 100))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| preview(tx, 0, chat, "60 reason: forbidden", 4, 100))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| deploy(tx, 1, chat, &r, 101))
                .is_err()
        );
        store
            .intelligence_write(|tx| deploy(tx, 0, chat, &r, 101))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| deploy(tx, 0, chat, &r, 101))
                .is_err()
        );
        assert!(!store.intelligence_write(|tx| tick(tx, 159)).unwrap());
        assert!(store.intelligence_write(|tx| tick(tx, 221)).unwrap());
        let row = list(store.connection(), 0).unwrap().remove(0);
        assert_eq!(row.next, 2);
        assert_eq!(row.outputs.len(), 1);
        assert_eq!(row.outputs[0].ordinal, 1);
        let h = history(store.connection(), &row, 221).unwrap();
        assert_eq!(
            h.next,
            NextSlot::Waiting {
                ordinal: 2,
                due: 280
            }
        );
        assert_eq!(h.slots[0].2, SlotState::MissingPast);
        assert_eq!(h.slots[1].2, SlotState::Recorded(221));
        assert_eq!(
            history(store.connection(), &row, 341).unwrap().next,
            NextSlot::Eligible {
                ordinal: 3,
                due: 340
            }
        );
        assert_eq!(
            history(store.connection(), &row, 341).unwrap().slots[2].2,
            SlotState::CoalescingCandidate
        );
        assert!(matches!(
            history(store.connection(), &row, 400).unwrap().next,
            NextSlot::None(_)
        ));
        let stop_r = stop_preview(store.connection(), 0, chat, &row).unwrap();
        assert!(stop_preview(store.connection(), 1, chat, &row).is_err());

        drop(store);
        let mut store = State::from_store(crate::storage::Store::open(&path).unwrap())
            .unwrap()
            .store
            .unwrap();
        assert!(!store.intelligence_write(|tx| tick(tx, 221)).unwrap());
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, true).unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, false).unwrap();
        assert!(store.intelligence_write(|tx| tick(tx, 281)).unwrap());
        assert_eq!(list(store.connection(), 0).unwrap()[0].status, "stopped");
        assert_eq!(list(store.connection(), 0).unwrap()[0].outputs.len(), 1);
        assert!(
            store
                .intelligence_write(|tx| stop_reviewed(tx, 0, chat, &stop_r))
                .is_err()
        );
        let stopped = list(store.connection(), 0).unwrap().remove(0);
        assert!(matches!(
            history(store.connection(), &stopped, 281).unwrap().next,
            NextSlot::None(_)
        ));
        let other = store
            .intelligence_write(|tx| preview(tx, 0, chat, "60 note: Synthetic stop", 2, 500))
            .unwrap();
        let id = store
            .intelligence_write(|tx| deploy(tx, 0, chat, &other, 501))
            .unwrap();
        let r = list(store.connection(), 0)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        let before = stop_preview(store.connection(), 0, chat, &r).unwrap();
        store.intelligence_write(|tx| tick(tx, 560)).unwrap();
        assert!(
            store
                .intelligence_write(|tx| stop_reviewed(tx, 0, chat, &before))
                .is_err()
        );
        let r = list(store.connection(), 0)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        let exact = stop_preview(store.connection(), 0, chat, &r).unwrap();
        store
            .intelligence_write(|tx| stop_reviewed(tx, 0, chat, &exact))
            .unwrap();
        assert!(!store.intelligence_write(|tx| tick(tx, 621)).unwrap());
        let r = list(store.connection(), 0)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(r.status, "stopped");
        assert_eq!(r.outputs.len(), 1);

        assert!(store.runs().unwrap().is_empty());
        assert!(list(store.connection(), 1).unwrap().is_empty());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn schema_version_is_strict_and_legacy_documents_still_decodes() {
        let spec = Spec {
            version: SCHEMA_VERSION,
            owner: 0,
            chat: 1,
            operation: "draft_note".into(),
            payload: "versioned note".into(),
            first: 1000,
            interval: 60,
            count: 2,
            expires: 1120,
        };
        let encoded = serde_json::to_string(&spec).unwrap();
        assert_eq!(Spec::decode(&encoded).unwrap(), spec);
        let legacy = encoded.replace("\"version\":1,", "");
        assert_eq!(Spec::decode(&legacy).unwrap().version, SCHEMA_VERSION);
        assert!(Spec::decode(&encoded.replace("\"version\":1", "\"version\":2")).is_err());
        assert!(
            Spec::decode(&encoded.replace("\"owner\":0,", "\"owner\":0,\"extra\":1,")).is_err()
        );
        let mut unsupported = spec.clone();
        unsupported.version = 2;
        assert!(unsupported.output().is_err());
    }

    #[test]
    fn slot_preview_is_bounded_deterministic_and_side_effect_free() {
        let spec = Spec {
            version: SCHEMA_VERSION,
            owner: 0,
            chat: 1,
            operation: "draft_checklist".into(),
            payload: "alpha\nbeta".into(),
            first: 2000,
            interval: 120,
            count: 4,
            expires: 2480,
        };
        let slots = preview_slots(&spec, 3).unwrap();
        assert_eq!(slots.len(), 3);
        assert_eq!(
            slots.iter().map(|s| s.0).collect::<Vec<_>>(),
            vec![2000, 2120, 2240]
        );
        assert!(slots.iter().all(|s| s.1 == spec.output().unwrap()));
        assert_eq!(preview_slots(&spec, 3).unwrap(), slots);
        assert!(preview_slots(&spec, 0).is_err());
        assert!(preview_slots(&spec, 11).is_err());
        let mut newer = spec.clone();
        newer.version = 2;
        assert!(preview_slots(&newer, 1).is_err());
    }
    #[test]
    fn legacy_raw_spec_digest_survives_restart_and_duplicate_tick() {
        let path = std::env::temp_dir().join(format!(
            "tara-p0-g2-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut c = Connection::open(&path).unwrap();
        fixture(&mut c);
        let r = finite(&mut c, 3);
        let raw: String = c
            .query_row(
                "SELECT spec FROM local_output_routines WHERE id=?",
                [r.id],
                |r| r.get(0),
            )
            .unwrap();
        let legacy = raw.replace("\"version\":1,", "");
        assert_ne!(legacy, raw);
        let digest = crate::library::digest(legacy.as_bytes());
        c.execute(
            "UPDATE local_output_routines SET spec=?,digest=? WHERE id=?",
            params![legacy, digest, r.id],
        )
        .unwrap();
        drop(c);
        let mut c = Connection::open(&path).unwrap();
        let before = list(&c, 0).unwrap().remove(0);
        assert_eq!(before.digest, digest);
        assert_eq!(before.spec.version, SCHEMA_VERSION);
        let tx = c.transaction().unwrap();
        assert!(tick(&tx, 160).unwrap());
        assert!(!tick(&tx, 160).unwrap());
        tx.commit().unwrap();
        let after = list(&c, 0).unwrap().remove(0);
        assert_eq!(after.outputs.len(), 1);
        assert_eq!(after.digest, digest);
        let stored: String = c
            .query_row(
                "SELECT spec FROM local_output_routines WHERE id=?",
                [r.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, legacy);
        drop(c);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn unsupported_persisted_version_cannot_generate_or_erase_history() {
        let mut c = Connection::open_in_memory().unwrap();
        fixture(&mut c);
        let r = seeded(&mut c);
        let before: i64 = c
            .query_row("SELECT count(*) FROM local_output_occurrences", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(before > 0);
        let raw: String = c
            .query_row(
                "SELECT spec FROM local_output_routines WHERE id=?",
                [r.id],
                |r| r.get(0),
            )
            .unwrap();
        let raw = raw.replace("\"version\":1", "\"version\":2");
        c.execute(
            "UPDATE local_output_routines SET spec=?,digest=? WHERE id=?",
            params![raw, crate::library::digest(raw.as_bytes()), r.id],
        )
        .unwrap();
        {
            let tx = c.transaction().unwrap();
            assert!(tick(&tx, 400).is_err());
        }
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_output_occurrences", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
            before
        );
    }
}
