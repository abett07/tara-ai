//! Source-currentness view for a learning proposal; does not expose suppressed
//! proposal text or turn acceptance-review evidence into active memory.
use crate::learning_review_card::{Review, ReviewCard, SourceLink, learning_card};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceState {
    Current,
    Changed { current_revision: i64 },
    Removed,
    Suppressed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceObservation {
    pub reviewed: SourceLink,
    pub state: SourceState,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewStatus {
    Pending,
    Accepted { reviewer: i64 },
    Rejected { reviewer: i64 },
}
#[derive(Debug, PartialEq, Eq)]
pub struct ProvenanceCard<'a> {
    pub candidate_id: i64,
    pub revision: i64,
    pub kind: crate::learning_review_card::CandidateKind,
    pub review: ReviewStatus,
    pub sources: Vec<(SourceLink, Option<SourceState>)>,
    /// Proposal content is shown only with current evidence for every source.
    pub proposal: Option<ReviewCard<'a>>,
}

pub fn provenance_card<'a>(
    owner: i64,
    candidate: ReviewCard<'a>,
    observations: &[SourceObservation],
) -> Result<ProvenanceCard<'a>, &'static str> {
    let candidate = learning_card(owner, candidate)?;
    if observations.len() > candidate.sources.len() {
        return Err("excess source observations");
    }
    let mut states = BTreeMap::new();
    for obs in observations {
        if !candidate.sources.contains(&obs.reviewed)
            || matches!(obs.state, SourceState::Changed { current_revision } if current_revision <= obs.reviewed.revision)
            || states
                .insert((obs.reviewed.source_id, obs.reviewed.revision), obs.state)
                .is_some()
        {
            return Err("invalid source observation");
        }
    }
    let sources = candidate
        .sources
        .iter()
        .map(|&s| (s, states.get(&(s.source_id, s.revision)).copied()))
        .collect::<Vec<_>>();
    let proposal = sources
        .iter()
        .all(|(_, s)| *s == Some(SourceState::Current))
        .then_some(candidate);
    let review = match candidate.review {
        Review::Pending => ReviewStatus::Pending,
        Review::Accepted { reviewer } => ReviewStatus::Accepted { reviewer },
        Review::Rejected { reviewer, .. } => ReviewStatus::Rejected { reviewer },
    };
    Ok(ProvenanceCard {
        candidate_id: candidate.candidate_id,
        revision: candidate.revision,
        kind: candidate.kind,
        review,
        sources,
        proposal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning_review_card::CandidateKind;
    const SOURCE: SourceLink = SourceLink {
        source_id: 6,
        revision: 2,
        owner_agent: 0,
    };
    const C: ReviewCard<'_> = ReviewCard {
        owner_agent: 0,
        candidate_id: 1,
        revision: 3,
        kind: CandidateKind::Memory,
        before: None,
        after: "Proposal",
        sources: &[SOURCE],
        review: Review::Pending,
    };
    #[test]
    fn preserves_pending_but_hides_text_when_source_is_missing_or_suppressed() {
        let current = SourceObservation {
            reviewed: SOURCE,
            state: SourceState::Current,
        };
        assert_eq!(provenance_card(0, C, &[current]).unwrap().proposal, Some(C));
        assert_eq!(
            provenance_card(0, C, &[]).unwrap().sources,
            [(SOURCE, None)]
        );
        let suppressed = SourceObservation {
            state: SourceState::Suppressed,
            ..current
        };
        let view = provenance_card(0, C, &[suppressed]).unwrap();
        assert_eq!(view.review, ReviewStatus::Pending);
        assert!(view.proposal.is_none());
    }
    #[test]
    fn accepts_historical_review_evidence_but_rejects_foreign_or_regressive_observations() {
        let accepted = ReviewCard {
            review: Review::Accepted { reviewer: 2 },
            ..C
        };
        let removed = SourceObservation {
            reviewed: SOURCE,
            state: SourceState::Removed,
        };
        let view = provenance_card(0, accepted, &[removed]).unwrap();
        assert_eq!(view.review, ReviewStatus::Accepted { reviewer: 2 });
        assert!(view.proposal.is_none());
        assert!(provenance_card(1, C, &[removed]).is_err());
        let invalid = SourceObservation {
            state: SourceState::Changed {
                current_revision: 1,
            },
            ..removed
        };
        assert!(provenance_card(0, C, &[invalid]).is_err());
    }
}
