//! SR-152: dated local study planning and explicit lesson/session observations.
//!
//! Independent of SR-216's personalized curriculum model. Lead hooks: keep a
//! Draft in native state, show the ENTIRE Review (including sources and base),
//! consume commit only on explicit save, and append the returned snapshot in
//! the same transaction that reads history and resolves trusted scope/sources.
//! Identity allocation, ownership, durable CAS/one-use receipts, native UI and
//! file destination review belong to the lead. Empty history is not proof an
//! identity is unused. Source pins are exact local provenance, not permissions
//! or verified educational claims. Never silently regenerate reviews on reopen.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub const VERSION: u8 = 1;
pub const MAX_LESSONS: usize = 200;
pub const MAX_SESSIONS: usize = 200;
pub const MAX_SOURCES: usize = 32;
pub const MAX_REVISIONS: usize = 256;
pub const MAX_JSON_BYTES: usize = 512 * 1024;
pub const MAX_MINUTES: u32 = 525_600;
const REVIEW_LIFETIME: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub bot_id: i64,
    pub chat_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourcePin {
    pub id: String,
    pub revision: u64,
    /// Digest of exact source content, resolved by the trusted local adapter.
    pub digest: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Unknown,
    NotStarted,
    InProgress,
    Completed,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::NotStarted => "Not started (supplied)",
            Self::InProgress => "In progress (supplied)",
            Self::Completed => "Completed (supplied)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub status: Status,
    /// Supplied progress only; no default 0/100 is stored or inferred.
    pub completion_percent: Option<u8>,
    /// Supplied score on an explicit 0..=100 scale, never inferred mastery.
    pub score_percent: Option<u8>,
}

impl Observation {
    fn validate(&self) -> Result<(), String> {
        let valid = match self.status {
            Status::Unknown => self.completion_percent.is_none(),
            Status::NotStarted => self.completion_percent.is_none_or(|n| n == 0),
            Status::InProgress => self.completion_percent.is_none_or(|n| (1..100).contains(&n)),
            Status::Completed => self.completion_percent.is_none_or(|n| n == 100),
        };
        if !valid || self.score_percent.is_some_and(|n| n > 100) {
            return Err("invalid supplied score or progress contradicts explicit status".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    pub source_id: Option<String>,
    /// Lesson status is independent of its sessions; completing sessions never
    /// automatically completes a lesson, or vice versa.
    pub observation: Observation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: String,
    pub lesson_id: String,
    pub goal: String,
    /// Strict Gregorian YYYY-MM-DD, a local date without timezone or clock.
    pub planned_date: String,
    /// May differ from planned date; None is unknown, including on completion.
    pub observed_date: Option<String>,
    pub planned_minutes: Option<u32>,
    pub observed_minutes: Option<u32>,
    pub observation: Observation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub sources: Vec<SourcePin>,
    pub lessons: Vec<Lesson>,
    pub sessions: Vec<Session>,
}

fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s == s.trim() && s.len() <= max && !s.chars().any(char::is_control)
}

fn date(s: &str) -> Result<jiff::civil::Date, String> {
    if s.len() != 10 || !s.bytes().enumerate().all(|(i, b)| {
        if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }
    }) {
        return Err("study dates must be YYYY-MM-DD".into());
    }
    let parsed = s.parse::<jiff::civil::Date>().map_err(|_| "invalid study date")?;
    if parsed.year() < 1 { return Err("study year must be positive".into()); }
    Ok(parsed)
}

fn source_fence(pins: &[SourcePin], current: &[SourcePin]) -> Result<(), String> {
    let valid = |p: &SourcePin| label(&p.id, 64) && p.revision > 0
        && p.digest.len() == 64 && p.digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    if pins.len() > MAX_SOURCES { return Err("too many study sources".into()); }
    let mut available = BTreeMap::new();
    for p in current {
        if !valid(p) || available.insert(p.id.as_str(), p).is_some() {
            return Err("invalid or duplicate current study source".into());
        }
    }
    let mut seen = BTreeSet::new();
    for p in pins {
        if !valid(p) || !seen.insert(&p.id) || available.get(p.id.as_str()).copied() != Some(p) {
            return Err("missing, changed or duplicate study source".into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub total: usize,
    pub unknown: usize,
    pub not_started: usize,
    pub in_progress: usize,
    pub completed: usize,
    /// Exact ratio; None for no records. This counts statuses, not mastery.
    pub completion_ratio: Option<(usize, usize)>,
    pub supplied_progress: usize,
    pub missing_progress: usize,
    pub scored: usize,
    pub missing_scores: usize,
    /// Exact sum/count of supplied scores only. Missing scores are excluded.
    pub score_mean_ratio: Option<(u64, usize)>,
}

fn progress<'a>(observations: impl Iterator<Item = &'a Observation>) -> Progress {
    let mut p = Progress::default();
    let mut score_sum = 0;
    for o in observations {
        p.total += 1;
        match o.status {
            Status::Unknown => p.unknown += 1,
            Status::NotStarted => p.not_started += 1,
            Status::InProgress => p.in_progress += 1,
            Status::Completed => p.completed += 1,
        }
        if o.completion_percent.is_some() { p.supplied_progress += 1; }
        if let Some(n) = o.score_percent { p.scored += 1; score_sum += u64::from(n); }
    }
    p.completion_ratio = (p.total > 0).then_some((p.completed, p.total));
    p.score_mean_ratio = (p.scored > 0).then_some((score_sum, p.scored));
    p.missing_scores = p.total - p.scored;
    p.missing_progress = p.total - p.supplied_progress;
    p
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TimeSummary {
    pub known_planned_minutes: u64,
    pub missing_planned_minutes: usize,
    pub known_observed_minutes: u64,
    pub missing_observed_minutes: usize,
    pub paired_sessions: usize,
    /// Observed minus planned, only where BOTH values are supplied.
    pub paired_variance_minutes: i64,
    pub missing_observed_dates: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inspection {
    /// Lexical lesson IDs and date/ID-sorted session IDs. Input order is kept
    /// in the reviewed snapshot; these orders make summaries reproducible.
    pub lesson_order: Vec<String>,
    pub session_order: Vec<String>,
    pub lessons: Progress,
    pub sessions: Progress,
    pub time: TimeSummary,
}

impl Draft {
    /// No clock, auto-schedule, external enrollment, score generation or
    /// inference of knowledge. Current sources must come from trusted scope.
    pub fn inspect(&self, current_sources: &[SourcePin]) -> Result<Inspection, String> {
        let start = date(&self.start_date)?;
        let end = date(&self.end_date)?;
        if !label(&self.title, 200) || start > end || self.lessons.is_empty()
            || self.lessons.len() > MAX_LESSONS || self.sessions.len() > MAX_SESSIONS {
            return Err("invalid study title, date range or record count".into());
        }
        source_fence(&self.sources, current_sources)?;
        let source_ids: BTreeSet<_> = self.sources.iter().map(|p| p.id.as_str()).collect();
        let mut lessons = BTreeMap::new();
        for lesson in &self.lessons {
            lesson.observation.validate()?;
            if !label(&lesson.id, 64) || !label(&lesson.title, 200)
                || lesson.source_id.as_ref().is_some_and(|id| !source_ids.contains(id.as_str()))
                || lessons.insert(lesson.id.as_str(), lesson).is_some() {
                return Err("invalid, duplicate or unpinned study lesson".into());
            }
        }
        let mut session_ids = BTreeSet::new();
        let mut sessions = Vec::new();
        let mut time = TimeSummary::default();
        for session in &self.sessions {
            session.observation.validate()?;
            let planned = date(&session.planned_date)?;
            if !label(&session.id, 64) || !label(&session.goal, 500)
                || !lessons.contains_key(session.lesson_id.as_str())
                || !session_ids.insert(session.id.as_str()) || planned < start || planned > end
                || [session.planned_minutes, session.observed_minutes].into_iter().flatten().any(|n| n > MAX_MINUTES) {
                return Err("invalid, duplicate, orphaned or out-of-range study session".into());
            }
            if let Some(observed) = &session.observed_date {
                date(observed)?; // Actual study may fall outside the planning window.
            } else { time.missing_observed_dates += 1; }
            if let Some(n) = session.planned_minutes { time.known_planned_minutes += u64::from(n); }
            else { time.missing_planned_minutes += 1; }
            if let Some(n) = session.observed_minutes { time.known_observed_minutes += u64::from(n); }
            else { time.missing_observed_minutes += 1; }
            if let (Some(planned), Some(observed)) = (session.planned_minutes, session.observed_minutes) {
                time.paired_sessions += 1;
                time.paired_variance_minutes += i64::from(observed) - i64::from(planned);
            }
            sessions.push(session);
        }
        sessions.sort_by_key(|s| (&s.planned_date, &s.id));
        Ok(Inspection {
            lesson_order: lessons.keys().map(|id| (*id).into()).collect(),
            session_order: sessions.iter().map(|s| s.id.clone()).collect(),
            lessons: progress(lessons.values().map(|l| &l.observation)),
            sessions: progress(sessions.iter().map(|s| &s.observation)),
            time,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedTracker {
    pub version: u8,
    pub scope: Scope,
    pub id: i64,
    pub revision: u64,
    pub draft: Draft,
    pub digest: String,
}

fn scope_valid(scope: Scope) -> bool { scope.bot_id >= 0 && scope.chat_id >= 0 }

fn digest(saved: &SavedTracker) -> Result<String, String> {
    Ok(crate::library::digest(&serde_json::to_vec(&(
        "dated-study-planner-tracker", saved.version, saved.scope, saved.id, saved.revision, &saved.draft,
    )).map_err(|e| e.to_string())?))
}

impl SavedTracker {
    pub fn inspect(&self, scope: Scope, sources: &[SourcePin]) -> Result<Inspection, String> {
        if !scope_valid(scope) || self.scope != scope || self.id <= 0 || self.version != VERSION
            || !(1..=MAX_REVISIONS as u64).contains(&self.revision) || self.digest != digest(self)? {
            return Err("foreign, changed or unsupported study tracker".into());
        }
        self.draft.inspect(sources)
    }

    /// Returns text only. The shared export flow must separately review the
    /// exact current revision/digest and destination before writing a file.
    pub fn export_json(&self, scope: Scope, sources: &[SourcePin]) -> Result<String, String> {
        self.inspect(scope, sources)?;
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if raw.len() > MAX_JSON_BYTES { return Err("study snapshot too large".into()); }
        Ok(raw)
    }

    /// Digests detect changes, not authenticity. Reopening arbitrary JSON must
    /// never create an owned stored identity or authorize source access.
    pub fn reopen_json(scope: Scope, sources: &[SourcePin], raw: &str) -> Result<Self, String> {
        if raw.len() > MAX_JSON_BYTES { return Err("study snapshot too large".into()); }
        let saved: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        saved.inspect(scope, sources)?;
        Ok(saved)
    }
}

/// Ephemeral, non-cloneable, non-serializable review, consumed even on denial.
#[derive(Debug)]
pub struct Review {
    scope: Scope,
    id: i64,
    expected: Option<SavedTracker>,
    draft: Draft,
    inspection: Inspection,
    created: Instant,
}

impl Review {
    pub fn scope(&self) -> Scope { self.scope }
    pub fn id(&self) -> i64 { self.id }
    pub fn expected(&self) -> Option<&SavedTracker> { self.expected.as_ref() }
    pub fn draft(&self) -> &Draft { &self.draft }
    pub fn inspection(&self) -> &Inspection { &self.inspection }

    /// Re-read full history and exact scoped sources inside the append
    /// transaction. All edits, including observations and source refreshes,
    /// require a fresh review. Old history is integrity-checked against its own
    /// pins, so an explicitly reviewed refresh can replace a stale source.
    pub fn commit(self, scope: Scope, id: i64, history: &[SavedTracker], current: &Draft,
        sources: &[SourcePin]) -> Result<SavedTracker, String> {
        if self.created.elapsed() >= REVIEW_LIFETIME || self.scope != scope || self.id != id
            || self.draft != *current || self.expected.as_ref() != history.last()
            || history.len() >= MAX_REVISIONS {
            return Err("expired, foreign, edited or stale study review".into());
        }
        self.draft.inspect(sources)?;
        for (index, previous) in history.iter().enumerate() {
            previous.inspect(scope, &previous.draft.sources)?;
            if previous.id != id || previous.revision != index as u64 + 1 {
                return Err("incomplete or mismatched study history".into());
            }
        }
        let mut saved = SavedTracker { version: VERSION, scope, id,
            revision: history.len() as u64 + 1, draft: self.draft, digest: String::new() };
        saved.digest = digest(&saved)?;
        saved.export_json(scope, sources)?;
        Ok(saved)
    }
}

pub fn review(scope: Scope, id: i64, expected: Option<&SavedTracker>, draft: &Draft,
    sources: &[SourcePin]) -> Result<Review, String> {
    if !scope_valid(scope) || id <= 0 { return Err("invalid study scope or identity".into()); }
    if let Some(saved) = expected {
        // Historical base integrity only; the new draft must resolve CURRENT pins.
        saved.inspect(scope, &saved.draft.sources)?;
        if saved.id != id { return Err("foreign study tracker identity".into()); }
    }
    let inspection = draft.inspect(sources)?;
    if serde_json::to_vec(draft).map_err(|e| e.to_string())?.len() > MAX_JSON_BYTES - 1024 {
        return Err("study draft too large".into());
    }
    Ok(Review { scope, id, expected: expected.cloned(), draft: draft.clone(), inspection, created: Instant::now() })
}
