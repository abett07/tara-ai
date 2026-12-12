//! Bind a supplied evidence classification to the exact draft and action.
//! Receipt authenticity belongs to the caller; there is no HTTP or retry logic.

use crate::browser_receipt_state::{Observation, ReceiptState, classify_receipt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplicationAction {
    pub draft_id: i64,
    pub action_id: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplicationReceipt<'a> {
    pub action: ApplicationAction,
    pub observed_at: i64,
    pub observed: Observation<'a>,
}

pub fn validate_application_receipt(
    expected: ApplicationAction,
    receipt: ApplicationReceipt<'_>,
) -> Result<ReceiptState, &'static str> {
    if expected.draft_id <= 0 || receipt.action != expected || receipt.observed_at < 0 {
        return Err("invalid or stale application action");
    }
    classify_receipt(expected.action_id, receipt.observed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::Receipt;
    const ACTION: ApplicationAction = ApplicationAction {
        draft_id: 7,
        action_id: 42,
    };
    const RECORD: ApplicationReceipt<'_> = ApplicationReceipt {
        action: ACTION,
        observed_at: 5,
        observed: Observation::DispatchedUnknown,
    };
    #[test]
    fn preserves_unknown_and_distinguishes_both_verified_outcomes() {
        let r = Receipt {
            action_id: 42,
            receipt_id: "synthetic-receipt-1",
        };
        for (observed, expected) in [
            (Observation::NotDispatched, ReceiptState::NotDispatched),
            (
                Observation::DispatchedUnknown,
                ReceiptState::DispatchedUnknown,
            ),
            (
                Observation::VerifiedSuccess(r),
                ReceiptState::VerifiedSuccess,
            ),
            (
                Observation::VerifiedFailure(r),
                ReceiptState::VerifiedFailure,
            ),
        ] {
            assert_eq!(
                validate_application_receipt(ACTION, ApplicationReceipt { observed, ..RECORD }),
                Ok(expected)
            );
        }
    }
    #[test]
    fn rejects_mismatched_and_unbounded_evidence() {
        assert!(
            validate_application_receipt(
                ApplicationAction {
                    draft_id: 8,
                    ..ACTION
                },
                RECORD
            )
            .is_err()
        );
        assert!(
            validate_application_receipt(
                ApplicationAction {
                    action_id: 43,
                    ..ACTION
                },
                RECORD
            )
            .is_err()
        );
        for (action_id, receipt_id) in [(1, "x"), (42, " "), (42, "\nx"), (42, &"z".repeat(129))] {
            let observed = Observation::VerifiedSuccess(Receipt {
                action_id,
                receipt_id,
            });
            assert!(
                validate_application_receipt(ACTION, ApplicationReceipt { observed, ..RECORD })
                    .is_err()
            );
        }
    }
}
