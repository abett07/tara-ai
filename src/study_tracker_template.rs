//! Produce a native study-session draft; only reviewed lesson state and scores
//! should enter the separate study_progress helper.

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use crate::study_progress::MAX_LESSONS;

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
