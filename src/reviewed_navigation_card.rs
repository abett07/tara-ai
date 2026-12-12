//! Show the exact reviewed destination, not permission to navigate.
use crate::browser_destination::{Destination, display_destination};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    PublicReadOnly,
    SeparateActionReview,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Proposed,
    Approved,
    Blocked,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Navigation<'a> {
    pub owner: i64,
    pub review_id: i64,
    pub destination: Destination<'a>,
    pub scope: Scope,
    pub expires_at: i64,
    pub state: State,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Card<'a> {
    pub review: Navigation<'a>,
    pub exact_url: String,
    pub expired: bool,
}

pub fn navigation_card(
    owner: i64,
    now: i64,
    review: Navigation<'_>,
) -> Result<Card<'_>, &'static str> {
    if owner < 0
        || review.owner != owner
        || review.review_id <= 0
        || now < 0
        || review.expires_at <= 0
    {
        return Err("invalid navigation review");
    }
    let d = display_destination(review.destination)?;
    if d.origin.strip_prefix("https://") != Some(review.destination.hostname) {
        return Err("destination must already be canonical");
    }
    Ok(Card {
        review,
        exact_url: format!("{}{}", d.origin, d.path),
        expired: now >= review.expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: Navigation<'_> = Navigation {
        owner: 0,
        review_id: 4,
        destination: Destination {
            hostname: "example.test",
            port: 443,
            path: "/work",
        },
        scope: Scope::PublicReadOnly,
        expires_at: 10,
        state: State::Approved,
    };
    #[test]
    fn exact_display_keeps_historical_approval_separate_from_expiry() {
        let c = navigation_card(0, 10, R).unwrap();
        assert_eq!(c.exact_url, "https://example.test/work");
        assert!(c.expired);
        assert_eq!(c.review.state, State::Approved);
    }
    #[test]
    fn rejects_foreign_and_noncanonical_destinations() {
        assert!(navigation_card(1, 9, R).is_err());
        let d = Destination {
            hostname: "EXAMPLE.test",
            ..R.destination
        };
        assert!(
            navigation_card(
                0,
                9,
                Navigation {
                    destination: d,
                    ..R
                }
            )
            .is_err()
        );
    }
}
