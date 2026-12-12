//! Check explicit promotion review plus the current source suppression fence.
use crate::learning_evidence_review::{
    Evidence, Review, Source, Verdict, validate_learning_review,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Available,
    Suppressed,
    Revoked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceState<'a> {
    pub source: Source<'a>,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Promotion<'a> {
    pub id: i64,
    pub review: Review<'a>,
    pub suppression_revision: i64,
}

/// Source states and a monotonic suppression revision must come from
/// current memory policy (including its aliases), in the promotion transaction.
pub fn validate_promotion_sources(
    current: Evidence<'_>,
    suppression_revision: i64,
    states: &[SourceState<'_>],
    promotion: Option<Promotion<'_>>,
) -> Result<(), &'static str> {
    let review = promotion.ok_or("candidate has no explicit promotion review")?;
    validate_learning_review(current, review.review)?;
    if review.id <= 0
        || review.review.verdict != Verdict::Accept
        || suppression_revision < 0
        || suppression_revision != review.suppression_revision
        || states.len() != current.sources.len()
        || current.sources.iter().any(|source| {
            !states
                .iter()
                .any(|state| state.source == *source && state.status == Status::Available)
        })
    {
        return Err("candidate rejected, or source missing, stale, suppressed or revoked");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning_evidence_review::{Candidate, CandidateKind, CompletedRun};
    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const S: Source<'_> = Source {
        owner_agent: 1,
        id: 2,
        revision: 3,
        sha256: HASH,
    };
    const E: Evidence<'_> = Evidence {
        candidate: Candidate {
            owner_agent: 1,
            id: 3,
            revision: 1,
            kind: CandidateKind::Memory,
            sha256: HASH,
        },
        run: CompletedRun {
            owner_agent: 1,
            run_id: 4,
            approval_id: 5,
            completed: true,
            result_sha256: HASH,
        },
        sources: &[S],
    };
    const P: Promotion<'_> = Promotion {
        id: 6,
        review: Review {
            evidence: E,
            reviewer_id: 0,
            verdict: Verdict::Accept,
        },
        suppression_revision: 5,
    };
    const CURRENT: SourceState<'_> = SourceState {
        source: S,
        status: Status::Available,
    };
    #[test]
    fn requires_explicit_acceptance_even_with_current_sources() {
        assert_eq!(
            validate_promotion_sources(E, 5, &[CURRENT], Some(P)),
            Ok(())
        );
        assert!(validate_promotion_sources(E, 5, &[CURRENT], None).is_err());
        let rejected = Promotion {
            review: Review {
                verdict: Verdict::Reject {
                    reason: "Insufficient evidence",
                },
                ..P.review
            },
            ..P
        };
        assert!(validate_promotion_sources(E, 5, &[CURRENT], Some(rejected)).is_err());
    }
    #[test]
    fn rejects_removed_suppressed_revoked_and_replaced_sources() {
        assert!(validate_promotion_sources(E, 5, &[], Some(P)).is_err());
        for status in [Status::Suppressed, Status::Revoked] {
            assert!(
                validate_promotion_sources(E, 5, &[SourceState { status, ..CURRENT }], Some(P))
                    .is_err()
            );
        }
        let revised = SourceState {
            source: Source { revision: 4, ..S },
            ..CURRENT
        };
        assert!(validate_promotion_sources(E, 5, &[revised], Some(P)).is_err());
        assert!(validate_promotion_sources(E, 6, &[CURRENT], Some(P)).is_err());
    }
}
