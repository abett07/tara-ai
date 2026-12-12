//! Chronological display of recorded application events, not a state machine.

use crate::browser_receipt_state::{Observation, ReceiptState, classify_receipt};
use crate::jobs::Status;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub owner_agent: i64,
    pub application: i64,
    pub sequence: i64,
    pub recorded_at: i64,
    pub status: Status,
    pub observation: Option<(i64, Observation<'a>)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventRow<'a> {
    pub event: Event<'a>,
    pub receipt_status: Option<ReceiptState>,
}

/// Sort by authoritative sequence, not wall-clock time. Histories may be partial.
pub fn timeline<'a>(
    owner: i64,
    application: i64,
    events: &[Event<'a>],
) -> Result<Vec<EventRow<'a>>, &'static str> {
    if owner < 0 || application <= 0 || events.len() > 128 {
        return Err("invalid timeline scope or size");
    }
    let mut result = BTreeMap::new();
    for &event in events {
        if event.owner_agent != owner
            || event.application != application
            || event.sequence <= 0
            || event.recorded_at < 0
        {
            return Err("invalid or cross-scope application event");
        }
        let receipt_status = event
            .observation
            .map(|(action, observed)| classify_receipt(action, observed))
            .transpose()?;
        match (event.status, receipt_status) {
            (Status::Submitted, Some(ReceiptState::VerifiedSuccess))
            | (Status::OutcomeUnknown, Some(ReceiptState::DispatchedUnknown))
            | (Status::Failed, Some(ReceiptState::VerifiedFailure | ReceiptState::NotDispatched))
            | (Status::InProgress, Some(ReceiptState::DispatchedUnknown)) => {}
            (Status::Submitted | Status::OutcomeUnknown, _) => {
                return Err("missing required outcome evidence");
            }
            (_, None) => {}
            _ => return Err("receipt contradicts event"),
        }
        if result
            .insert(
                event.sequence,
                EventRow {
                    event,
                    receipt_status,
                },
            )
            .is_some()
        {
            return Err("duplicate event sequence");
        }
    }
    Ok(result.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::Receipt;
    const E: Event<'_> = Event {
        owner_agent: 0,
        application: 1,
        sequence: 1,
        recorded_at: 100,
        status: Status::OutcomeUnknown,
        observation: Some((7, Observation::DispatchedUnknown)),
    };
    #[test]
    fn preserves_unknown_then_explicit_confirmation_in_sequence_order() {
        let submitted = Event {
            sequence: 2,
            recorded_at: 99,
            status: Status::Submitted,
            observation: Some((
                7,
                Observation::VerifiedSuccess(Receipt {
                    action_id: 7,
                    receipt_id: "fixture",
                }),
            )),
            ..E
        };
        let rows = timeline(0, 1, &[submitted, E]).unwrap();
        assert_eq!(
            rows[0].receipt_status,
            Some(ReceiptState::DispatchedUnknown)
        );
        assert_eq!(rows[1].event, submitted);
    }
    #[test]
    fn no_receipt_invention_cross_scope_or_duplicate_events() {
        assert!(
            timeline(
                0,
                1,
                &[Event {
                    status: Status::Submitted,
                    observation: None,
                    ..E
                }]
            )
            .is_err()
        );
        assert!(timeline(0, 1, &[E, E]).is_err());
        assert!(timeline(0, 2, &[E]).is_err());
        assert!(
            timeline(
                0,
                1,
                &[Event {
                    status: Status::Failed,
                    ..E
                }]
            )
            .is_err()
        );
    }
}
