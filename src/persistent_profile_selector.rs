//! Inert display row for a scoped persistent profile; not a launch decision.

use crate::browser_profile_identity::{Profile, ProfileMode, validate_origin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Open,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastObservation {
    NoRecord,
    Unknown {
        at: i64,
    },
    Observed {
        at: i64,
        session_state: SessionState,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileRow<'a> {
    pub origin: &'a str,
    pub profile_id: i64,
    pub name: &'a str,
    pub storage_generation: &'a str,
    pub last_observation: LastObservation,
    pub revoked: bool,
}

pub fn profile_row<'a>(
    owner: i64,
    now: i64,
    profile: Profile<'a>,
    name: &'a str,
    storage_generation: &'a str,
    last_observation: LastObservation,
    revoked: bool,
) -> Result<ProfileRow<'a>, &'static str> {
    if owner < 0
        || profile.agent_id != owner
        || profile.profile_id <= 0
        || profile.revision <= 0
        || profile.mode != ProfileMode::Persistent
        || now < 0
        || name.len() > 120
        || name.trim().is_empty()
        || name.chars().any(char::is_control)
        || !(1..=96).contains(&storage_generation.len())
        || !storage_generation
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || matches!(last_observation, LastObservation::Unknown { at } | LastObservation::Observed { at, .. }
            if !(0..=now).contains(&at))
    {
        return Err("invalid persistent profile row");
    }
    validate_origin(profile.origin)?;
    Ok(ProfileRow {
        origin: profile.origin,
        profile_id: profile.profile_id,
        name,
        storage_generation,
        last_observation,
        revoked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: Profile<'_> = Profile {
        agent_id: 0,
        profile_id: 1,
        origin: "https://example.test",
        revision: 1,
        mode: ProfileMode::Persistent,
    };
    #[test]
    fn retains_unknown_and_revocation_without_inference() {
        let closed = LastObservation::Observed {
            at: 8,
            session_state: SessionState::Closed,
        };
        let record = profile_row(0, 9, P, "Work", "gen_2", closed, true).unwrap();
        assert_eq!(record.last_observation, closed);
        let last = LastObservation::Unknown { at: 8 };
        let row = profile_row(0, 9, P, "Work", "gen_2", last, true).unwrap();
        assert_eq!(
            (row.last_observation, row.revoked, row.storage_generation),
            (last, true, "gen_2")
        );
    }
    #[test]
    fn rejects_other_owners_paths_and_unverified_origin() {
        let last = LastObservation::NoRecord;
        assert!(profile_row(1, 9, P, "Work", "gen_2", last, false).is_err());
        assert!(profile_row(0, 9, P, "Work", "../file", last, false).is_err());
        let other = Profile {
            origin: "https://example.test/a",
            ..P
        };
        assert!(profile_row(0, 9, other, "Work", "gen_2", last, false).is_err());
    }
}
