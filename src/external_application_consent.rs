//! Bind explicit external application evidence without applying or replaying.
use crate::application_receipt_record::{
    ApplicationAction, ApplicationReceipt, validate_application_receipt,
};
use crate::browser_observation_revision::is_sha256;
use crate::browser_profile_identity::validate_origin;
use crate::browser_receipt_state::ReceiptState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection<'a> {
    pub owner: i64,
    pub employer_id: i64,
    pub job_id: i64,
    pub listing_revision: i64,
    pub exact_origin: &'a str,
    pub user_selected: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Consent<'a> {
    pub selection: Selection<'a>,
    pub applicant_version: i64,
    pub original_resume_sha256: &'a str,
    pub reviewed_fields_sha256: &'a str,
    pub preparation_review_id: i64,
    pub final_approval_id: i64,
    pub final_revision: i64,
    pub finally_approved: bool,
    pub action: ApplicationAction,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt<'a> {
    pub consent: Consent<'a>,
    pub receipt: ApplicationReceipt<'a>,
}

pub fn check_external_consent(
    owner: i64,
    current: Consent<'_>,
    approved: Consent<'_>,
    observed: Option<Receipt<'_>>,
) -> Result<Option<ReceiptState>, &'static str> {
    let s = current.selection;
    validate_origin(s.exact_origin)?;
    if owner < 0
        || s.owner != owner
        || !s.user_selected
        || !current.finally_approved
        || [
            s.employer_id,
            s.job_id,
            s.listing_revision,
            current.applicant_version,
            current.preparation_review_id,
            current.final_approval_id,
            current.final_revision,
            current.action.draft_id,
            current.action.action_id,
        ]
        .iter()
        .any(|&id| id <= 0)
        || current.preparation_review_id == current.final_approval_id
        || !is_sha256(current.original_resume_sha256)
        || !is_sha256(current.reviewed_fields_sha256)
        || current != approved
    {
        return Err("missing or stale explicit employer, applicant or submission consent");
    }
    let Some(r) = observed else { return Ok(None) };
    if r.consent != approved {
        return Err("receipt is outside exact reviewed application");
    }
    validate_application_receipt(current.action, r.receipt).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::{Observation, Receipt as Proof};
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const C: Consent<'_> = Consent {
        selection: Selection {
            owner: 0,
            employer_id: 1,
            job_id: 2,
            listing_revision: 3,
            exact_origin: "https://example.test",
            user_selected: true,
        },
        applicant_version: 4,
        original_resume_sha256: SHA,
        reviewed_fields_sha256: SHA,
        preparation_review_id: 5,
        final_approval_id: 6,
        final_revision: 1,
        finally_approved: true,
        action: ApplicationAction {
            draft_id: 7,
            action_id: 8,
        },
    };
    const R: Receipt<'_> = Receipt {
        consent: C,
        receipt: ApplicationReceipt {
            action: C.action,
            observed_at: 10,
            observed: Observation::DispatchedUnknown,
        },
    };
    #[test]
    fn preserves_absent_unknown_and_known_receipts_separately() {
        assert_eq!(check_external_consent(0, C, C, None), Ok(None));
        assert_eq!(
            check_external_consent(0, C, C, Some(R)),
            Ok(Some(ReceiptState::DispatchedUnknown))
        );
        let observed = Observation::VerifiedSuccess(Proof {
            action_id: 8,
            receipt_id: "mock-only",
        });
        let receipt = ApplicationReceipt {
            observed,
            ..R.receipt
        };
        assert_eq!(
            check_external_consent(0, C, C, Some(Receipt { receipt, ..R })),
            Ok(Some(ReceiptState::VerifiedSuccess))
        );
    }
    #[test]
    fn refuses_substituted_job_resume_or_final_approval() {
        let selection = Selection {
            job_id: 999,
            ..C.selection
        };
        for changed in [
            Consent { selection, ..C },
            Consent {
                finally_approved: false,
                ..C
            },
            Consent {
                original_resume_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                ..C
            },
        ] {
            assert!(check_external_consent(0, C, changed, Some(R)).is_err());
            assert!(
                check_external_consent(
                    0,
                    C,
                    C,
                    Some(Receipt {
                        consent: changed,
                        ..R
                    })
                )
                .is_err()
            );
        }
    }
}
