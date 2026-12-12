//! Reviewed, project-scoped milestone transitions. Persist the result with a
//! snapshot check; feed progress_input into the existing milestone summary.

use crate::milestone_progress::Milestone;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MilestoneKey {
    pub id: i64,
    pub project_id: i64,
    pub owner_agent: i64,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilestoneRecord {
    pub key: MilestoneKey,
    pub title: String,
    pub due: Option<i64>,
    pub completed_at: Option<i64>,
    pub changed_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MilestoneAction {
    Complete,
    Reopen,
}

pub fn validate_milestone(record: &MilestoneRecord) -> Result<(), &'static str> {
    let k = record.key;
    if k.id <= 0 || k.project_id <= 0 || k.owner_agent < 0 || k.revision <= 0 {
        return Err("invalid milestone key");
    }
    if record.title.len() > 120
        || record.title.trim().is_empty()
        || record.title.chars().any(char::is_control)
    {
        return Err("invalid milestone title");
    }
    if record.changed_at < 0
        || record
            .completed_at
            .is_some_and(|at| at < 0 || at > record.changed_at)
    {
        return Err("invalid milestone timestamp");
    }
    Ok(())
}

pub fn transition_milestone(
    current: &MilestoneRecord,
    expected: MilestoneKey,
    action: MilestoneAction,
    recorded_at: i64,
) -> Result<MilestoneRecord, &'static str> {
    validate_milestone(current)?;
    if current.key != expected || recorded_at < current.changed_at {
        return Err("stale milestone identity or timestamp");
    }
    let completed_at = match (current.completed_at, action) {
        (None, MilestoneAction::Complete) => Some(recorded_at),
        (Some(_), MilestoneAction::Reopen) => None,
        _ => return Err("invalid milestone transition"),
    };
    let revision = current
        .key
        .revision
        .checked_add(1)
        .ok_or("milestone revision overflow")?;
    Ok(MilestoneRecord {
        key: MilestoneKey {
            revision,
            ..current.key
        },
        changed_at: recorded_at,
        completed_at,
        ..current.clone()
    })
}

pub fn progress_input(record: &MilestoneRecord) -> Result<Milestone, &'static str> {
    validate_milestone(record)?;
    Ok(Milestone {
        id: record.key.id,
        complete: record.completed_at.is_some(),
        due: record.due,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::milestone_progress::summarize_milestones;
    fn record() -> MilestoneRecord {
        MilestoneRecord {
            key: MilestoneKey {
                id: 1,
                project_id: 3,
                owner_agent: 0,
                revision: 1,
            },
            title: "Submit draft".into(),
            due: Some(15),
            completed_at: None,
            changed_at: 10,
        }
    }

    #[test]
    fn complete_then_reopen_preserves_identity_and_feeds_summary() {
        let m = record();
        let done = transition_milestone(&m, m.key, MilestoneAction::Complete, 20).unwrap();
        assert_eq!(done.completed_at, Some(20));
        assert_eq!(
            summarize_milestones(20, &[progress_input(&done).unwrap()])
                .unwrap()
                .complete,
            1
        );
        let opened = transition_milestone(&done, done.key, MilestoneAction::Reopen, 20).unwrap();
        assert_eq!(
            opened.key,
            MilestoneKey {
                revision: 3,
                ..m.key
            }
        );
        assert_eq!(
            summarize_milestones(20, &[progress_input(&opened).unwrap()])
                .unwrap()
                .overdue_ids,
            [1]
        );
    }

    #[test]
    fn rejects_wrong_scope_stale_and_invalid_transitions() {
        let mut m = record();
        for key in [
            MilestoneKey {
                project_id: 2,
                ..m.key
            },
            MilestoneKey {
                owner_agent: 1,
                ..m.key
            },
            MilestoneKey { id: 2, ..m.key },
            MilestoneKey {
                revision: 2,
                ..m.key
            },
        ] {
            assert!(transition_milestone(&m, key, MilestoneAction::Complete, 20).is_err());
        }
        assert!(transition_milestone(&m, m.key, MilestoneAction::Complete, 9).is_err());
        assert!(transition_milestone(&m, m.key, MilestoneAction::Reopen, 20).is_err());
        m.key.revision = i64::MAX;
        assert!(transition_milestone(&m, m.key, MilestoneAction::Complete, 20).is_err());
        m.title.clear();
        assert!(progress_input(&m).is_err());
    }
}
