//! Classifies recorded observations; validates shape, not receipt authenticity.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt<'a> {
    pub action_id: i64,
    pub receipt_id: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation<'a> {
    NotDispatched,
    DispatchedUnknown,
    VerifiedSuccess(Receipt<'a>),
    VerifiedFailure(Receipt<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptState {
    NotDispatched,
    DispatchedUnknown,
    VerifiedSuccess,
    VerifiedFailure,
}

/// Invalid verified evidence is rejected. An unknown observation stays unknown
/// and this helper never returns authorization to repeat an action.
pub fn classify_receipt(
    expected_action_id: i64,
    observed: Observation<'_>,
) -> Result<ReceiptState, &'static str> {
    if expected_action_id <= 0 {
        return Err("expected action ID must be positive");
    }
    let (receipt, state) = match observed {
        Observation::NotDispatched => return Ok(ReceiptState::NotDispatched),
        Observation::DispatchedUnknown => return Ok(ReceiptState::DispatchedUnknown),
        Observation::VerifiedSuccess(receipt) => (receipt, ReceiptState::VerifiedSuccess),
        Observation::VerifiedFailure(receipt) => (receipt, ReceiptState::VerifiedFailure),
    };
    if receipt.action_id != expected_action_id {
        return Err("receipt is for a different action");
    }
    let id = receipt.receipt_id;
    if id.len() > 128 || id.trim().is_empty() || id.chars().any(char::is_control) {
        return Err("invalid receipt ID");
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_each_explicit_outcome() {
        let receipt = Receipt {
            action_id: 3,
            receipt_id: "fixture-123",
        };
        for (observed, expected) in [
            (Observation::NotDispatched, ReceiptState::NotDispatched),
            (
                Observation::DispatchedUnknown,
                ReceiptState::DispatchedUnknown,
            ),
            (
                Observation::VerifiedSuccess(receipt),
                ReceiptState::VerifiedSuccess,
            ),
            (
                Observation::VerifiedFailure(receipt),
                ReceiptState::VerifiedFailure,
            ),
        ] {
            assert_eq!(classify_receipt(3, observed), Ok(expected));
        }
    }

    #[test]
    fn both_verified_outcomes_require_current_valid_receipt() {
        let receipt = Receipt {
            action_id: 9,
            receipt_id: "fixture-123",
        };
        for observed in [
            Observation::VerifiedSuccess(receipt),
            Observation::VerifiedFailure(receipt),
        ] {
            assert!(classify_receipt(3, observed).is_err());
        }
        for receipt_id in ["", " ", "id\n", &"é".repeat(65)] {
            let bad = Receipt {
                receipt_id,
                ..receipt
            };
            assert!(classify_receipt(9, Observation::VerifiedSuccess(bad)).is_err());
            assert!(classify_receipt(9, Observation::VerifiedFailure(bad)).is_err());
        }
        assert!(classify_receipt(0, Observation::NotDispatched).is_err());
    }
}
