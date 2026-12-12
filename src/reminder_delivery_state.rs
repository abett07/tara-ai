//! Check a reminder delivery transition against the current persisted state.
//! Receipt provenance belongs to the caller; this module never displays or replays a reminder.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryState {
    Queued,
    Displayed,
    Acknowledged,
    Dismissed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayEvidence<'a> {
    pub reminder_id: i64,
    pub receipt_id: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReminderDelivery<'a> {
    pub id: i64,
    pub state: DeliveryState,
    pub evidence: Option<DisplayEvidence<'a>>,
}

pub fn transition_delivery<'a>(
    current: ReminderDelivery<'a>,
    expected: DeliveryState,
    target: DeliveryState,
    observed: Option<DisplayEvidence<'a>>,
) -> Result<ReminderDelivery<'a>, &'static str> {
    use DeliveryState::*;
    if current.id <= 0 || current.state != expected {
        return Err("invalid or stale reminder state");
    }
    let valid = |e: DisplayEvidence<'_>| {
        e.reminder_id == current.id
            && e.receipt_id.len() <= 128
            && !e.receipt_id.trim().is_empty()
            && !e.receipt_id.chars().any(char::is_control)
    };
    if current.evidence.is_some_and(|e| !valid(e))
        || (matches!(expected, Displayed | Acknowledged) && current.evidence.is_none())
        || (matches!(expected, Queued | Unknown) && current.evidence.is_some())
    {
        return Err("invalid persisted display evidence");
    }

    let evidence = match (expected, target, observed) {
        (Queued, Displayed, Some(e)) if valid(e) => Some(e),
        (Queued, Unknown | Dismissed, None)
        | (Displayed, Acknowledged | Dismissed, None)
        | (Acknowledged | Unknown, Dismissed, None) => current.evidence,
        _ => return Err("invalid delivery transition or evidence"),
    };
    Ok(ReminderDelivery {
        state: target,
        evidence,
        ..current
    })
}

#[cfg(test)]
mod tests {
    use super::{DeliveryState::*, *};
    const QUEUE: ReminderDelivery<'_> = ReminderDelivery {
        id: 1,
        state: Queued,
        evidence: None,
    };
    const EVIDENCE: DisplayEvidence<'_> = DisplayEvidence {
        reminder_id: 1,
        receipt_id: "fixture-001",
    };

    #[test]
    fn binds_evidence_to_display_and_retains_it_through_acknowledgement() {
        let displayed = transition_delivery(QUEUE, Queued, Displayed, Some(EVIDENCE)).unwrap();
        let ack = transition_delivery(displayed, Displayed, Acknowledged, None).unwrap();
        let dismissed = transition_delivery(ack, Acknowledged, Dismissed, None).unwrap();
        assert_eq!(dismissed.evidence, Some(EVIDENCE));
        assert!(transition_delivery(displayed, Queued, Dismissed, None).is_err());
    }

    #[test]
    fn rejects_missing_or_wrong_evidence_and_does_not_replay_unknown() {
        assert!(transition_delivery(QUEUE, Queued, Displayed, None).is_err());
        for e in [
            DisplayEvidence {
                reminder_id: 2,
                ..EVIDENCE
            },
            DisplayEvidence {
                receipt_id: "\tx",
                ..EVIDENCE
            },
        ] {
            assert!(transition_delivery(QUEUE, Queued, Displayed, Some(e)).is_err());
        }
        let unknown = transition_delivery(QUEUE, Queued, Unknown, None).unwrap();
        assert!(transition_delivery(unknown, Unknown, Queued, None).is_err());
        assert!(transition_delivery(unknown, Unknown, Displayed, Some(EVIDENCE)).is_err());
        assert_eq!(
            transition_delivery(unknown, Unknown, Dismissed, None)
                .unwrap()
                .evidence,
            None
        );
    }
}
