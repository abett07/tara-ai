//! Summarizes supplied claims. Expiration never establishes an execution outcome.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimState {
    Pending,
    Live,
    Completed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerClaim {
    pub id: i64,
    pub deadline: i64,
    pub state: ClaimState,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LeaseSummary {
    pub pending: usize,
    pub active: usize,
    pub expired: usize,
    pub completed: usize,
    pub unknown: usize,
    /// Expired live claims, in ascending ID order, that need reconciliation.
    /// These are separate from already-recorded unknowns and are not ready to retry.
    pub unknown_candidates: Vec<i64>,
}

/// Equality to a live claim's deadline is expired. Other states are preserved.
pub fn summarize_leases(now: i64, claims: &[WorkerClaim]) -> Result<LeaseSummary, &'static str> {
    if claims.len() > 100 {
        return Err("more than 100 worker claims");
    }
    let mut ids = BTreeSet::new();
    let mut result = LeaseSummary::default();
    for claim in claims {
        if claim.id <= 0 || !ids.insert(claim.id) {
            return Err("claim IDs must be positive and unique");
        }
        match claim.state {
            ClaimState::Pending => result.pending += 1,
            ClaimState::Live if claim.deadline <= now => {
                result.expired += 1;
                result.unknown_candidates.push(claim.id);
            }
            ClaimState::Live => result.active += 1,
            ClaimState::Completed => result.completed += 1,
            ClaimState::Unknown => result.unknown += 1,
        }
    }
    result.unknown_candidates.sort_unstable();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{ClaimState::*, *};
    fn claim(id: i64, deadline: i64, state: ClaimState) -> WorkerClaim {
        WorkerClaim {
            id,
            deadline,
            state,
        }
    }

    #[test]
    fn expired_live_claims_are_unknown_candidates_not_ready_work() {
        let claims = [
            claim(5, 9, Live),
            claim(3, 10, Live),
            claim(7, 11, Live),
            claim(4, 9, Pending),
            claim(6, 1, Unknown),
            claim(1, 0, Completed),
        ];
        assert_eq!(
            summarize_leases(10, &claims),
            Ok(LeaseSummary {
                pending: 1,
                active: 1,
                expired: 2,
                completed: 1,
                unknown: 1,
                unknown_candidates: vec![3, 5],
            })
        );
        assert_eq!(summarize_leases(0, &[]), Ok(LeaseSummary::default()));
    }

    #[test]
    fn rejects_invalid_identifiers_and_oversized_batches() {
        let c = claim(1, i64::MIN, Live);
        assert!(summarize_leases(0, &[c, claim(1, 2, Completed)]).is_err());
        assert!(summarize_leases(0, &[claim(0, 2, Pending)]).is_err());
        assert!(summarize_leases(0, &[c; 101]).is_err());
        assert_eq!(
            summarize_leases(i64::MAX, &[c]).unwrap().unknown_candidates,
            [1]
        );
    }
}
