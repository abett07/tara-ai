//! Habit streaks from explicit day indices (SR-145).
//! No date or timezone inference: callers supply day numbers and an as-of day.

pub const MAX_ENTRIES: usize = 366;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HabitEntry {
    pub day: i64,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HabitSummary {
    pub total_completed: usize,
    /// Consecutive done days ending exactly on the as-of day (0 if that day
    /// is missing or not done).
    pub current_streak: usize,
    pub longest_streak: usize,
}

/// Entries must be sorted by strictly increasing day, with no day after
/// `as_of_day`. Missing days break streaks.
pub fn summarize(entries: &[HabitEntry], as_of_day: i64) -> Result<HabitSummary, String> {
    if entries.len() > MAX_ENTRIES {
        return Err(format!(
            "{} entries, maximum is {MAX_ENTRIES}",
            entries.len()
        ));
    }
    let mut total_completed = 0usize;
    let mut longest_streak = 0usize;
    let mut run = 0usize;
    let mut previous_day: Option<i64> = None;
    for entry in entries {
        if entry.day > as_of_day {
            return Err(format!("day {} is after the as-of day", entry.day));
        }
        if let Some(previous) = previous_day {
            if entry.day == previous {
                return Err(format!("duplicate day {}", entry.day));
            }
            if entry.day < previous {
                return Err("entries must be sorted by day".to_string());
            }
            if entry.day != previous + 1 {
                run = 0;
            }
        }
        if entry.done {
            total_completed += 1;
            run += 1;
            longest_streak = longest_streak.max(run);
        } else {
            run = 0;
        }
        previous_day = Some(entry.day);
    }
    let current_streak = match entries.last() {
        Some(last) if last.day == as_of_day && last.done => run,
        _ => 0,
    };
    Ok(HabitSummary {
        total_completed,
        current_streak,
        longest_streak,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(input: &[(i64, bool)]) -> Vec<HabitEntry> {
        input
            .iter()
            .map(|&(day, done)| HabitEntry { day, done })
            .collect()
    }

    #[test]
    fn streaks_with_missing_and_undone_days() {
        let s = summarize(
            &entries(&[
                (1, true),
                (2, true),
                (3, false),
                (5, true),
                (6, true),
                (7, true),
            ]),
            7,
        )
        .unwrap();
        assert_eq!(s.total_completed, 5);
        assert_eq!((s.current_streak, s.longest_streak), (3, 3));
    }

    #[test]
    fn current_streak_needs_done_as_of_day() {
        let data = entries(&[(1, true), (2, true)]);
        assert_eq!(summarize(&data, 3).unwrap().current_streak, 0);
        assert_eq!(
            summarize(&entries(&[(3, false)]), 3)
                .unwrap()
                .current_streak,
            0
        );
        assert_eq!(summarize(&[], 3).unwrap().longest_streak, 0);
    }

    #[test]
    fn rejects_duplicate_unsorted_future_and_oversized() {
        assert!(summarize(&entries(&[(1, true), (1, false)]), 2).is_err());
        assert!(summarize(&entries(&[(2, true), (1, true)]), 2).is_err());
        assert!(summarize(&entries(&[(3, true)]), 2).is_err());
        let many: Vec<HabitEntry> = (0..=MAX_ENTRIES as i64)
            .map(|day| HabitEntry { day, done: true })
            .collect();
        assert!(summarize(&many, MAX_ENTRIES as i64).is_err());
    }
}
