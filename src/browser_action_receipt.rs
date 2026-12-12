//! Bind a receipt to one recorded action and its original observation.

use crate::browser_observation_revision::{ObservationRef, validate_observation};
use crate::browser_receipt_state::{Observation, ReceiptState, classify_receipt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionBinding<'a> {
    pub action_id: i64,
    pub observation: ObservationRef<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionReceipt<'a> {
    pub action: ActionBinding<'a>,
    pub evidence: Observation<'a>,
}

/// The first binding is historical, from the authoritative action record.
/// Receipt shape is not authenticity; there is no input dispatch or retry.
pub fn action_receipt(
    owner: i64,
    recorded: ActionBinding<'_>,
    receipt: ActionReceipt<'_>,
) -> Result<ReceiptState, &'static str> {
    if recorded.action_id != receipt.action.action_id {
        return Err("receipt is for a different action");
    }
    validate_observation(owner, recorded.observation, receipt.action.observation)?;
    classify_receipt(recorded.action_id, receipt.evidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::Receipt;
    const A: ActionBinding<'_> = ActionBinding {
        action_id: 7,
        observation: ObservationRef {
            owner_agent: 0,
            session_id: 1,
            page_id: 2,
            navigation_sequence: 3,
            observation_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        },
    };
    #[test]
    fn unknown_is_unchanged_and_success_requires_bound_receipt() {
        let unknown = ActionReceipt {
            action: A,
            evidence: Observation::DispatchedUnknown,
        };
        assert_eq!(
            action_receipt(0, A, unknown),
            Ok(ReceiptState::DispatchedUnknown)
        );
        let known = ActionReceipt {
            evidence: Observation::VerifiedSuccess(Receipt {
                action_id: 7,
                receipt_id: "fixture",
            }),
            ..unknown
        };
        assert_eq!(
            action_receipt(0, A, known),
            Ok(ReceiptState::VerifiedSuccess)
        );
        let mismatch = ActionReceipt {
            evidence: Observation::VerifiedFailure(Receipt {
                action_id: 8,
                receipt_id: "fixture",
            }),
            ..known
        };
        assert!(action_receipt(0, A, mismatch).is_err());
    }
    #[test]
    fn rejects_cross_owner_action_and_page() {
        let r = ActionReceipt {
            action: A,
            evidence: Observation::DispatchedUnknown,
        };
        assert!(action_receipt(1, A, r).is_err());
        assert!(action_receipt(0, ActionBinding { action_id: 9, ..A }, r).is_err());
        let changed = ObservationRef {
            page_id: 88,
            ..A.observation
        };
        assert!(
            action_receipt(
                0,
                ActionBinding {
                    observation: changed,
                    ..A
                },
                r
            )
            .is_err()
        );
    }
}
