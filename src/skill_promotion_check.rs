//! Evaluates an evidence threshold only, not promotion or statistical significance.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluationEvidence {
    pub total_cases: usize,
    pub wins: usize,
    pub ties: usize,
    pub losses: usize,
    pub missing_pairs: usize,
    /// Mean of (skill minus baseline) over complete paired scores in [0, 100].
    pub mean_improvement: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvidenceThresholds {
    pub minimum_complete_pairs: usize,
    pub minimum_mean_improvement: f64,
    pub maximum_losses: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IneligibleReason {
    TooFewCompletePairs,
    MissingMean,
    MeanBelowThreshold,
    TooManyLosses,
}

#[derive(Debug, PartialEq, Eq)]
pub struct EvidenceEligibility {
    pub complete_pairs: usize,
    pub reasons: Vec<IneligibleReason>,
}

impl EvidenceEligibility {
    pub fn is_eligible(&self) -> bool {
        self.reasons.is_empty()
    }
}

pub fn check_evidence(
    evidence: EvaluationEvidence,
    thresholds: EvidenceThresholds,
) -> Result<EvidenceEligibility, &'static str> {
    if !(1..=50).contains(&thresholds.minimum_complete_pairs)
        || thresholds.maximum_losses > 50
        || !(-100.0..=100.0).contains(&thresholds.minimum_mean_improvement)
    {
        return Err("thresholds outside supported bounds");
    }
    let [wins, ties, losses, missing] = [
        evidence.wins,
        evidence.ties,
        evidence.losses,
        evidence.missing_pairs,
    ];
    if evidence.total_cases > 50
        || [wins, ties, losses, missing]
            .into_iter()
            .any(|n| n > evidence.total_cases)
    {
        return Err("case counts out of bounds");
    }
    let complete_pairs = wins + ties + losses; // Each validated count is at most 50.
    if complete_pairs + missing != evidence.total_cases {
        return Err("case counts do not match the total");
    }
    match evidence.mean_improvement {
        None if complete_pairs == 0 => {}
        Some(mean) if complete_pairs != 0 => {
            let min = -(losses as f64 * 100.0) / complete_pairs as f64;
            let max = wins as f64 * 100.0 / complete_pairs as f64;
            if !(min..=max).contains(&mean) {
                return Err("mean is nonfinite or inconsistent with outcome counts");
            }
        }
        _ => return Err("mean must be present exactly when there are complete pairs"),
    }

    let mut reasons = Vec::new();
    if complete_pairs < thresholds.minimum_complete_pairs {
        reasons.push(IneligibleReason::TooFewCompletePairs);
    }
    match evidence.mean_improvement {
        None => reasons.push(IneligibleReason::MissingMean),
        Some(mean) if mean < thresholds.minimum_mean_improvement => {
            reasons.push(IneligibleReason::MeanBelowThreshold)
        }
        Some(_) => {}
    }
    if losses > thresholds.maximum_losses {
        reasons.push(IneligibleReason::TooManyLosses);
    }
    Ok(EvidenceEligibility {
        complete_pairs,
        reasons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const EVIDENCE: EvaluationEvidence = EvaluationEvidence {
        total_cases: 5,
        wins: 2,
        ties: 1,
        losses: 1,
        missing_pairs: 1,
        mean_improvement: Some(5.0),
    };
    const POLICY: EvidenceThresholds = EvidenceThresholds {
        minimum_complete_pairs: 4,
        minimum_mean_improvement: 5.0,
        maximum_losses: 1,
    };

    #[test]
    fn includes_threshold_edges_and_reports_independent_reasons() {
        assert!(check_evidence(EVIDENCE, POLICY).unwrap().is_eligible());
        let stricter = EvidenceThresholds {
            minimum_complete_pairs: 5,
            minimum_mean_improvement: 5.1,
            maximum_losses: 0,
        };
        assert_eq!(
            check_evidence(EVIDENCE, stricter).unwrap().reasons,
            [
                IneligibleReason::TooFewCompletePairs,
                IneligibleReason::MeanBelowThreshold,
                IneligibleReason::TooManyLosses
            ]
        );
    }

    #[test]
    fn missing_mean_never_qualifies_when_all_pairs_are_missing() {
        let missing = EvaluationEvidence {
            wins: 0,
            ties: 0,
            losses: 0,
            missing_pairs: 5,
            mean_improvement: None,
            ..EVIDENCE
        };
        assert_eq!(
            check_evidence(missing, POLICY).unwrap().reasons,
            [
                IneligibleReason::TooFewCompletePairs,
                IneligibleReason::MissingMean
            ]
        );
    }

    #[test]
    fn rejects_inconsistent_counts_and_impossible_means() {
        for evidence in [
            EvaluationEvidence {
                total_cases: 4,
                ..EVIDENCE
            },
            EvaluationEvidence {
                wins: usize::MAX,
                ..EVIDENCE
            },
            EvaluationEvidence {
                mean_improvement: None,
                ..EVIDENCE
            },
            EvaluationEvidence {
                mean_improvement: Some(f64::NAN),
                ..EVIDENCE
            },
            EvaluationEvidence {
                mean_improvement: Some(51.0),
                ..EVIDENCE
            },
        ] {
            assert!(check_evidence(evidence, POLICY).is_err());
        }
        assert!(
            check_evidence(
                EVIDENCE,
                EvidenceThresholds {
                    minimum_complete_pairs: 0,
                    ..POLICY
                }
            )
            .is_err()
        );
        assert!(
            check_evidence(
                EVIDENCE,
                EvidenceThresholds {
                    minimum_mean_improvement: f64::INFINITY,
                    ..POLICY
                }
            )
            .is_err()
        );
    }
}
