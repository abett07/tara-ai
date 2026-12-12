//! Summarizes explicit milestones. Does not infer completion or send reminders.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Milestone {
    pub id: i64,
    pub complete: bool,
    pub due: Option<i64>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct MilestoneSummary {
    pub complete: usize,
    pub total: usize,
    pub complete_percent: Option<u8>,
    pub overdue_ids: Vec<i64>,
}

/// A milestone becomes overdue after its deadline, and only if incomplete.
pub fn summarize_milestones(
    now: i64,
    milestones: &[Milestone],
) -> Result<MilestoneSummary, &'static str> {
    if milestones.len() > 50 {
        return Err("more than 50 milestones");
    }
    let mut ids = BTreeSet::new();
    let mut overdue = Vec::new();
    let mut complete = 0;
    for m in milestones {
        if m.id <= 0 || !ids.insert(m.id) {
            return Err("milestone IDs must be positive and unique");
        }
        if m.complete {
            complete += 1;
        } else if let Some(due) = m.due.filter(|&due| due < now) {
            overdue.push((due, m.id));
        }
    }
    overdue.sort_unstable();
    let total = milestones.len();
    // At most 50 milestones, so the numerator cannot overflow.
    let complete_percent = (total > 0).then(|| ((complete * 100 + total / 2) / total) as u8);
    Ok(MilestoneSummary {
        complete,
        total,
        complete_percent,
        overdue_ids: overdue.into_iter().map(|(_, id)| id).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(id: i64, complete: bool, due: Option<i64>) -> Milestone {
        Milestone { id, complete, due }
    }

    #[test]
    fn orders_only_overdue_incomplete_milestones_by_deadline_then_id() {
        let data = [
            item(5, false, Some(9)),
            item(8, true, Some(8)),
            item(2, false, Some(9)),
            item(3, false, Some(i64::MIN)),
            item(1, false, Some(10)),
            item(6, false, None),
        ];
        assert_eq!(
            summarize_milestones(10, &data),
            Ok(MilestoneSummary {
                complete: 1,
                total: 6,
                complete_percent: Some(17),
                overdue_ids: vec![3, 2, 5],
            })
        );
        assert_eq!(
            summarize_milestones(1, &[]),
            Ok(MilestoneSummary::default())
        );
    }

    #[test]
    fn rejects_nonpositive_duplicate_and_excess_ids() {
        assert!(summarize_milestones(0, &[item(0, true, None)]).is_err());
        assert!(summarize_milestones(0, &[item(1, true, None), item(1, false, None)]).is_err());
        let full: Vec<_> = (1..=51).map(|id| item(id, true, None)).collect();
        assert!(summarize_milestones(0, &full).is_err());
        assert_eq!(
            summarize_milestones(0, &full[..50])
                .unwrap()
                .complete_percent,
            Some(100)
        );
    }
}
