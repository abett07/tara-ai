//! Inert external application review, not submission permission or a receipt generator.
use crate::application_receipt_record::{
    ApplicationAction, ApplicationReceipt, validate_application_receipt,
};
use crate::browser_destination::{Destination, display_destination};
use crate::browser_receipt_state::ReceiptState;
use crate::browser_transfer_meta::{TransferDirection, TransferMetadata, validate_transfer};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Missing,
    CandidateVersion(i64),
    ExplicitUserAnswer(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldSource<'a> {
    pub field_id: &'a str,
    pub source: Source,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review<'a> {
    pub owner: i64,
    pub draft_id: i64,
    pub employer: &'a str,
    pub job: &'a str,
    pub destination: Destination<'a>,
    pub fields: &'a [FieldSource<'a>],
    pub attachment: Option<TransferMetadata<'a>>,
    pub final_approval: Option<(i64, i64)>, // approval ID, action ID
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card<'a> {
    pub review: Review<'a>,
    pub receipt: Option<ReceiptState>,
}
pub fn application_card<'a>(
    owner: i64,
    review: Review<'a>,
    receipt: Option<ApplicationReceipt<'_>>,
) -> Result<Card<'a>, &'static str> {
    let label = |s: &str| {
        (1..=160).contains(&s.len()) && !s.trim().is_empty() && !s.chars().any(char::is_control)
    };
    let dest = display_destination(review.destination)?;
    if owner < 0
        || owner != review.owner
        || review.draft_id <= 0
        || !label(review.employer)
        || !label(review.job)
        || dest.origin.strip_prefix("https://") != Some(review.destination.hostname)
        || review.fields.len() > 64
    {
        return Err("invalid scoped application review");
    }
    if let Some(m) = review.attachment {
        validate_transfer(&m)?;
        if m.direction != TransferDirection::Upload {
            return Err("wrong attachment direction");
        }
    }
    let mut ids = BTreeSet::new();
    for f in review.fields {
        if !(1..=64).contains(&f.field_id.len())
            || !f
                .field_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
            || !ids.insert(f.field_id)
            || matches!(f.source, Source::CandidateVersion(id) | Source::ExplicitUserAnswer(id) if id <= 0)
        {
            return Err("invalid field source reference");
        }
    }
    let status = match (review.final_approval, receipt) {
        (Some((approval, action_id)), r) if approval > 0 && action_id > 0 => r
            .map(|r| {
                validate_application_receipt(
                    ApplicationAction {
                        draft_id: review.draft_id,
                        action_id,
                    },
                    r,
                )
            })
            .transpose(),
        (None, None) => Ok(None),
        _ => Err("receipt lacks a matching final review"),
    }?;
    Ok(Card {
        review,
        receipt: status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::Observation;
    const R: Review<'_> = Review {
        owner: 0,
        draft_id: 4,
        employer: "Example Employer",
        job: "Fixture Role",
        destination: Destination {
            hostname: "example.test",
            port: 443,
            path: "/apply",
        },
        fields: &[FieldSource {
            field_id: "name",
            source: Source::Missing,
        }],
        attachment: None,
        final_approval: Some((1, 2)),
    };
    const E: ApplicationReceipt<'_> = ApplicationReceipt {
        action: ApplicationAction {
            draft_id: 4,
            action_id: 2,
        },
        observed_at: 9,
        observed: Observation::DispatchedUnknown,
    };
    #[test]
    fn approval_is_not_a_receipt_and_unknown_remains_unknown() {
        assert_eq!(
            application_card(0, R, None),
            Ok(Card {
                review: R,
                receipt: None
            })
        );
        assert_eq!(
            application_card(0, R, Some(E)).unwrap().receipt,
            Some(ReceiptState::DispatchedUnknown)
        );
    }
    #[test]
    fn rejects_foreign_receipt_or_absent_final_approval() {
        assert!(application_card(1, R, Some(E)).is_err());
        assert!(
            application_card(
                0,
                Review {
                    final_approval: None,
                    ..R
                },
                Some(E)
            )
            .is_err()
        );
        assert!(application_card(0, Review { draft_id: 5, ..R }, Some(E)).is_err());
    }
}
