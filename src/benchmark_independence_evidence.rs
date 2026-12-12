//! Bind recorded scorer provenance to stable principals and a pinned case pair.

use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Principal {
    pub authority_id: i64,
    pub subject_id: i64,
}
impl Principal {
    fn valid(self) -> bool {
        self.authority_id > 0 && self.subject_id > 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output<'a> {
    pub run_id: i64,
    pub output_id: i64,
    pub output_sha256: &'a str,
    pub executor: Principal,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair<'a> {
    pub benchmark_id: i64,
    pub case_sha256: &'a str,
    pub rubric_sha256: &'a str,
    pub baseline: Output<'a>,
    pub skill: Output<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    HumanReview { record_id: i64 },
    EvaluatorReport { record_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoringEvidence<'a> {
    pub pair: Pair<'a>,
    pub scored_output: Output<'a>,
    pub evaluator: Principal,
    pub source: Source,
}

/// Distinct principal records are a necessary check, not a finding of
/// scientific independence. Verify identity and authenticate the receipt upstream.
pub fn validate_scoring_evidence(
    expected: Pair<'_>,
    e: ScoringEvidence<'_>,
) -> Result<Source, &'static str> {
    if expected.benchmark_id <= 0
        || !is_sha256(expected.case_sha256)
        || !is_sha256(expected.rubric_sha256)
        || expected.baseline.run_id == expected.skill.run_id
        || expected.baseline.output_id == expected.skill.output_id
        || !e.evaluator.valid()
    {
        return Err("invalid benchmark identity");
    }
    for r in [expected.baseline, expected.skill] {
        if r.run_id <= 0
            || r.output_id <= 0
            || !is_sha256(r.output_sha256)
            || !r.executor.valid()
            || r.executor == e.evaluator
        {
            return Err("invalid output or self-scoring principal");
        }
    }
    if expected != e.pair
        || ![expected.baseline, expected.skill].contains(&e.scored_output)
        || matches!(e.source, Source::HumanReview { record_id } | Source::EvaluatorReport { record_id } if record_id <= 0)
    {
        return Err("stale identity or missing scoring provenance");
    }
    Ok(e.source)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const EXEC: Principal = Principal {
        authority_id: 1,
        subject_id: 1,
    };
    const A: Output<'_> = Output {
        run_id: 1,
        output_id: 10,
        output_sha256: SHA,
        executor: EXEC,
    };
    const P: Pair<'_> = Pair {
        benchmark_id: 1,
        case_sha256: SHA,
        rubric_sha256: SHA,
        baseline: A,
        skill: Output {
            run_id: 2,
            output_id: 20,
            ..A
        },
    };
    const E: ScoringEvidence<'_> = ScoringEvidence {
        pair: P,
        scored_output: A,
        evaluator: Principal {
            subject_id: 2,
            ..EXEC
        },
        source: Source::HumanReview { record_id: 1 },
    };
    #[test]
    fn permits_exact_provenance_even_if_both_arms_have_same_output_digest() {
        assert_eq!(validate_scoring_evidence(P, E), Ok(E.source));
        assert!(
            validate_scoring_evidence(
                P,
                ScoringEvidence {
                    evaluator: EXEC,
                    ..E
                }
            )
            .is_err()
        );
    }
    #[test]
    fn rejects_altered_run_output_or_rubric() {
        let changed = Output { output_id: 11, ..A };
        let stale = Pair {
            rubric_sha256: "stale",
            ..P
        };
        assert!(validate_scoring_evidence(P, ScoringEvidence { pair: stale, ..E }).is_err());
        assert!(
            validate_scoring_evidence(
                P,
                ScoringEvidence {
                    scored_output: changed,
                    ..E
                }
            )
            .is_err()
        );
    }
}
