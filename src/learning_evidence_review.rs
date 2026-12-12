//! Review the exact immutable input to a learning decision. Never promotes.

use crate::browser_observation_revision::is_sha256;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateKind {
    Memory,
    Skill,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate<'a> {
    pub owner_agent: i64,
    pub id: i64,
    pub revision: i64,
    pub kind: CandidateKind,
    pub sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompletedRun<'a> {
    pub owner_agent: i64,
    pub run_id: i64,
    pub approval_id: i64,
    pub completed: bool,
    pub result_sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source<'a> {
    pub owner_agent: i64,
    pub id: i64,
    pub revision: i64,
    pub sha256: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence<'a> {
    pub candidate: Candidate<'a>,
    pub run: CompletedRun<'a>,
    pub sources: &'a [Source<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict<'a> {
    Accept,
    Reject { reason: &'a str },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review<'a> {
    pub evidence: Evidence<'a>,
    pub reviewer_id: i64,
    pub verdict: Verdict<'a>,
}

/// Use the current approved run, scoped source revisions and exact observed
/// hashes from authoritative storage, not candidate-generated claims.
pub fn validate_learning_review(
    current: Evidence<'_>,
    review: Review<'_>,
) -> Result<(), &'static str> {
    let (c, r) = (current.candidate, current.run);
    if c.owner_agent < 0
        || r.owner_agent != c.owner_agent
        || [c.id, c.revision, r.run_id, r.approval_id]
            .iter()
            .any(|&id| id <= 0)
        || !r.completed
        || !is_sha256(c.sha256)
        || !is_sha256(r.result_sha256)
        || !(1..=16).contains(&current.sources.len())
    {
        return Err("invalid candidate or approved completed run");
    }
    let mut unique = BTreeSet::new();
    for s in current.sources {
        if s.owner_agent != c.owner_agent
            || s.id <= 0
            || s.revision <= 0
            || !is_sha256(s.sha256)
            || !unique.insert(s.id)
        {
            return Err("invalid scoped source lineage");
        }
    }
    if current != review.evidence || review.reviewer_id < 0 {
        return Err("invalid reviewer or stale evidence");
    }
    if let Verdict::Reject { reason } = review.verdict {
        if reason.len() > 512 || reason.trim().is_empty() || reason.chars().any(char::is_control) {
            return Err("rejection requires a bounded reason");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const S: Source<'_> = Source {
        owner_agent: 0,
        id: 3,
        revision: 1,
        sha256: SHA,
    };
    const E: Evidence<'_> = Evidence {
        candidate: Candidate {
            owner_agent: 0,
            id: 1,
            revision: 2,
            kind: CandidateKind::Skill,
            sha256: SHA,
        },
        run: CompletedRun {
            owner_agent: 0,
            run_id: 5,
            approval_id: 1,
            completed: true,
            result_sha256: SHA,
        },
        sources: &[S],
    };
    fn accepts(current: Evidence<'_>, snapshot: Evidence<'_>, verdict: Verdict<'_>) -> bool {
        validate_learning_review(
            current,
            Review {
                evidence: snapshot,
                reviewer_id: 0,
                verdict,
            },
        )
        .is_ok()
    }
    #[test]
    fn validates_explicit_review_and_rejection_reason() {
        assert!(accepts(E, E, Verdict::Accept));
        assert!(accepts(
            E,
            E,
            Verdict::Reject {
                reason: "Contradiction"
            }
        ));
        assert!(!accepts(E, E, Verdict::Reject { reason: " " }));
    }
    #[test]
    fn rejects_incomplete_unapproved_stale_and_cross_owner_evidence() {
        let verify_run = |run| {
            let changed = Evidence { run, ..E };
            accepts(changed, changed, Verdict::Accept)
        };
        let incomplete = CompletedRun {
            completed: false,
            ..E.run
        };
        let unapproved = CompletedRun {
            approval_id: 0,
            ..E.run
        };
        assert!(!verify_run(incomplete));
        assert!(!verify_run(unapproved));
        let foreign = [Source {
            owner_agent: 7,
            ..S
        }];
        let wrong = Evidence {
            sources: &foreign,
            ..E
        };
        assert!(!accepts(wrong, wrong, Verdict::Accept));
        let stale = Candidate {
            revision: 1,
            ..E.candidate
        };
        assert!(!accepts(
            E,
            Evidence {
                candidate: stale,
                ..E
            },
            Verdict::Accept
        ));
    }
}
