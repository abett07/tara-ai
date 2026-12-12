//! Validate bounded observations, not browser dispatch or policy enforcement.
use crate::browser_boundary_evidence::{Assessment, Scope};
use crate::browser_observation_revision::is_sha256;
use crate::browser_profile_identity::validate_origin;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin<'a> {
    Https(&'a str),
    Fixture(i64),
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Script,
    Style,
    Image,
    Font,
    Frame,
    Fetch,
    ServiceWorker,
    WebSocket,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    AllowedRead { evidence_id: i64 },
    Blocked { evidence_id: i64 },
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resource<'a> {
    pub assessment: Assessment<'a>,
    pub request_id: i64,
    pub origin: Origin<'a>,
    pub kind: Kind,
    pub method: Method,
    pub decision: Decision,
}

pub fn validate_subresources(
    expected: Assessment<'_>,
    rows: &[Resource<'_>],
) -> Result<(), &'static str> {
    if expected.id <= 0 || !is_sha256(expected.build_sha256) || rows.len() > 128 {
        return Err("invalid subresource assessment");
    }
    match expected.scope {
        Scope::ExternalOrigin(o) => validate_origin(o)?,
        Scope::SyntheticFixture(id) if id <= 0 => return Err("invalid fixture identity"),
        _ => {}
    }
    let mut seen = BTreeSet::new();
    for r in rows {
        if r.assessment != expected || r.request_id <= 0 || !seen.insert(r.request_id) {
            return Err("invalid, duplicate or foreign resource record");
        }
        match r.origin {
            Origin::Https(o) => validate_origin(o)?,
            Origin::Fixture(id) if id <= 0 => return Err("invalid fixture origin"),
            _ => {}
        }
        let same_origin = match (expected.scope, r.origin) {
            (Scope::ExternalOrigin(a), Origin::Https(b)) => a == b,
            (Scope::SyntheticFixture(a), Origin::Fixture(b)) => a == b,
            _ => false,
        };
        match r.decision {
            Decision::AllowedRead { evidence_id }
                if evidence_id > 0
                    && same_origin
                    && matches!(r.method, Method::Get | Method::Head)
                    && !matches!(r.kind, Kind::ServiceWorker | Kind::WebSocket) => {}
            Decision::Blocked { evidence_id } if evidence_id > 0 => {}
            Decision::Unknown => {}
            _ => return Err("decision outside this read-only evidence contract"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Assessment<'_> = Assessment {
        id: 1,
        scope: Scope::SyntheticFixture(2),
        build_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    const R: Resource<'_> = Resource {
        assessment: A,
        request_id: 1,
        origin: Origin::Fixture(2),
        kind: Kind::Script,
        method: Method::Get,
        decision: Decision::AllowedRead { evidence_id: 3 },
    };
    #[test]
    fn allowed_read_requires_explicit_same_origin_and_safe_kind() {
        assert_eq!(validate_subresources(A, &[R]), Ok(()));
        for r in [
            Resource {
                origin: Origin::Unknown,
                ..R
            },
            Resource {
                method: Method::Post,
                ..R
            },
            Resource {
                kind: Kind::ServiceWorker,
                ..R
            },
        ] {
            assert!(validate_subresources(A, &[r]).is_err());
        }
    }
    #[test]
    fn retains_blocked_and_unknown_observations_without_counting_them_as_allowed() {
        let blocked = Resource {
            origin: Origin::Https("https://example.test"),
            decision: Decision::Blocked { evidence_id: 4 },
            ..R
        };
        let unknown = Resource {
            request_id: 2,
            origin: Origin::Unknown,
            decision: Decision::Unknown,
            ..R
        };
        assert_eq!(validate_subresources(A, &[blocked, unknown]), Ok(()));
        assert!(validate_subresources(A, &[unknown, unknown]).is_err());
    }
}
