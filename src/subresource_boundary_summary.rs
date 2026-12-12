//! Summarize supplied subresource decisions, not external isolation or coverage.
use crate::browser_boundary_evidence::{Assessment, Scope};
use crate::browser_observation_revision::is_sha256;
use crate::browser_profile_identity::validate_origin;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResourceClass {
    Script,
    Style,
    Image,
    Font,
    Fetch,
    Frame,
    ServiceWorker,
    WebSocket,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub allowed: u32,
    pub blocked: u32,
    pub unknown: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub assessment: Assessment<'a>,
    pub class: ResourceClass,
    /// Missing counts do not represent zero observed requests.
    pub counts: Option<Counts>,
}

pub fn boundary_summary<'a>(
    expected: Assessment<'a>,
    rows: &[Row<'a>],
) -> Result<Vec<Row<'a>>, &'static str> {
    if expected.id <= 0 || !is_sha256(expected.build_sha256) || rows.len() > 9 {
        return Err("invalid assessment");
    }
    match expected.scope {
        Scope::SyntheticFixture(id) if id <= 0 => return Err("invalid fixture scope"),
        Scope::ExternalOrigin(origin) => validate_origin(origin)?,
        _ => {}
    }
    let mut ordered = BTreeMap::new();
    for &r in rows {
        if r.assessment != expected
            || ordered.insert(r.class, r).is_some()
            || r.counts.is_some_and(|c| {
                u64::from(c.allowed) + u64::from(c.blocked) + u64::from(c.unknown) > 10_000
            })
        {
            return Err("foreign, duplicate or out-of-bounds resource counts");
        }
    }
    Ok(ordered.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Assessment<'_> = Assessment {
        id: 1,
        scope: Scope::SyntheticFixture(2),
        build_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    const R: Row<'_> = Row {
        assessment: A,
        class: ResourceClass::Fetch,
        counts: None,
    };
    #[test]
    fn preserves_unobserved_counts_separately_from_unknown_requests() {
        let t = Row {
            class: ResourceClass::Script,
            counts: Some(Counts {
                allowed: 0,
                blocked: 1,
                unknown: 2,
            }),
            ..R
        };
        assert_eq!(boundary_summary(A, &[R, t]), Ok(vec![t, R]));
    }
    #[test]
    fn rejects_cross_scope_duplicate_and_unbounded_counts() {
        let external = Assessment {
            scope: Scope::ExternalOrigin("https://example.test"),
            ..A
        };
        assert!(boundary_summary(external, &[R]).is_err());
        assert!(boundary_summary(A, &[R, R]).is_err());
        let invalid = Row {
            counts: Some(Counts {
                allowed: u32::MAX,
                blocked: 0,
                unknown: 1,
            }),
            ..R
        };
        assert!(boundary_summary(A, &[invalid]).is_err());
    }
}
