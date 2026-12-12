//! Exact syntactic navigation review. Not a browser, DNS or egress check.

use crate::browser_destination::{Destination, display_destination};
use crate::browser_profile_identity::validate_origin;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionRevision {
    pub agent_id: i64,
    pub profile_id: i64,
    pub profile_revision: i64,
    pub session_id: i64,
    pub session_revision: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Ready,
    Closed,
    Paused,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavigationReview<'a> {
    pub binding: SessionRevision,
    pub origin: &'a str,
    pub exact_url: &'a str,
    pub approved: bool,
}

pub fn validate_navigation(
    current: SessionRevision,
    state: SessionState,
    requested_url: &str,
    allowed_origins: &[&str],
    review: NavigationReview<'_>,
) -> Result<(), &'static str> {
    if state != SessionState::Ready
        || !review.approved
        || current != review.binding
        || current.agent_id < 0
        || [
            current.profile_id,
            current.profile_revision,
            current.session_id,
            current.session_revision,
        ]
        .into_iter()
        .any(|x| x <= 0)
        || requested_url.len() > 2309
        || requested_url != review.exact_url
        || !(1..=32).contains(&allowed_origins.len())
    {
        return Err("navigation is unapproved, stale, unavailable, or over bounds");
    }
    validate_origin(review.origin)?;
    let mut allowlist = BTreeSet::new();
    for &o in allowed_origins {
        validate_origin(o)?;
        if !allowlist.insert(o) {
            return Err("duplicate allowed origin");
        }
    }
    if !allowlist.contains(review.origin) {
        return Err("origin is outside the allowed set");
    }
    let path = requested_url
        .strip_prefix(review.origin)
        .ok_or("URL has a different origin")?;
    display_destination(Destination {
        hostname: &review.origin["https://".len()..],
        port: 443,
        path,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ORIGIN: &str = "https://example.test";
    const BINDING: SessionRevision = SessionRevision {
        agent_id: 0,
        profile_id: 8,
        profile_revision: 2,
        session_id: 4,
        session_revision: 6,
    };
    const R: NavigationReview<'_> = NavigationReview {
        binding: BINDING,
        origin: ORIGIN,
        exact_url: "https://example.test/jobs/1",
        approved: true,
    };
    #[test]
    fn requires_exact_target_current_revision_and_approval() {
        let call = |binding, state, origins: &[&str], review| {
            validate_navigation(binding, state, R.exact_url, origins, review)
        };
        let ready = SessionState::Ready;
        let origins = &[ORIGIN];
        let stale = SessionRevision {
            session_revision: 5,
            ..BINDING
        };
        let unapproved = NavigationReview {
            approved: false,
            ..R
        };
        assert_eq!(call(BINDING, ready, origins, R), Ok(()));
        assert!(call(BINDING, SessionState::Unknown, origins, R).is_err());
        assert!(call(BINDING, ready, origins, unapproved).is_err());
        assert!(call(stale, ready, origins, R).is_err());
        assert!(call(BINDING, ready, &["https://other.test"], R).is_err());
    }

    #[test]
    fn rejects_ambiguous_authority_paths_and_embedded_secrets() {
        for url in [
            "https://example.test.evil.test/",
            "https://example.test@evil.test/",
            "https://example.test:443/",
            "https://example.test/a/../b",
            "https://example.test/%2e",
            "https://example.test/?key=private",
            "https://example.test/#data",
            r"https://example.test\wrong.test/a",
        ] {
            let r = NavigationReview {
                exact_url: url,
                ..R
            };
            assert!(
                validate_navigation(BINDING, SessionState::Ready, url, &[ORIGIN], r).is_err(),
                "{url}"
            );
        }
    }
}
