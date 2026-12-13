//! SR-216: user-supplied learning goals, lessons, planning and observations.
//!
//! Integration: keep an editable Draft in shared state; display ALL Review
//! fields (draft, scope, id, base revision/digest and inspection) before save.
//! Re-read the complete history and call commit in the SAME store transaction
//! that appends its returned SavedPlan. The store owns identity allocation,
//! trusted owner/chat lookup, atomic append/CAS and durable one-use receipts.
//! A caller-supplied empty history cannot prove an identity is unused.
//!
//! JSON is a bounded, versioned local snapshot for persistence/export/inspection,
//! not authorization to import, enroll, grade, dispatch tools or share context.
//! Existing reviewed source reports remain separate exact-source evidence:
//! copying their text here does not inherit source provenance or verification.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub const VERSION: u8 = 1;
pub const MAX_LESSONS: usize = 200;
pub const MAX_DAYS: u16 = 366;
pub const MAX_REVISIONS: usize = 256;
pub const MAX_JSON_BYTES: usize = 512 * 1024;
pub const MAX_OBSERVED_MINUTES: u32 = 525_600;
const REVIEW_LIFETIME: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub bot_id: i64,
    pub chat_id: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservedStatus {
    Unknown,
    NotStarted,
    InProgress,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lesson {
    /// Stable, exact, case-sensitive ID; surrounding whitespace is rejected.
    pub id: String,
    pub title: String,
    /// User-supplied activity only; no generated instruction or evaluation.
    pub activity: Option<String>,
    pub prerequisites: Vec<String>,
    pub planned_minutes: Option<u16>,
    /// User's target; never copied into observed progress or used to scale
    /// planned minutes. All supplied planned minutes enter the schedule.
    pub planned_completion_percent: Option<u8>,
    pub observed_status: ObservedStatus,
    pub observed_completion_percent: Option<u8>,
    /// May be zero or unknown even for an explicitly completed lesson.
    /// A supplied total is bounded by MAX_OBSERVED_MINUTES per lesson.
    pub observed_minutes: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub goal: String,
    /// None means the user has not supplied this information.
    pub level: Option<String>,
    pub preferences: Vec<String>,
    pub daily_minutes: Option<u16>,
    /// Relative planning days, not dates, calendar writes or assignments.
    pub horizon_days: u16,
    pub lessons: Vec<Lesson>,
}

fn label(s: &str, max: usize) -> bool {
    !s.is_empty() && s == s.trim() && s.len() <= max && !s.chars().any(char::is_control)
}

fn scope_valid(scope: Scope) -> bool {
    scope.bot_id >= 0 && scope.chat_id >= 0
}

impl Draft {
    /// Returns lexical topological order. No map/index default invents a lesson.
    pub fn sequence(&self) -> Result<Vec<&Lesson>, String> {
        if !label(&self.goal, 300)
            || self.level.as_ref().is_some_and(|s| !label(s, 120))
            || self.preferences.len() > 16
            || self.preferences.iter().any(|s| !label(s, 160))
            || self.daily_minutes.is_some_and(|n| !(1..=720).contains(&n))
            || !(1..=MAX_DAYS).contains(&self.horizon_days)
            || self.lessons.is_empty()
            || self.lessons.len() > MAX_LESSONS
        {
            return Err(
                "invalid learning goal, preferences, budget, horizon or lesson count".into(),
            );
        }
        let mut by_id = BTreeMap::new();
        for lesson in &self.lessons {
            if !label(&lesson.id, 64)
                || !label(&lesson.title, 120)
                || lesson.activity.as_ref().is_some_and(|s| !label(s, 1000))
                || lesson.prerequisites.len() > MAX_LESSONS - 1
                || lesson
                    .planned_minutes
                    .is_some_and(|n| !(1..=1440).contains(&n))
                || lesson
                    .observed_minutes
                    .is_some_and(|n| n > MAX_OBSERVED_MINUTES)
                || lesson.planned_completion_percent.is_some_and(|n| n > 100)
                || lesson.observed_completion_percent.is_some_and(|n| n > 100)
                || by_id.insert(lesson.id.as_str(), lesson).is_some()
            {
                return Err("invalid or duplicate learning lesson".into());
            }
            let percent = lesson.observed_completion_percent;
            let valid_progress = match lesson.observed_status {
                ObservedStatus::Unknown => percent.is_none(),
                ObservedStatus::NotStarted => percent.is_none_or(|n| n == 0),
                ObservedStatus::InProgress => percent.is_none_or(|n| (1..100).contains(&n)),
                ObservedStatus::Completed => percent.is_none_or(|n| n == 100),
            };
            if !valid_progress {
                return Err("observed percent contradicts explicit lesson status".into());
            }
        }
        for lesson in &self.lessons {
            let mut seen = BTreeSet::new();
            for prerequisite in &lesson.prerequisites {
                if prerequisite == &lesson.id
                    || !by_id.contains_key(prerequisite.as_str())
                    || !seen.insert(prerequisite)
                {
                    return Err("missing, self or duplicate prerequisite".into());
                }
            }
        }
        let mut ordered = Vec::with_capacity(by_id.len());
        let mut done = BTreeSet::new();
        while ordered.len() < by_id.len() {
            let next = by_id
                .values()
                .find(|lesson| {
                    !done.contains(lesson.id.as_str())
                        && lesson
                            .prerequisites
                            .iter()
                            .all(|p| done.contains(p.as_str()))
                })
                .ok_or("cyclic learning prerequisites")?;
            done.insert(next.id.as_str());
            ordered.push(*next);
        }
        Ok(ordered)
    }

    /// Relative planning order only, independent of observed completion.
    /// Lessons may span days. A missing duration blocks all following day
    /// offsets, including independent lessons, rather than inventing a start.
    /// Prerequisites determine order, not mastery or permission to study.
    pub fn inspect(&self) -> Result<Inspection, String> {
        let sequence = self.sequence()?;
        let mut out = Inspection {
            sequence: sequence.iter().map(|l| l.id.clone()).collect(),
            slots: vec![],
            unscheduled: vec![],
            progress: Progress::default(),
        };
        let (mut day, mut used) = (1u16, 0u16);
        let mut unknown_barrier = false;
        for lesson in sequence {
            let p = &mut out.progress;
            match lesson.observed_status {
                ObservedStatus::Unknown => p.unknown += 1,
                ObservedStatus::NotStarted => p.not_started += 1,
                ObservedStatus::InProgress => p.in_progress += 1,
                ObservedStatus::Completed => p.completed += 1,
            }
            if let Some(n) = lesson.observed_minutes {
                p.known_observed_minutes += u64::from(n);
            } else {
                p.unknown_observed_minutes += 1;
            }
            if let Some(n) = lesson.planned_minutes {
                p.known_planned_minutes += u64::from(n);
            } else {
                p.unknown_planned_minutes += 1;
            }
            let reason = if lesson.planned_minutes.is_none() {
                unknown_barrier = true;
                Some(UnscheduledReason::UnknownDuration)
            } else if unknown_barrier {
                Some(UnscheduledReason::FollowingUnknownDuration)
            } else if self.daily_minutes.is_none() {
                Some(UnscheduledReason::UnknownBudget)
            } else {
                None
            };
            let remaining = lesson.planned_minutes;
            if let Some(reason) = reason {
                out.unscheduled.push(Unscheduled {
                    lesson_id: lesson.id.clone(),
                    remaining_minutes: remaining,
                    reason,
                });
                continue;
            }
            // Both values were checked above. Split over relative days, never
            // exceeding the user budget or horizon; never fabricate zero slots.
            let budget = self.daily_minutes.ok_or("missing daily budget")?;
            let mut minutes = remaining.ok_or("missing lesson duration")?;
            while minutes > 0 && day <= self.horizon_days {
                let allocated = minutes.min(budget - used);
                out.slots.push(Slot {
                    lesson_id: lesson.id.clone(),
                    day,
                    minutes: allocated,
                });
                minutes -= allocated;
                used += allocated;
                if used == budget {
                    day += 1;
                    used = 0;
                }
            }
            if minutes > 0 {
                out.unscheduled.push(Unscheduled {
                    lesson_id: lesson.id.clone(),
                    remaining_minutes: Some(minutes),
                    reason: UnscheduledReason::HorizonExceeded,
                });
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub unknown: usize,
    pub not_started: usize,
    pub in_progress: usize,
    /// Count of explicit user observations, not knowledge or mastery.
    pub completed: usize,
    pub known_planned_minutes: u64,
    pub unknown_planned_minutes: usize,
    pub known_observed_minutes: u64,
    pub unknown_observed_minutes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Slot {
    pub lesson_id: String,
    pub day: u16,
    pub minutes: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnscheduledReason {
    UnknownDuration,
    FollowingUnknownDuration,
    UnknownBudget,
    HorizonExceeded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unscheduled {
    pub lesson_id: String,
    pub remaining_minutes: Option<u16>,
    pub reason: UnscheduledReason,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inspection {
    pub sequence: Vec<String>,
    pub slots: Vec<Slot>,
    pub unscheduled: Vec<Unscheduled>,
    pub progress: Progress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedPlan {
    pub version: u8,
    pub scope: Scope,
    pub id: i64,
    pub revision: u64,
    pub draft: Draft,
    pub digest: String,
}

fn digest(plan: &SavedPlan) -> Result<String, String> {
    Ok(crate::library::digest(
        &serde_json::to_vec(&(
            "personalized-learning-plan",
            plan.version,
            plan.scope,
            plan.id,
            plan.revision,
            &plan.draft,
        ))
        .map_err(|e| e.to_string())?,
    ))
}

impl SavedPlan {
    pub fn inspect(&self, scope: Scope) -> Result<Inspection, String> {
        if !scope_valid(scope)
            || self.scope != scope
            || self.id <= 0
            || self.version != VERSION
            || !(1..=MAX_REVISIONS as u64).contains(&self.revision)
            || self.digest != digest(self)?
        {
            return Err("foreign, changed or unsupported learning plan".into());
        }
        self.draft.inspect()
    }

    /// Same exact snapshot for store persistence and local export. Inspection
    /// is recomputed on reopen; caller-authored schedule/summary is not trusted.
    /// Returns text only; file destination review and writes belong to the
    /// existing shared export boundary, not this plan's save review.
    pub fn export_json(&self, scope: Scope) -> Result<String, String> {
        self.inspect(scope)?;
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if raw.len() > MAX_JSON_BYTES {
            return Err("learning snapshot too large".into());
        }
        Ok(raw)
    }

    /// Inspection only. Digests detect changes, not authenticity or ownership.
    pub fn reopen_json(scope: Scope, raw: &str) -> Result<Self, String> {
        if raw.len() > MAX_JSON_BYTES {
            return Err("learning snapshot too large".into());
        }
        let saved: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        saved.inspect(scope)?;
        Ok(saved)
    }
}

/// Ephemeral, non-serializable and consumed on commit. Never persist a review
/// as reusable approval, or regenerate one silently on save/reopen.
#[derive(Debug)]
pub struct Review {
    scope: Scope,
    id: i64,
    expected: Option<SavedPlan>,
    draft: Draft,
    inspection: Inspection,
    created: Instant,
}

impl Review {
    pub fn scope(&self) -> Scope {
        self.scope
    }
    pub fn id(&self) -> i64 {
        self.id
    }
    pub fn expected(&self) -> Option<&SavedPlan> {
        self.expected.as_ref()
    }
    pub fn draft(&self) -> &Draft {
        &self.draft
    }
    pub fn inspection(&self) -> &Inspection {
        &self.inspection
    }

    /// Caller must check trusted scope/identity and current draft, then append
    /// exactly this result transactionally. All edits, including observations,
    /// need a fresh review; stale saves fail without a merged/partial result.
    pub fn commit(
        self,
        scope: Scope,
        id: i64,
        history: &[SavedPlan],
        current: &Draft,
    ) -> Result<SavedPlan, String> {
        if self.created.elapsed() >= REVIEW_LIFETIME
            || self.scope != scope
            || self.id != id
            || self.draft != *current
            || self.expected.as_ref() != history.last()
            || history.len() >= MAX_REVISIONS
        {
            return Err("expired, foreign, edited or stale learning review".into());
        }
        for (index, previous) in history.iter().enumerate() {
            previous.inspect(scope)?;
            if previous.id != id || previous.revision != index as u64 + 1 {
                return Err("incomplete or mismatched learning history".into());
            }
        }
        let mut saved = SavedPlan {
            version: VERSION,
            scope,
            id,
            revision: history.len() as u64 + 1,
            draft: self.draft,
            digest: String::new(),
        };
        saved.digest = digest(&saved)?;
        saved.export_json(scope)?;
        Ok(saved)
    }
}

pub fn review(
    scope: Scope,
    id: i64,
    expected: Option<&SavedPlan>,
    draft: &Draft,
) -> Result<Review, String> {
    if !scope_valid(scope) || id <= 0 {
        return Err("invalid learning scope or identity".into());
    }
    if let Some(saved) = expected {
        saved.inspect(scope)?;
        if saved.id != id {
            return Err("foreign learning plan identity".into());
        }
    }
    let inspection = draft.inspect()?;
    let raw = serde_json::to_vec(draft).map_err(|e| e.to_string())?;
    if raw.len() > MAX_JSON_BYTES - 1024 {
        return Err("learning draft too large".into());
    }
    Ok(Review {
        scope,
        id,
        expected: expected.cloned(),
        draft: draft.clone(),
        inspection,
        created: Instant::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        Scope {
            bot_id: 0,
            chat_id: 1,
        }
    }

    fn lesson(id: &str, minutes: Option<u16>, prerequisites: &[&str]) -> Lesson {
        Lesson {
            id: id.into(),
            title: format!("Lesson {id}"),
            activity: None,
            prerequisites: prerequisites.iter().map(|s| (*s).into()).collect(),
            planned_minutes: minutes,
            planned_completion_percent: Some(100),
            observed_status: ObservedStatus::Unknown,
            observed_completion_percent: None,
            observed_minutes: None,
        }
    }

    fn draft() -> Draft {
        Draft {
            goal: "Practice supplied vector exercises".into(),
            level: Some("Beginner (self supplied)".into()),
            preferences: vec!["Short practice sessions".into()],
            daily_minutes: Some(25),
            horizon_days: 3,
            lessons: vec![lesson("b", Some(20), &["a"]), lesson("a", Some(40), &[])],
        }
    }

    fn save(d: &Draft) -> SavedPlan {
        review(scope(), 7, None, d)
            .unwrap()
            .commit(scope(), 7, &[], d)
            .unwrap()
    }

    #[test]
    fn prerequisite_sequence_is_lexical_and_independent_of_input_order() {
        let mut d = draft();
        d.lessons.push(lesson("c", Some(1), &[]));
        let original = d.inspect().unwrap();
        assert_eq!(original.sequence, ["a", "b", "c"]);
        d.lessons.reverse();
        assert_eq!(d.inspect().unwrap(), original);
        // Even a completed dependent is sequenced after its prerequisite.
        d.lessons[0].observed_status = ObservedStatus::Completed;
        assert_eq!(d.inspect().unwrap().sequence, original.sequence);
    }

    #[test]
    fn rejects_cycles_missing_self_duplicate_dependencies_and_duplicate_ids() {
        let d = draft();
        let mut bad = d.clone();
        bad.lessons[1].prerequisites = vec!["b".into()];
        assert!(bad.inspect().is_err());
        for prerequisites in [
            vec!["missing".into()],
            vec!["b".into()],
            vec!["a".into(), "a".into()],
        ] {
            let mut bad = d.clone();
            bad.lessons[0].prerequisites = prerequisites;
            assert!(bad.inspect().is_err());
        }
        let mut bad = d.clone();
        bad.lessons[0].id = "a".into();
        assert!(bad.inspect().is_err());
        let mut bad = d.clone();
        bad.lessons[0].id = " a ".into();
        assert!(bad.inspect().is_err());
        let mut bad = d;
        bad.lessons[0].prerequisites[0] = " a ".into();
        assert!(bad.inspect().is_err());
    }

    #[test]
    fn bounded_schedule_splits_without_exceeding_daily_budget_or_horizon() {
        let mut d = draft();
        let result = d.inspect().unwrap();
        assert_eq!(
            result.slots,
            vec![
                Slot {
                    lesson_id: "a".into(),
                    day: 1,
                    minutes: 25
                },
                Slot {
                    lesson_id: "a".into(),
                    day: 2,
                    minutes: 15
                },
                Slot {
                    lesson_id: "b".into(),
                    day: 2,
                    minutes: 10
                },
                Slot {
                    lesson_id: "b".into(),
                    day: 3,
                    minutes: 10
                },
            ]
        );
        assert!(result.unscheduled.is_empty());
        d.horizon_days = 1;
        let result = d.inspect().unwrap();
        assert_eq!(
            result.unscheduled,
            vec![
                Unscheduled {
                    lesson_id: "a".into(),
                    remaining_minutes: Some(15),
                    reason: UnscheduledReason::HorizonExceeded
                },
                Unscheduled {
                    lesson_id: "b".into(),
                    remaining_minutes: Some(20),
                    reason: UnscheduledReason::HorizonExceeded
                },
            ]
        );
        assert_eq!(
            result
                .slots
                .iter()
                .map(|s| u32::from(s.minutes))
                .sum::<u32>(),
            25
        );
        // Exhaustive finite small budget/horizon grid, including exact fits.
        for budget in 1..=30 {
            for horizon in 1..=4 {
                d.daily_minutes = Some(budget);
                d.horizon_days = horizon;
                let r = d.inspect().unwrap();
                for day in 1..=horizon {
                    assert!(
                        r.slots
                            .iter()
                            .filter(|s| s.day == day)
                            .map(|s| s.minutes)
                            .sum::<u16>()
                            <= budget
                    );
                }
                assert!(r.slots.iter().all(|s| s.minutes > 0 && s.day <= horizon));
                let allocated = r.slots.iter().map(|s| u32::from(s.minutes)).sum::<u32>();
                let remaining = r
                    .unscheduled
                    .iter()
                    .map(|s| u32::from(s.remaining_minutes.unwrap()))
                    .sum::<u32>();
                assert_eq!(allocated, 60.min(u32::from(budget) * u32::from(horizon)));
                assert_eq!(allocated + remaining, 60);
            }
        }
    }

    #[test]
    fn unknown_duration_and_budget_remain_explicit_and_block_speculative_days() {
        let mut d = draft();
        d.lessons[1].planned_minutes = None;
        let r = d.inspect().unwrap();
        assert!(r.slots.is_empty());
        assert_eq!(r.unscheduled[0].reason, UnscheduledReason::UnknownDuration);
        assert_eq!(r.unscheduled[0].remaining_minutes, None);
        assert_eq!(
            r.unscheduled[1].reason,
            UnscheduledReason::FollowingUnknownDuration
        );
        assert_eq!(r.progress.known_planned_minutes, 20);
        assert_eq!(r.progress.unknown_planned_minutes, 1);
        // Retain only justified prefix slots when a later duration is unknown.
        d = draft();
        d.lessons[0].planned_minutes = None;
        d.lessons.push(lesson("c", Some(5), &[]));
        let r = d.inspect().unwrap();
        assert_eq!(
            r.slots.iter().map(|s| u32::from(s.minutes)).sum::<u32>(),
            40
        );
        assert!(r.slots.iter().all(|s| s.lesson_id == "a"));
        assert_eq!(
            r.unscheduled[1].reason,
            UnscheduledReason::FollowingUnknownDuration
        );
        d = draft();
        d.daily_minutes = None;
        let r = d.inspect().unwrap();
        assert!(r.slots.is_empty());
        assert!(
            r.unscheduled
                .iter()
                .all(|s| s.reason == UnscheduledReason::UnknownBudget)
        );
        assert_eq!(r.progress.unknown, 2);
    }

    #[test]
    fn planned_observed_and_unknown_are_distinct_no_time_or_percent_infers_completion() {
        let mut d = draft();
        d.lessons[0].observed_minutes = Some(20);
        d.lessons[1].observed_minutes = Some(0);
        let r = d.inspect().unwrap();
        assert_eq!(
            (
                r.progress.completed,
                r.progress.unknown,
                r.progress.known_observed_minutes
            ),
            (0, 2, 20)
        );
        d.lessons[0].observed_status = ObservedStatus::Completed;
        // Completed does not fill in a missing observed percent.
        let reopened =
            SavedPlan::reopen_json(scope(), &save(&d).export_json(scope()).unwrap()).unwrap();
        assert_eq!(reopened.draft.lessons[0].observed_completion_percent, None);
        assert_eq!(reopened.inspect(scope()).unwrap().progress.completed, 1);
        let table = super::super::build_learning_plan_table(&d).unwrap();
        assert_eq!(&table.rows[0][4..], ["100", "Unknown", "Unknown", "0"]);
        assert_eq!(
            &table.rows[1][5..],
            ["Completed (user reported)", "Unknown", "20"]
        );
        let mut cleared = reopened.draft.clone();
        cleared.lessons[0].observed_status = ObservedStatus::Unknown;
        cleared.lessons[0].observed_minutes = None;
        let cleared = review(scope(), 7, Some(&reopened), &cleared)
            .unwrap()
            .commit(scope(), 7, &[reopened], &cleared)
            .unwrap();
        let cleared =
            SavedPlan::reopen_json(scope(), &cleared.export_json(scope()).unwrap()).unwrap();
        assert_eq!(cleared.inspect(scope()).unwrap().progress.completed, 0);
        for (status, valid) in [
            (ObservedStatus::Unknown, vec![None]),
            (ObservedStatus::NotStarted, vec![None, Some(0)]),
            (ObservedStatus::InProgress, vec![None, Some(1), Some(99)]),
            (ObservedStatus::Completed, vec![None, Some(100)]),
        ] {
            for percent in [None, Some(0), Some(1), Some(99), Some(100), Some(101)] {
                d.lessons[0].observed_status = status;
                d.lessons[0].observed_completion_percent = percent;
                assert_eq!(
                    d.inspect().is_ok(),
                    valid.contains(&percent),
                    "{status:?} {percent:?}"
                );
            }
        }
    }

    #[test]
    fn all_user_edits_require_fresh_exact_review_and_reopen_preserves_them() {
        let d = draft();
        let first = save(&d);
        let mut edits = vec![];
        let mut e = d.clone();
        e.goal = "New explicit goal".into();
        edits.push(e);
        let mut e = d.clone();
        e.level = None;
        edits.push(e);
        let mut e = d.clone();
        e.preferences.clear();
        edits.push(e);
        let mut e = d.clone();
        e.daily_minutes = None;
        edits.push(e);
        let mut e = d.clone();
        e.horizon_days = 1;
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].planned_completion_percent = Some(50);
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].observed_status = ObservedStatus::Completed;
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].observed_minutes = Some(0);
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].activity = Some("Supplied practice".into());
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].prerequisites.clear();
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].id = "renamed".into();
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].title = "Edited lesson title".into();
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].planned_minutes = None;
        edits.push(e);
        let mut e = d.clone();
        e.lessons[0].observed_status = ObservedStatus::InProgress;
        e.lessons[0].observed_completion_percent = Some(50);
        edits.push(e);
        for edited in edits {
            assert!(
                review(scope(), 7, Some(&first), &d)
                    .unwrap()
                    .commit(scope(), 7, &[first.clone()], &edited)
                    .is_err()
            );
            let r = review(scope(), 7, Some(&first), &edited).unwrap();
            assert_eq!(r.scope(), scope());
            assert_eq!(r.id(), 7);
            assert_eq!(r.expected(), Some(&first));
            assert_eq!(r.draft(), &edited);
            assert_eq!(r.inspection(), &edited.inspect().unwrap());
            let saved = r.commit(scope(), 7, &[first.clone()], &edited).unwrap();
            assert_eq!(saved.revision, 2);
            let raw = saved.export_json(scope()).unwrap();
            assert_eq!(SavedPlan::reopen_json(scope(), &raw).unwrap(), saved);
            assert_eq!(saved.draft, edited);
        }
    }

    #[test]
    fn foreign_stale_expired_and_incomplete_history_fail_closed() {
        let d = draft();
        let first = save(&d);
        let foreign = Scope {
            bot_id: 1,
            ..scope()
        };
        let foreign_chat = Scope {
            chat_id: 2,
            ..scope()
        };
        for other in [foreign, foreign_chat] {
            assert!(first.inspect(other).is_err());
            assert!(first.export_json(other).is_err());
            assert!(SavedPlan::reopen_json(other, &first.export_json(scope()).unwrap()).is_err());
            assert!(review(other, 7, Some(&first), &d).is_err());
            assert!(
                review(scope(), 7, None, &d)
                    .unwrap()
                    .commit(other, 7, &[], &d)
                    .is_err()
            );
        }
        assert!(review(scope(), 8, Some(&first), &d).is_err());
        assert!(
            review(scope(), 7, None, &d)
                .unwrap()
                .commit(scope(), 8, &[], &d)
                .is_err()
        );
        let second = review(scope(), 7, Some(&first), &d)
            .unwrap()
            .commit(scope(), 7, &[first.clone()], &d)
            .unwrap();
        let history = [first.clone(), second.clone()];
        assert!(
            review(scope(), 7, Some(&first), &d)
                .unwrap()
                .commit(scope(), 7, &history, &d)
                .is_err()
        );
        assert!(
            review(scope(), 7, None, &d)
                .unwrap()
                .commit(scope(), 7, &history, &d)
                .is_err()
        );
        assert!(
            review(scope(), 7, Some(&second), &d)
                .unwrap()
                .commit(scope(), 7, &[second.clone()], &d)
                .is_err()
        );
        let mut expired = review(scope(), 7, Some(&first), &d).unwrap();
        expired.created = Instant::now() - REVIEW_LIFETIME;
        assert!(expired.commit(scope(), 7, &[first], &d).is_err());
        let mut changed = second.clone();
        changed.draft.goal = "Changed outside review".into();
        assert!(changed.inspect(scope()).is_err());
        assert!(review(scope(), 7, Some(&changed), &d).is_err());
        // A contiguous, exact history succeeds; history is never auto-merged.
        let third = review(scope(), 7, Some(&second), &d)
            .unwrap()
            .commit(scope(), 7, &history, &d)
            .unwrap();
        assert_eq!(third.revision, 3);
    }

    #[test]
    fn strict_versioned_snapshot_rejects_tampering_extra_fields_and_oversize() {
        let saved = save(&draft());
        let raw = saved.export_json(scope()).unwrap();
        for (key, value) in [
            ("version", serde_json::json!(2)),
            ("revision", serde_json::json!(0)),
            ("digest", serde_json::json!("wrong")),
            ("grade", serde_json::json!(100)),
        ] {
            let mut json: serde_json::Value = serde_json::from_str(&raw).unwrap();
            json[key] = value;
            assert!(SavedPlan::reopen_json(scope(), &json.to_string()).is_err());
        }
        let mut json: serde_json::Value = serde_json::from_str(&raw).unwrap();
        json["draft"]["lessons"][0]["mastery"] = serde_json::json!(true);
        assert!(SavedPlan::reopen_json(scope(), &json.to_string()).is_err());
        assert!(SavedPlan::reopen_json(scope(), &" ".repeat(MAX_JSON_BYTES + 1)).is_err());
        assert!(SavedPlan::reopen_json(scope(), &raw[..raw.len() - 1]).is_err());
    }

    #[test]
    fn validates_bounds_and_maximum_history_without_truncation() {
        let d = draft();
        for minutes in [0, 721] {
            let mut b = d.clone();
            b.daily_minutes = Some(minutes);
            assert!(b.inspect().is_err());
        }
        for horizon in [0, MAX_DAYS + 1] {
            let mut b = d.clone();
            b.horizon_days = horizon;
            assert!(b.inspect().is_err());
        }
        for minutes in [0, 1441] {
            let mut b = d.clone();
            b.lessons[0].planned_minutes = Some(minutes);
            assert!(b.inspect().is_err());
        }
        let mut b = d.clone();
        b.lessons[0].planned_completion_percent = Some(101);
        assert!(b.inspect().is_err());
        let mut b = d.clone();
        b.lessons[0].observed_minutes = Some(MAX_OBSERVED_MINUTES + 1);
        assert!(b.inspect().is_err());
        let mut b = d.clone();
        b.lessons.clear();
        assert!(b.inspect().is_err());
        let mut b = d.clone();
        b.goal = "\tgoal".into();
        assert!(b.inspect().is_err());
        let mut b = d.clone();
        b.level = Some(String::new());
        assert!(b.inspect().is_err());
        let mut b = d.clone();
        b.preferences = vec!["é".repeat(81)];
        assert!(b.inspect().is_err());
        let mut b = d.clone();
        b.lessons = (0..MAX_LESSONS)
            .map(|i| lesson(&format!("{i:03}"), Some(1440), &[]))
            .collect();
        b.daily_minutes = Some(1);
        b.horizon_days = MAX_DAYS;
        let r = b.inspect().unwrap();
        assert_eq!(r.slots.len(), MAX_DAYS as usize);
        assert_eq!(r.progress.known_planned_minutes, MAX_LESSONS as u64 * 1440);
        b.lessons.push(lesson("overflow", None, &[]));
        assert!(b.inspect().is_err());
        let mut history = vec![];
        for _ in 0..MAX_REVISIONS {
            let next = review(scope(), 7, history.last(), &d)
                .unwrap()
                .commit(scope(), 7, &history, &d)
                .unwrap();
            history.push(next);
        }
        assert!(
            review(scope(), 7, history.last(), &d)
                .unwrap()
                .commit(scope(), 7, &history, &d)
                .is_err()
        );
    }
}
