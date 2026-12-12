//! Validate exactly reviewed Google Calendar metadata reads. No OAuth or API calls.
use crate::connector_capability_meta::CapabilityAccess;
use crate::connector_scope_review::{Scope, review_scopes};
use crate::profile_pause_generation_fence::Pause;
use std::collections::BTreeSet;

pub const EVENT_READ_SCOPE: Scope<'static> = Scope {
    id: "https://www.googleapis.com/auth/calendar.events.readonly",
    access: CapabilityAccess::Read,
};
const MAX_EPOCH: i64 = 253_402_300_799;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub owner_agent: i64,
    pub id: i64,
    pub revision: i64,
    pub active: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    TimeOnly,
    TimeAndTitle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub grant: Grant,
    pub calendar_id: i64, // Opaque local identifier, resolved only by the connector.
    pub from: i64,
    pub until: i64,
    pub projection: Projection,
    pub limit: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review {
    pub window: Window,
    pub id: i64,
    pub issued_at: i64,
    pub expires_at: i64,
    pub pause_revision: i64,
    pub approved: bool,
    pub consumed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub id: i64,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub title: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<'a> {
    pub window: Window,
    pub review_id: i64,
    pub events: &'a [Event<'a>],
}

fn valid_window(w: Window) -> bool {
    w.grant.owner_agent >= 0
        && w.grant.id > 0
        && w.grant.revision > 0
        && w.grant.active
        && w.calendar_id > 0
        && w.from >= 0
        && w.until <= MAX_EPOCH
        && w.until > w.from
        && w.until - w.from <= 31 * 86_400
        && (1..=128).contains(&w.limit)
}

pub fn validate_read_window(
    now: i64,
    pause: Pause,
    current: Grant,
    scopes: &[Scope<'_>],
    proposed: Window,
    review: Review,
) -> Result<(), &'static str> {
    if !valid_window(proposed)
        || proposed.grant != current
        || proposed != review.window
        || review.id <= 0
        || !review.approved
        || review.consumed
        || review.issued_at < 0
        || now < review.issued_at
        || now >= review.expires_at
        || pause.revision < 0
        || pause.paused
        || pause.revision != review.pause_revision
        || scopes != [EVENT_READ_SCOPE]
    {
        return Err("unapproved, expired, overbroad or stale calendar read");
    }
    review_scopes(&[], scopes, &[EVENT_READ_SCOPE])?;
    Ok(())
}

/// Match the trusted receipt to its exact reviewed projection. Only wholly
/// contained events fit this window; authentication and current policy rechecks
/// before displaying a delayed response belong to the caller.
pub fn validate_event_projection(
    review: Review,
    observation: Observation<'_>,
) -> Result<(), &'static str> {
    let w = review.window;
    let events = observation.events;
    if !valid_window(w)
        || !review.approved
        || review.id <= 0
        || observation.window != w
        || observation.review_id != review.id
        || events.len() > usize::from(w.limit)
    {
        return Err("event metadata does not match the reviewed calendar window");
    }
    let mut seen = BTreeSet::new();
    for e in events {
        if e.id <= 0
            || !seen.insert(e.id)
            || e.start < w.from
            || e.end > w.until
            || e.end <= e.start
            || e.title.is_some_and(|t| {
                w.projection != Projection::TimeAndTitle
                    || t.len() > 200
                    || t.trim().is_empty()
                    || t.chars().any(char::is_control)
            })
        {
            return Err("out-of-window or unreviewed event metadata");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: Grant = Grant {
        owner_agent: 0,
        id: 4,
        revision: 1,
        active: true,
    };
    const W: Window = Window {
        grant: G,
        calendar_id: 5,
        from: 100,
        until: 200,
        projection: Projection::TimeOnly,
        limit: 2,
    };
    const R: Review = Review {
        window: W,
        id: 6,
        issued_at: 30,
        expires_at: 70,
        pause_revision: 2,
        approved: true,
        consumed: false,
    };
    const P: Pause = Pause {
        revision: 2,
        paused: false,
    };
    #[test]
    fn checks_review_owner_expiry_scope_and_pause() {
        let scopes = &[EVENT_READ_SCOPE];
        assert_eq!(validate_read_window(30, P, G, scopes, W, R), Ok(()));
        assert!(validate_read_window(70, P, G, scopes, W, R).is_err());
        assert!(
            validate_read_window(
                30,
                P,
                Grant {
                    owner_agent: 1,
                    ..G
                },
                scopes,
                W,
                R
            )
            .is_err()
        );
        assert!(
            validate_read_window(
                30,
                P,
                G,
                &[Scope {
                    access: CapabilityAccess::Write,
                    ..EVENT_READ_SCOPE
                }],
                W,
                R
            )
            .is_err()
        );
        assert!(validate_read_window(30, Pause { revision: 4, ..P }, G, scopes, W, R).is_err());
        assert!(validate_read_window(30, P, G, scopes, Window { until: 201, ..W }, R).is_err());
    }
    #[test]
    fn rejects_extra_fields_duplicate_and_out_of_range_events() {
        let e = Event {
            id: 1,
            start: 100,
            end: 200,
            all_day: false,
            title: None,
        };
        fn observation<'a>(events: &'a [Event<'a>]) -> Observation<'a> {
            Observation {
                window: W,
                review_id: R.id,
                events,
            }
        }
        assert_eq!(validate_event_projection(R, observation(&[e])), Ok(()));
        let changed = Observation {
            window: Window {
                calendar_id: 6,
                ..W
            },
            ..observation(&[])
        };
        assert!(validate_event_projection(R, changed).is_err());
        assert!(validate_event_projection(R, observation(&[e, e])).is_err());
        assert!(validate_event_projection(R, observation(&[Event { start: 99, ..e }])).is_err());
        assert!(
            validate_event_projection(
                R,
                observation(&[Event {
                    title: Some("Not approved"),
                    ..e
                }])
            )
            .is_err()
        );
    }
}
