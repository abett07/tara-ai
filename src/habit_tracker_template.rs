//! Builds the native editor's habit-plan draft. A blank or planned cell is not
//! activity; only actual records should later feed habit_summary.

use crate::artifact_table::{ArtifactTable, MAX_ROWS};
use std::collections::BTreeSet;

/// Makes one row for each explicitly supplied date/habit pair. Planned indices
/// are (date, habit), zero-based. No records are marked complete.
pub fn build_habit_table(
    habits: &[&str],
    dates: &[&str],
    planned: &[(usize, usize)],
) -> Result<ArtifactTable, String> {
    if habits.len() > MAX_ROWS
        || dates.len() > MAX_ROWS
        || planned.len() > MAX_ROWS
        || habits
            .len()
            .checked_mul(dates.len())
            .is_none_or(|n| n > MAX_ROWS)
    {
        return Err("habit grid exceeds 200 rows".into());
    }
    let mut seen = BTreeSet::new();
    for &habit in habits {
        if habit.len() > 80
            || habit.trim().is_empty()
            || habit.chars().any(char::is_control)
            || !seen.insert(habit.trim())
        {
            return Err("invalid or duplicate habit name".into());
        }
    }
    seen.clear();
    for &date in dates {
        if !valid_date(date) || !seen.insert(date) {
            return Err("dates must be unique valid YYYY-MM-DD labels".into());
        }
    }
    let mut planned_cells = BTreeSet::new();
    for &(d, h) in planned {
        if d >= dates.len() || h >= habits.len() || !planned_cells.insert((d, h)) {
            return Err("invalid or duplicate planned habit slot".into());
        }
    }
    let mut rows = Vec::with_capacity(habits.len() * dates.len());
    for (d, &date) in dates.iter().enumerate() {
        for (h, &habit) in habits.iter().enumerate() {
            let status = if planned_cells.contains(&(d, h)) {
                "Planned"
            } else {
                ""
            };
            rows.push(vec![date.into(), habit.trim().into(), status.into()]);
        }
    }
    ArtifactTable::new(["Date", "Habit", "Status"].map(String::from).to_vec(), rows)
}

fn valid_date(date: &str) -> bool {
    let b = date.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !(b[..4]
            .iter()
            .chain(&b[5..7])
            .chain(&b[8..])
            .all(u8::is_ascii_digit))
    {
        return false;
    }
    let parse = |bytes: &[u8]| bytes.iter().fold(0u16, |n, c| n * 10 + u16::from(c - b'0'));
    let (year, month, day) = (parse(&b[..4]), parse(&b[5..7]), parse(&b[8..]));
    let max_day = match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year > 0 && (1..=max_day).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_only_explicit_plans_and_blank_slots() {
        let table = build_habit_table(&["Walk", "Read"], &["2028-02-29"], &[(0, 1)]).unwrap();
        assert_eq!(
            table.rows,
            [
                vec!["2028-02-29", "Walk", ""],
                vec!["2028-02-29", "Read", "Planned"]
            ]
        );
        assert!(table.validate().is_ok());
        assert!(build_habit_table(&[], &[], &[]).unwrap().rows.is_empty());
    }

    #[test]
    fn rejects_bad_dates_names_coordinates_and_batch_sizes() {
        for date in [
            "1900-02-29",
            "2025-04-31",
            "0000-01-01",
            "2026-1-01",
            "2026-01-00",
        ] {
            assert!(build_habit_table(&["A"], &[date], &[]).is_err());
        }
        assert!(build_habit_table(&["Walk", " Walk "], &["2026-01-01"], &[]).is_err());
        assert!(build_habit_table(&["Walk"], &["2026-01-01"; 2], &[]).is_err());
        assert!(build_habit_table(&["Walk"], &["2026-01-01"], &[(0, 1)]).is_err());
        assert!(build_habit_table(&["Walk"], &["2026-01-01"], &[(0, 0); 2]).is_err());
        assert!(build_habit_table(&["Walk"; 101], &["2026-01-01", "2026-01-02"], &[]).is_err());
    }
}
