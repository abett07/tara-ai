//! Side-by-side measured usage. Unknown is not zero; no cost estimation.
use crate::benchmark_run_equivalence_card::{EvidenceStatus, RunEquivalenceCard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurement {
    pub run_id: i64,
    pub evidence_id: i64,
    pub elapsed_millis: Option<u64>,
    pub tokens: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub benchmark_id: i64,
    pub review_id: i64,
    pub max_pair_millis: u64,
    pub max_pair_tokens: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetStatus {
    Unknown,
    Within,
    Exceeded,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageCard {
    pub budget: Budget,
    pub baseline: Option<Measurement>,
    pub assisted: Option<Measurement>,
    pub elapsed_budget: BudgetStatus,
    pub token_budget: BudgetStatus,
    /// Assisted minus baseline; only when observed arms are comparable.
    pub elapsed_delta_millis: Option<i128>,
    pub token_delta: Option<i128>,
}

pub fn usage_card(
    pair: &RunEquivalenceCard<'_>,
    budget: Budget,
    baseline: Option<Measurement>,
    assisted: Option<Measurement>,
) -> Result<UsageCard, &'static str> {
    if budget.benchmark_id <= 0
        || budget.benchmark_id != pair.benchmark_id
        || budget.review_id <= 0
        || !(1..=86_400_000).contains(&budget.max_pair_millis)
        || !(1..=100_000_000).contains(&budget.max_pair_tokens)
    {
        return Err("invalid reviewed budget");
    }
    for (measurement, arm) in [(baseline, pair.baseline), (assisted, pair.assisted)] {
        if measurement.is_some_and(|m| {
            m.run_id <= 0 || m.evidence_id <= 0 || arm.is_none_or(|a| a.output.run_id != m.run_id)
        }) {
            return Err("usage evidence is not bound to this run");
        }
    }
    let matched = [
        pair.case,
        pair.provider,
        pair.model,
        pair.context,
        pair.config,
        pair.skill,
    ]
    .into_iter()
    .all(|s| s == EvidenceStatus::ObservedMatch);
    let compare = |field: fn(Measurement) -> Option<u64>, maximum| {
        let a = baseline.and_then(field).map(i128::from);
        let b = assisted.and_then(field).map(i128::from);
        let known_total = a.unwrap_or(0) + b.unwrap_or(0);
        let complete = a.zip(b);
        let status = if known_total > i128::from(maximum) {
            BudgetStatus::Exceeded
        } else if complete.is_some() {
            BudgetStatus::Within
        } else {
            BudgetStatus::Unknown
        };
        (status, complete.filter(|_| matched).map(|(a, b)| b - a))
    };
    let (elapsed_budget, elapsed_delta_millis) =
        compare(|m| m.elapsed_millis, budget.max_pair_millis);
    let (token_budget, token_delta) = compare(|m| m.tokens, budget.max_pair_tokens);
    Ok(UsageCard {
        budget,
        baseline,
        assisted,
        elapsed_budget,
        token_budget,
        elapsed_delta_millis,
        token_delta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::benchmark_independence_evidence::{Output, Pair, Principal};
    use crate::benchmark_run_equivalence_card::{Arm, SkillObservation, run_equivalence_card};
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const OUT: Output<'_> = Output {
        run_id: 1,
        output_id: 1,
        output_sha256: SHA,
        executor: Principal {
            authority_id: 1,
            subject_id: 1,
        },
    };
    const PAIR: Pair<'_> = Pair {
        benchmark_id: 1,
        case_sha256: SHA,
        rubric_sha256: SHA,
        baseline: OUT,
        skill: Output {
            run_id: 2,
            output_id: 2,
            ..OUT
        },
    };
    const ARM: Arm<'_> = Arm {
        output: OUT,
        case_sha256: Some(SHA),
        provider: Some("fixture"),
        model: Some("model"),
        context_sha256: Some(SHA),
        config_sha256: Some(SHA),
        skill: Some(SkillObservation::WithoutSkill),
    };
    const BUDGET: Budget = Budget {
        benchmark_id: 1,
        review_id: 3,
        max_pair_millis: 500,
        max_pair_tokens: 10,
    };
    const A: Measurement = Measurement {
        run_id: 1,
        evidence_id: 4,
        elapsed_millis: Some(200),
        tokens: Some(0),
    };
    const B: Measurement = Measurement {
        run_id: 2,
        evidence_id: 5,
        elapsed_millis: Some(100),
        tokens: None,
    };
    fn pair(model: &'static str) -> RunEquivalenceCard<'static> {
        run_equivalence_card(
            PAIR,
            1,
            Some(ARM),
            Some(Arm {
                output: PAIR.skill,
                model: Some(model),
                skill: Some(SkillObservation::WithRevision(1)),
                ..ARM
            }),
        )
        .unwrap()
    }
    #[test]
    fn preserves_missing_usage_and_only_compares_matching_arms() {
        let c = usage_card(&pair("model"), BUDGET, Some(A), Some(B)).unwrap();
        assert_eq!(c.token_budget, BudgetStatus::Unknown);
        assert_eq!(c.token_delta, None);
        assert_eq!(c.elapsed_delta_millis, Some(-100));
        assert_eq!(c.elapsed_budget, BudgetStatus::Within);
        assert_eq!(
            usage_card(&pair("other"), BUDGET, Some(A), Some(B))
                .unwrap()
                .elapsed_delta_millis,
            None
        );
    }
    #[test]
    fn detects_over_budget_from_partial_evidence_and_rejects_crossed_runs() {
        let over = Measurement {
            elapsed_millis: Some(u64::MAX),
            ..A
        };
        assert_eq!(
            usage_card(&pair("model"), BUDGET, Some(over), None)
                .unwrap()
                .elapsed_budget,
            BudgetStatus::Exceeded
        );
        assert!(usage_card(&pair("model"), BUDGET, Some(B), Some(A)).is_err());
    }
}
