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
    CREATE TABLE IF NOT EXISTS local_output_replacements(parent INTEGER PRIMARY KEY REFERENCES local_output_routines(id),successor INTEGER NOT NULL UNIQUE REFERENCES local_output_routines(id),confirmed INTEGER NOT NULL CHECK(confirmed>=0),CHECK(successor>parent));")
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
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
    fn output(&self) -> rusqlite::Result<String> {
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
pub struct Routine {
    pub id: i64,
    pub digest: String,
    pub spec: Spec,
    pub status: String,
    pub next: u64,
    pub pause_revision: i64,
    pub outputs: Vec<Occurrence>,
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
        let spec: Spec = serde_json::from_str(&raw).map_err(|_| invalid())?;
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
        if outputs.len() > 10
            || outputs.last().map_or(0, |o| o.ordinal.saturating_add(1)) != next
            || outputs.iter().any(|o| {
                o.ordinal >= next
                    || spec.due(o.ordinal) != Ok(o.due)
                    || o.body != body
                    || o.generated < o.due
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
    if r.spec.owner!=owner||r.status!="active"||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?||!list(c,owner)?.contains(r){return Err(invalid());}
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
        list(tx, owner)?;
        let spec = serde_json::from_str::<Spec>(&raw).ok().filter(|s| {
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
    pub notice: String,
}
impl Panel {
    /// Navigation handlers must call this before leaving the originating view.
    /// Current-scope checks and polling are additional fences, not a navigation log.
    pub fn clear_replacement(&mut self) {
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
    let mut out=col().gap(6.).child(text("Finite local output routines").font(k.ty.ui_medium))
        .child(text("Explicit standing permission for deterministic note/checklist snapshots only. Worker must be active. Max 10 scheduled slots / 7 days, missed slots coalesce, pause stops future output. No provider, tool or file action.").font(k.ty.small).wrap_anywhere())
        .child(TextInput::new(&s.local_routines.raw).label("Seconds + note: or checklist:").width(None).on_edit(|s:&mut State|{s.local_routines.preview=None;s.local_routines.replacement_review=None;&mut s.local_routines.raw}).build(k).key("local-routine-raw"))
        .child(TextInput::new(&s.local_routines.count).label("Occurrence count (1–10)").width(None).on_edit(|s:&mut State|{s.local_routines.preview=None;s.local_routines.replacement_review=None;&mut s.local_routines.count}).build(k).key("local-routine-count"))
        .child(Button::new("Preview local routine").variant(ButtonVariant::Outline).on_press(State::preview_local_routine).build(k).key("local-routine-preview"))
        .child(text(&s.local_routines.notice).font(k.ty.small).wrap_anywhere());
    if let Some(p) = s
        .local_routines
        .preview
        .as_ref()
        .filter(|p| p.spec.owner == s.active_bot_id() && p.spec.chat == s.current().id)
    {
        out=out.child(text(format!("First UTC epoch {} · every {} seconds · {} slots · expires {}\nExact output:\n{}",p.spec.first,p.spec.interval,p.spec.count,p.spec.expires,p.output)).font(k.ty.small).wrap_anywhere())
        .child(Button::new("Deploy exact finite local output policy").on_press(State::deploy_local_routine).build(k).key("local-routine-deploy"));
    }
    if let Some(target) = s.local_routines.replacement_target.as_ref().filter(|r| {
        r.spec.owner == s.active_bot_id() && r.spec.chat == s.current().id && !s.current().archived
    }) {
        out = out
            .child(text(format!("Replacement selected: routine #{}", target.id)).font(k.ty.small))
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
                p.spec, p.pause, review.reviewed_at, p.review_until, p.output)).font(k.ty.small).wrap_anywhere())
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
                "Routine #{} · {} · {} outputs / {} slots",
                r.id,
                r.status,
                r.outputs.len(),
                r.spec.count
            ))
            .font(k.ty.ui_medium)
            .wrap_anywhere(),
        );
        out = out.child(text(routine_metadata(r)).font(k.ty.small).wrap_anywhere());
        if let Some(o) = r.outputs.last() {
            out = out.child(
                text(format!(
                    "Latest slot {} (UTC epoch {}):\n{}",
                    o.ordinal + 1,
                    o.due,
                    o.body
                ))
                .font(k.ty.small)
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
            out = out.child(text(label).font(k.ty.small).wrap_anywhere());
            for (ordinal, due, state) in &h.slots {
                let status = match state {
                    SlotState::Recorded(at) => {
                        format!("Recorded local output · generated UTC epoch {at}")
                    }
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
                out=out.child(text(format!("Stop exact routine #{} at next index {}. Retain {} recorded output(s), no retry or remote action.",v.routine.id,v.routine.next,v.routine.outputs.len())).font(k.ty.small).wrap_anywhere())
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
}
