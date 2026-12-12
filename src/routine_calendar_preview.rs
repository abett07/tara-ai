//! Display supplied resolved occurrences. No zone lookup or candidate generation.

use crate::local_time_offset::{LocalTime, to_epoch_seconds};
use crate::zoned_occurrence_policy::{Resolution, UtcCandidate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub original_local: LocalTime,
    pub resolution: Resolution,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarPreview<'a> {
    pub zone: &'a str,
    pub occurrences: &'a [Occurrence],
}

pub fn calendar_preview(p: CalendarPreview<'_>) -> Result<CalendarPreview<'_>, &'static str> {
    if p.zone.len() > 64
        || !(p.zone == "UTC" || p.zone.contains('/'))
        || p.zone.split('/').any(|part| {
            !part.starts_with(|c: char| c.is_ascii_alphabetic())
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
        })
        || p.occurrences.len() > 50
    {
        return Err("invalid display zone or occurrence count");
    }
    let mut previous = None;
    for o in p.occurrences {
        // Offset zero validates the wall-clock fields only; this isn't the UTC occurrence.
        let wall = to_epoch_seconds(o.original_local, 0)?;
        if previous.replace(wall).is_some_and(|last| last >= wall) {
            return Err("local rows must be ordered and unique");
        }
        let valid_utc = |c: UtcCandidate| {
            (-840..=840).contains(&c.offset_minutes)
                && (-50_400..=253_402_300_799).contains(&c.epoch_seconds)
        };
        match o.resolution {
            Resolution::Unique(c) if !valid_utc(c) => {
                return Err("UTC candidate outside preview bounds");
            }
            Resolution::Fold {
                earlier,
                later,
                selected,
            } if !valid_utc(earlier)
                || !valid_utc(later)
                || earlier.epoch_seconds >= later.epoch_seconds
                || (selected != earlier && selected != later) =>
            {
                return Err("invalid supplied fold evidence");
            }
            _ => {}
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DAY: LocalTime = LocalTime {
        year: 2027,
        month: 3,
        day: 14,
        hour: 2,
        minute: 30,
        second: 0,
    };
    const GAP: Occurrence = Occurrence {
        original_local: DAY,
        resolution: Resolution::SkippedGap,
    };
    const P: CalendarPreview<'_> = CalendarPreview {
        zone: "America/Chicago",
        occurrences: &[GAP],
    };
    #[test]
    fn preserves_supplied_gap_and_does_not_invent_an_instant() {
        assert_eq!(calendar_preview(P), Ok(P));
        assert!(calendar_preview(CalendarPreview { zone: "", ..P }).is_err());
        assert!(
            calendar_preview(CalendarPreview {
                occurrences: &[GAP, GAP],
                ..P
            })
            .is_err()
        );
    }
    #[test]
    fn preserves_fold_choice_but_rejects_an_unreported_selection() {
        let earlier = UtcCandidate {
            epoch_seconds: 1825569000,
            offset_minutes: -300,
        };
        let later = UtcCandidate {
            epoch_seconds: 1825572600,
            offset_minutes: -360,
        };
        let fold = |selected| Occurrence {
            original_local: LocalTime {
                month: 11,
                day: 7,
                hour: 1,
                ..DAY
            },
            resolution: Resolution::Fold {
                earlier,
                later,
                selected,
            },
        };
        let latest = [fold(later)];
        let preview = CalendarPreview {
            occurrences: &latest,
            ..P
        };
        assert_eq!(calendar_preview(preview), Ok(preview));
        assert!(
            calendar_preview(CalendarPreview {
                occurrences: &[fold(UtcCandidate {
                    epoch_seconds: 0,
                    ..earlier
                })],
                ..P
            })
            .is_err()
        );
    }
}
