//! Exact dry-run and owner decision binding. No deployment or operation is performed.
use crate::browser_observation_revision::is_sha256;
use crate::profile_pause_generation_fence::Pause;
use crate::routine_occurrence_identity::{RecurrenceKey, validate_occurrences};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cadence {
    IntervalSeconds(u32),
    NamedEveryDays(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    LocalNoteProposal,
    LocalChecklistProposal,
    LocalBriefing,
    ReasoningProposal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Definition<'a> {
    pub recurrence: RecurrenceKey<'a>,
    pub cadence: Cadence,
    pub operation: Operation,
    // Trusted canonical digest covers the full rule, parameters and local time policy.
    pub definition_sha256: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DryRun<'a> {
    pub id: i64,
    pub definition: Definition<'a>,
    pub observed_at: i64,
    pub passed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision<'a> {
    pub id: i64,
    pub definition: Definition<'a>,
    pub dry_run_id: i64,
    pub pause_revision: i64,
    pub approved: bool,
    pub reviewed_at: i64,
    pub expires_at: i64,
}

pub fn validate_definition(definition: Definition<'_>) -> Result<(), &'static str> {
    validate_occurrences(definition.recurrence, &[])?;
    let cadence_valid = match definition.cadence {
        Cadence::IntervalSeconds(s) => {
            (1..=31_536_000).contains(&s) && definition.recurrence.zone == "UTC"
        }
        Cadence::NamedEveryDays(d) => (1..=365).contains(&d),
    };
    if !cadence_valid || !is_sha256(definition.definition_sha256) {
        return Err("invalid routine cadence or definition digest");
    }
    Ok(())
}

/// Caller supplies the trusted human decision and saves it transactionally.
pub fn validate_deployment(
    now: i64,
    pause: Pause,
    current: Definition<'_>,
    dry_run: DryRun<'_>,
    decision: Decision<'_>,
) -> Result<(), &'static str> {
    validate_definition(current)?;
    if pause.paused
        || pause.revision < 0
        || decision.pause_revision != pause.revision
        || current != dry_run.definition
        || current != decision.definition
        || dry_run.id <= 0
        || dry_run.id != decision.dry_run_id
        || !dry_run.passed
        || decision.id <= 0
        || !decision.approved
        || dry_run.observed_at < 0
        || dry_run.observed_at > decision.reviewed_at
        || now < decision.reviewed_at
        || now >= decision.expires_at
    {
        return Err("unapproved, expired, paused or stale deployment review");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) const D: Definition<'_> = Definition {
        recurrence: RecurrenceKey {
            owner_agent: 0,
            routine_id: 1,
            revision: 2,
            zone: "UTC",
        },
        cadence: Cadence::IntervalSeconds(3600),
        operation: Operation::LocalNoteProposal,
        definition_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    };
    const TEST: DryRun<'_> = DryRun {
        id: 5,
        definition: D,
        observed_at: 10,
        passed: true,
    };
    const REVIEW: Decision<'_> = Decision {
        id: 2,
        definition: D,
        dry_run_id: 5,
        pause_revision: 3,
        approved: true,
        reviewed_at: 11,
        expires_at: 20,
    };
    const PAUSE: Pause = Pause {
        revision: 3,
        paused: false,
    };

    #[test]
    fn dry_run_is_not_consent_and_expiry_is_exclusive() {
        assert_eq!(validate_deployment(11, PAUSE, D, TEST, REVIEW), Ok(()));
        assert!(validate_deployment(20, PAUSE, D, TEST, REVIEW).is_err());
        assert!(
            validate_deployment(
                11,
                PAUSE,
                D,
                TEST,
                Decision {
                    approved: false,
                    ..REVIEW
                }
            )
            .is_err()
        );
        assert!(
            validate_deployment(
                11,
                PAUSE,
                D,
                DryRun {
                    passed: false,
                    ..TEST
                },
                REVIEW
            )
            .is_err()
        );
    }
    #[test]
    fn changed_cadence_operation_and_pause_invalidate_approval() {
        for current in [
            Definition {
                cadence: Cadence::IntervalSeconds(3601),
                ..D
            },
            Definition {
                operation: Operation::ReasoningProposal,
                ..D
            },
        ] {
            assert!(validate_deployment(11, PAUSE, current, TEST, REVIEW).is_err());
        }
        assert!(
            validate_deployment(
                11,
                Pause {
                    revision: 5,
                    ..PAUSE
                },
                D,
                TEST,
                REVIEW
            )
            .is_err()
        );
    }
}
