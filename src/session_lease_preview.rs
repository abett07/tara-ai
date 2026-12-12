//! Presents an explicit lease timestamp; no clock, renewal, retry or launch.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeasePreview {
    Active,
    ExpiringWithin30s,
    Expired,
    Closed,
    Unknown,
}

/// Seconds on the same timeline. Equality to the deadline means expired.
pub fn preview_lease(now: i64, deadline: Option<i64>, closed: bool) -> LeasePreview {
    if closed {
        return LeasePreview::Closed;
    }
    let Some(deadline) = deadline else {
        return LeasePreview::Unknown;
    };
    match deadline.saturating_sub(now) {
        i64::MIN..=0 => LeasePreview::Expired,
        1..=30 => LeasePreview::ExpiringWithin30s,
        _ => LeasePreview::Active,
    }
}

#[cfg(test)]
mod tests {
    use super::{LeasePreview::*, *};

    #[test]
    fn handles_near_expiry_and_exact_boundaries() {
        for (deadline, expected) in [
            (99, Expired),
            (100, Expired),
            (101, ExpiringWithin30s),
            (130, ExpiringWithin30s),
            (131, Active),
        ] {
            assert_eq!(preview_lease(100, Some(deadline), false), expected);
        }
    }

    #[test]
    fn closed_and_missing_are_distinct_and_extremes_do_not_wrap() {
        assert_eq!(preview_lease(0, None, false), Unknown);
        assert_eq!(preview_lease(0, None, true), Closed);
        assert_eq!(preview_lease(0, Some(100), true), Closed);
        assert_eq!(preview_lease(i64::MIN, Some(i64::MAX), false), Active);
        assert_eq!(preview_lease(i64::MAX, Some(i64::MIN), false), Expired);
    }
}
