//! Compare an exact owner-reviewed HTTPS origin and scope, not network safety.
use crate::browser_profile_identity::validate_origin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    PublicReadOnly,
    FormAction { action_review_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OriginReview<'a> {
    pub owner: i64,
    pub review_id: i64,
    pub origin: &'a str,
    pub issued_at: i64,
    pub expires_at: i64,
    pub scope: Scope,
    pub approved: bool,
}

pub fn validate_origin_review(
    owner: i64,
    now: i64,
    exact_origin: &str,
    required: Scope,
    review: OriginReview<'_>,
) -> Result<(), &'static str> {
    validate_origin(exact_origin)?;
    if owner < 0
        || review.owner != owner
        || review.review_id <= 0
        || review.origin != exact_origin
        || !review.approved
        || review.issued_at < 0
        || now < review.issued_at
        || now >= review.expires_at
        || required != review.scope
        || matches!(required, Scope::FormAction { action_review_id } if action_review_id <= 0)
    {
        return Err("origin review is stale, malformed, or out of scope");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: OriginReview<'_> = OriginReview {
        owner: 0,
        review_id: 2,
        origin: "https://example.test",
        issued_at: 5,
        expires_at: 10,
        scope: Scope::PublicReadOnly,
        approved: true,
    };
    #[test]
    fn checks_owner_exact_origin_and_expiry_boundary() {
        assert_eq!(validate_origin_review(0, 5, R.origin, R.scope, R), Ok(()));
        assert!(validate_origin_review(0, 10, R.origin, R.scope, R).is_err());
        assert!(validate_origin_review(1, 9, R.origin, R.scope, R).is_err());
    }
    #[test]
    fn rejects_read_to_form_escalation_and_noncanonical_origins() {
        let form = Scope::FormAction {
            action_review_id: 3,
        };
        assert!(validate_origin_review(0, 9, R.origin, form, R).is_err());
        for origin in [
            "https://EXAMPLE.test",
            "https://example.test:443",
            "https://example.test/",
        ] {
            assert!(
                validate_origin_review(0, 9, origin, R.scope, OriginReview { origin, ..R })
                    .is_err()
            );
        }
    }
}
