//! Validate supplied redirect proof. No network, DNS, or egress decisions.
use crate::browser_destination::{Destination, display_destination};
use crate::browser_origin_allowlist_review::{OriginReview, Scope, validate_origin_review};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Navigation {
    pub owner: i64,
    pub id: i64,
    pub revision: i64,
    pub initial_review_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peer<'a> {
    PublicPinned {
        evidence_id: i64,
        navigation: Navigation,
        destination: Destination<'a>,
    },
    Private,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hop<'a> {
    pub navigation: Navigation,
    pub sequence: u8,
    pub from: Destination<'a>,
    pub to: Destination<'a>,
    pub review: Option<OriginReview<'a>>,
    pub peer: Peer<'a>,
}

fn exact_url(d: Destination<'_>) -> Result<(String, String), &'static str> {
    let v = display_destination(d)?;
    if v.origin.strip_prefix("https://") != Some(d.hostname) {
        return Err("noncanonical hop");
    }
    Ok((format!("{}{}", v.origin, v.path), v.origin))
}

pub fn validate_redirect_chain(
    expected: Navigation,
    start: Destination<'_>,
    now: i64,
    expected_hops: u8,
    hops: &[Hop<'_>],
) -> Result<(), &'static str> {
    if expected.owner < 0
        || expected.id <= 0
        || expected.revision <= 0
        || expected.initial_review_id <= 0
        || now < 0
        || expected_hops > 10
        || usize::from(expected_hops) != hops.len()
    {
        return Err("invalid navigation or missing redirect observations");
    }
    let mut current = exact_url(start)?.0;
    let mut visited = BTreeSet::from([current.clone()]);
    let mut reviews = BTreeSet::from([expected.initial_review_id]);
    let mut evidence = BTreeSet::new();
    for (index, h) in hops.iter().enumerate() {
        if h.navigation != expected
            || usize::from(h.sequence) != index + 1
            || exact_url(h.from)?.0 != current
        {
            return Err("unscoped, discontinuous, or unverified redirect");
        }
        let (url, origin) = exact_url(h.to)?;
        if !matches!(h.peer, Peer::PublicPinned { evidence_id, navigation, destination }
            if navigation == expected && destination == h.to && evidence_id > 0 && evidence.insert(evidence_id))
        {
            return Err("private, unknown, reused or misbound redirect peer evidence");
        }
        let review = h.review.ok_or("redirect requires its own origin review")?;
        validate_origin_review(expected.owner, now, &origin, Scope::PublicReadOnly, review)?;
        if !visited.insert(url.clone()) || !reviews.insert(review.review_id) {
            return Err("redirect loop or reused approval");
        }
        current = url;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const N: Navigation = Navigation {
        owner: 0,
        id: 1,
        revision: 2,
        initial_review_id: 3,
    };
    const A: Destination<'_> = Destination {
        hostname: "example.test",
        port: 443,
        path: "/start",
    };
    const H: Hop<'_> = Hop {
        navigation: N,
        sequence: 1,
        from: A,
        to: Destination { path: "/end", ..A },
        review: Some(OriginReview {
            owner: 0,
            review_id: 4,
            origin: "https://example.test",
            issued_at: 3,
            expires_at: 10,
            scope: Scope::PublicReadOnly,
            approved: true,
        }),
        peer: Peer::PublicPinned {
            evidence_id: 5,
            navigation: N,
            destination: Destination { path: "/end", ..A },
        },
    };
    #[test]
    fn requires_exact_revision_and_independently_reviewed_complete_chain() {
        assert_eq!(validate_redirect_chain(N, A, 5, 1, &[H]), Ok(()));
        assert!(validate_redirect_chain(N, A, 5, 2, &[H]).is_err());
        assert!(validate_redirect_chain(Navigation { revision: 3, ..N }, A, 5, 1, &[H]).is_err());
    }
    #[test]
    fn rejects_unverified_or_private_peer_missing_review_and_loop() {
        let wrong_peer = Peer::PublicPinned {
            evidence_id: 5,
            navigation: N,
            destination: A,
        };
        assert!(
            validate_redirect_chain(
                N,
                A,
                5,
                1,
                &[Hop {
                    peer: wrong_peer,
                    ..H
                }]
            )
            .is_err()
        );
        for h in [
            Hop {
                peer: Peer::Unknown,
                ..H
            },
            Hop {
                peer: Peer::Private,
                ..H
            },
            Hop { review: None, ..H },
            Hop {
                to: A,
                peer: Peer::PublicPinned {
                    evidence_id: 5,
                    navigation: N,
                    destination: A,
                },
                ..H
            },
        ] {
            assert!(validate_redirect_chain(N, A, 5, 1, &[h]).is_err());
        }
    }
}
