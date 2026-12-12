//! Inert preview of one reviewed provider window and optional recorded event metadata.
use crate::connector_capability_meta::CapabilityAccess;
use crate::connector_scope_review::{Scope, review_scopes};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window<'a> {
    pub owner_agent: i64,
    pub grant_id: i64,
    pub grant_revision: i64,
    pub review_id: i64,
    pub calendar_catalog_id: i64,
    pub scope: Scope<'a>,
    pub start: i64,
    /// Exclusive UTC timestamp.
    pub end: i64,
    pub expires_at: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub event_record_id: i64,
    pub start: i64,
    pub end: i64,
    pub label: Option<&'a str>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot<'a> {
    pub reviewed: Window<'a>,
    pub evidence_id: i64,
    pub events: &'a [Event<'a>],
}
#[derive(Debug, PartialEq, Eq)]
pub struct CalendarPreview<'a> {
    pub reviewed: Window<'a>,
    pub expired: bool,
    /// None means unobserved, Some(empty) is an explicitly recorded empty result.
    pub events: Option<Vec<Event<'a>>>,
}

pub fn calendar_read_preview<'a>(
    selected_owner: i64,
    reviewed: Window<'a>,
    trusted_catalog: &[Scope<'a>],
    now: i64,
    snapshot: Option<Snapshot<'a>>,
) -> Result<CalendarPreview<'a>, &'static str> {
    let max_time = 253_402_300_799;
    if selected_owner < 0
        || reviewed.owner_agent != selected_owner
        || [
            reviewed.grant_id,
            reviewed.grant_revision,
            reviewed.review_id,
            reviewed.calendar_catalog_id,
        ]
        .iter()
        .any(|&v| v <= 0)
        || reviewed.scope.access != CapabilityAccess::Read
        || !(0..=max_time).contains(&now)
        || !(1..=max_time).contains(&reviewed.expires_at)
        || !(0..=max_time).contains(&reviewed.start)
        || !(0..=max_time).contains(&reviewed.end)
        || !(1..=31 * 86_400).contains(&(reviewed.end - reviewed.start))
    {
        return Err("invalid reviewed calendar window");
    }
    review_scopes(&[], &[reviewed.scope], trusted_catalog)?;
    let events = if let Some(s) = snapshot {
        if s.reviewed != reviewed || s.evidence_id <= 0 || s.events.len() > 100 {
            return Err("invalid or out-of-scope calendar snapshot");
        }
        let mut ids = BTreeSet::new();
        let mut rows = s.events.to_vec();
        for row in &rows {
            // Display events overlapping the reviewed half-open UTC window.
            if row.event_record_id <= 0
                || !ids.insert(row.event_record_id)
                || row.start < 0
                || row.end > max_time
                || row.end <= row.start
                || row.end <= reviewed.start
                || row.start >= reviewed.end
                || row.label.is_some_and(|s| {
                    s.len() > 240 || s.trim().is_empty() || s.chars().any(char::is_control)
                })
            {
                return Err("invalid or out-of-window event metadata");
            }
        }
        rows.sort_unstable_by_key(|e| (e.start, e.event_record_id));
        Some(rows)
    } else {
        None
    };
    Ok(CalendarPreview {
        reviewed,
        expired: now >= reviewed.expires_at,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCOPE: Scope<'_> = Scope {
        id: "calendar.events.readonly",
        access: CapabilityAccess::Read,
    };
    const WINDOW: Window<'_> = Window {
        owner_agent: 0,
        grant_id: 1,
        grant_revision: 2,
        review_id: 3,
        calendar_catalog_id: 4,
        scope: SCOPE,
        start: 30,
        end: 90,
        expires_at: 20,
    };
    const SNAP: Snapshot<'_> = Snapshot {
        reviewed: WINDOW,
        evidence_id: 5,
        events: &[],
    };
    #[test]
    fn distinguishes_unobserved_from_empty_and_reports_expired_review() {
        let missing = calendar_read_preview(0, WINDOW, &[SCOPE], 19, None).unwrap();
        assert!(!missing.expired);
        assert!(missing.events.is_none());
        let empty = calendar_read_preview(0, WINDOW, &[SCOPE], 20, Some(SNAP)).unwrap();
        assert!(empty.expired);
        assert_eq!(empty.events, Some(vec![]));
    }
    #[test]
    fn rejects_foreign_scope_writes_and_events_at_exclusive_end() {
        assert!(calendar_read_preview(1, WINDOW, &[SCOPE], 19, None).is_err());
        let write = Scope {
            access: CapabilityAccess::Write,
            ..SCOPE
        };
        assert!(
            calendar_read_preview(
                0,
                Window {
                    scope: write,
                    ..WINDOW
                },
                &[write],
                19,
                None
            )
            .is_err()
        );
        let event = Event {
            event_record_id: 7,
            start: 90,
            end: 95,
            label: None,
        };
        assert!(
            calendar_read_preview(
                0,
                WINDOW,
                &[SCOPE],
                19,
                Some(Snapshot {
                    events: &[event],
                    ..SNAP
                })
            )
            .is_err()
        );
        let stale = Snapshot {
            reviewed: Window {
                grant_revision: 1,
                ..WINDOW
            },
            ..SNAP
        };
        assert!(calendar_read_preview(0, WINDOW, &[SCOPE], 19, Some(stale)).is_err());
    }
}
