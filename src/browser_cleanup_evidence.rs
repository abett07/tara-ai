//! Bind close evidence to a session generation without declaring reconnect safe.

use crate::browser_receipt_state::{Observation, ReceiptState, classify_receipt};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionKey {
    pub owner_agent: i64,
    pub session_id: i64,
    pub generation: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    Unobserved,
    Expired { at: i64 },
    Verified { at: i64, evidence_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Operation<'a> {
    pub action_id: i64,
    pub receipt: Observation<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cleanup<'a> {
    pub key: SessionKey,
    pub close: Close,
    pub operations: &'a [Operation<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CleanupStatus {
    pub verified_closed: bool,
    pub unresolved_operations: usize,
}

pub fn cleanup_status(
    expected: SessionKey,
    now: i64,
    outstanding: &[i64],
    observed: Cleanup<'_>,
) -> Result<CleanupStatus, &'static str> {
    if expected.owner_agent < 0
        || expected.session_id <= 0
        || expected.generation <= 0
        || observed.key != expected
        || now < 0
        || outstanding.len() > 64
        || observed.operations.len() > outstanding.len()
    {
        return Err("invalid session generation or outstanding count");
    }
    let mut unresolved: BTreeSet<_> = outstanding.iter().copied().collect();
    if unresolved.len() != outstanding.len() || unresolved.iter().any(|&id| id <= 0) {
        return Err("invalid outstanding operations");
    }
    let mut seen = BTreeSet::new();
    for o in observed.operations {
        if !unresolved.contains(&o.action_id) || !seen.insert(o.action_id) {
            return Err("unexpected or repeated operation");
        }
        if !matches!(
            classify_receipt(o.action_id, o.receipt)?,
            ReceiptState::DispatchedUnknown | ReceiptState::VerifiedFailure
        ) {
            // A verified failure need not prove that the action had no side effects.
            unresolved.remove(&o.action_id);
        }
    }
    let verified_closed = match observed.close {
        Close::Unobserved => false,
        Close::Expired { at } if (0..=now).contains(&at) => false,
        Close::Verified { at, evidence_id } if (0..=now).contains(&at) && evidence_id > 0 => true,
        _ => return Err("invalid close evidence"),
    };
    Ok(CleanupStatus {
        verified_closed,
        unresolved_operations: unresolved.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: SessionKey = SessionKey {
        owner_agent: 0,
        session_id: 1,
        generation: 2,
    };
    const C: Cleanup<'_> = Cleanup {
        key: K,
        close: Close::Expired { at: 2 },
        operations: &[],
    };
    #[test]
    fn expiry_and_missing_effect_evidence_do_not_prove_cleanup() {
        assert_eq!(
            cleanup_status(K, 2, &[1], C),
            Ok(CleanupStatus {
                verified_closed: false,
                unresolved_operations: 1,
            })
        );
    }
    #[test]
    fn closure_does_not_resolve_unknown_effects_and_stale_keys_fail() {
        let o = Operation {
            action_id: 1,
            receipt: Observation::DispatchedUnknown,
        };
        let v = Cleanup {
            close: Close::Verified {
                at: 2,
                evidence_id: 1,
            },
            operations: &[o],
            ..C
        };
        assert_eq!(
            cleanup_status(K, 2, &[1], v),
            Ok(CleanupStatus {
                verified_closed: true,
                unresolved_operations: 1,
            })
        );
        assert!(cleanup_status(SessionKey { generation: 3, ..K }, 2, &[1], v).is_err());
    }
}
