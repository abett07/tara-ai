//! Convert supplied session plans and optional observations to a native table.
//! The date is a display label; no sensor access or fitness analytics occur here.

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use crate::fitness_summary::MAX_WORKOUTS;

// Kept under the existing module so integration does not require a shared lib.rs edit.
#[path = "fitness_goal_plan.rs"]
pub mod goal_plan;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FitnessSession<'a> {
    pub exercise: &'a str,
    pub session: &'a str,
    pub planned_date: &'a str,
    pub recorded_seconds: Option<i64>,
    pub recorded_repetitions: Option<i64>,
}

pub fn build_fitness_table(sessions: &[FitnessSession<'_>]) -> Result<ArtifactTable, String> {
    if sessions.len() > MAX_ROWS.min(MAX_WORKOUTS) {
        return Err("too many sessions".into());
    }
    let valid =
        |s: &str, n| s.len() <= n && !s.trim().is_empty() && !s.chars().any(char::is_control);
    let mut rows = Vec::with_capacity(sessions.len());
    for session in sessions {
        if !valid(session.exercise, 120)
            || !valid(session.session, 80)
            || !valid(session.planned_date, 32)
            || [session.recorded_seconds, session.recorded_repetitions]
                .into_iter()
                .flatten()
                .any(|n| n < 0)
        {
            return Err("invalid session label or negative recorded amount".into());
        }
        rows.push(vec![
            session.exercise.into(),
            session.session.into(),
            session.planned_date.into(),
            session
                .recorded_seconds
                .map(|n| n.to_string())
                .unwrap_or_default(),
            session
                .recorded_repetitions
                .map(|n| n.to_string())
                .unwrap_or_default(),
        ]);
    }
    ArtifactTable::new(
        [
            "Exercise",
            "Session",
            "Planned date",
            "Recorded seconds",
            "Recorded repetitions",
        ]
        .map(String::from)
        .to_vec(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const SESSION: FitnessSession<'_> = FitnessSession {
        exercise: "Marche",
        session: "Plan A",
        planned_date: "2026-12-13",
        recorded_seconds: Some(0),
        recorded_repetitions: None,
    };

    #[test]
    fn preserves_optional_observations_and_returns_an_editable_table() {
        let table = build_fitness_table(&[
            SESSION,
            FitnessSession {
                recorded_seconds: None,
                recorded_repetitions: Some(7),
                ..SESSION
            },
        ])
        .unwrap();
        assert_eq!(table.rows[0], ["Marche", "Plan A", "2026-12-13", "0", ""]);
        assert_eq!(&table.rows[1][3..], ["", "7"]);
        assert!(table.validate().is_ok());
    }

    #[test]
    fn rejects_bad_labels_negative_observations_and_excess_sessions() {
        for session in [
            FitnessSession {
                exercise: "",
                ..SESSION
            },
            FitnessSession {
                session: "\nA",
                ..SESSION
            },
            FitnessSession {
                planned_date: &"é".repeat(17),
                ..SESSION
            },
            FitnessSession {
                recorded_repetitions: Some(-1),
                ..SESSION
            },
        ] {
            assert!(build_fitness_table(&[session]).is_err());
        }
        assert!(build_fitness_table(&[SESSION; 201]).is_err());
    }
}
