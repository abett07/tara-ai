//! Ranks supplied unresolved commitments, without retrieval or notifications.

use std::collections::BTreeSet;

const SEVEN_DAYS: i64 = 7 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Commitment {
    pub id: i64,
    pub unresolved: bool,
    pub due: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Overdue,
    Imminent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RankedCommitment {
    pub id: i64,
    pub due: i64,
    pub urgency: Urgency,
}

/// The window is [now, now + 7 days]; only dates strictly before now are overdue.
pub fn rank_commitments(
    now: i64,
    commitments: &[Commitment],
) -> Result<Vec<RankedCommitment>, &'static str> {
    if commitments.len() > 100 {
        return Err("more than 100 commitments");
    }
    let end = now
        .checked_add(SEVEN_DAYS)
        .ok_or("seven-day window overflow")?;
    let mut seen = BTreeSet::new();
    let mut ranked = Vec::new();
    for c in commitments {
        if c.id <= 0 || !seen.insert(c.id) {
            return Err("commitment IDs must be positive and unique");
        }
        if !c.unresolved {
            continue;
        }
        let Some(due) = c.due.filter(|&due| due <= end) else {
            continue;
        };
        let urgency = if due < now {
            Urgency::Overdue
        } else {
            Urgency::Imminent
        };
        ranked.push(RankedCommitment {
            id: c.id,
            due,
            urgency,
        });
    }
    ranked.sort_unstable_by_key(|c| (c.due, c.id));
    Ok(ranked)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn commitment(id: i64, unresolved: bool, due: Option<i64>) -> Commitment {
        Commitment {
            id,
            unresolved,
            due,
        }
    }

    #[test]
    fn ranks_by_deadline_and_id_and_preserves_window_edges() {
        use Urgency::*;
        let data = [
            commitment(4, true, Some(SEVEN_DAYS)),
            commitment(2, true, Some(-5)),
            commitment(1, true, Some(-5)),
            commitment(3, true, Some(0)),
            commitment(5, false, Some(-8)),
            commitment(6, true, None),
            commitment(7, true, Some(SEVEN_DAYS + 1)),
        ];
        let got = rank_commitments(0, &data).unwrap();
        assert_eq!(
            got.iter().map(|c| (c.id, c.urgency)).collect::<Vec<_>>(),
            [(1, Overdue), (2, Overdue), (3, Imminent), (4, Imminent)]
        );
    }

    #[test]
    fn rejects_invalid_window_duplicate_and_excess_records() {
        assert!(rank_commitments(i64::MAX, &[]).is_err());
        assert!(rank_commitments(i64::MAX - SEVEN_DAYS, &[]).is_ok());
        let c = commitment(1, false, None);
        assert!(rank_commitments(0, &[c, commitment(1, true, Some(0))]).is_err());
        assert!(rank_commitments(0, &[c; 101]).is_err());
        assert!(rank_commitments(0, &[commitment(0, false, None)]).is_err());
    }
}
