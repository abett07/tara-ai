//! An eligibility check for one authoritative occurrence and attempt slot.
use crate::profile_pause_generation_fence::Pause;
use crate::routine_deployment_review::{Definition, validate_definition};
use crate::routine_occurrence_identity::{OccurrenceKey, validate_occurrences};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deployment<'a> {
    pub id: i64,
    pub revision: i64,
    pub definition: Definition<'a>,
    pub pause_revision: i64,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptState {
    PendingReview,
    Approved { approval_id: i64, expires_at: i64 },
    Consumed,
    OutcomeUnknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot<'a> {
    pub occurrence: OccurrenceKey<'a>,
    pub deployment: Deployment<'a>,
    pub state: AttemptState,
}

/// Authoritative inputs only. Compare and consume the slot in the same
/// durable claim transaction; a positive result here does not reserve it.
pub fn check_dispatch_attempt(
    now: i64,
    pause: Pause,
    current: Deployment<'_>,
    expected: OccurrenceKey<'_>,
    slot: Slot<'_>,
) -> Result<i64, &'static str> {
    validate_definition(current.definition)?;
    validate_occurrences(current.definition.recurrence, &[expected])?;
    if now < 0
        || expected.instant.epoch_seconds < 0
        || now < expected.instant.epoch_seconds
        || current.id <= 0
        || current.revision <= 0
        || !current.active
        || pause.paused
        || pause.revision < 0
        || current.pause_revision != pause.revision
        || current != slot.deployment
        || expected != slot.occurrence
    {
        return Err("unavailable or stale deployment/occurrence");
    }
    match slot.state {
        AttemptState::Approved {
            approval_id,
            expires_at,
        } if approval_id > 0 && now < expires_at => Ok(approval_id),
        _ => Err("missing approval or attempt is not replayable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_time_offset::LocalTime;
    use crate::routine_deployment_review::{Cadence, Operation};
    use crate::routine_occurrence_identity::RecurrenceKey;
    use crate::zoned_occurrence_policy::UtcCandidate;

    const K: RecurrenceKey<'_> = RecurrenceKey {
        owner_agent: 0,
        routine_id: 1,
        revision: 2,
        zone: "UTC",
    };
    const O: OccurrenceKey<'_> = OccurrenceKey {
        recurrence: K,
        original_local: LocalTime {
            year: 1970,
            month: 1,
            day: 1,
            hour: 1,
            minute: 0,
            second: 0,
        },
        instant: UtcCandidate {
            epoch_seconds: 3600,
            offset_minutes: 0,
        },
    };
    const D: Deployment<'_> = Deployment {
        id: 9,
        revision: 1,
        pause_revision: 5,
        active: true,
        definition: Definition {
            recurrence: K,
            cadence: Cadence::IntervalSeconds(3600),
            operation: Operation::LocalBriefing,
            definition_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        },
    };
    const P: Pause = Pause {
        revision: 5,
        paused: false,
    };
    const S: Slot<'_> = Slot {
        occurrence: O,
        deployment: D,
        state: AttemptState::Approved {
            approval_id: 7,
            expires_at: 4000,
        },
    };

    #[test]
    fn requires_fresh_one_use_approval_after_due() {
        assert_eq!(check_dispatch_attempt(3600, P, D, O, S), Ok(7));
        for t in [3599, 4000] {
            assert!(check_dispatch_attempt(t, P, D, O, S).is_err());
        }
        for state in [
            AttemptState::PendingReview,
            AttemptState::Consumed,
            AttemptState::OutcomeUnknown,
        ] {
            assert!(check_dispatch_attempt(3700, P, D, O, Slot { state, ..S }).is_err());
        }
    }
    #[test]
    fn revoked_revised_foreign_and_pause_resume_are_denied() {
        for current in [
            Deployment { active: false, ..D },
            Deployment { revision: 2, ..D },
        ] {
            assert!(check_dispatch_attempt(3700, P, current, O, S).is_err());
        }
        assert!(check_dispatch_attempt(3700, Pause { revision: 7, ..P }, D, O, S).is_err());
        let foreign = OccurrenceKey {
            recurrence: RecurrenceKey {
                owner_agent: 3,
                ..K
            },
            ..O
        };
        assert!(check_dispatch_attempt(3700, P, D, foreign, S).is_err());
    }
}
