//! Inert display of a source-linked candidate's explicit review outcome.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateKind {
    Memory,
    Skill,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Review<'a> {
    Pending,
    Accepted { reviewer: i64 },
    Rejected { reviewer: i64, reason: &'a str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceLink {
    pub source_id: i64,
    pub revision: i64,
    pub owner_agent: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewCard<'a> {
    pub owner_agent: i64,
    pub candidate_id: i64,
    pub revision: i64,
    pub kind: CandidateKind,
    pub before: Option<&'a str>,
    pub after: &'a str,
    pub sources: &'a [SourceLink],
    pub review: Review<'a>,
}

pub fn learning_card(owner: i64, card: ReviewCard<'_>) -> Result<ReviewCard<'_>, &'static str> {
    let text = |s: &str, max| {
        s.len() <= max
            && !s.trim().is_empty()
            && !s
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\n'))
    };
    if owner < 0
        || card.owner_agent != owner
        || card.candidate_id <= 0
        || card.revision <= 0
        || !(1..=16).contains(&card.sources.len())
        || card.before.is_some_and(|v| !text(v, 4096))
        || !text(card.after, 4096)
    {
        return Err("invalid candidate or text");
    }
    let mut unique = BTreeSet::new();
    for s in card.sources {
        if s.owner_agent != owner
            || s.source_id <= 0
            || s.revision <= 0
            || !unique.insert((s.source_id, s.revision))
        {
            return Err("invalid source link");
        }
    }
    match card.review {
        Review::Pending => {}
        Review::Accepted { reviewer } if reviewer >= 0 => {}
        Review::Rejected { reviewer, reason } if reviewer >= 0 && text(reason, 512) => {}
        _ => return Err("invalid review evidence"),
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CARD: ReviewCard<'_> = ReviewCard {
        owner_agent: 0,
        candidate_id: 3,
        revision: 2,
        kind: CandidateKind::Memory,
        before: None,
        after: "<inert literal>",
        sources: &[SourceLink {
            source_id: 2,
            revision: 1,
            owner_agent: 0,
        }],
        review: Review::Pending,
    };
    #[test]
    fn preserves_pending_and_explicit_rejection_without_inventing_before_text() {
        assert_eq!(learning_card(0, CARD), Ok(CARD));
        let rejected = ReviewCard {
            review: Review::Rejected {
                reviewer: 0,
                reason: "Contradicted source",
            },
            ..CARD
        };
        assert_eq!(learning_card(0, rejected), Ok(rejected));
    }
    #[test]
    fn rejects_missing_sources_wrong_owner_and_blank_rejection() {
        assert!(learning_card(1, CARD).is_err());
        assert!(
            learning_card(
                0,
                ReviewCard {
                    sources: &[],
                    ..CARD
                }
            )
            .is_err()
        );
        assert!(
            learning_card(
                0,
                ReviewCard {
                    review: Review::Rejected {
                        reviewer: 1,
                        reason: " "
                    },
                    ..CARD
                }
            )
            .is_err()
        );
    }
}
