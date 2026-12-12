//! Bind a reviewed persistent profile snapshot to its exact storage generation.

use crate::browser_profile_identity::{Profile, ProfileMode, validate_origin};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generation<'a> {
    pub profile: Profile<'a>,
    pub opaque_generation: &'a str,
    pub revocation_epoch: u64,
    pub revoked: bool,
}

pub fn validate_generation(
    owner: i64,
    current: Generation<'_>,
    reviewed: Generation<'_>,
) -> Result<(), &'static str> {
    let p = current.profile;
    let g = current.opaque_generation;
    validate_origin(p.origin)?;
    if owner < 0
        || p.agent_id != owner
        || p.profile_id <= 0
        || p.revision <= 0
        || p.mode != ProfileMode::Persistent
        || current.revoked
        || !(1..=96).contains(&g.len())
        || !g
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || current != reviewed
    {
        return Err("stale, revoked, malformed, or foreign profile generation");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: Generation<'_> = Generation {
        profile: Profile {
            agent_id: 0,
            profile_id: 1,
            revision: 2,
            origin: "https://example.test",
            mode: ProfileMode::Persistent,
        },
        opaque_generation: "gen_3",
        revocation_epoch: 0,
        revoked: false,
    };
    #[test]
    fn exact_review_only_matches_current_owner_and_storage() {
        assert_eq!(validate_generation(0, G, G), Ok(()));
        assert!(validate_generation(1, G, G).is_err());
        let new = Generation {
            opaque_generation: "gen_4",
            ..G
        };
        assert!(validate_generation(0, new, G).is_err());
    }
    #[test]
    fn rejects_revocation_epoch_reuse_or_pathlike_metadata() {
        assert!(
            validate_generation(
                0,
                Generation {
                    revocation_epoch: 1,
                    ..G
                },
                G
            )
            .is_err()
        );
        let revoked = Generation { revoked: true, ..G };
        assert!(validate_generation(0, revoked, revoked).is_err());
        let bad = Generation {
            opaque_generation: "../path",
            ..G
        };
        assert!(validate_generation(0, bad, bad).is_err());
    }
}
