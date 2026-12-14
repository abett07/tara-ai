//! Pure Today/Yesterday grouping for chat history.
//!
//! Schema verdict (2026-12-13, integration 48bc169): `chats` and
//! `messages` have no timestamp column and `Conversation` has no
//! timestamp field, so every live conversation is currently `Undated`.
//! This module classifies supplied timestamps only; wiring real headers
//! needs an additive `chats.updated_at_ms` column (separate slice).

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HistoryGroup {
    Today,
    Yesterday,
    Previous7Days,
    Older,
    Undated,
}

impl HistoryGroup {
    pub fn label(self) -> &'static str {
        match self {
            HistoryGroup::Today => "Today",
            HistoryGroup::Yesterday => "Yesterday",
            HistoryGroup::Previous7Days => "Previous 7 days",
            HistoryGroup::Older => "Older",
            HistoryGroup::Undated => "Undated",
        }
    }
}

const DAY_MS: i64 = 86_400_000;

fn local_day(ms: i64, tz_offset_ms: i64) -> Option<i64> {
    ms.checked_add(tz_offset_ms)
        .map(|shifted| shifted.div_euclid(DAY_MS))
}

/// Classify one supplied timestamp. Fail-closed: missing, negative, or
/// future-day timestamps are `Undated`, never guessed into a group.
pub fn group_for(updated_at_ms: Option<i64>, now_ms: i64, tz_offset_ms: i64) -> HistoryGroup {
    let Some(ts) = updated_at_ms.filter(|ts| *ts >= 0) else {
        return HistoryGroup::Undated;
    };
    let (Some(day), Some(today)) = (local_day(ts, tz_offset_ms), local_day(now_ms, tz_offset_ms))
    else {
        return HistoryGroup::Undated;
    };
    match today.checked_sub(day) {
        Some(0) => HistoryGroup::Today,
        Some(1) => HistoryGroup::Yesterday,
        Some(2..=7) => HistoryGroup::Previous7Days,
        Some(8..) => HistoryGroup::Older,
        _ => HistoryGroup::Undated,
    }
}

/// Bucket display-order indices by group, preserving input order inside
/// each bucket and emitting buckets in Today..Undated order, non-empty only.
pub fn grouped_indices(
    updated_at_ms: &[Option<i64>],
    now_ms: i64,
    tz_offset_ms: i64,
) -> Vec<(HistoryGroup, Vec<usize>)> {
    let mut buckets: Vec<(HistoryGroup, Vec<usize>)> = Vec::new();
    for group in [
        HistoryGroup::Today,
        HistoryGroup::Yesterday,
        HistoryGroup::Previous7Days,
        HistoryGroup::Older,
        HistoryGroup::Undated,
    ] {
        let indices: Vec<usize> = updated_at_ms
            .iter()
            .enumerate()
            .filter(|(_, ts)| group_for(**ts, now_ms, tz_offset_ms) == group)
            .map(|(index, _)| index)
            .collect();
        if !indices.is_empty() {
            buckets.push((group, indices));
        }
    }
    buckets
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-13 16:00 UTC in epoch ms; offset 0 unless stated.
    const NOW: i64 = 1_797_177_600_000;

    #[test]
    fn today_yesterday_previous_older_boundaries() {
        assert_eq!(group_for(Some(NOW), NOW, 0), HistoryGroup::Today);
        assert_eq!(
            group_for(Some(NOW - DAY_MS), NOW, 0),
            HistoryGroup::Yesterday
        );
        assert_eq!(
            group_for(Some(NOW - 2 * DAY_MS), NOW, 0),
            HistoryGroup::Previous7Days
        );
        assert_eq!(
            group_for(Some(NOW - 7 * DAY_MS), NOW, 0),
            HistoryGroup::Previous7Days
        );
        assert_eq!(
            group_for(Some(NOW - 8 * DAY_MS), NOW, 0),
            HistoryGroup::Older
        );
    }

    #[test]
    fn timezone_offset_moves_day_boundary() {
        // 01:00 UTC today is still yesterday at UTC-6.
        let early = NOW - 11 * 3_600_000;
        assert_eq!(group_for(Some(early), NOW, 0), HistoryGroup::Today);
        assert_eq!(
            group_for(Some(early), NOW, -6 * 3_600_000),
            HistoryGroup::Yesterday
        );
    }

    #[test]
    fn missing_invalid_future_fail_closed_undated() {
        assert_eq!(group_for(None, NOW, 0), HistoryGroup::Undated);
        assert_eq!(group_for(Some(-1), NOW, 0), HistoryGroup::Undated);
        assert_eq!(group_for(Some(NOW + DAY_MS), NOW, 0), HistoryGroup::Undated);
        assert_eq!(group_for(Some(i64::MAX), NOW, 0), HistoryGroup::Undated);
    }

    #[test]
    fn grouped_indices_order_and_empty() {
        let stamps = [
            Some(NOW - DAY_MS),
            Some(NOW),
            None,
            Some(NOW - 30 * DAY_MS),
            Some(NOW - 3_600_000),
        ];
        assert_eq!(
            grouped_indices(&stamps, NOW, 0),
            vec![
                (HistoryGroup::Today, vec![1, 4]),
                (HistoryGroup::Yesterday, vec![0]),
                (HistoryGroup::Older, vec![3]),
                (HistoryGroup::Undated, vec![2]),
            ]
        );
        assert!(grouped_indices(&[], NOW, 0).is_empty());
        assert_eq!(HistoryGroup::Today.label(), "Today");
        assert_eq!(HistoryGroup::Yesterday.label(), "Yesterday");
    }
}
