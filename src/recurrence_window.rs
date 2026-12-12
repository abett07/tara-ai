//! Coalesces a strictly ordered, bounded preview window. It never advances a
//! watermark or creates an execution. Missed means older due occurrences in the slice.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecurrenceWindow {
    pub latest_due: Option<i64>,
    pub next_future: Option<i64>,
    pub missed_count: usize,
}

/// Supplied occurrences must be later than the already-accounted watermark.
pub fn summarize_window(
    now: i64,
    accounted_through: Option<i64>,
    max_count: usize,
    occurrences: &[i64],
) -> Result<RecurrenceWindow, &'static str> {
    if now < 0
        || !(1..=200).contains(&max_count)
        || occurrences.len() > max_count
        || accounted_through.is_some_and(|t| t < 0 || t > now)
    {
        return Err("invalid time window or count");
    }
    if occurrences
        .first()
        .is_some_and(|&t| t < 0 || accounted_through.is_some_and(|last| t <= last))
        || occurrences.windows(2).any(|p| p[0] >= p[1])
    {
        return Err("stale, duplicate, or unordered occurrence");
    }
    let due = occurrences.partition_point(|&t| t <= now);
    Ok(RecurrenceWindow {
        latest_due: due.checked_sub(1).map(|i| occurrences[i]),
        next_future: occurrences.get(due).copied(),
        missed_count: due.saturating_sub(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesces_only_the_supplied_due_values_and_preserves_the_next_one() {
        assert_eq!(
            summarize_window(10, Some(2), 9, &[3, 7, 10, 11]),
            Ok(RecurrenceWindow {
                latest_due: Some(10),
                next_future: Some(11),
                missed_count: 2
            })
        );
        assert_eq!(
            summarize_window(10, None, 9, &[11, 12]).unwrap().latest_due,
            None
        );
        assert_eq!(
            summarize_window(10, None, 9, &[]).unwrap().next_future,
            None
        );
    }
    #[test]
    fn rejects_stale_or_malformed_windows() {
        for data in [&[2, 4][..], &[4, 3], &[3, 3], &[3, 4, 5]] {
            assert!(summarize_window(10, Some(2), 2, data).is_err());
        }
        assert!(summarize_window(10, Some(11), 2, &[]).is_err());
        assert!(summarize_window(10, None, 0, &[]).is_err());
        assert!(summarize_window(10, None, 2, &[-1]).is_err());
    }
}
