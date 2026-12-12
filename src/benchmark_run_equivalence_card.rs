//! Compare observed run inputs; never claims scientific independence or scoring.
use crate::benchmark_independence_evidence::{Output, Pair};
use crate::browser_observation_revision::is_sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillObservation {
    WithoutSkill,
    WithRevision(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arm<'a> {
    pub output: Output<'a>,
    pub case_sha256: Option<&'a str>,
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
    pub context_sha256: Option<&'a str>,
    pub config_sha256: Option<&'a str>,
    pub skill: Option<SkillObservation>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceStatus {
    Missing,
    ObservedMatch,
    Mismatch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunEquivalenceCard<'a> {
    pub benchmark_id: i64,
    pub reviewed_skill_revision: i64,
    pub baseline: Option<Arm<'a>>,
    pub assisted: Option<Arm<'a>>,
    pub case: EvidenceStatus,
    pub provider: EvidenceStatus,
    pub model: EvidenceStatus,
    pub context: EvidenceStatus,
    pub config: EvidenceStatus,
    pub skill: EvidenceStatus,
}

pub fn run_equivalence_card<'a>(
    pair: Pair<'_>,
    skill_revision: i64,
    baseline: Option<Arm<'a>>,
    assisted: Option<Arm<'a>>,
) -> Result<RunEquivalenceCard<'a>, &'static str> {
    use EvidenceStatus::*;
    if pair.benchmark_id <= 0
        || skill_revision <= 0
        || !is_sha256(pair.case_sha256)
        || !is_sha256(pair.rubric_sha256)
        || pair.baseline.run_id == pair.skill.run_id
        || pair.baseline.output_id == pair.skill.output_id
    {
        return Err("invalid paired benchmark identity");
    }
    let label = |s: &str| {
        (1..=128).contains(&s.len()) && !s.trim().is_empty() && !s.chars().any(char::is_control)
    };
    for (arm, output) in [(baseline, pair.baseline), (assisted, pair.skill)] {
        if output.run_id <= 0
            || output.output_id <= 0
            || !is_sha256(output.output_sha256)
            || output.executor.authority_id <= 0
            || output.executor.subject_id <= 0
            || arm.is_some_and(|a| {
                a.output != output
                    || a.provider.is_some_and(|v| !label(v))
                    || a.model.is_some_and(|v| !label(v))
                    || [a.case_sha256, a.context_sha256, a.config_sha256]
                        .into_iter()
                        .flatten()
                        .any(|v| !is_sha256(v))
                    || matches!(a.skill, Some(SkillObservation::WithRevision(r)) if r <= 0)
            })
        {
            return Err("invalid or mismatched run observation");
        }
    }
    let cmp = |field: fn(Arm<'a>) -> Option<&'a str>| match (
        baseline.and_then(field),
        assisted.and_then(field),
    ) {
        (Some(a), Some(b)) if a == b => ObservedMatch,
        (Some(_), Some(_)) => Mismatch,
        _ => Missing,
    };
    let cases = [
        baseline.and_then(|a| a.case_sha256),
        assisted.and_then(|a| a.case_sha256),
    ];
    let case = if cases.iter().flatten().any(|&c| c != pair.case_sha256) {
        Mismatch
    } else if cases.contains(&None) {
        Missing
    } else {
        ObservedMatch
    };
    let skills = [
        baseline.and_then(|a| a.skill),
        assisted.and_then(|a| a.skill),
    ];
    let expected_skills = [
        SkillObservation::WithoutSkill,
        SkillObservation::WithRevision(skill_revision),
    ];
    let skill = if skills
        .into_iter()
        .zip(expected_skills)
        .any(|(s, expected)| s.is_some_and(|s| s != expected))
    {
        Mismatch
    } else if skills.contains(&None) {
        Missing
    } else {
        ObservedMatch
    };
    Ok(RunEquivalenceCard {
        benchmark_id: pair.benchmark_id,
        reviewed_skill_revision: skill_revision,
        baseline,
        assisted,
        case,
        provider: cmp(|a| a.provider),
        model: cmp(|a| a.model),
        context: cmp(|a| a.context_sha256),
        config: cmp(|a| a.config_sha256),
        skill,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::benchmark_independence_evidence::Principal;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const O: Output<'_> = Output {
        run_id: 1,
        output_id: 3,
        output_sha256: SHA,
        executor: Principal {
            authority_id: 1,
            subject_id: 1,
        },
    };
    const P: Pair<'_> = Pair {
        benchmark_id: 1,
        case_sha256: SHA,
        rubric_sha256: SHA,
        baseline: O,
        skill: Output {
            run_id: 2,
            output_id: 4,
            ..O
        },
    };
    const BASE: Arm<'_> = Arm {
        output: O,
        case_sha256: Some(SHA),
        provider: Some("fixture"),
        model: Some("model"),
        context_sha256: Some(SHA),
        config_sha256: Some(SHA),
        skill: Some(SkillObservation::WithoutSkill),
    };
    #[test]
    fn marks_mismatch_and_missing_fields_without_discarding_supplied_values() {
        let arm = Arm {
            output: P.skill,
            provider: Some("other"),
            model: None,
            skill: Some(SkillObservation::WithRevision(4)),
            ..BASE
        };
        let card = run_equivalence_card(P, 4, Some(BASE), Some(arm)).unwrap();
        assert_eq!(card.assisted, Some(arm));
        assert_eq!(card.provider, EvidenceStatus::Mismatch);
        assert_eq!(card.model, EvidenceStatus::Missing);
        assert_eq!(card.skill, EvidenceStatus::ObservedMatch);
    }
    #[test]
    fn reports_wrong_skill_even_with_missing_peer_and_rejects_wrong_run() {
        let wrong = Arm {
            skill: Some(SkillObservation::WithRevision(1)),
            ..BASE
        };
        assert_eq!(
            run_equivalence_card(P, 4, Some(wrong), None).unwrap().skill,
            EvidenceStatus::Mismatch
        );
        assert!(run_equivalence_card(P, 4, None, Some(BASE)).is_err());
    }
}
