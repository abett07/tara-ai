//! SR-122: exact reviewed, durable LOCAL event plans. No provider dispatch path.
//!
//! Lead hooks: register `migrate` and table readiness in Store, call `review_save`
//! or `review_cancel` from the existing contextual chat/calendar card, display the
//! complete Review, and pass it unchanged to `apply` in a Store transaction after
//! explicit confirmation. Discard review on editor/scope change or denial. Load
//! `list` after commit/reopen. Do not report a local receipt as an external event.
//! The UI must pass the CURRENT editor draft to `apply` (not a clone retrieved
//! from Review), show expected ID/revision, calendar ID/label, wall endpoints,
//! zone/fold, every resolved UTC interval/offset, recurrence, duplicate/overlap
//! rows and omitted count. Empty matches never means available. Deny/back clears
//! the ephemeral Review and causes no write. Local state transitions are:
//! absent -> Planned(1); Planned(n) -> Planned(n+1) or Cancelled(n+1).
//! Cancelled is terminal; a new plan requires a new explicit review.
//!
//! ExternalProposal is user-supplied intent, not a discovered calendar, grant,
//! calendar ownership or permission. The existing Calendar connector is a fixed
//! primary-calendar readonly GET with partial, temporary pages. It cannot verify
//! a chosen calendar, free/busy or write authority. No page metadata is copied
//! here. A future registered create operation needs separate authorization,
//! exact destination/calendar/zone/interval review, durable claim before I/O,
//! one-shot bounded transport, provider receipt reconciliation and unknown-outcome
//! quarantine. Local idempotency below does not imply provider idempotency.
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};

const MAX_PLANS: usize = 100;
const MAX_OCCURRENCES: usize = 50;
pub const LOCAL_ONLY_LABEL: &str = "Local scheduling plan — no external event created";
pub const UNKNOWN_LABEL: &str =
    "External conflicts and availability unknown; local overlap checks are advisory";

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn safe(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
fn encode<T: Serialize>(v: &T) -> rusqlite::Result<String> {
    serde_json::to_string(v).map_err(|_| invalid())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum CalendarSelection {
    LocalOnly,
    /// User-asserted opaque selection only; never used to construct a URL.
    ExternalProposal {
        provider: Provider,
        calendar_id: String,
        label: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    Google,
    Microsoft,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Zone {
    FixedOffsetMinutes(i16),
    Named { name: String, fold: Fold },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fold {
    Reject,
    Earlier,
    Later,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recurrence {
    Once,
    Daily { count: u8 },
    Weekly { count: u8 },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub title: String,
    pub location: String,
    pub notes: String,
    pub calendar: CalendarSelection,
    pub zone: Zone,
    /// Explicit wall-clock endpoints, YYYY-MM-DD HH:MM. End is exclusive.
    pub start: String,
    pub end: String,
    pub recurrence: Recurrence,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub start: i64,
    pub end: i64,
    pub start_offset: i16,
    pub end_offset: i16,
}

impl Draft {
    /// Resolve BOTH endpoints per occurrence; never carry an offset across DST.
    /// Gaps fail the whole plan. No all-day, infinite rule or provider RRULE.
    pub fn intervals(&self) -> Result<Vec<Interval>, String> {
        if !safe(&self.title, 256)
            || self.location.len() > 512
            || self.notes.len() > 2048
            || self.location.chars().any(char::is_control)
            || self.notes.chars().any(char::is_control)
        {
            return Err("Use bounded plain event text.".into());
        }
        if let CalendarSelection::ExternalProposal {
            calendar_id, label, ..
        } = &self.calendar
        {
            if !safe(calendar_id, 512) || !safe(label, 256) {
                return Err("Select an exact bounded calendar ID and label.".into());
            }
        }
        let (count, step) = match self.recurrence {
            Recurrence::Once => (1, 0),
            Recurrence::Daily { count } => (count, 1),
            Recurrence::Weekly { count } => (count, 7),
        };
        if count == 0 || usize::from(count) > MAX_OCCURRENCES {
            return Err("Use 1–50 explicit occurrences.".into());
        }
        let parse = |s: &str| -> Result<jiff::civil::DateTime, String> {
            super::date(s)?;
            let dt = s
                .parse::<jiff::civil::DateTime>()
                .map_err(|_| "Invalid date/time.")?;
            if !(1970..=2100).contains(&dt.year()) {
                return Err("Use years 1970–2100.".into());
            }
            Ok(dt)
        };
        let start = parse(&self.start)?;
        let end = parse(&self.end)?;
        if matches!(&self.zone, Zone::Named { name, .. } if !safe(name, 64)) {
            return Err("Use a bounded IANA timezone name.".into());
        }
        if end <= start {
            return Err("End must be after start in the selected wall clock.".into());
        }
        let resolve = |dt: jiff::civil::DateTime| -> Result<(i64, i16), String> {
            let text = format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute()
            );
            match &self.zone {
                Zone::FixedOffsetMinutes(offset) => Ok((
                    crate::local_time_offset::to_epoch_seconds(super::date(&text)?, *offset)
                        .map_err(str::to_owned)?,
                    *offset,
                )),
                Zone::Named { name, fold } => {
                    let policy = match fold {
                        Fold::Reject => "reject",
                        Fold::Earlier => "earlier",
                        Fold::Later => "later",
                    };
                    let expanded =
                        crate::zoned_calendar::expand(&text, &format!("{name};{policy};reject"))?;
                    let v = &expanded.dates[0];
                    Ok((v.due, v.offset))
                }
            }
        };
        let mut out: Vec<Interval> = Vec::new();
        for n in 0..count {
            let span = jiff::Span::new().days(i32::from(n) * step);
            let a = start.checked_add(span).map_err(|_| "Date limit.")?;
            let b = end.checked_add(span).map_err(|_| "Date limit.")?;
            if b.year() > 2100 {
                return Err("Date limit.".into());
            }
            let (start, start_offset) = resolve(a)?;
            let (end, end_offset) = resolve(b)?;
            if end <= start || end - start > 31 * 86400 {
                return Err("Use a positive event duration of at most 31 days.".into());
            }
            if out.last().is_some_and(|p| p.end > start) {
                return Err("Proposed occurrences overlap or duplicate each other.".into());
            }
            out.push(Interval {
                start,
                end,
                start_offset,
                end_offset,
            });
        }
        Ok(out)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Planned,
    Cancelled,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: i64,
    pub owner: i64,
    pub chat: i64,
    pub revision: i64,
    pub status: Status,
    pub draft: Draft,
    pub intervals: Vec<Interval>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    DuplicateInterval,
    Overlap,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub plan_id: i64,
    pub revision: i64,
    pub proposed_index: usize,
    pub existing_index: usize,
    pub kind: ConflictKind,
}
/// No conflicts is scoped only to the selected owner's local active plans.
/// No external page, free/busy evidence or availability assertion is accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictReport {
    pub matches: Vec<Conflict>,
    pub omitted: usize,
    pub unknown_label: &'static str,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
enum Action {
    Save { old: Option<Record>, draft: Draft },
    Cancel(Record),
}
/// Opaque immutable review: edits must generate a fresh five-minute review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    owner: i64,
    chat: i64,
    created: i64,
    nonce: String,
    action: Action,
    basis: Vec<Record>,
    intervals: Vec<Interval>,
    conflicts: ConflictReport,
}
impl Review {
    pub fn draft(&self) -> &Draft {
        match &self.action {
            Action::Save { draft, .. } => draft,
            Action::Cancel(old) => &old.draft,
        }
    }
    pub fn intervals(&self) -> &[Interval] {
        &self.intervals
    }
    pub fn conflicts(&self) -> &ConflictReport {
        &self.conflicts
    }
    pub fn cancelling(&self) -> bool {
        matches!(self.action, Action::Cancel(_))
    }
    pub fn expected(&self) -> Option<&Record> {
        match &self.action {
            Action::Save { old, .. } => old.as_ref(),
            Action::Cancel(old) => Some(old),
        }
    }
    pub fn expires(&self) -> i64 {
        self.created + 300
    }
    pub fn local_label(&self) -> &'static str {
        LOCAL_ONLY_LABEL
    }
}

/// Explicit integration hook ONLY; no implicit schema migration in commands.
/// Lead must register migration/readiness alongside Store schema initialization.
pub fn migrate(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS local_calendar_event_plans(
        id INTEGER PRIMARY KEY AUTOINCREMENT,owner INTEGER NOT NULL,chat INTEGER NOT NULL,
        revision INTEGER NOT NULL CHECK(revision>0),record TEXT NOT NULL CHECK(length(record)<=20000));
        CREATE TABLE IF NOT EXISTS local_calendar_event_receipts(
        nonce TEXT PRIMARY KEY,owner INTEGER NOT NULL,chat INTEGER NOT NULL,
        plan_id INTEGER NOT NULL REFERENCES local_calendar_event_plans(id),
        review_digest TEXT NOT NULL CHECK(length(review_digest)=64),
        result TEXT NOT NULL CHECK(length(result)<=20000));")
}
fn scope(db: &Connection, owner: i64, chat: i64) -> rusqlite::Result<()> {
    if owner < 0
        || chat < 0
        || !crate::runs::owner_exists(db, owner, chat)?
        || db.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    // Review is unavailable until BOTH tables and all required columns exist.
    db.prepare("SELECT nonce,owner,chat,plan_id,review_digest,result FROM local_calendar_event_receipts LIMIT 0")?;
    Ok(())
}
pub fn list(db: &Connection, owner: i64) -> rusqlite::Result<Vec<Record>> {
    let mut q = db.prepare("SELECT id,chat,revision,record FROM local_calendar_event_plans WHERE owner=? ORDER BY id LIMIT 101")?;
    let records = q
        .query_map([owner], |r| {
            let raw: String = r.get(3)?;
            if raw.len() > 20000 {
                return Err(invalid());
            }
            let v: Record = serde_json::from_str(&raw).map_err(|_| invalid())?;
            if v.owner != owner
                || v.id != r.get::<_, i64>(0)?
                || v.chat != r.get::<_, i64>(1)?
                || v.revision != r.get::<_, i64>(2)?
                || v.id <= 0
                || v.revision <= 0
                || v.chat < 0
                || v.draft.intervals().map_err(|_| invalid())? != v.intervals
            {
                return Err(invalid());
            }
            Ok(v)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if records.len() > MAX_PLANS {
        return Err(invalid());
    }
    Ok(records)
}
fn prepare(
    db: &Connection,
    owner: i64,
    chat: i64,
    action: Action,
    now: i64,
) -> rusqlite::Result<Review> {
    scope(db, owner, chat)?;
    if now <= 0 || now.checked_add(300).is_none() {
        return Err(invalid());
    }
    let basis = list(db, owner)?;
    let (old, draft) = match &action {
        Action::Save { old, draft } => (old.as_ref(), draft),
        Action::Cancel(old) => (Some(old), &old.draft),
    };
    if let Some(old) = old {
        if old.owner != owner
            || old.chat != chat
            || old.status != Status::Planned
            || !basis.contains(old)
        {
            return Err(invalid());
        }
        old.revision.checked_add(1).ok_or_else(invalid)?;
    } else if basis.len() >= MAX_PLANS {
        return Err(invalid());
    }
    let intervals = draft.intervals().map_err(|_| invalid())?;
    if matches!(action, Action::Save { .. })
        && intervals
            .iter()
            .any(|i| i.start <= now || i.end.saturating_sub(now) > 365 * 86400)
    {
        return Err(invalid());
    }
    let mut conflicts = ConflictReport {
        matches: Vec::new(),
        omitted: 0,
        unknown_label: UNKNOWN_LABEL,
    };
    if matches!(action, Action::Save { .. }) {
        for v in basis
            .iter()
            .filter(|v| v.status == Status::Planned && Some(v.id) != old.map(|v| v.id))
        {
            for (i, a) in intervals.iter().enumerate() {
                for (j, b) in v.intervals.iter().enumerate() {
                    if a.start < b.end && b.start < a.end {
                        if conflicts.matches.len() < 100 {
                            conflicts.matches.push(Conflict {
                                plan_id: v.id,
                                revision: v.revision,
                                proposed_index: i,
                                existing_index: j,
                                kind: if a.start == b.start && a.end == b.end {
                                    ConflictKind::DuplicateInterval
                                } else {
                                    ConflictKind::Overlap
                                },
                            });
                        } else {
                            conflicts.omitted += 1;
                        }
                    }
                }
            }
        }
    }
    Ok(Review {
        owner,
        chat,
        created: now,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        action,
        basis,
        intervals,
        conflicts,
    })
}
pub fn review_save(
    db: &Connection,
    owner: i64,
    chat: i64,
    old: Option<&Record>,
    draft: &Draft,
    now: i64,
) -> rusqlite::Result<Review> {
    prepare(
        db,
        owner,
        chat,
        Action::Save {
            old: old.cloned(),
            draft: draft.clone(),
        },
        now,
    )
}
pub fn review_cancel(
    db: &Connection,
    owner: i64,
    chat: i64,
    old: &Record,
    now: i64,
) -> rusqlite::Result<Review> {
    prepare(db, owner, chat, Action::Cancel(old.clone()), now)
}

/// Exact explicit LOCAL confirmation only. One nonce yields one immutable local
/// receipt. Same-review retry returns the same record only while still current;
/// edits/cancellation never revive an older receipt. No external approval/claim.
/// A savepoint rolls back BOTH plan and receipt even if the caller catches error
/// and commits the surrounding Store transaction.
pub fn apply(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    review: &Review,
    current_draft: &Draft,
    now: i64,
) -> rusqlite::Result<Record> {
    scope(tx, owner, chat)?;
    if owner != review.owner
        || chat != review.chat
        || current_draft != review.draft()
        || now < review.created
        || now >= review.expires()
    {
        return Err(invalid());
    }
    let digest = crate::library::digest(
        encode(&(
            review.owner,
            review.chat,
            review.created,
            &review.action,
            &review.basis,
            &review.intervals,
        ))?
        .as_bytes(),
    );
    let mut q = tx.prepare("SELECT owner,chat,plan_id,result,review_digest FROM local_calendar_event_receipts WHERE nonce=?")?;
    let mut rows = q.query([&review.nonce])?;
    if let Some(row) = rows.next()? {
        let raw: String = row.get(3)?;
        if raw.len() > 20000 {
            return Err(invalid());
        }
        let receipt: Record = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if row.get::<_, i64>(0)? != owner
            || row.get::<_, i64>(1)? != chat
            || row.get::<_, i64>(2)? != receipt.id
            || receipt.owner != owner
            || receipt.chat != chat
            || row.get::<_, String>(4)? != digest
            || !list(tx, owner)?.contains(&receipt)
        {
            return Err(invalid());
        }
        return Ok(receipt);
    }
    drop(rows);
    drop(q);
    let current = prepare(tx, owner, chat, review.action.clone(), now)?;
    if current.basis != review.basis
        || current.intervals != review.intervals
        || current.conflicts != review.conflicts
    {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT local_calendar_event_apply")?;
    let result = (|| {
        let mut record = match &review.action {
            Action::Save { old, draft } => Record {
                id: old.as_ref().map_or(0, |r| r.id),
                owner,
                chat,
                revision: old.as_ref().map_or(1, |r| r.revision + 1),
                status: Status::Planned,
                draft: draft.clone(),
                intervals: review.intervals.clone(),
            },
            Action::Cancel(old) => Record {
                revision: old.revision + 1,
                status: Status::Cancelled,
                ..old.clone()
            },
        };
        if record.id == 0 {
            tx.execute("INSERT INTO local_calendar_event_plans(owner,chat,revision,record) VALUES(?,?,1,'{}')", params![owner,chat])?;
            record.id = tx.last_insert_rowid();
        }
        let raw = encode(&record)?;
        if raw.len() > 20000 {
            return Err(invalid());
        }
        if tx.execute("UPDATE local_calendar_event_plans SET revision=?,record=? WHERE id=? AND owner=? AND chat=?",
            params![record.revision,raw,record.id,owner,chat])? != 1 { return Err(invalid()); }
        tx.execute(
            "INSERT INTO local_calendar_event_receipts VALUES(?,?,?,?,?,?)",
            params![review.nonce, owner, chat, record.id, digest, raw],
        )?;
        Ok(record)
    })();
    match result {
        Ok(v) => {
            tx.execute_batch("RELEASE local_calendar_event_apply")?;
            Ok(v)
        }
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO local_calendar_event_apply; RELEASE local_calendar_event_apply",
            )?;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_798_761_600; // 2027-01-01 UTC

    fn fixture(db: &Connection) {
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
            CREATE TABLE bots(id INTEGER PRIMARY KEY);
            CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL);
            CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);
            INSERT INTO bots VALUES(1),(2);
            INSERT INTO chats VALUES(10,1),(11,1),(20,2);",
        )
        .unwrap();
        migrate(db).unwrap();
    }
    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        fixture(&db);
        db
    }
    fn draft() -> Draft {
        Draft {
            title: "Appointment planning".into(),
            location: "Supplied location".into(),
            notes: "Bring supplied questions".into(),
            calendar: CalendarSelection::LocalOnly,
            zone: Zone::FixedOffsetMinutes(0),
            start: "2027-01-02 09:00".into(),
            end: "2027-01-02 10:00".into(),
            recurrence: Recurrence::Once,
        }
    }
    fn save(db: &mut Connection, r: &Review, now: i64) -> rusqlite::Result<Record> {
        let tx = db.transaction()?;
        let result = apply(&tx, 1, 10, r, r.draft(), now)?;
        tx.commit()?;
        Ok(result)
    }
    fn create(db: &mut Connection, d: &Draft) -> Record {
        let r = review_save(db, 1, 10, None, d, NOW).unwrap();
        save(db, &r, NOW).unwrap()
    }

    #[test]
    fn exact_event_edits_require_fresh_review_for_every_field() {
        let mut db = db();
        let original = draft();
        let review = review_save(&db, 1, 10, None, &original, NOW).unwrap();
        let mut variants = Vec::new();
        let mut d = original.clone();
        d.title.push('!');
        variants.push(d);
        let mut d = original.clone();
        d.location.push('!');
        variants.push(d);
        let mut d = original.clone();
        d.notes.push('!');
        variants.push(d);
        let mut d = original.clone();
        d.start = "2027-01-02 09:01".into();
        variants.push(d);
        let mut d = original.clone();
        d.end = "2027-01-02 10:01".into();
        variants.push(d);
        let mut d = original.clone();
        d.zone = Zone::FixedOffsetMinutes(60);
        variants.push(d);
        let mut d = original.clone();
        d.recurrence = Recurrence::Daily { count: 2 };
        variants.push(d);
        let external = CalendarSelection::ExternalProposal {
            provider: Provider::Google,
            calendar_id: "supplied-calendar".into(),
            label: "Supplied work calendar".into(),
        };
        let mut d = original.clone();
        d.calendar = external;
        variants.push(d);
        for d in variants {
            let tx = db.transaction().unwrap();
            assert!(apply(&tx, 1, 10, &review, &d, NOW).is_err());
            tx.commit().unwrap();
            assert!(list(&db, 1).unwrap().is_empty());
        }
        let record = save(&mut db, &review, NOW).unwrap();
        let mut edited = original.clone();
        edited.title = "Revised event".into();
        let edit = review_save(&db, 1, 10, Some(&record), &edited, NOW).unwrap();
        assert_eq!(edit.expected(), Some(&record));
        let revised = save(&mut db, &edit, NOW).unwrap();
        assert_eq!(revised.id, record.id);
        assert_eq!(revised.revision, 2);
        assert_eq!(revised.draft, edited);
        assert!(save(&mut db, &review, NOW).is_err());
    }

    #[test]
    fn exact_external_calendar_selection_is_only_local_intent() {
        let mut db = db();
        let mut d = draft();
        d.calendar = CalendarSelection::ExternalProposal {
            provider: Provider::Microsoft,
            calendar_id: "opaque selected id".into(),
            label: "User supplied calendar".into(),
        };
        let r = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        assert_eq!(r.local_label(), LOCAL_ONLY_LABEL);
        assert_eq!(r.conflicts().unknown_label, UNKNOWN_LABEL);
        assert_eq!(save(&mut db, &r, NOW).unwrap().draft.calendar, d.calendar);
        for calendar in [
            CalendarSelection::LocalOnly,
            CalendarSelection::ExternalProposal {
                provider: Provider::Google,
                calendar_id: "opaque selected id".into(),
                label: "User supplied calendar".into(),
            },
            CalendarSelection::ExternalProposal {
                provider: Provider::Microsoft,
                calendar_id: "other".into(),
                label: "User supplied calendar".into(),
            },
            CalendarSelection::ExternalProposal {
                provider: Provider::Microsoft,
                calendar_id: "opaque selected id".into(),
                label: "Different label".into(),
            },
        ] {
            let mut changed = d.clone();
            changed.calendar = calendar;
            let tx = db.transaction().unwrap();
            assert!(apply(&tx, 1, 10, &r, &changed, NOW).is_err());
        }
    }

    #[test]
    fn zones_explicit_end_and_dst_folds_gaps() {
        let mut d = draft();
        let utc = d.intervals().unwrap()[0].clone();
        d.zone = Zone::FixedOffsetMinutes(60);
        assert_eq!(d.intervals().unwrap()[0].start, utc.start - 3600);
        d.zone = Zone::FixedOffsetMinutes(841);
        assert!(d.intervals().is_err());
        d.zone = Zone::Named {
            name: "America/New_York".into(),
            fold: Fold::Reject,
        };
        d.start = "2027-11-07 01:10".into();
        d.end = "2027-11-07 01:40".into();
        assert!(d.intervals().is_err());
        d.zone = Zone::Named {
            name: "America/New_York".into(),
            fold: Fold::Earlier,
        };
        let earlier = d.intervals().unwrap()[0].clone();
        d.zone = Zone::Named {
            name: "America/New_York".into(),
            fold: Fold::Later,
        };
        assert_eq!(d.intervals().unwrap()[0].start - earlier.start, 3600);
        d.start = "2027-03-14 02:10".into();
        d.end = "2027-03-14 03:10".into();
        assert!(d.intervals().is_err());
        d.start = "2027-03-14 01:30".into();
        d.end = "2027-03-14 03:30".into();
        let crossing = d.intervals().unwrap()[0].clone();
        assert_eq!(crossing.end - crossing.start, 3600);
        assert_eq!((crossing.start_offset, crossing.end_offset), (-300, -240));
        d.end = d.start.clone();
        assert!(d.intervals().is_err());
        d.start = "2027-02-30 10:00".into();
        assert!(d.intervals().is_err());
        d.zone = Zone::Named {
            name: "Mars/Olympus".into(),
            fold: Fold::Reject,
        };
        assert!(d.intervals().is_err());
    }

    #[test]
    fn finite_recurrence_resolves_both_endpoints_and_rejects_whole_gap_batch() {
        let mut d = draft();
        d.zone = Zone::Named {
            name: "America/New_York".into(),
            fold: Fold::Reject,
        };
        d.start = "2027-03-13 09:00".into();
        d.end = "2027-03-13 10:00".into();
        d.recurrence = Recurrence::Daily { count: 3 };
        let intervals = d.intervals().unwrap();
        assert_eq!(intervals.len(), 3);
        assert_eq!(intervals[1].start - intervals[0].start, 23 * 3600);
        assert_eq!(intervals[2].start - intervals[1].start, 24 * 3600);
        assert!(intervals.iter().all(|i| i.end - i.start == 3600));
        d.recurrence = Recurrence::Weekly { count: 2 };
        assert_eq!(
            d.intervals().unwrap()[1].start - intervals[0].start,
            7 * 86400 - 3600
        );
        for count in [0, 51] {
            d.recurrence = Recurrence::Daily { count };
            assert!(d.intervals().is_err());
        }
        d.recurrence = Recurrence::Daily { count: 3 };
        d.start = "2027-03-13 02:10".into();
        d.end = "2027-03-13 03:10".into();
        assert!(d.intervals().is_err());
        d.zone = Zone::FixedOffsetMinutes(0);
        d.end = "2027-03-15 03:10".into();
        assert!(d.intervals().is_err()); // self-overlapping daily series
    }

    #[test]
    fn duplicate_overlap_touching_and_unknown_labels() {
        let mut db = db();
        let d = draft();
        let first = create(&mut db, &d);
        let dup = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        assert_eq!(dup.conflicts().matches.len(), 1);
        assert_eq!(
            dup.conflicts().matches[0].kind,
            ConflictKind::DuplicateInterval
        );
        let mut overlap = d.clone();
        overlap.start = "2027-01-02 09:30".into();
        overlap.end = "2027-01-02 10:30".into();
        let r = review_save(&db, 1, 10, None, &overlap, NOW).unwrap();
        assert_eq!(r.conflicts().matches[0].kind, ConflictKind::Overlap);
        let mut touching = d.clone();
        touching.start = d.end.clone();
        touching.end = "2027-01-02 11:00".into();
        let r = review_save(&db, 1, 10, None, &touching, NOW).unwrap();
        assert!(r.conflicts().matches.is_empty());
        assert_eq!(r.conflicts().unknown_label, UNKNOWN_LABEL);
        let editing_self = review_save(&db, 1, 10, Some(&first), &d, NOW).unwrap();
        assert!(editing_self.conflicts().matches.is_empty());
        // An equivalent absolute interval in a different clock/calendar still conflicts.
        let mut other = d.clone();
        other.zone = Zone::FixedOffsetMinutes(60);
        other.start = "2027-01-02 10:00".into();
        other.end = "2027-01-02 11:00".into();
        assert_eq!(
            review_save(&db, 1, 10, None, &other, NOW)
                .unwrap()
                .conflicts()
                .matches[0]
                .kind,
            ConflictKind::DuplicateInterval
        );
    }

    #[test]
    fn bounded_conflict_report_has_exact_omitted_count() {
        let mut db = db();
        let mut d = draft();
        d.recurrence = Recurrence::Daily { count: 50 };
        for _ in 0..3 {
            create(&mut db, &d);
        }
        let r = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        assert_eq!(r.conflicts().matches.len(), 100);
        assert_eq!(r.conflicts().omitted, 50);
        assert!(
            r.conflicts()
                .matches
                .iter()
                .all(|c| c.kind == ConflictKind::DuplicateInterval)
        );
    }

    #[test]
    fn conflict_snapshot_change_stale_foreign_archived_and_expiry_deny() {
        let mut db = db();
        let d = draft();
        let before = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        let record = create(&mut db, &d);
        assert!(save(&mut db, &before, NOW).is_err());
        assert!(review_save(&db, 2, 20, Some(&record), &d, NOW).is_err());
        assert!(review_save(&db, 1, 11, Some(&record), &d, NOW).is_err());
        let r = review_cancel(&db, 1, 10, &record, NOW).unwrap();
        for (owner, chat, now) in [
            (2, 20, NOW),
            (1, 11, NOW),
            (1, 10, NOW - 1),
            (1, 10, NOW + 300),
        ] {
            let tx = db.transaction().unwrap();
            assert!(apply(&tx, owner, chat, &r, &d, now).is_err());
        }
        db.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(save(&mut db, &r, NOW).is_err());
        assert_eq!(list(&db, 1).unwrap(), vec![record]);
    }

    #[test]
    fn cancellation_terminal_no_revive_and_idempotent_receipts() {
        let mut db = db();
        let d = draft();
        let r = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        let record = save(&mut db, &r, NOW).unwrap();
        assert_eq!(save(&mut db, &r, NOW + 1).unwrap(), record);
        assert_eq!(list(&db, 1).unwrap().len(), 1);
        let cancel = review_cancel(&db, 1, 10, &record, NOW).unwrap();
        assert!(cancel.cancelling());
        let cancelled = save(&mut db, &cancel, NOW).unwrap();
        assert_eq!(cancelled.status, Status::Cancelled);
        assert_eq!(cancelled.revision, 2);
        assert_eq!(save(&mut db, &cancel, NOW).unwrap(), cancelled);
        assert!(save(&mut db, &r, NOW).is_err());
        assert!(review_cancel(&db, 1, 10, &cancelled, NOW).is_err());
        assert!(review_save(&db, 1, 10, Some(&cancelled), &d, NOW).is_err());
        assert!(review_save(&db, 1, 10, Some(&record), &d, NOW).is_err());
        assert!(
            review_save(&db, 1, 10, None, &d, NOW)
                .unwrap()
                .conflicts()
                .matches
                .is_empty()
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM local_calendar_event_receipts",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
    }

    #[test]
    fn atomic_receipt_failure_even_when_outer_transaction_commits() {
        let mut db = db();
        let d = draft();
        let r = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        db.execute_batch("CREATE TRIGGER reject_event_receipt BEFORE INSERT ON local_calendar_event_receipts BEGIN SELECT RAISE(ABORT,'fixture receipt failure'); END;").unwrap();
        {
            let tx = db.transaction().unwrap();
            assert!(apply(&tx, 1, 10, &r, &d, NOW).is_err());
            tx.commit().unwrap();
        }
        assert!(list(&db, 1).unwrap().is_empty());
        db.execute_batch("DROP TRIGGER reject_event_receipt")
            .unwrap();
        let record = save(&mut db, &r, NOW).unwrap();
        let mut edited = d.clone();
        edited.title = "Edit fails atomically".into();
        let edit = review_save(&db, 1, 10, Some(&record), &edited, NOW).unwrap();
        let cancel = review_cancel(&db, 1, 10, &record, NOW).unwrap();
        db.execute_batch("CREATE TRIGGER reject_event_receipt BEFORE INSERT ON local_calendar_event_receipts BEGIN SELECT RAISE(ABORT,'fixture receipt failure'); END;").unwrap();
        {
            let tx = db.transaction().unwrap();
            assert!(apply(&tx, 1, 10, &cancel, &d, NOW).is_err());
            tx.commit().unwrap();
        }
        assert_eq!(list(&db, 1).unwrap(), vec![record]);
        {
            let tx = db.transaction().unwrap();
            assert!(apply(&tx, 1, 10, &edit, &edited, NOW).is_err());
            tx.commit().unwrap();
        }
        assert_eq!(list(&db, 1).unwrap()[0].revision, 1);
    }

    #[test]
    fn receipt_digest_and_corrupt_persisted_intervals_fail_closed() {
        let mut db = db();
        let d = draft();
        let r = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        let mut record = save(&mut db, &r, NOW).unwrap();
        db.execute(
            "UPDATE local_calendar_event_receipts SET review_digest=?",
            ["0".repeat(64)],
        )
        .unwrap();
        assert!(save(&mut db, &r, NOW).is_err());
        record.intervals[0].end += 60;
        db.execute(
            "UPDATE local_calendar_event_plans SET record=?",
            [encode(&record).unwrap()],
        )
        .unwrap();
        assert!(list(&db, 1).is_err());
        assert!(review_save(&db, 1, 10, None, &d, NOW).is_err());
    }

    #[test]
    fn durable_reopen_retains_exact_plan_and_cancel_receipts() {
        let path = std::env::temp_dir().join(format!(
            "tara-b3-event-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut db = Connection::open(&path).unwrap();
        fixture(&db);
        let d = draft();
        let r = review_save(&db, 1, 10, None, &d, NOW).unwrap();
        let record = save(&mut db, &r, NOW).unwrap();
        drop(db);
        let mut db = Connection::open(&path).unwrap();
        assert_eq!(list(&db, 1).unwrap(), vec![record.clone()]);
        assert_eq!(save(&mut db, &r, NOW).unwrap(), record);
        let r = review_cancel(&db, 1, 10, &record, NOW).unwrap();
        let cancelled = save(&mut db, &r, NOW).unwrap();
        drop(db);
        let mut db = Connection::open(&path).unwrap();
        assert_eq!(list(&db, 1).unwrap(), vec![cancelled.clone()]);
        assert_eq!(save(&mut db, &r, NOW).unwrap(), cancelled);
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bounds_invalid_and_missing_schema_fail_closed() {
        let mut d = draft();
        d.title = "x".repeat(257);
        assert!(d.intervals().is_err());
        d = draft();
        d.start = "2027-01-02".into();
        assert!(d.intervals().is_err());
        d = draft();
        d.notes.push('\n');
        assert!(d.intervals().is_err());
        let db = db();
        d = draft();
        assert!(review_save(&db, 1, 20, None, &d, NOW).is_err());
        assert!(review_save(&db, 1, 10, None, &d, 0).is_err());
        assert!(review_save(&db, 1, 10, None, &d, i64::MAX).is_err());
        assert!(review_save(&db, 1, 10, None, &d, d.intervals().unwrap()[0].start).is_err());
        let empty = Connection::open_in_memory().unwrap();
        assert!(list(&empty, 1).is_err());
    }
}
