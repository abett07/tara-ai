//! Match observed execution inputs, not scientific independence or score validity.
use crate::benchmark_independence_evidence::{Output, Pair};
use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Execution<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub case_sha256: &'a str,
    // Hash of identical pre-skill context; the skill is separately pinned.
    pub context_sha256: &'a str,
    pub configuration_sha256: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skill<'a> {
    pub id: i64,
    pub revision: i64,
    pub sha256: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<'a> {
    pub output: Output<'a>,
    pub execution: Option<Execution<'a>>,
    // None is missing evidence, Some(None) is observed no-skill execution.
    pub skill: Option<Option<Skill<'a>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Equivalence {
    EquivalentInputs,
    DifferentInputs,
    Unverified,
}

fn valid(e: Execution<'_>) -> bool {
    [e.provider, e.model]
        .iter()
        .all(|s| !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        && [e.case_sha256, e.context_sha256, e.configuration_sha256]
            .into_iter()
            .all(is_sha256)
}
fn valid_skill(s: Skill<'_>) -> bool {
    s.id > 0 && s.revision > 0 && is_sha256(s.sha256)
}

pub fn compare_execution(
    pair: Pair<'_>,
    reviewed: Execution<'_>,
    skill: Skill<'_>,
    baseline: Observation<'_>,
    assisted: Observation<'_>,
) -> Result<Equivalence, &'static str> {
    if pair.benchmark_id <= 0
        || !is_sha256(pair.rubric_sha256)
        || pair.baseline.run_id == pair.skill.run_id
        || pair.baseline.output_id == pair.skill.output_id
        || pair.baseline != baseline.output
        || pair.skill != assisted.output
        || reviewed.case_sha256 != pair.case_sha256
        || !valid(reviewed)
        || !valid_skill(skill)
        || [pair.baseline, pair.skill].iter().any(|o| {
            o.run_id <= 0
                || o.output_id <= 0
                || !is_sha256(o.output_sha256)
                || o.executor.authority_id <= 0
                || o.executor.subject_id <= 0
        })
    {
        return Err("malformed or mismatched reviewed benchmark identity");
    }
    let (mut missing, mut differs) = (false, false);
    for (obs, expected_skill) in [(baseline, None), (assisted, Some(skill))] {
        match obs.execution {
            Some(e) if !valid(e) => return Err("malformed execution observation"),
            Some(e) => differs |= e != reviewed,
            None => missing = true,
        }
        match obs.skill {
            Some(Some(s)) if !valid_skill(s) => return Err("malformed skill observation"),
            Some(actual) => differs |= actual != expected_skill,
            None => missing = true,
        }
    }
    Ok(if differs {
        Equivalence::DifferentInputs
    } else if missing {
        Equivalence::Unverified
    } else {
        Equivalence::EquivalentInputs
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::benchmark_independence_evidence::Principal;
    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const E: Execution<'_> = Execution {
        provider: "fixture",
        model: "v1",
        case_sha256: HASH,
        context_sha256: HASH,
        configuration_sha256: HASH,
    };
    const S: Skill<'_> = Skill {
        id: 1,
        revision: 2,
        sha256: HASH,
    };
    const P: Pair<'_> = Pair {
        benchmark_id: 2,
        case_sha256: HASH,
        rubric_sha256: HASH,
        baseline: Output {
            run_id: 3,
            output_id: 4,
            output_sha256: HASH,
            executor: Principal {
                authority_id: 1,
                subject_id: 5,
            },
        },
        skill: Output {
            run_id: 6,
            output_id: 7,
            output_sha256: HASH,
            executor: Principal {
                authority_id: 1,
                subject_id: 5,
            },
        },
    };
    const B: Observation<'_> = Observation {
        output: P.baseline,
        execution: Some(E),
        skill: Some(None),
    };
    const A: Observation<'_> = Observation {
        output: P.skill,
        execution: Some(E),
        skill: Some(Some(S)),
    };
    #[test]
    fn matches_only_reviewed_difference_and_rejects_unbound_runs() {
        assert_eq!(
            compare_execution(P, E, S, B, A),
            Ok(Equivalence::EquivalentInputs)
        );
        assert!(compare_execution(P, E, S, B, B).is_err());
        let wrong = Observation {
            skill: Some(Some(Skill { revision: 3, ..S })),
            ..A
        };
        assert_eq!(
            compare_execution(P, E, S, B, wrong),
            Ok(Equivalence::DifferentInputs)
        );
    }
    #[test]
    fn flags_missing_and_detects_different_model_even_with_other_evidence_missing() {
        let missing = Observation { skill: None, ..B };
        assert_eq!(
            compare_execution(P, E, S, missing, A),
            Ok(Equivalence::Unverified)
        );
        let different = Observation {
            execution: Some(Execution { model: "v2", ..E }),
            ..A
        };
        assert_eq!(
            compare_execution(P, E, S, missing, different),
            Ok(Equivalence::DifferentInputs)
        );
    }
}
