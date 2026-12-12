//! Evidence-only binding for a synthetic intent with two distinct approvals.

use crate::application_receipt_record::{
    ApplicationAction, ApplicationReceipt, validate_application_receipt,
};
use crate::application_review_snapshot::{
    ApplicationBinding, ReviewSnapshot, validate_application_review,
};
use crate::ats_field_descriptor::FieldDescriptor;
use crate::browser_observation_revision::is_sha256;
use crate::browser_receipt_state::ReceiptState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Approval {
    pub id: i64,
    pub revision: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntentReview<'a> {
    pub owner_agent: i64,
    pub fixture_id: i64,
    pub intent_id: i64,
    pub candidate_version: i64,
    pub resume_version: i64,
    pub manifest_sha256: &'a str,
    pub upload: Approval,
    pub review_page_sha256: &'a str,
    pub submit: Approval,
    pub submit_action_id: i64,
}
/// Optional upstream saved-application review if a real source record exists.
/// Its HTTPS source is not the synthetic destination; never synthesize one.
pub struct SourceReview<'a> {
    pub current: ApplicationBinding<'a>,
    pub fields: &'a [FieldDescriptor<'a>],
    pub snapshot: ReviewSnapshot<'a>,
}

pub fn validate_intent_review(
    current: IntentReview<'_>,
    approved: IntentReview<'_>,
    source: Option<SourceReview<'_>>,
    receipt: Option<ApplicationReceipt<'_>>,
) -> Result<Option<ReceiptState>, &'static str> {
    if current.owner_agent < 0
        || [
            current.fixture_id,
            current.intent_id,
            current.candidate_version,
            current.resume_version,
            current.upload.id,
            current.upload.revision,
            current.submit.id,
            current.submit.revision,
            current.submit_action_id,
        ]
        .iter()
        .any(|&id| id <= 0)
        || current.upload.id == current.submit.id
        || !is_sha256(current.manifest_sha256)
        || !is_sha256(current.review_page_sha256)
        || current != approved
    {
        return Err("invalid or stale synthetic intent or approval revisions");
    }
    if let Some(s) = source {
        if s.current.owner_agent != current.owner_agent
            || s.current.candidate_version != current.candidate_version
            || s.current.resume_version != current.resume_version
        {
            return Err("upstream source candidate or résumé does not match the intent");
        }
        validate_application_review(s.current, s.fields, s.snapshot)?;
    }
    let action = ApplicationAction {
        draft_id: current.intent_id,
        action_id: current.submit_action_id,
    };
    receipt
        .map(|r| validate_application_receipt(action, r))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::{Observation, Receipt};
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const K: IntentReview<'_> = IntentReview {
        owner_agent: 0,
        fixture_id: 1,
        intent_id: 2,
        candidate_version: 3,
        resume_version: 4,
        manifest_sha256: SHA,
        review_page_sha256: SHA,
        upload: Approval { id: 5, revision: 1 },
        submit: Approval { id: 6, revision: 1 },
        submit_action_id: 8,
    };
    const R: ApplicationReceipt<'_> = ApplicationReceipt {
        action: ApplicationAction {
            draft_id: 2,
            action_id: 8,
        },
        observed_at: 10,
        observed: Observation::DispatchedUnknown,
    };
    #[test]
    fn missing_unknown_and_verified_receipts_stay_separate() {
        assert_eq!(validate_intent_review(K, K, None, None), Ok(None));
        assert_eq!(
            validate_intent_review(K, K, None, Some(R)),
            Ok(Some(ReceiptState::DispatchedUnknown))
        );
        let observed = Observation::VerifiedSuccess(Receipt {
            action_id: 8,
            receipt_id: "fixture-receipt",
        });
        let verified = ApplicationReceipt { observed, ..R };
        assert_eq!(
            validate_intent_review(K, K, None, Some(verified)),
            Ok(Some(ReceiptState::VerifiedSuccess))
        );
    }
    #[test]
    fn rejects_reused_approval_and_stale_resume_or_revision() {
        let submit = Approval {
            revision: 2,
            ..K.submit
        };
        for k in [
            IntentReview {
                submit: K.upload,
                ..K
            },
            IntentReview { submit, ..K },
            IntentReview {
                resume_version: 5,
                ..K
            },
        ] {
            assert!(validate_intent_review(K, k, None, Some(R)).is_err());
        }
    }
    #[test]
    fn validates_optional_pinned_upstream_scope_without_using_it_as_fixture_destination() {
        use crate::application_review_snapshot::ReviewedField;
        use crate::ats_field_descriptor::FieldKind;
        use crate::browser_destination::Destination;
        let binding = ApplicationBinding {
            owner_agent: 0,
            draft_id: 20,
            draft_revision: 1,
            candidate_version: K.candidate_version,
            resume_version: K.resume_version,
            source_observation: 1,
            destination: Destination {
                hostname: "example.test",
                port: 443,
                path: "/jobs",
            },
        };
        let fields = [FieldDescriptor {
            id: "name",
            label: "Name",
            required: true,
            kind: FieldKind::Text,
        }];
        let reviewed = [ReviewedField {
            id: "name",
            confirmed: true,
        }];
        let source = |current| SourceReview {
            current,
            fields: &fields,
            snapshot: ReviewSnapshot {
                binding,
                reviewed_fields: &reviewed,
            },
        };
        assert_eq!(
            validate_intent_review(K, K, Some(source(binding)), None),
            Ok(None)
        );
        let changed = ApplicationBinding {
            candidate_version: 10,
            ..binding
        };
        assert!(validate_intent_review(K, K, Some(source(changed)), None).is_err());
    }
}
