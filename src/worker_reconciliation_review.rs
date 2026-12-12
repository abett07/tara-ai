//! Review an owner-confirmed stop against an exact recorded unknown run claim.
//! The historical execution outcome remains unknown; nothing is stopped or retried here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerIdentity {
    pub run_id: i64,
    pub lease_id: i64,
    pub agent_id: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedOutcome {
    Unknown,
    Running,
    Completed,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerSnapshot {
    pub identity: WorkerIdentity,
    pub outcome: RecordedOutcome,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopReview<'a> {
    pub expected: WorkerSnapshot,
    pub owner_confirmed: bool,
    pub evidence_ref: &'a str,
}

pub fn review_reconciliation<'a>(
    current: WorkerSnapshot,
    review: StopReview<'a>,
) -> Result<StopReview<'a>, &'static str> {
    let id = current.identity;
    if current != review.expected
        || id.run_id <= 0
        || id.lease_id <= 0
        || id.agent_id < 0
        || current.outcome != RecordedOutcome::Unknown
        || !review.owner_confirmed
    {
        return Err("stale or unconfirmed worker reconciliation");
    }
    let evidence = review.evidence_ref;
    if evidence.len() > 128 || evidence.trim().is_empty() || evidence.chars().any(char::is_control)
    {
        return Err("invalid stop evidence reference");
    }
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: WorkerSnapshot = WorkerSnapshot {
        identity: WorkerIdentity {
            run_id: 3,
            lease_id: 2,
            agent_id: 0,
        },
        outcome: RecordedOutcome::Unknown,
    };
    const R: StopReview<'_> = StopReview {
        expected: S,
        owner_confirmed: true,
        evidence_ref: "local-stop-01",
    };
    #[test]
    fn binds_review_to_exact_unknown_claim_without_reclassifying() {
        assert_eq!(review_reconciliation(S, R), Ok(R));
        for identity in [
            WorkerIdentity {
                run_id: 4,
                ..S.identity
            },
            WorkerIdentity {
                lease_id: 3,
                ..S.identity
            },
            WorkerIdentity {
                agent_id: 1,
                ..S.identity
            },
        ] {
            assert!(review_reconciliation(WorkerSnapshot { identity, ..S }, R).is_err());
        }
    }
    #[test]
    fn requires_confirmation_unknown_status_and_bounded_evidence() {
        assert!(
            review_reconciliation(
                S,
                StopReview {
                    owner_confirmed: false,
                    ..R
                }
            )
            .is_err()
        );
        assert!(
            review_reconciliation(
                S,
                StopReview {
                    evidence_ref: "\t",
                    ..R
                }
            )
            .is_err()
        );
        let terminal = WorkerSnapshot {
            outcome: RecordedOutcome::Completed,
            ..S
        };
        assert!(
            review_reconciliation(
                terminal,
                StopReview {
                    expected: terminal,
                    ..R
                }
            )
            .is_err()
        );
    }
}
