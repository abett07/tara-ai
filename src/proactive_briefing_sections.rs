//! Group supplied project-attention records. This never queries, sends, or infers.

use crate::local_time_offset::{LocalTime, to_epoch_seconds};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Attention {
    Overdue,
    Blocked,
    DueToday,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttentionRow<'a> {
    pub owner_agent: i64,
    pub project_id: i64,
    pub source_id: i64,
    /// A local date at midnight, not an instant.
    pub for_day: LocalTime,
    pub kind: Attention,
    pub text: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Section<'a> {
    pub kind: Attention,
    pub rows: Vec<AttentionRow<'a>>,
    pub omitted: usize,
}

fn validate_day(day: LocalTime) -> Result<(), &'static str> {
    if (day.hour, day.minute, day.second) != (0, 0, 0) {
        return Err("expected a date at midnight");
    }
    to_epoch_seconds(day, 0).map(|_| ())
}

pub fn briefing_sections<'a>(
    owner: i64,
    day: LocalTime,
    limit_per_section: usize,
    rows: &[AttentionRow<'a>],
) -> Result<[Section<'a>; 3], &'static str> {
    validate_day(day)?;
    if owner < 0 || !(1..=12).contains(&limit_per_section) || rows.len() > 128 {
        return Err("invalid briefing owner or limits");
    }
    let mut unique = BTreeSet::new();
    let mut selected = Vec::new();
    for &r in rows {
        validate_day(r.for_day)?;
        if r.owner_agent != owner
            || r.project_id <= 0
            || r.source_id <= 0
            || r.text.len() > 160
            || r.text.trim().is_empty()
            || r.text.chars().any(char::is_control)
        {
            return Err("invalid or cross-owner project attention");
        }
        if r.for_day == day {
            if !unique.insert((r.project_id, r.source_id, r.kind)) {
                return Err("duplicate attention source");
            }
            selected.push(r);
        }
    }
    selected.sort_unstable_by_key(|r| (r.kind, r.project_id, r.source_id));
    Ok(
        [Attention::Overdue, Attention::Blocked, Attention::DueToday].map(|kind| {
            let mut matching = selected.iter().copied().filter(|r| r.kind == kind);
            let rows = matching.by_ref().take(limit_per_section).collect();
            Section {
                kind,
                rows,
                omitted: matching.count(),
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const DAY: LocalTime = LocalTime {
        year: 2028,
        month: 2,
        day: 29,
        hour: 0,
        minute: 0,
        second: 0,
    };
    const ROW: AttentionRow<'_> = AttentionRow {
        owner_agent: 0,
        project_id: 1,
        source_id: 1,
        for_day: DAY,
        kind: Attention::Overdue,
        text: "Confirmed deadline passed",
    };
    #[test]
    fn filters_by_date_sorts_and_exposes_omission_not_fiction() {
        let rows = [
            AttentionRow {
                source_id: 2,
                ..ROW
            },
            ROW,
            AttentionRow {
                for_day: LocalTime { day: 28, ..DAY },
                ..ROW
            },
        ];
        let sections = briefing_sections(0, DAY, 1, &rows).unwrap();
        assert_eq!(
            (&sections[0].rows[..], sections[0].omitted),
            (&[ROW][..], 1)
        );
        assert!(sections[1].rows.is_empty());
    }
    #[test]
    fn rejects_other_owners_and_bad_dates_or_duplicates() {
        assert!(briefing_sections(1, DAY, 1, &[ROW]).is_err());
        assert!(briefing_sections(0, LocalTime { year: 2100, ..DAY }, 1, &[]).is_err());
        assert!(briefing_sections(0, DAY, 1, &[ROW, ROW]).is_err());
    }
}
