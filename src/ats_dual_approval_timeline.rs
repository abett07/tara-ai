//! Preserve the two ATS review decisions and their independent observations.

use crate::browser_receipt_state::{Observation, ReceiptState, classify_receipt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action<'a> {
    pub id: i64,
    pub approval: Option<i64>,
    pub receipt: Option<Observation<'a>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeline<'a> {
    pub intent_id: i64,
    pub transfer: Option<Action<'a>>,
    pub review_page_evidence: Option<i64>,
    pub submission: Option<Action<'a>>,
}

pub fn dual_approval_timeline(t: Timeline<'_>) -> Result<Timeline<'_>, &'static str> {
    let status = |a: Option<Action<'_>>| {
        let Some(a) = a else { return Ok(None) };
        if a.id <= 0 || a.approval.is_some_and(|id| id <= 0) {
            return Err("invalid action or approval");
        }
        let state = a.receipt.map(|o| classify_receipt(a.id, o)).transpose()?;
        if state.is_some_and(|s| s != ReceiptState::NotDispatched) && a.approval.is_none() {
            return Err("action observed without its separate approval");
        }
        Ok(state)
    };
    let transfer = status(t.transfer)?;
    status(t.submission)?;
    if t.intent_id <= 0
        || t.review_page_evidence.is_some_and(|id| id <= 0)
        || (t.review_page_evidence.is_some() && transfer != Some(ReceiptState::VerifiedSuccess))
        || (t.submission.and_then(|s| s.approval).is_some() && t.review_page_evidence.is_none())
    {
        return Err("invalid review-page or submission evidence");
    }
    if let (Some(a), Some(b)) = (t.transfer, t.submission) {
        if a.id == b.id || a.approval.is_some_and(|x| b.approval == Some(x)) {
            return Err("transfer and submission are not independent");
        }
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::Receipt;
    const T: Timeline<'_> = Timeline {
        intent_id: 1,
        transfer: Some(Action {
            id: 2,
            approval: Some(3),
            receipt: Some(Observation::VerifiedSuccess(Receipt {
                action_id: 2,
                receipt_id: "fixture-transfer",
            })),
        }),
        review_page_evidence: Some(4),
        submission: Some(Action {
            id: 5,
            approval: Some(6),
            receipt: Some(Observation::DispatchedUnknown),
        }),
    };
    #[test]
    fn preserves_unknown_final_outcome_after_separate_review() {
        assert_eq!(dual_approval_timeline(T), Ok(T));
    }
    #[test]
    fn rejects_reused_approval_missing_review_and_unbound_receipt() {
        let a = T.submission.unwrap();
        let reused = Action {
            approval: Some(3),
            ..a
        };
        let wrong = Action {
            receipt: Some(Observation::VerifiedSuccess(Receipt {
                action_id: 99,
                receipt_id: "foreign",
            })),
            ..a
        };
        for submission in [Some(reused), Some(wrong)] {
            assert!(dual_approval_timeline(Timeline { submission, ..T }).is_err());
        }
        assert!(
            dual_approval_timeline(Timeline {
                review_page_evidence: None,
                ..T
            })
            .is_err()
        );
    }
}
