//! Check pinned metadata and supplied policy evidence; does not decide licensing.

use crate::browser_destination::{Destination, display_destination};
use crate::browser_observation_revision::is_sha256;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    Network,
    LocalFiles,
    Process,
    Database,
    Rendering,
    Compute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin<'a> {
    pub name: &'a str,
    pub version: &'a str,
    pub source_url: &'a str,
    pub source_sha256: &'a str,
    pub license_id: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review<'a> {
    pub pin: Pin<'a>,
    pub provenance_id: i64,
    pub license_evidence_id: i64,
    pub capability_evidence_id: i64,
    pub capabilities: &'a [Capability],
    pub mandatory_paid_dependency: bool,
}

// Stable exact releases and full lowercase Git object IDs only.
fn pinned_version(version: &str) -> bool {
    if matches!(version.len(), 40 | 64)
        && version
            .bytes()
            .all(|b| b.is_ascii_digit() || b"abcdef".contains(&b))
    {
        return true;
    }
    if version.len() > 64 {
        return false;
    }
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    (0..3).all(|_| {
        parts.next().is_some_and(|p| {
            !p.is_empty()
                && (p.len() == 1 || !p.starts_with('0'))
                && p.bytes().all(|b| b.is_ascii_digit())
        })
    }) && parts.next().is_none()
}

pub fn validate_dependency_review(
    expected: Pin<'_>,
    review: Review<'_>,
    allowed_licenses: &[&str],
    required: &[Capability],
) -> Result<(), &'static str> {
    let token = |s: &str| {
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
    };
    if !token(expected.name)
        || !pinned_version(expected.version)
        || !token(expected.license_id)
        || !is_sha256(expected.source_sha256)
        || expected.source_url.len() > 2309
        || !(1..=32).contains(&allowed_licenses.len())
        || !allowed_licenses.iter().all(|s| token(s))
        || !allowed_licenses.contains(&expected.license_id)
        || expected != review.pin
        || [
            review.provenance_id,
            review.license_evidence_id,
            review.capability_evidence_id,
        ]
        .iter()
        .any(|&id| id <= 0)
        || review.mandatory_paid_dependency
    {
        return Err("missing pinned, approved and non-mandatory-paid dependency evidence");
    }
    let rest = expected
        .source_url
        .strip_prefix("https://")
        .ok_or("source must use HTTPS")?;
    let path_at = rest
        .find('/')
        .ok_or("source requires a repository or package path")?;
    let (hostname, path) = rest.split_at(path_at);
    let dest = display_destination(Destination {
        hostname,
        port: 443,
        path,
    })?;
    if path == "/" || &dest.origin["https://".len()..] != hostname {
        return Err("source must be canonical with a repository or package path");
    }
    if required.len() > 6 || review.capabilities.len() > 6 {
        return Err("too many capabilities");
    }
    let found: BTreeSet<_> = review.capabilities.iter().copied().collect();
    let need: BTreeSet<_> = required.iter().copied().collect();
    if found.len() != review.capabilities.len() || need.len() != required.len() || found != need {
        return Err("capabilities must match the exact reviewed set");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: Pin<'_> = Pin {
        name: "formatter",
        version: "1.2.3",
        source_url: "https://example.test/repo",
        source_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        license_id: "MIT",
    };
    const CAP: &[Capability] = &[Capability::Rendering];
    const R: Review<'_> = Review {
        pin: P,
        provenance_id: 1,
        license_evidence_id: 2,
        capability_evidence_id: 3,
        capabilities: CAP,
        mandatory_paid_dependency: false,
    };
    #[test]
    fn requires_exact_pin_and_capabilities() {
        assert_eq!(validate_dependency_review(P, R, &["MIT"], CAP), Ok(()));
        assert!(validate_dependency_review(P, R, &["Apache-2.0"], CAP).is_err());
        assert!(validate_dependency_review(P, R, &["MIT"], &[Capability::Network]).is_err());
    }
    #[test]
    fn rejects_unpinned_or_paid_requirements_and_missing_evidence() {
        for version in ["latest", "^1.2.3", "1.2.3-", "01.2.3"] {
            let p = Pin { version, ..P };
            assert!(validate_dependency_review(p, Review { pin: p, ..R }, &["MIT"], CAP).is_err());
        }
        let paid = Review {
            mandatory_paid_dependency: true,
            ..R
        };
        assert!(validate_dependency_review(P, paid, &["MIT"], CAP).is_err());
        let missing = Review {
            license_evidence_id: 0,
            ..R
        };
        assert!(validate_dependency_review(P, missing, &["MIT"], CAP).is_err());
    }
}
