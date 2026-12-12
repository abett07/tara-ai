//! Descriptive paired scores only. No inference or authority to promote a skill.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluationCase {
    pub case_id: i64,
    pub baseline: Option<f64>,
    pub skill: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EvaluationSummary {
    pub wins: usize,
    pub ties: usize,
    pub losses: usize,
    pub missing_pairs: usize,
    /// Skill minus baseline, averaged over complete pairs only.
    pub mean_paired_difference: Option<f64>,
}

pub fn summarize_evaluation(cases: &[EvaluationCase]) -> Result<EvaluationSummary, &'static str> {
    if cases.len() > 50 {
        return Err("more than 50 cases");
    }
    let mut ids = BTreeSet::new();
    let mut summary = EvaluationSummary::default();
    let mut difference_sum = 0.0;
    for case in cases {
        if case.case_id <= 0 || !ids.insert(case.case_id) {
            return Err("case IDs must be positive and unique");
        }
        for score in [case.baseline, case.skill].into_iter().flatten() {
            if !(0.0..=100.0).contains(&score) {
                return Err("scores must be finite and within 0–100");
            }
        }
        let (Some(baseline), Some(skill)) = (case.baseline, case.skill) else {
            summary.missing_pairs += 1;
            continue;
        };
        if skill > baseline {
            summary.wins += 1;
        } else if skill < baseline {
            summary.losses += 1;
        } else {
            summary.ties += 1;
        }
        // At most 50 differences, each in [-100, 100].
        difference_sum += skill - baseline;
    }
    let paired = cases.len() - summary.missing_pairs;
    summary.mean_paired_difference = (paired > 0).then(|| difference_sum / paired as f64);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn case(case_id: i64, baseline: Option<f64>, skill: Option<f64>) -> EvaluationCase {
        EvaluationCase {
            case_id,
            baseline,
            skill,
        }
    }

    #[test]
    fn compares_only_complete_pairs() {
        let result = summarize_evaluation(&[
            case(1, Some(20.0), Some(50.0)),
            case(2, Some(0.0), Some(0.0)),
            case(3, Some(20.0), Some(10.0)),
            case(4, Some(100.0), None),
            case(5, None, Some(80.0)),
        ])
        .unwrap();
        assert_eq!(
            (
                result.wins,
                result.ties,
                result.losses,
                result.missing_pairs
            ),
            (1, 1, 1, 2)
        );
        assert_eq!(result.mean_paired_difference, Some(20.0 / 3.0));
        assert_eq!(
            summarize_evaluation(&[case(1, None, None)])
                .unwrap()
                .mean_paired_difference,
            None
        );
    }

    #[test]
    fn rejects_bad_ids_and_invalid_scores_even_in_unpaired_cases() {
        assert!(summarize_evaluation(&[case(0, None, None)]).is_err());
        assert!(summarize_evaluation(&[case(1, None, None); 2]).is_err());
        assert!(summarize_evaluation(&[case(1, None, None); 51]).is_err());
        for score in [f64::NAN, f64::INFINITY, -1.0, 100.1] {
            assert!(summarize_evaluation(&[case(1, None, Some(score))]).is_err());
        }
    }
}
