//! Bind an explicit standalone-to-owned grant review; never transfer a grant.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding<'a> {
    pub source_grant_id: i64,
    pub source_revision: i64,
    /// Opaque record identity, never a client ID, token, credential path or email.
    pub opaque_binding: &'a str,
    pub target_owner: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review<'a> {
    pub binding: Binding<'a>,
    pub review_id: i64,
    pub approved: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer<'a> {
    pub binding: Binding<'a>,
    pub review_id: i64,
    pub owned_grant_id: i64,
    pub evidence_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NoRecordedTransfer,
    Consumed { owned_grant_id: i64 },
}

pub fn review_adoption(
    current: Binding<'_>,
    review: Review<'_>,
    observed: &[Transfer<'_>],
) -> Result<Status, &'static str> {
    let x = current.opaque_binding;
    if current.source_grant_id <= 0
        || current.source_revision <= 0
        || current.target_owner < 0
        || !(1..=128).contains(&x.len())
        || !x
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        || current != review.binding
        || review.review_id <= 0
        || !review.approved
    {
        return Err("stale, invalid, or unapproved transfer review");
    }
    match observed {
        [] => Ok(Status::NoRecordedTransfer),
        [t] if t.binding == current
            && t.review_id == review.review_id
            && t.owned_grant_id > 0
            && t.evidence_id > 0 =>
        {
            Ok(Status::Consumed {
                owned_grant_id: t.owned_grant_id,
            })
        }
        _ => Err("ambiguous or mismatched transfer receipt"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const B: Binding<'_> = Binding {
        source_grant_id: 1,
        source_revision: 2,
        opaque_binding: "old_record_3",
        target_owner: 0,
    };
    const R: Review<'_> = Review {
        binding: B,
        review_id: 3,
        approved: true,
    };
    const T: Transfer<'_> = Transfer {
        binding: B,
        review_id: 3,
        owned_grant_id: 4,
        evidence_id: 5,
    };
    #[test]
    fn approval_is_not_transfer_and_single_exact_receipt_is_consumed() {
        assert_eq!(review_adoption(B, R, &[]), Ok(Status::NoRecordedTransfer));
        assert_eq!(
            review_adoption(B, R, &[T]),
            Ok(Status::Consumed { owned_grant_id: 4 })
        );
        assert!(review_adoption(B, R, &[T, T]).is_err());
    }
    #[test]
    fn rejects_wrong_owner_source_revision_and_missing_explicit_review() {
        assert!(
            review_adoption(
                Binding {
                    target_owner: 1,
                    ..B
                },
                R,
                &[T]
            )
            .is_err()
        );
        assert!(
            review_adoption(
                Binding {
                    source_revision: 3,
                    ..B
                },
                R,
                &[]
            )
            .is_err()
        );
        assert!(
            review_adoption(
                B,
                Review {
                    approved: false,
                    ..R
                },
                &[]
            )
            .is_err()
        );
    }
}
