//! Chooses among explicit caller-supplied UTC candidates. No timezone database.

use crate::local_time_offset::{LocalTime, to_epoch_seconds};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UtcCandidate {
    pub epoch_seconds: i64,
    pub offset_minutes: i16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapPolicy {
    Reject,
    Skip,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldPolicy {
    Reject,
    Earlier,
    Later,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    SkippedGap,
    Unique(UtcCandidate),
    Fold {
        earlier: UtcCandidate,
        later: UtcCandidate,
        selected: UtcCandidate,
    },
}

pub fn resolve_occurrence(
    local: LocalTime,
    candidates: &[UtcCandidate],
    gap: GapPolicy,
    fold: FoldPolicy,
) -> Result<Resolution, &'static str> {
    to_epoch_seconds(local, 0)?;
    if candidates.len() > 2
        || candidates
            .windows(2)
            .any(|p| p[0].epoch_seconds >= p[1].epoch_seconds)
    {
        return Err("UTC candidates must be unique and in order");
    }
    for c in candidates {
        if to_epoch_seconds(local, c.offset_minutes)? != c.epoch_seconds {
            return Err("candidate does not match local time and offset");
        }
    }
    Ok(match candidates {
        [] if gap == GapPolicy::Skip => Resolution::SkippedGap,
        [] => return Err("local occurrence has no supplied UTC instant"),
        [only] => Resolution::Unique(*only),
        [earlier, later] => {
            let selected = match fold {
                FoldPolicy::Reject => {
                    return Err("ambiguous local occurrence requires explicit fold choice");
                }
                FoldPolicy::Earlier => earlier,
                FoldPolicy::Later => later,
            };
            Resolution::Fold {
                earlier: *earlier,
                later: *later,
                selected: *selected,
            }
        }
        _ => return Err("too many candidates"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const LOCAL: LocalTime = LocalTime {
        year: 2026,
        month: 11,
        day: 1,
        hour: 1,
        minute: 30,
        second: 0,
    };
    fn candidate(offset_minutes: i16) -> UtcCandidate {
        UtcCandidate {
            epoch_seconds: to_epoch_seconds(LOCAL, offset_minutes).unwrap(),
            offset_minutes,
        }
    }
    #[test]
    fn distinguishes_gap_unique_and_explicit_fold_selection() {
        let (a, b) = (candidate(-240), candidate(-300));
        assert_eq!(
            resolve_occurrence(LOCAL, &[], GapPolicy::Skip, FoldPolicy::Reject),
            Ok(Resolution::SkippedGap)
        );
        assert_eq!(
            resolve_occurrence(LOCAL, &[a], GapPolicy::Reject, FoldPolicy::Reject),
            Ok(Resolution::Unique(a))
        );
        for (policy, selected) in [(FoldPolicy::Earlier, a), (FoldPolicy::Later, b)] {
            assert_eq!(
                resolve_occurrence(LOCAL, &[a, b], GapPolicy::Reject, policy),
                Ok(Resolution::Fold {
                    earlier: a,
                    later: b,
                    selected
                })
            );
        }
        assert!(resolve_occurrence(LOCAL, &[a, b], GapPolicy::Reject, FoldPolicy::Reject).is_err());
    }
    #[test]
    fn rejects_bad_candidate_order_and_inconsistent_instants() {
        let (a, b) = (candidate(-240), candidate(-300));
        for c in [
            &[b, a][..],
            &[a, a],
            &[a, b, b],
            &[UtcCandidate {
                offset_minutes: 0,
                ..a
            }],
        ] {
            assert!(resolve_occurrence(LOCAL, c, GapPolicy::Skip, FoldPolicy::Later).is_err());
        }
        assert!(resolve_occurrence(LOCAL, &[], GapPolicy::Reject, FoldPolicy::Later).is_err());
    }
}
