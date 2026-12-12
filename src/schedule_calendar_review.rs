//! Reviews supplied future occurrences. The label is for display only; it is
//! not interpreted as a timezone and no occurrences are generated or saved.

use crate::local_time_offset::from_epoch_seconds;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarProposal<'a> {
    pub owner_agent: i64,
    pub zone_label: &'a str,
    pub offset_minutes: i16,
    pub occurrences: &'a [i64],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarReview<'a> {
    pub proposal: CalendarProposal<'a>,
    pub first: i64,
    pub last: i64,
    pub count: usize,
}

pub fn review_calendar<'a>(
    now: i64,
    proposal: CalendarProposal<'a>,
) -> Result<CalendarReview<'a>, &'static str> {
    let times = proposal.occurrences;
    if proposal.owner_agent < 0
        || !(1..=50).contains(&times.len())
        || proposal.zone_label.len() > 64
        || proposal.zone_label.trim().is_empty()
        || proposal.zone_label.chars().any(char::is_control)
    {
        return Err("invalid owner, occurrence count or zone label");
    }
    if times[0] <= now || times.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err("occurrences must be strictly increasing and in the future");
    }
    for &time in times {
        from_epoch_seconds(time, proposal.offset_minutes)?;
    }
    Ok(CalendarReview {
        proposal,
        first: times[0],
        last: times[times.len() - 1],
        count: times.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: CalendarProposal<'_> = CalendarProposal {
        owner_agent: 0,
        zone_label: "Owner supplied -06:00",
        offset_minutes: -360,
        occurrences: &[1_800_000_000, 1_800_003_600],
    };
    #[test]
    fn preserves_exact_occurrences_and_represents_summary() {
        let result = review_calendar(1_799_999_999, P).unwrap();
        assert_eq!(result.proposal, P);
        assert_eq!(
            (result.first, result.last, result.count),
            (1_800_000_000, 1_800_003_600, 2)
        );
    }
    #[test]
    fn rejects_bad_labels_times_offsets_and_sizes() {
        let now = 1_800_000_000;
        for occurrences in [
            &[][..],
            &[now],
            &[now - 1],
            &[now + 2, now + 1],
            &[now + 1, now + 1],
            &[i64::MAX],
            &[now + 1; 51],
        ] {
            assert!(review_calendar(now, CalendarProposal { occurrences, ..P }).is_err());
        }
        assert!(
            review_calendar(
                now - 1,
                CalendarProposal {
                    offset_minutes: 900,
                    ..P
                }
            )
            .is_err()
        );
        assert!(
            review_calendar(
                now - 1,
                CalendarProposal {
                    zone_label: "Bad\nlabel",
                    ..P
                }
            )
            .is_err()
        );
    }
}
