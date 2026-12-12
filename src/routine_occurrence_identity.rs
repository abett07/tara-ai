//! Bind the scheduler's resolved identity to one scoped recurrence revision.

use crate::local_time_offset::{LocalTime, to_epoch_seconds};
use crate::zoned_occurrence_policy::UtcCandidate;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecurrenceKey<'a> {
    pub owner_agent: i64,
    pub routine_id: i64,
    pub revision: i64,
    pub zone: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OccurrenceKey<'a> {
    pub recurrence: RecurrenceKey<'a>,
    pub original_local: LocalTime,
    pub instant: UtcCandidate,
}

/// No named-zone lookup. Supply authoritative candidates/choices and recheck
/// the durable occurrence ledger with an atomic uniqueness constraint.
pub fn validate_occurrences(
    expected: RecurrenceKey<'_>,
    resolved: &[OccurrenceKey<'_>],
) -> Result<(), &'static str> {
    let z = expected.zone;
    if expected.owner_agent < 0
        || expected.routine_id <= 0
        || expected.revision <= 0
        || resolved.len() > 128
        || z.len() > 64
        || !(z == "UTC" || z.contains('/'))
        || z.split('/').any(|p| {
            !p.starts_with(|c: char| c.is_ascii_alphabetic())
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
        })
    {
        return Err("invalid recurrence scope, zone label or sample size");
    }
    let (mut wall_times, mut instants) = (BTreeSet::new(), BTreeSet::new());
    for o in resolved {
        if o.recurrence != expected
            || to_epoch_seconds(o.original_local, o.instant.offset_minutes)?
                != o.instant.epoch_seconds
        {
            return Err("stale recurrence revision or inconsistent occurrence instant");
        }
        let wall = to_epoch_seconds(o.original_local, 0)?;
        if !wall_times.insert(wall) || !instants.insert(o.instant.epoch_seconds) {
            return Err("duplicate wall-clock or UTC occurrence");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: RecurrenceKey<'_> = RecurrenceKey {
        owner_agent: 0,
        routine_id: 6,
        revision: 1,
        zone: "America/Chicago",
    };
    const FOLD: OccurrenceKey<'_> = OccurrenceKey {
        recurrence: KEY,
        original_local: LocalTime {
            year: 2027,
            month: 11,
            day: 7,
            hour: 1,
            minute: 30,
            second: 0,
        },
        instant: UtcCandidate {
            epoch_seconds: 1825569000,
            offset_minutes: -300,
        },
    };
    #[test]
    fn permits_one_resolved_fold_not_duplicate_or_two_choices() {
        let later = OccurrenceKey {
            instant: UtcCandidate {
                epoch_seconds: 1825572600,
                offset_minutes: -360,
            },
            ..FOLD
        };
        assert_eq!(validate_occurrences(KEY, &[FOLD]), Ok(()));
        assert_eq!(validate_occurrences(KEY, &[later]), Ok(()));
        assert!(validate_occurrences(KEY, &[FOLD, later]).is_err());
        assert!(validate_occurrences(KEY, &[FOLD, FOLD]).is_err());
    }
    #[test]
    fn rejects_stale_schedule_and_inconsistent_utc_instant() {
        assert!(validate_occurrences(RecurrenceKey { revision: 2, ..KEY }, &[FOLD]).is_err());
        let bad = OccurrenceKey {
            instant: UtcCandidate {
                epoch_seconds: 0,
                ..FOLD.instant
            },
            ..FOLD
        };
        assert!(validate_occurrences(KEY, &[bad]).is_err());
    }
}
