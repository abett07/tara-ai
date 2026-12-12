//! Display classification only. It does not authorize a retry or any other effect.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewOutcome {
    Pending,
    Denied,
    Completed,
    Failed,
    Unknown,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewDisplay {
    pub label: &'static str,
    pub requires_reconciliation: bool,
}

pub fn review_display(outcome: ReviewOutcome) -> ReviewDisplay {
    let label = match outcome {
        ReviewOutcome::Pending => "Pending review",
        ReviewOutcome::Denied => "Denied",
        ReviewOutcome::Completed => "Completed",
        ReviewOutcome::Failed => "Failed",
        ReviewOutcome::Unknown => "Outcome unknown",
        ReviewOutcome::Cancelled => "Cancelled",
    };
    ReviewDisplay {
        label,
        requires_reconciliation: outcome == ReviewOutcome::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::{ReviewOutcome::*, *};

    #[test]
    fn labels_each_explicit_outcome() {
        for (outcome, label) in [
            (Pending, "Pending review"),
            (Denied, "Denied"),
            (Completed, "Completed"),
            (Failed, "Failed"),
            (Unknown, "Outcome unknown"),
            (Cancelled, "Cancelled"),
        ] {
            assert_eq!(review_display(outcome).label, label);
        }
    }

    #[test]
    fn only_unknown_requires_reconciliation() {
        for outcome in [Pending, Denied, Completed, Failed, Cancelled] {
            assert!(!review_display(outcome).requires_reconciliation);
        }
        assert!(review_display(Unknown).requires_reconciliation);
    }
}
