//! Pure browser profile identity and exclusive-lease check. No storage or cookies.

use crate::browser_destination::{Destination, display_destination};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileMode {
    Persistent,
    Ephemeral { session_id: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile<'a> {
    pub agent_id: i64,
    pub profile_id: i64,
    pub origin: &'a str,
    pub revision: i64,
    pub mode: ProfileMode,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub agent_id: i64,
    pub profile_id: i64,
    pub profile_revision: i64,
    pub session_id: i64,
    pub lease_id: i64,
    pub expires_at: i64,
}

pub fn validate_origin(origin: &str) -> Result<(), &'static str> {
    let hostname = origin
        .strip_prefix("https://")
        .ok_or("expected HTTPS origin")?;
    if display_destination(Destination {
        hostname,
        port: 443,
        path: "/",
    })?
    .origin
        != origin
    {
        return Err("expected canonical HTTPS origin");
    }
    Ok(())
}

/// Supply all authoritative lease records for this profile. A valid snapshot
/// is not a lock; persistence must check exclusivity in the claim transaction.
pub fn validate_profile_reuse(
    expected: Profile<'_>,
    current: Profile<'_>,
    requested: Lease,
    leases: &[Lease],
    now: i64,
) -> Result<(), &'static str> {
    validate_origin(current.origin)?;
    if expected != current
        || current.agent_id < 0
        || current.profile_id <= 0
        || current.revision <= 0
        || now < 0
        || leases.len() > 32
    {
        return Err("wrong owner, stale profile or invalid scope");
    }
    let valid_lease = |l: Lease| {
        l.agent_id == current.agent_id
            && l.profile_id == current.profile_id
            && l.profile_revision > 0
            && l.session_id > 0
            && l.lease_id > 0
            && l.expires_at >= 0
    };
    if !valid_lease(requested)
        || requested.profile_revision != current.revision
        || requested.expires_at <= now
        || matches!(current.mode, ProfileMode::Ephemeral { session_id } if session_id != requested.session_id)
    {
        return Err("invalid requested lease or ephemeral session");
    }
    let mut active = None;
    let mut ids = std::collections::BTreeSet::new();
    for &l in leases {
        if !valid_lease(l) || !ids.insert(l.lease_id) {
            return Err("invalid lease ledger");
        }
        if l.expires_at > now && active.replace(l).is_some() {
            return Err("more than one active profile lease");
        }
    }
    if active != Some(requested) {
        return Err("requested lease is not the current exclusive lease");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: Profile<'_> = Profile {
        agent_id: 0,
        profile_id: 8,
        origin: "https://example.test",
        revision: 1,
        mode: ProfileMode::Persistent,
    };
    const L: Lease = Lease {
        agent_id: 0,
        profile_id: 8,
        profile_revision: 1,
        session_id: 2,
        lease_id: 1,
        expires_at: 10,
    };
    #[test]
    fn requires_exact_live_exclusive_lease() {
        let other = Lease {
            lease_id: 2,
            session_id: 3,
            ..L
        };
        assert_eq!(validate_profile_reuse(P, P, L, &[L], 9), Ok(()));
        assert!(validate_profile_reuse(P, P, L, &[L], 10).is_err());
        assert!(validate_profile_reuse(P, P, L, &[L, other], 9).is_err());
        assert!(validate_profile_reuse(P, P, L, &[], 9).is_err());
    }
    #[test]
    fn refuses_other_owners_stale_revision_and_ephemeral_reuse() {
        let next = Profile { revision: 2, ..P };
        assert!(validate_profile_reuse(P, next, L, &[L], 9).is_err());
        assert!(validate_profile_reuse(next, next, L, &[L], 9).is_err());
        assert!(validate_profile_reuse(P, P, L, &[Lease { agent_id: 7, ..L }], 9).is_err());
        let ephemeral = Profile {
            mode: ProfileMode::Ephemeral { session_id: 3 },
            ..P
        };
        assert!(validate_profile_reuse(ephemeral, ephemeral, L, &[L], 9).is_err());
    }
}
