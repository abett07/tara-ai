//! Counts tasks by their supplied agent assignment; no assignment or dispatch logic.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponsibilityState {
    Pending,
    Active,
    Done,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskResponsibility {
    pub task_id: i64,
    pub agent_id: i64,
    pub state: ResponsibilityState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentSummary {
    pub agent_id: i64,
    pub assigned: usize,
    /// All tasks not done, including blocked tasks.
    pub open: usize,
    pub done: usize,
    /// A subset of open tasks.
    pub blocked: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponsibilityError {
    TooManyTasks,
    InvalidAgent { index: usize },
    DuplicateTask { task_id: i64 },
}

/// Returns ascending agent IDs. Task IDs are opaque and must be unique globally.
pub fn summarize_responsibilities(
    tasks: &[TaskResponsibility],
) -> Result<Vec<AgentSummary>, ResponsibilityError> {
    if tasks.len() > 200 {
        return Err(ResponsibilityError::TooManyTasks);
    }
    let mut seen = BTreeSet::new();
    let mut grouped = BTreeMap::new();
    for (index, task) in tasks.iter().enumerate() {
        if task.agent_id < 0 {
            return Err(ResponsibilityError::InvalidAgent { index });
        }
        if !seen.insert(task.task_id) {
            return Err(ResponsibilityError::DuplicateTask {
                task_id: task.task_id,
            });
        }

        let tally = grouped
            .entry(task.agent_id)
            .or_insert_with(|| AgentSummary {
                agent_id: task.agent_id,
                ..AgentSummary::default()
            });
        tally.assigned += 1;
        match task.state {
            ResponsibilityState::Done => tally.done += 1,
            ResponsibilityState::Pending | ResponsibilityState::Active => tally.open += 1,
            ResponsibilityState::Blocked => {
                tally.open += 1;
                tally.blocked += 1;
            }
        }
    }
    Ok(grouped.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::{ResponsibilityState::*, *};

    fn task(task_id: i64, agent_id: i64, state: ResponsibilityState) -> TaskResponsibility {
        TaskResponsibility {
            task_id,
            agent_id,
            state,
        }
    }

    #[test]
    fn groups_in_agent_order_without_losing_blocked_work() {
        let tasks = [
            task(4, 8, Done),
            task(2, 0, Active),
            task(7, 8, Blocked),
            task(3, 0, Pending),
        ];
        assert_eq!(
            summarize_responsibilities(&tasks),
            Ok(vec![
                AgentSummary {
                    agent_id: 0,
                    assigned: 2,
                    open: 2,
                    done: 0,
                    blocked: 0
                },
                AgentSummary {
                    agent_id: 8,
                    assigned: 2,
                    open: 1,
                    done: 1,
                    blocked: 1
                },
            ])
        );
    }

    #[test]
    fn rejects_negative_agents_and_duplicate_ids_across_agents() {
        assert_eq!(
            summarize_responsibilities(&[task(1, 0, Done), task(1, 2, Active)]),
            Err(ResponsibilityError::DuplicateTask { task_id: 1 })
        );
        assert_eq!(
            summarize_responsibilities(&[task(1, 0, Done), task(2, -1, Done)]),
            Err(ResponsibilityError::InvalidAgent { index: 1 })
        );
    }

    #[test]
    fn bounds_batch_and_has_no_group_for_empty_input() {
        assert_eq!(summarize_responsibilities(&[]), Ok(vec![]));
        let mut data: Vec<_> = (0..200).map(|id| task(id, 0, Done)).collect();
        assert_eq!(summarize_responsibilities(&data).unwrap()[0].done, 200);
        data.push(task(200, 1, Done));
        assert_eq!(
            summarize_responsibilities(&data),
            Err(ResponsibilityError::TooManyTasks)
        );
    }
}
