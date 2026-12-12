//! Counts supplied local widget events in a rolling 90-day seconds window.
//! Caller owns event persistence, scoping and retention. No telemetry is emitted.

use std::collections::BTreeSet;

pub const WINDOW_SECONDS: i64 = 90 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageAction {
    Viewed,
    Edited,
    Refreshed,
    Duplicated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageEvent {
    pub event_sequence: i64,
    pub widget_id: i64,
    pub widget_revision: i64,
    pub action: UsageAction,
    pub recorded_at: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UsageCounts {
    pub viewed: usize,
    pub edited: usize,
    pub refreshed: usize,
    pub duplicated: usize,
}

pub fn validate_usage_event(e: UsageEvent) -> Result<(), &'static str> {
    if e.event_sequence <= 0 || e.widget_id <= 0 || e.widget_revision <= 0 || e.recorded_at < 0 {
        return Err("invalid usage identity or timestamp");
    }
    Ok(())
}

/// Both window edges are inclusive. Reject future or duplicate input even
/// when it would not affect the rendered summary.
pub fn summarize_usage(now: i64, events: &[UsageEvent]) -> Result<UsageCounts, &'static str> {
    if now < 0 || events.len() > 1000 {
        return Err("invalid clock or more than 1000 events");
    }
    let earliest = now.saturating_sub(WINDOW_SECONDS);
    let mut ids = BTreeSet::new();
    let mut counts = UsageCounts::default();
    for &e in events {
        validate_usage_event(e)?;
        if e.recorded_at > now || !ids.insert(e.event_sequence) {
            return Err("future event or duplicate sequence");
        }
        if e.recorded_at < earliest {
            continue;
        }
        match e.action {
            UsageAction::Viewed => counts.viewed += 1,
            UsageAction::Edited => counts.edited += 1,
            UsageAction::Refreshed => counts.refreshed += 1,
            UsageAction::Duplicated => counts.duplicated += 1,
        }
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::{UsageAction::*, *};
    fn event(event_sequence: i64, recorded_at: i64, action: UsageAction) -> UsageEvent {
        UsageEvent {
            event_sequence,
            recorded_at,
            action,
            widget_id: 2,
            widget_revision: 5,
        }
    }
    #[test]
    fn counts_only_supplied_events_inside_window_including_endpoints() {
        let now = WINDOW_SECONDS + 10;
        let events = [
            event(1, 9, Viewed),
            event(2, 10, Viewed),
            event(3, now, Edited),
            event(4, now, Refreshed),
            event(5, 11, Duplicated),
        ];
        assert_eq!(
            summarize_usage(now, &events),
            Ok(UsageCounts {
                viewed: 1,
                edited: 1,
                refreshed: 1,
                duplicated: 1
            })
        );
    }
    #[test]
    fn rejects_future_duplicates_bad_ids_and_excess_events() {
        let e = event(1, 4, Viewed);
        assert!(summarize_usage(3, &[e]).is_err());
        assert!(summarize_usage(WINDOW_SECONDS + 99, &[e, e]).is_err());
        assert!(summarize_usage(5, &[e; 1001]).is_err());
        assert!(
            validate_usage_event(UsageEvent {
                widget_revision: 0,
                ..e
            })
            .is_err()
        );
    }
}
