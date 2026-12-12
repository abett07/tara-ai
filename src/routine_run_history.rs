//! Read-only chronological projection of supplied routine events.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Scheduled,
    Approved { approval_id: i64 },
    Completed { evidence_id: i64 },
    OutcomeUnknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub owner_agent: i64,
    pub routine_id: i64,
    pub sequence: i64,
    pub occurrence_at: i64,
    pub recorded_at: i64,
    pub kind: EventKind,
}

pub fn run_history(owner: i64, routine: i64, events: &[Event]) -> Result<Vec<Event>, &'static str> {
    if owner < 0 || routine <= 0 || events.len() > 128 {
        return Err("invalid history scope or size");
    }
    let mut sequences = BTreeSet::new();
    let valid_time = |t| (0..=253_402_300_799).contains(&t);
    for e in events {
        if e.owner_agent != owner
            || e.routine_id != routine
            || e.sequence <= 0
            || !sequences.insert(e.sequence)
            || !valid_time(e.occurrence_at)
            || !valid_time(e.recorded_at)
        {
            return Err("invalid, duplicate, or cross-scope event");
        }
        match e.kind {
            EventKind::Approved { approval_id }
            | EventKind::Completed {
                evidence_id: approval_id,
            } if approval_id <= 0 => return Err("approved/completed event lacks evidence"),
            _ => {}
        }
    }
    let mut rows = events.to_vec();
    rows.sort_unstable_by_key(|e| (e.recorded_at, e.sequence));
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    const E: Event = Event {
        owner_agent: 0,
        routine_id: 1,
        sequence: 1,
        occurrence_at: 9,
        recorded_at: 8,
        kind: EventKind::Scheduled,
    };
    #[test]
    fn sorts_chronologically_with_stable_ties_and_keeps_unknown() {
        let unknown = Event {
            sequence: 3,
            recorded_at: 9,
            kind: EventKind::OutcomeUnknown,
            ..E
        };
        let approved = Event {
            sequence: 2,
            kind: EventKind::Approved { approval_id: 1 },
            ..E
        };
        assert_eq!(
            run_history(0, 1, &[unknown, approved, E]),
            Ok(vec![E, approved, unknown])
        );
        assert_eq!(run_history(0, 1, &[]), Ok(vec![]));
    }
    #[test]
    fn rejects_wrong_scope_duplicate_and_unproven_completion() {
        let bad = Event {
            kind: EventKind::Completed { evidence_id: 0 },
            ..E
        };
        assert!(run_history(0, 1, &[bad]).is_err());
        assert!(run_history(0, 1, &[E, E]).is_err());
        assert!(run_history(1, 1, &[E]).is_err());
    }
}
