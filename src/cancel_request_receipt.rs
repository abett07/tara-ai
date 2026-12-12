//! Records an already-observed cancellation outcome. It never stops a process,
//! deduces success, or authorizes replay of an uncertain external operation.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunClaim {
    pub run_id: i64,
    /// No claim is valid only for a request or pre-dispatch acknowledgement.
    pub claim_generation: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelOutcome {
    Requested,
    AcknowledgedBeforeDispatch,
    StoppedLocal,
    UnknownExternal,
    CompletedBeforeStop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CancelReceipt {
    pub identity: RunClaim,
    pub observed_at: i64,
    pub outcome: CancelOutcome,
}

pub fn classify_cancellation(
    expected: RunClaim,
    receipt: CancelReceipt,
) -> Result<CancelOutcome, &'static str> {
    if expected.run_id <= 0
        || expected.claim_generation.is_some_and(|g| g <= 0)
        || receipt.identity != expected
        || receipt.observed_at < 0
    {
        return Err("invalid or mismatched run claim");
    }
    if expected.claim_generation.is_none()
        && !matches!(
            receipt.outcome,
            CancelOutcome::Requested | CancelOutcome::AcknowledgedBeforeDispatch
        )
    {
        return Err("observed execution outcome needs a claim");
    }
    Ok(receipt.outcome)
}

#[cfg(test)]
mod tests {
    use super::{CancelOutcome::*, *};
    const KEY: RunClaim = RunClaim {
        run_id: 9,
        claim_generation: Some(2),
    };
    #[test]
    fn preserves_each_explicit_outcome() {
        for outcome in [
            Requested,
            AcknowledgedBeforeDispatch,
            StoppedLocal,
            UnknownExternal,
            CompletedBeforeStop,
        ] {
            assert_eq!(
                classify_cancellation(
                    KEY,
                    CancelReceipt {
                        identity: KEY,
                        observed_at: 42,
                        outcome
                    }
                ),
                Ok(outcome)
            );
        }
    }
    #[test]
    fn rejects_stale_claims_and_unclaimed_execution_outcomes() {
        let receipt = CancelReceipt {
            identity: KEY,
            observed_at: 42,
            outcome: UnknownExternal,
        };
        for expected in [
            RunClaim {
                claim_generation: Some(3),
                ..KEY
            },
            RunClaim { run_id: 8, ..KEY },
        ] {
            assert!(classify_cancellation(expected, receipt).is_err());
        }
        let unclaimed = RunClaim {
            claim_generation: None,
            ..KEY
        };
        let prior = CancelReceipt {
            identity: unclaimed,
            ..receipt
        };
        assert!(classify_cancellation(unclaimed, prior).is_err());
        assert_eq!(
            classify_cancellation(
                unclaimed,
                CancelReceipt {
                    outcome: AcknowledgedBeforeDispatch,
                    ..prior
                }
            ),
            Ok(AcknowledgedBeforeDispatch)
        );
    }
}
