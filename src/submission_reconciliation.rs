//! Classify the bounded authoritative attempt ledger. Never authorizes retry.

use crate::application_receipt_record::{
    ApplicationAction, ApplicationReceipt, validate_application_receipt,
};
use crate::browser_receipt_state::{Observation, ReceiptState};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmissionKey {
    pub owner_agent: i64,
    pub action: ApplicationAction,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt<'a> {
    pub owner_agent: i64,
    pub receipt: ApplicationReceipt<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconciliation<'a> {
    NeedsFreshReview {
        current: ReceiptState,
    },
    HoldUnknown,
    AlreadyConfirmed {
        reference: &'a str,
        other_attempt_unknown: bool,
    },
    MultipleConfirmations,
}

/// A confirmed or unresolved *earlier* attempt still prevents reuse. An
/// adapter must verify receipt authenticity; missing ledger entries are not
/// proof of safety. Load and fence dispatch against the ledger transactionally.
pub fn reconcile_submission<'a>(
    key: SubmissionKey,
    attempts: &[Attempt<'a>],
) -> Result<Reconciliation<'a>, &'static str> {
    let ApplicationAction {
        draft_id,
        action_id,
    } = key.action;
    if key.owner_agent < 0 || draft_id <= 0 || action_id <= 0 || !(1..=32).contains(&attempts.len())
    {
        return Err("invalid submission key or ledger size");
    }
    let (mut current, mut confirmation) = (None, None);
    let (mut unknown, mut multiple) = (false, false);
    let mut ids = BTreeSet::new();
    for a in attempts {
        let id = a.receipt.action.action_id;
        if a.owner_agent != key.owner_agent || !ids.insert(id) {
            return Err("invalid or duplicate scoped attempt");
        }
        let state = validate_application_receipt(
            ApplicationAction {
                draft_id,
                action_id: id,
            },
            a.receipt,
        )?;
        if id == action_id {
            current = Some(state);
        }
        unknown |= state == ReceiptState::DispatchedUnknown;
        if let Observation::VerifiedSuccess(r) = a.receipt.observed {
            multiple |= confirmation.replace(r.receipt_id).is_some();
        }
    }
    let current = current.ok_or("current attempt not recorded")?;
    Ok(if multiple {
        Reconciliation::MultipleConfirmations
    } else if let Some(reference) = confirmation {
        Reconciliation::AlreadyConfirmed {
            reference,
            other_attempt_unknown: unknown,
        }
    } else if unknown {
        Reconciliation::HoldUnknown
    } else {
        Reconciliation::NeedsFreshReview { current }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::Receipt;
    const K: SubmissionKey = SubmissionKey {
        owner_agent: 0,
        action: ApplicationAction {
            draft_id: 1,
            action_id: 2,
        },
    };
    fn attempt(id: i64, observed: Observation<'_>) -> Attempt<'_> {
        Attempt {
            owner_agent: 0,
            receipt: ApplicationReceipt {
                action: ApplicationAction {
                    action_id: id,
                    ..K.action
                },
                observed_at: 1,
                observed,
            },
        }
    }
    fn success(id: i64, receipt_id: &str) -> Attempt<'_> {
        attempt(
            id,
            Observation::VerifiedSuccess(Receipt {
                action_id: id,
                receipt_id,
            }),
        )
    }
    #[test]
    fn blocks_new_attempt_when_earlier_one_is_unknown_or_confirmed() {
        use Reconciliation::*;
        let new = attempt(2, Observation::NotDispatched);
        let unknown = attempt(1, Observation::DispatchedUnknown);
        assert_eq!(reconcile_submission(K, &[new, unknown]), Ok(HoldUnknown));
        let outcome = AlreadyConfirmed {
            reference: "one",
            other_attempt_unknown: false,
        };
        assert_eq!(
            reconcile_submission(K, &[success(1, "one"), new]),
            Ok(outcome)
        );
        let pending = NeedsFreshReview {
            current: ReceiptState::NotDispatched,
        };
        assert_eq!(reconcile_submission(K, &[new]), Ok(pending));
    }
    #[test]
    fn distinguishes_one_confirmation_with_an_unknown_attempt_from_two_confirmations() {
        use Reconciliation::*;
        let one = success(1, "one");
        let two = success(2, "two");
        let unknown = attempt(2, Observation::DispatchedUnknown);
        let outcome = AlreadyConfirmed {
            reference: "one",
            other_attempt_unknown: true,
        };
        assert_eq!(reconcile_submission(K, &[one, unknown]), Ok(outcome));
        assert_eq!(
            reconcile_submission(K, &[two, one]),
            Ok(MultipleConfirmations)
        );
    }
    #[test]
    fn rejects_missing_current_duplicate_mismatched_and_cross_owner_receipts() {
        let new = attempt(2, Observation::NotDispatched);
        let other = Attempt {
            owner_agent: 1,
            ..new
        };
        let wrong = Observation::VerifiedSuccess(Receipt {
            action_id: 9,
            receipt_id: "wrong",
        });
        for attempts in [
            &[new, new][..],
            &[other],
            &[attempt(1, Observation::DispatchedUnknown)],
            &[attempt(2, wrong)],
        ] {
            assert!(reconcile_submission(K, attempts).is_err());
        }
    }
}
