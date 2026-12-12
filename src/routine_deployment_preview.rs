//! Display exact routine and dry-run evidence. Neither approves nor deploys.
use crate::routine_occurrence_identity::{OccurrenceKey, RecurrenceKey, validate_occurrences};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cadence {
    IntervalSeconds(u32),
    NamedCalendar {
        every_days: u16,
        hour: u8,
        minute: u8,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routine<'a> {
    pub key: RecurrenceKey<'a>,
    pub cadence: Cadence,
    pub proposed_operation: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DryRun<'a> {
    pub routine: Routine<'a>,
    pub evidence_id: i64,
    pub succeeded: bool,
    pub sampled_occurrences: &'a [OccurrenceKey<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Review {
    Pending,
    Recorded { id: i64, expires_at: i64 },
    Revoked { id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewRecord<'a> {
    pub routine: Routine<'a>,
    pub state: Review,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeploymentPreview<'a> {
    pub routine: Routine<'a>,
    pub dry_run: Option<DryRun<'a>>,
    pub review: Review,
    pub expired: bool,
    pub paused: bool,
}

pub fn deployment_preview<'a>(
    owner: i64,
    routine: Routine<'a>,
    dry_run: Option<DryRun<'a>>,
    review: ReviewRecord<'_>,
    paused: bool,
    now: i64,
) -> Result<DeploymentPreview<'a>, &'static str> {
    let max_time = 253_402_300_799;
    validate_occurrences(routine.key, &[])?;
    if owner != routine.key.owner_agent
        || routine != review.routine
        || !(0..=max_time).contains(&now)
        || !(1..=2048).contains(&routine.proposed_operation.len())
        || routine.proposed_operation.trim().is_empty()
        || routine.proposed_operation.chars().any(char::is_control)
        || !match routine.cadence {
            Cadence::IntervalSeconds(s) => (1..=31_536_000).contains(&s),
            Cadence::NamedCalendar {
                every_days,
                hour,
                minute,
            } => (1..=365).contains(&every_days) && hour < 24 && minute < 60,
        }
    {
        return Err("invalid or stale routine preview");
    }
    if let Some(d) = dry_run {
        if d.evidence_id <= 0 || d.routine != routine {
            return Err("dry run belongs to a different review snapshot");
        }
        validate_occurrences(routine.key, d.sampled_occurrences)?;
    }
    let expired = match review.state {
        Review::Pending => false,
        Review::Recorded { id, expires_at } if id > 0 && (1..=max_time).contains(&expires_at) => {
            now >= expires_at
        }
        Review::Revoked { id } if id > 0 => false,
        _ => return Err("invalid review observation"),
    };
    Ok(DeploymentPreview {
        routine,
        dry_run,
        review: review.state,
        expired,
        paused,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: Routine<'_> = Routine {
        key: RecurrenceKey {
            owner_agent: 0,
            routine_id: 2,
            revision: 3,
            zone: "UTC",
        },
        cadence: Cadence::NamedCalendar {
            every_days: 1,
            hour: 9,
            minute: 30,
        },
        proposed_operation: "Summarize local project tasks",
    };
    const DRY: DryRun<'_> = DryRun {
        routine: R,
        evidence_id: 11,
        succeeded: true,
        sampled_occurrences: &[],
    };
    #[test]
    fn dry_run_does_not_change_pending_review() {
        let pending = ReviewRecord {
            routine: R,
            state: Review::Pending,
        };
        let row = deployment_preview(0, R, Some(DRY), pending, false, 30).unwrap();
        assert_eq!(row.review, Review::Pending);
        assert_eq!(row.dry_run, Some(DRY));
    }
    #[test]
    fn reports_expiry_at_boundary_and_rejects_stale_or_foreign_review() {
        let recorded = ReviewRecord {
            routine: R,
            state: Review::Recorded {
                id: 8,
                expires_at: 30,
            },
        };
        let row = deployment_preview(0, R, None, recorded, true, 30).unwrap();
        assert!(row.expired && row.paused);
        assert!(deployment_preview(1, R, None, recorded, true, 30).is_err());
        let edited = Routine {
            proposed_operation: "Send email",
            ..R
        };
        assert!(deployment_preview(0, edited, None, recorded, true, 30).is_err());
    }
}
