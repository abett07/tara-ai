//! Classifies a caller-supplied deadline without consulting a clock.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadlineAttention {
    Completed,
    Overdue,
    DueNow,
    DueWithin24h,
    Later,
    Unscheduled,
}

/// All times are seconds on the same timeline. The 24-hour boundary is inclusive.
pub fn classify_deadline(now: i64, due: Option<i64>, completed: bool) -> DeadlineAttention {
    use DeadlineAttention::*;
    if completed {
        return Completed;
    }
    let Some(due) = due else {
        return Unscheduled;
    };
    match due.saturating_sub(now) {
        i64::MIN..=-1 => Overdue,
        0 => DueNow,
        1..=86_400 => DueWithin24h,
        _ => Later,
    }
}

#[cfg(test)]
mod tests {
    use super::{DeadlineAttention::*, *};

    #[test]
    fn classifies_deadline_boundaries() {
        assert_eq!(classify_deadline(100, Some(99), false), Overdue);
        assert_eq!(classify_deadline(100, Some(100), false), DueNow);
        assert_eq!(classify_deadline(100, Some(101), false), DueWithin24h);
        assert_eq!(classify_deadline(100, Some(86_500), false), DueWithin24h);
        assert_eq!(classify_deadline(100, Some(86_501), false), Later);
    }

    #[test]
    fn distinguishes_completion_and_missing_deadlines() {
        assert_eq!(classify_deadline(100, None, false), Unscheduled);
        assert_eq!(classify_deadline(100, None, true), Completed);
        assert_eq!(classify_deadline(100, Some(0), true), Completed);
    }

    #[test]
    fn handles_extreme_timestamps_without_wrapping() {
        assert_eq!(classify_deadline(i64::MIN, Some(i64::MAX), false), Later);
        assert_eq!(classify_deadline(i64::MAX, Some(i64::MIN), false), Overdue);
    }
}
