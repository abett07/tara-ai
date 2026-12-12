//! Convert already-scoped persisted project events to the activity list model.
//! Caller supplies recorded status keys; this does not reconstruct state from action text.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivitySource {
    Project(i64),
    Milestone { project_id: i64, milestone_id: i64 },
    Commitment(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityAction {
    Created,
    Edited,
    Paused,
    Resumed,
    Completed,
    Reopened,
    Resolved,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordedEvent<'a> {
    pub sequence: i64,
    pub source: ActivitySource,
    pub action: ActivityAction,
    pub recorded_at: i64,
    pub status_key: &'a str,
    pub label: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityRow<'a> {
    pub sequence: i64,
    pub source: ActivitySource,
    pub action: ActivityAction,
    pub recorded_at: i64,
    pub status: &'static str,
    pub label: &'a str,
}

pub fn build_activity_rows<'a>(
    events: &[RecordedEvent<'a>],
) -> Result<Vec<ActivityRow<'a>>, &'static str> {
    if events.len() > 100 {
        return Err("more than 100 activity events");
    }
    let mut rows = BTreeMap::new();
    for event in events {
        use ActivitySource::*;
        let valid_id = match event.source {
            Project(id) | Commitment(id) => id > 0,
            Milestone {
                project_id,
                milestone_id,
            } => project_id > 0 && milestone_id > 0,
        };
        if !valid_id
            || event.sequence <= 0
            || event.recorded_at < 0
            || event.label.len() > 160
            || event.label.trim().is_empty()
            || event.label.chars().any(char::is_control)
        {
            return Err("invalid activity event");
        }
        let status = match (event.source, event.status_key) {
            (Project(_), "active") => "Active",
            (Project(_), "paused") => "Paused",
            (Project(_) | Milestone { .. }, "completed") => "Completed",
            (Milestone { .. } | Commitment(_), "open") => "Open",
            (Commitment(_), "resolved") => "Resolved",
            (Commitment(_), "cancelled") => "Cancelled",
            _ => return Err("unknown or incompatible recorded status"),
        };
        let row = ActivityRow {
            sequence: event.sequence,
            source: event.source,
            action: event.action,
            recorded_at: event.recorded_at,
            status,
            label: event.label,
        };
        if rows.insert(event.sequence, row).is_some() {
            return Err("duplicate activity sequence");
        }
    }
    Ok(rows.into_values().rev().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const EVENT: RecordedEvent<'static> = RecordedEvent {
        sequence: 1,
        source: ActivitySource::Project(2),
        action: ActivityAction::Paused,
        recorded_at: 12,
        status_key: "paused",
        label: "Test project",
    };

    #[test]
    fn preserves_provenance_and_sorts_by_sequence_not_timestamp() {
        let milestone = RecordedEvent {
            sequence: 2,
            source: ActivitySource::Milestone {
                project_id: 2,
                milestone_id: 8,
            },
            action: ActivityAction::Completed,
            recorded_at: 10,
            status_key: "completed",
            label: "Sample milestone",
        };
        let out = build_activity_rows(&[EVENT, milestone]).unwrap();
        assert_eq!(
            (
                out[0].source,
                out[0].action,
                out[0].status,
                out[0].recorded_at
            ),
            (milestone.source, ActivityAction::Completed, "Completed", 10)
        );
        assert_eq!(out[1].sequence, 1);
    }

    #[test]
    fn rejects_duplicate_ids_malformed_labels_and_unknown_states() {
        assert!(build_activity_rows(&[EVENT, EVENT]).is_err());
        assert!(build_activity_rows(&[EVENT; 101]).is_err());
        for status_key in ["unknown", "resolved", "Paused"] {
            assert!(
                build_activity_rows(&[RecordedEvent {
                    status_key,
                    ..EVENT
                }])
                .is_err()
            );
        }
        assert!(
            build_activity_rows(&[RecordedEvent {
                source: ActivitySource::Commitment(0),
                ..EVENT
            }])
            .is_err()
        );
        assert!(
            build_activity_rows(&[RecordedEvent {
                label: "\tBad",
                ..EVENT
            }])
            .is_err()
        );
    }
}
