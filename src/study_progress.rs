//! Study progress from explicit lesson records (SR-152).
//! Mean score covers supplied scores only; missing scores stay missing.

use std::collections::HashSet;

pub const MAX_LESSONS: usize = 200;
pub const MAX_ID_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LessonStatus {
    Completed,
    NotStarted,
    InProgress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lesson {
    pub id: String,
    pub status: LessonStatus,
    /// Reviewed score, 0..=100, when one exists.
    pub score: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudySummary {
    pub total: usize,
    pub completed: usize,
    pub in_progress: usize,
    pub not_started: usize,
    /// `None` when there are no lessons.
    pub completion_percent: Option<f64>,
    pub scored: usize,
    pub missing_scores: usize,
    /// `None` when no score was supplied.
    pub mean_score: Option<f64>,
}

pub fn summarize(lessons: &[Lesson]) -> Result<StudySummary, String> {
    if lessons.len() > MAX_LESSONS {
        return Err(format!(
            "{} lessons, maximum is {MAX_LESSONS}",
            lessons.len()
        ));
    }
    let mut ids = HashSet::new();
    let (mut completed, mut in_progress, mut not_started) = (0usize, 0usize, 0usize);
    let mut score_sum = 0i64;
    let mut scored = 0usize;
    for lesson in lessons {
        let id = lesson.id.trim();
        if id.is_empty() || id.len() > MAX_ID_BYTES || id.chars().any(char::is_control) {
            return Err("lesson id must be a short non-empty label".to_string());
        }
        if !ids.insert(id.to_string()) {
            return Err(format!("duplicate lesson id {id:?}"));
        }
        match lesson.status {
            LessonStatus::Completed => completed += 1,
            LessonStatus::InProgress => in_progress += 1,
            LessonStatus::NotStarted => not_started += 1,
        }
        if let Some(score) = lesson.score {
            if !(0..=100).contains(&score) {
                return Err("scores must be between 0 and 100".to_string());
            }
            score_sum += score;
            scored += 1;
        }
    }
    let total = lessons.len();
    Ok(StudySummary {
        total,
        completed,
        in_progress,
        not_started,
        completion_percent: (total > 0).then_some(completed as f64 * 100.0 / total as f64),
        scored,
        missing_scores: total - scored,
        mean_score: (scored > 0).then_some(score_sum as f64 / scored as f64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson(id: &str, status: LessonStatus, score: Option<i64>) -> Lesson {
        Lesson {
            id: id.to_string(),
            status,
            score,
        }
    }

    #[test]
    fn completion_and_mean_of_supplied_scores_only() {
        let s = summarize(&[
            lesson("a", LessonStatus::Completed, Some(80)),
            lesson("b", LessonStatus::Completed, None),
            lesson("c", LessonStatus::InProgress, Some(100)),
            lesson("d", LessonStatus::NotStarted, None),
        ])
        .unwrap();
        assert_eq!(
            (s.total, s.completed, s.in_progress, s.not_started),
            (4, 2, 1, 1)
        );
        assert_eq!(s.completion_percent, Some(50.0));
        assert_eq!((s.scored, s.missing_scores), (2, 2));
        assert_eq!(s.mean_score, Some(90.0));
    }

    #[test]
    fn empty_input_has_no_percent_or_mean() {
        let s = summarize(&[]).unwrap();
        assert_eq!((s.completion_percent, s.mean_score), (None, None));
    }

    #[test]
    fn rejects_duplicates_bad_ids_and_scores() {
        assert!(
            summarize(&[
                lesson("a", LessonStatus::Completed, None),
                lesson(" a ", LessonStatus::NotStarted, None),
            ])
            .is_err()
        );
        assert!(summarize(&[lesson("", LessonStatus::Completed, None)]).is_err());
        assert!(summarize(&[lesson("a", LessonStatus::Completed, Some(101))]).is_err());
        assert!(summarize(&[lesson("a", LessonStatus::Completed, Some(-1))]).is_err());
    }
}
