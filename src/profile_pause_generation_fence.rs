//! Compare persistent generation and pause revision at completion, without I/O.
use crate::profile_storage_generation::{Generation, validate_generation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub revision: i64,
    pub paused: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Claim<'a> {
    pub action_id: i64,
    pub session_id: i64,
    pub generation: Generation<'a>,
    pub pause_revision: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub action_id: i64,
    pub session_id: i64,
    pub evidence_id: i64,
}

pub fn validate_profile_completion(
    owner: i64,
    current: Generation<'_>,
    pause: Pause,
    claimed: Claim<'_>,
    completion: Completion,
) -> Result<(), &'static str> {
    validate_generation(owner, current, claimed.generation)?;
    if pause.paused
        || pause.revision < 0
        || claimed.pause_revision != pause.revision
        || claimed.action_id <= 0
        || claimed.session_id <= 0
        || completion.evidence_id <= 0
        || (completion.action_id, completion.session_id) != (claimed.action_id, claimed.session_id)
    {
        return Err("stale pause revision or mismatched completion");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_profile_identity::{Profile, ProfileMode};
    const G: Generation<'_> = Generation {
        profile: Profile {
            agent_id: 0,
            profile_id: 1,
            origin: "https://example.test",
            revision: 1,
            mode: ProfileMode::Persistent,
        },
        opaque_generation: "old",
        revocation_epoch: 0,
        revoked: false,
    };
    const P: Pause = Pause {
        revision: 5,
        paused: false,
    };
    const C: Claim<'_> = Claim {
        action_id: 2,
        session_id: 3,
        generation: G,
        pause_revision: 5,
    };
    const E: Completion = Completion {
        action_id: 2,
        session_id: 3,
        evidence_id: 4,
    };
    #[test]
    fn rejects_late_completion_after_pause_and_resume() {
        assert_eq!(validate_profile_completion(0, G, P, C, E), Ok(()));
        assert!(validate_profile_completion(0, G, Pause { paused: true, ..P }, C, E).is_err());
        assert!(validate_profile_completion(0, G, Pause { revision: 7, ..P }, C, E).is_err());
    }
    #[test]
    fn rejects_revocation_and_other_sessions() {
        assert!(
            validate_profile_completion(
                0,
                Generation {
                    revocation_epoch: 1,
                    ..G
                },
                P,
                C,
                E
            )
            .is_err()
        );
        assert!(
            validate_profile_completion(0, G, P, C, Completion { session_id: 9, ..E }).is_err()
        );
    }
}
