//! Classifies recorded refresh state; no timer, scheduling, retry or network.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshFlag {
    Idle,
    Paused,
    InFlight,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshState {
    Fresh,
    Due,
    Paused,
    Busy,
    Unknown,
}

/// An idle widget with no known success is Unknown. Age exactly equal to the
/// interval is Due. Unknown is not permission to attempt a refresh.
pub fn classify_refresh(
    now: i64,
    last_success: Option<i64>,
    interval_seconds: i64,
    flag: RefreshFlag,
) -> Result<RefreshState, &'static str> {
    if !(60..=86_400).contains(&interval_seconds) {
        return Err("refresh interval outside 60–86400 seconds");
    }
    if last_success.is_some_and(|last| last > now) {
        return Err("last success is in the future");
    }
    Ok(match flag {
        RefreshFlag::Paused => RefreshState::Paused,
        RefreshFlag::InFlight => RefreshState::Busy,
        RefreshFlag::Unknown => RefreshState::Unknown,
        RefreshFlag::Idle => match last_success {
            None => RefreshState::Unknown,
            Some(last) if now.saturating_sub(last) < interval_seconds => RefreshState::Fresh,
            Some(_) => RefreshState::Due,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::RefreshFlag::{Idle, InFlight};
    use super::*;

    #[test]
    fn classifies_fresh_due_and_extreme_ages() {
        assert_eq!(
            classify_refresh(100, Some(41), 60, Idle),
            Ok(RefreshState::Fresh)
        );
        assert_eq!(
            classify_refresh(100, Some(40), 60, Idle),
            Ok(RefreshState::Due)
        );
        assert_eq!(
            classify_refresh(i64::MAX, Some(i64::MIN), 86_400, Idle),
            Ok(RefreshState::Due)
        );
    }

    #[test]
    fn respects_explicit_flags_and_rejects_bad_data_in_any_state() {
        assert_eq!(
            classify_refresh(100, Some(0), 60, RefreshFlag::Paused),
            Ok(RefreshState::Paused)
        );
        assert_eq!(
            classify_refresh(100, None, 60, InFlight),
            Ok(RefreshState::Busy)
        );
        assert_eq!(
            classify_refresh(100, Some(100), 60, RefreshFlag::Unknown),
            Ok(RefreshState::Unknown)
        );
        assert_eq!(
            classify_refresh(100, None, 60, Idle),
            Ok(RefreshState::Unknown)
        );
        assert!(classify_refresh(100, Some(101), 60, InFlight).is_err());
        assert!(classify_refresh(100, None, 59, Idle).is_err());
        assert!(classify_refresh(100, None, 86_401, Idle).is_err());
    }
}
