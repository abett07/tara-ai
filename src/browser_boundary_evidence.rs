//! Classify exact supplied isolation evidence, not network policy or permissions.

use crate::browser_observation_revision::is_sha256;
use crate::browser_profile_identity::validate_origin;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope<'a> {
    SyntheticFixture(i64),
    ExternalOrigin(&'a str),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assessment<'a> {
    pub id: i64,
    pub scope: Scope<'a>,
    pub build_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Check {
    DnsIpPinning,
    Redirects,
    Subresources,
    ServiceWorkers,
    WebSockets,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    Unverified,
    Passed(i64),
    Failed(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence<'a> {
    pub assessment: Assessment<'a>,
    pub check: Check,
    pub observed: Observation,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Incomplete,
    ObservedFailure,
    AllRequiredChecksObserved,
}

pub fn classify_boundaries(
    a: Assessment<'_>,
    rows: &[Evidence<'_>],
) -> Result<Coverage, &'static str> {
    if a.id <= 0 || !is_sha256(a.build_sha256) || rows.len() > 5 {
        return Err("invalid assessment");
    }
    match a.scope {
        Scope::SyntheticFixture(id) if id <= 0 => return Err("invalid fixture"),
        Scope::ExternalOrigin(origin) => validate_origin(origin)?,
        _ => {}
    }
    let mut seen = BTreeSet::new();
    let mut passed = 0;
    let mut failed = false;
    for r in rows {
        if r.assessment != a || !seen.insert(r.check) {
            return Err("foreign or repeated check");
        }
        match r.observed {
            Observation::Passed(id) if id > 0 => passed += 1,
            Observation::Failed(id) if id > 0 => failed = true,
            Observation::Unverified => {}
            _ => return Err("observed result requires evidence"),
        }
    }
    Ok(if failed {
        Coverage::ObservedFailure
    } else if passed == 5 {
        Coverage::AllRequiredChecksObserved
    } else {
        Coverage::Incomplete
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Assessment<'_> = Assessment {
        id: 1,
        scope: Scope::SyntheticFixture(1),
        build_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    fn rows() -> [Evidence<'static>; 5] {
        use Check::*;
        [
            DnsIpPinning,
            Redirects,
            Subresources,
            ServiceWorkers,
            WebSockets,
        ]
        .map(|check| Evidence {
            assessment: A,
            check,
            observed: Observation::Passed(1),
        })
    }
    #[test]
    fn requires_all_five_observed_checks() {
        let mut r = rows();
        assert_eq!(
            classify_boundaries(A, &r),
            Ok(Coverage::AllRequiredChecksObserved)
        );
        assert_eq!(classify_boundaries(A, &r[..4]), Ok(Coverage::Incomplete));
        r[4].observed = Observation::Unverified;
        assert_eq!(classify_boundaries(A, &r), Ok(Coverage::Incomplete));
    }
    #[test]
    fn keeps_failure_and_cannot_relabel_fixture_evidence_as_external() {
        let mut r = rows();
        r[2].observed = Observation::Failed(1);
        assert_eq!(classify_boundaries(A, &r), Ok(Coverage::ObservedFailure));
        let external = Assessment {
            scope: Scope::ExternalOrigin("https://example.test"),
            ..A
        };
        assert!(classify_boundaries(external, &r).is_err());
    }
}
