//! Evidence-only controlled comparison. No derived scores or activation.

use crate::browser_observation_revision::is_sha256;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score<'a> {
    pub rubric_sha256: &'a str,
    pub reviewer_id: i64,
    pub evidence_id: i64,
    pub basis_points: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm<'a> {
    Missing,
    Failed {
        run_id: i64,
    },
    Unknown {
        run_id: i64,
    },
    Completed {
        run_id: i64,
        output_sha256: &'a str,
        score: Option<Score<'a>>,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair<'a> {
    pub case_sha256: &'a str,
    pub baseline: Arm<'a>,
    pub skill: Arm<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eligibility {
    Unknown,
    Ineligible(i64),
    Eligible(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison<'a> {
    pub benchmark_id: i64,
    pub skill_revision: i64,
    pub rubric_sha256: &'a str,
    pub pairs: &'a [Pair<'a>],
    pub eligibility: Eligibility,
    pub activation_review_id: Option<i64>,
}

pub fn comparison_card(c: Comparison<'_>) -> Result<Comparison<'_>, &'static str> {
    if c.benchmark_id <= 0
        || c.skill_revision <= 0
        || !is_sha256(c.rubric_sha256)
        || c.pairs.len() > 50
    {
        return Err("invalid comparison snapshot");
    }
    let (mut ids, mut runs) = (BTreeSet::new(), BTreeSet::new());
    let mut scored_pair = false;
    for p in c.pairs {
        if !is_sha256(p.case_sha256) || !ids.insert(p.case_sha256) {
            return Err("invalid or duplicate case");
        }
        let scored = |a| matches!(a, Arm::Completed { score: Some(_), .. });
        scored_pair |= scored(p.baseline) && scored(p.skill);
        for a in [p.baseline, p.skill] {
            let run = match a {
                Arm::Missing => continue,
                Arm::Failed { run_id } | Arm::Unknown { run_id } => run_id,
                Arm::Completed {
                    run_id,
                    output_sha256,
                    score,
                } => {
                    if !is_sha256(output_sha256)
                        || score.is_some_and(|s| {
                            s.rubric_sha256 != c.rubric_sha256
                                || s.reviewer_id <= 0
                                || s.evidence_id <= 0
                                || s.basis_points > 10_000
                        })
                    {
                        return Err("invalid or wrong-rubric score evidence");
                    }
                    run_id
                }
            };
            if run <= 0 || !runs.insert(run) {
                return Err("invalid or repeated run");
            }
        }
    }
    if matches!(c.eligibility, Eligibility::Ineligible(id) | Eligibility::Eligible(id) if id <= 0)
        || (matches!(c.eligibility, Eligibility::Eligible(_)) && !scored_pair)
        || c.activation_review_id
            .is_some_and(|id| id <= 0 || !matches!(c.eligibility, Eligibility::Eligible(_)))
    {
        return Err("invalid eligibility or activation review reference");
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const P: Pair<'_> = Pair {
        case_sha256: SHA,
        baseline: Arm::Missing,
        skill: Arm::Unknown { run_id: 4 },
    };
    const C: Comparison<'_> = Comparison {
        benchmark_id: 1,
        skill_revision: 2,
        rubric_sha256: SHA,
        pairs: &[P],
        eligibility: Eligibility::Unknown,
        activation_review_id: None,
    };
    #[test]
    fn preserves_missing_and_unknown_without_scores_or_activation() {
        assert_eq!(comparison_card(C), Ok(C));
        assert!(
            comparison_card(Comparison {
                eligibility: Eligibility::Eligible(1),
                ..C
            })
            .is_err()
        );
    }
    #[test]
    fn rejects_duplicate_case_failed_rubric_binding_and_fake_activation() {
        assert!(
            comparison_card(Comparison {
                pairs: &[P, P],
                ..C
            })
            .is_err()
        );
        assert!(
            comparison_card(Comparison {
                activation_review_id: Some(3),
                ..C
            })
            .is_err()
        );
        let score = Score {
            rubric_sha256: "stale",
            reviewer_id: 1,
            evidence_id: 2,
            basis_points: 10,
        };
        let p = Pair {
            baseline: Arm::Completed {
                run_id: 5,
                output_sha256: SHA,
                score: Some(score),
            },
            ..P
        };
        assert!(comparison_card(Comparison { pairs: &[p], ..C }).is_err());
    }
    #[test]
    fn presents_reviewed_scores_and_eligibility_without_activating() {
        let score = Score {
            rubric_sha256: SHA,
            reviewer_id: 1,
            evidence_id: 2,
            basis_points: 8700,
        };
        let run = |run_id, score| Arm::Completed {
            run_id,
            output_sha256: SHA,
            score: Some(score),
        };
        let skill_score = Score {
            evidence_id: 3,
            basis_points: 9300,
            ..score
        };
        let pairs = [Pair {
            baseline: run(1, score),
            skill: run(2, skill_score),
            ..P
        }];
        let reviewed = Comparison {
            pairs: &pairs,
            eligibility: Eligibility::Eligible(4),
            activation_review_id: Some(5),
            ..C
        };
        assert_eq!(comparison_card(reviewed), Ok(reviewed));
    }
}
