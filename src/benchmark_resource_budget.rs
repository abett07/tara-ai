//! Post-run budget evidence for an exact pair, not quotas, cost or estimates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairKey {
    pub benchmark_id: i64,
    pub baseline_run_id: i64,
    pub assisted_run_id: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub pair: PairKey,
    pub review_id: i64,
    pub max_elapsed_ms: u64,
    pub max_total_tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub run_id: i64,
    pub elapsed_ms: Option<u64>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Within { total: u64 },
    Exceeded,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub elapsed: Metric,
    pub tokens: Metric,
}

fn metric<const N: usize>(items: [Option<u64>; N], cap: u64) -> Metric {
    let (mut total, mut missing) = (0_u64, false);
    for n in items {
        if let Some(n) = n {
            let Some(sum) = total.checked_add(n) else {
                return Metric::Exceeded;
            };
            if sum > cap {
                return Metric::Exceeded;
            }
            total = sum;
        } else {
            missing = true;
        }
    }
    if missing {
        Metric::Unknown
    } else {
        Metric::Within { total }
    }
}

/// Elapsed is the sum of recorded arm durations, not the pair's wall-clock time.
pub fn check_resource_budget(
    expected: PairKey,
    reviewed: Budget,
    baseline: Usage,
    assisted: Usage,
) -> Result<Comparison, &'static str> {
    if expected != reviewed.pair
        || expected.benchmark_id <= 0
        || reviewed.review_id <= 0
        || baseline.run_id <= 0
        || assisted.run_id <= 0
        || baseline.run_id == assisted.run_id
        || (baseline.run_id, assisted.run_id)
            != (expected.baseline_run_id, expected.assisted_run_id)
        || !(1..=86_400_000).contains(&reviewed.max_elapsed_ms)
        || reviewed.max_total_tokens > 100_000_000
    {
        return Err("unreviewed pair or invalid evaluation budget");
    }
    Ok(Comparison {
        elapsed: metric(
            [baseline.elapsed_ms, assisted.elapsed_ms],
            reviewed.max_elapsed_ms,
        ),
        tokens: metric(
            [
                baseline.input_tokens,
                baseline.output_tokens,
                assisted.input_tokens,
                assisted.output_tokens,
            ],
            reviewed.max_total_tokens,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const K: PairKey = PairKey {
        benchmark_id: 1,
        baseline_run_id: 2,
        assisted_run_id: 3,
    };
    const B: Budget = Budget {
        pair: K,
        review_id: 4,
        max_elapsed_ms: 100,
        max_total_tokens: 100,
    };
    const L: Usage = Usage {
        run_id: 2,
        elapsed_ms: Some(50),
        input_tokens: Some(20),
        output_tokens: Some(30),
    };
    const R: Usage = Usage { run_id: 3, ..L };
    #[test]
    fn includes_both_arms_both_token_kinds_and_exact_limit() {
        let both = Metric::Within { total: 100 };
        assert_eq!(
            check_resource_budget(K, B, L, R),
            Ok(Comparison {
                elapsed: both,
                tokens: both
            })
        );
        assert!(check_resource_budget(K, B, R, L).is_err());
    }
    #[test]
    fn keeps_missing_unknown_and_known_overage_definitive() {
        let left = Usage {
            input_tokens: None,
            output_tokens: Some(u64::MAX),
            ..L
        };
        let right = Usage {
            elapsed_ms: None,
            ..R
        };
        assert_eq!(
            check_resource_budget(K, B, left, right),
            Ok(Comparison {
                elapsed: Metric::Unknown,
                tokens: Metric::Exceeded
            })
        );
        assert_eq!(
            check_resource_budget(
                K,
                B,
                Usage {
                    output_tokens: None,
                    ..L
                },
                R
            )
            .unwrap()
            .tokens,
            Metric::Unknown
        );
    }
}
