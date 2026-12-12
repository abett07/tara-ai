//! Summarizes supplied tracker states without inferring or recording completion.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerState {
    Todo,
    InProgress,
    Done,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackerEntry {
    pub id: i64,
    pub state: TrackerState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackerSummary {
    pub total: usize,
    pub todo: usize,
    pub in_progress: usize,
    pub done: usize,
    pub blocked: usize,
    pub done_percent: Option<u8>,
}

/// Rounds to nearest integer percent, with halves rounding up.
pub fn summarize_tracker(entries: &[TrackerEntry]) -> Result<TrackerSummary, &'static str> {
    if entries.len() > 200 {
        return Err("more than 200 entries");
    }
    let mut ids = BTreeSet::new();
    let mut result = TrackerSummary {
        total: entries.len(),
        ..TrackerSummary::default()
    };
    for entry in entries {
        if entry.id <= 0 || !ids.insert(entry.id) {
            return Err("entry IDs must be positive and unique");
        }
        match entry.state {
            TrackerState::Todo => result.todo += 1,
            TrackerState::InProgress => result.in_progress += 1,
            TrackerState::Done => result.done += 1,
            TrackerState::Blocked => result.blocked += 1,
        }
    }
    // There are at most 200 entries and the rounded result is at most 100.
    result.done_percent =
        (result.total != 0).then(|| ((result.done * 100 + result.total / 2) / result.total) as u8);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{TrackerState::*, *};
    fn entries(states: &[TrackerState]) -> Vec<TrackerEntry> {
        states
            .iter()
            .enumerate()
            .map(|(i, &state)| TrackerEntry {
                id: i as i64 + 1,
                state,
            })
            .collect()
    }

    #[test]
    fn counts_explicit_states_and_rounds_progress() {
        let s = summarize_tracker(&entries(&[
            Done, Blocked, InProgress, Todo, Todo, Todo, Todo, Todo,
        ]))
        .unwrap();
        assert_eq!(
            s,
            TrackerSummary {
                total: 8,
                todo: 5,
                in_progress: 1,
                done: 1,
                blocked: 1,
                done_percent: Some(13)
            }
        );
        assert_eq!(
            summarize_tracker(&entries(&[Blocked]))
                .unwrap()
                .done_percent,
            Some(0)
        );
        assert_eq!(summarize_tracker(&[]), Ok(TrackerSummary::default()));
    }

    #[test]
    fn rejects_duplicate_and_nonpositive_ids_and_bounds_count() {
        let entry = TrackerEntry { id: 1, state: Done };
        assert!(
            summarize_tracker(&[
                entry,
                TrackerEntry {
                    state: Blocked,
                    ..entry
                }
            ])
            .is_err()
        );
        assert!(summarize_tracker(&[TrackerEntry { id: 0, ..entry }]).is_err());
        assert!(summarize_tracker(&entries(&[Done; 201])).is_err());
        assert_eq!(
            summarize_tracker(&entries(&[Done; 200]))
                .unwrap()
                .done_percent,
            Some(100)
        );
    }
}
