//! Legacy native study-session drafts and the editable SR-216 plan contract.
//! Recorded minutes never imply completion, scores or mastery.

// Keep the owned increment reachable without changing the shared module list.
#[path = "learning_plan_personalized.rs"]
pub mod learning_plan_personalized;

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use crate::study_progress::MAX_LESSONS;

/// Native projection of explicit lesson planning and observations. The complete
/// draft (goal, level, preferences, activity and horizon) must also be shown in
/// the lead's review UI; this table alone is not the full save review.
/// Artifact table size limits apply independently of the JSON plan contract.
pub fn build_learning_plan_table(
    draft: &learning_plan_personalized::Draft,
) -> Result<ArtifactTable, String> {
    use learning_plan_personalized::ObservedStatus;
    let unknown = |value: Option<u32>| {
        value
            .map(|n| n.to_string())
            .unwrap_or_else(|| "Unknown".into())
    };
    let rows = draft
        .sequence()?
        .into_iter()
        .map(|lesson| {
            vec![
                lesson.id.clone(),
                lesson.title.clone(),
                if lesson.prerequisites.is_empty() {
                    "None supplied".into()
                } else {
                    lesson.prerequisites.join(", ")
                },
                unknown(lesson.planned_minutes.map(u32::from)),
                unknown(lesson.planned_completion_percent.map(u32::from)),
                match lesson.observed_status {
                    ObservedStatus::Unknown => "Unknown",
                    ObservedStatus::NotStarted => "Not started",
                    ObservedStatus::InProgress => "In progress",
                    ObservedStatus::Completed => "Completed (user reported)",
                }
                .into(),
                unknown(lesson.observed_completion_percent.map(u32::from)),
                unknown(lesson.observed_minutes),
            ]
        })
        .collect();
    ArtifactTable::new(
        [
            "Lesson ID",
            "Title",
            "Prerequisites",
            "Planned minutes",
            "Planned completion %",
            "Observed status",
            "Observed completion %",
            "Observed minutes",
        ]
        .map(String::from)
        .to_vec(),
        rows,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StudySession<'a> {
    pub subject: &'a str,
    pub topic: &'a str,
    pub session_goal: &'a str,
    pub planned_minutes: Option<i64>,
    pub recorded_minutes: Option<i64>,
}

pub fn build_study_table(sessions: &[StudySession<'_>]) -> Result<ArtifactTable, String> {
    if sessions.len() > MAX_ROWS.min(MAX_LESSONS) {
        return Err("too many study sessions".into());
    }
    let valid =
        |s: &str, n| s.len() <= n && !s.trim().is_empty() && !s.chars().any(char::is_control);
    let mut rows = Vec::with_capacity(sessions.len());
    for s in sessions {
        if !valid(s.subject, 64)
            || !valid(s.topic, 80)
            || !valid(s.session_goal, 128)
            || [s.planned_minutes, s.recorded_minutes]
                .into_iter()
                .flatten()
                .any(|n| n < 0)
        {
            return Err("invalid study label or negative minutes".into());
        }
        rows.push(vec![
            s.subject.into(),
            s.topic.into(),
            s.session_goal.into(),
            s.planned_minutes.map(|n| n.to_string()).unwrap_or_default(),
            s.recorded_minutes
                .map(|n| n.to_string())
                .unwrap_or_default(),
        ]);
    }
    ArtifactTable::new(
        [
            "Subject",
            "Topic",
            "Session goal",
            "Planned minutes",
            "Recorded minutes",
        ]
        .map(String::from)
        .to_vec(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const SESSION: StudySession<'_> = StudySession {
        subject: "Math",
        topic: "Vectors",
        session_goal: "Practice projection",
        planned_minutes: Some(25),
        recorded_minutes: None,
    };

    #[test]
    fn preserves_explicit_times_without_claiming_completion_or_scores() {
        let other = StudySession {
            planned_minutes: None,
            recorded_minutes: Some(0),
            ..SESSION
        };
        let table = build_study_table(&[SESSION, other]).unwrap();
        assert_eq!(
            table.rows[0],
            ["Math", "Vectors", "Practice projection", "25", ""]
        );
        assert_eq!(&table.rows[1][3..], ["", "0"]);
        assert_eq!(table.columns.len(), 5);
        assert!(table.validate().is_ok());
    }

    #[test]
    fn rejects_bad_labels_negative_times_and_oversized_inputs() {
        assert!(
            build_study_table(&[StudySession {
                subject: "\tMath",
                ..SESSION
            }])
            .is_err()
        );
        assert!(
            build_study_table(&[StudySession {
                session_goal: &"é".repeat(65),
                ..SESSION
            }])
            .is_err()
        );
        assert!(
            build_study_table(&[StudySession {
                recorded_minutes: Some(-1),
                ..SESSION
            }])
            .is_err()
        );
        assert!(build_study_table(&[SESSION; 201]).is_err());
    }
}
