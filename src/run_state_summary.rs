//! Counts supplied run states. Unknown outcomes are not successful completion.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Awaiting,
    Approved,
    Running,
    Completed,
    Failed,
    Denied,
    Cancelled,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunRecord {
    pub id: i64,
    pub state: RunState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunStateSummary {
    pub total: usize,
    pub awaiting: usize,
    pub approved: usize,
    pub running: usize,
    pub completed: usize,
    pub failed: usize,
    pub denied: usize,
    pub cancelled: usize,
    pub unknown: usize,
}

pub fn summarize_runs(runs: &[RunRecord]) -> Result<RunStateSummary, &'static str> {
    if runs.len() > 200 {
        return Err("more than 200 runs");
    }
    let mut ids = BTreeSet::new();
    let mut counts = RunStateSummary {
        total: runs.len(),
        ..RunStateSummary::default()
    };
    for run in runs {
        if run.id <= 0 || !ids.insert(run.id) {
            return Err("run IDs must be positive and unique");
        }
        match run.state {
            RunState::Awaiting => counts.awaiting += 1,
            RunState::Approved => counts.approved += 1,
            RunState::Running => counts.running += 1,
            RunState::Completed => counts.completed += 1,
            RunState::Failed => counts.failed += 1,
            RunState::Denied => counts.denied += 1,
            RunState::Cancelled => counts.cancelled += 1,
            RunState::Unknown => counts.unknown += 1,
        }
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::{RunState::*, *};

    #[test]
    fn counts_explicit_states_and_keeps_unknown_separate() {
        let data = [
            Awaiting, Approved, Running, Completed, Failed, Denied, Cancelled, Unknown, Unknown,
        ];
        let runs: Vec<_> = data
            .into_iter()
            .enumerate()
            .map(|(i, state)| RunRecord {
                id: i as i64 + 1,
                state,
            })
            .collect();
        assert_eq!(
            summarize_runs(&runs),
            Ok(RunStateSummary {
                total: 9,
                awaiting: 1,
                approved: 1,
                running: 1,
                completed: 1,
                failed: 1,
                denied: 1,
                cancelled: 1,
                unknown: 2,
            })
        );
        assert_eq!(summarize_runs(&[]), Ok(RunStateSummary::default()));
    }

    #[test]
    fn rejects_nonpositive_duplicate_and_oversized_inputs() {
        let run = RunRecord {
            id: 1,
            state: Completed,
        };
        assert!(
            summarize_runs(&[
                run,
                RunRecord {
                    state: Unknown,
                    ..run
                }
            ])
            .is_err()
        );
        assert!(summarize_runs(&[RunRecord { id: 0, ..run }]).is_err());
        assert!(summarize_runs(&[run; 201]).is_err());
        let full: Vec<_> = (1..=200)
            .map(|id| RunRecord { id, state: Unknown })
            .collect();
        assert_eq!(summarize_runs(&full).unwrap().completed, 0);
        assert_eq!(summarize_runs(&full).unwrap().unknown, 200);
    }
}
