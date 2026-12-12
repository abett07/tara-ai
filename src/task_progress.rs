//! Summarizes explicit task state, without inferring completion.

const MAX_TASKS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    Active,
    Done,
    Blocked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub pending: usize,
    pub active: usize,
    pub done: usize,
    pub blocked: usize,
    pub completion_percent: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooManyTasks;

/// Counts all supplied states. Percent is rounded to nearest, with half rounding up.
pub fn summarize_progress(tasks: &[TaskState]) -> Result<Progress, TooManyTasks> {
    if tasks.len() > MAX_TASKS {
        return Err(TooManyTasks);
    }

    let mut result = Progress::default();
    for task in tasks {
        match task {
            TaskState::Pending => result.pending += 1,
            TaskState::Active => result.active += 1,
            TaskState::Done => result.done += 1,
            TaskState::Blocked => result.blocked += 1,
        }
    }

    let total = tasks.len();
    if total != 0 {
        // At most 200 tasks; the intermediate fits and the result is at most 100.
        result.completion_percent = Some(((result.done * 100 + total / 2) / total) as u8);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{TaskState::*, *};

    #[test]
    fn counts_every_state_without_equating_blocked_with_done() {
        assert_eq!(
            summarize_progress(&[Active, Done, Blocked, Pending, Blocked]),
            Ok(Progress {
                pending: 1,
                active: 1,
                done: 1,
                blocked: 2,
                completion_percent: Some(20),
            })
        );
        assert_eq!(
            summarize_progress(&[Blocked]).unwrap().completion_percent,
            Some(0)
        );
    }

    #[test]
    fn rounds_percent_and_distinguishes_empty() {
        assert_eq!(summarize_progress(&[]), Ok(Progress::default()));
        assert_eq!(
            summarize_progress(&[Done, Pending, Active])
                .unwrap()
                .completion_percent,
            Some(33)
        );
        let mut tasks = [Pending; 8];
        tasks[0] = Done;
        assert_eq!(
            summarize_progress(&tasks).unwrap().completion_percent,
            Some(13)
        );
    }

    #[test]
    fn enforces_batch_limit() {
        assert_eq!(
            summarize_progress(&[Done; 200]).unwrap().completion_percent,
            Some(100)
        );
        assert_eq!(summarize_progress(&[Done; 201]), Err(TooManyTasks));
    }
}
