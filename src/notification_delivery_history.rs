//! Display recorded delivery and duplicate suppression without sending anything.
use crate::notification_inbox_record::{InboxRecord, validate_inbox_record};
use crate::reminder_delivery_state::{
    DeliveryState, DisplayEvidence, ReminderDelivery, transition_delivery,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery<'a> {
    Queued,
    Delivered {
        receipt: DisplayEvidence<'a>,
        at: i64,
    },
    Acknowledged {
        receipt: DisplayEvidence<'a>,
        delivered_at: i64,
        at: i64,
    },
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub notification: InboxRecord<'a>,
    pub source_revision: i64,
    pub occurrence_at: i64,
    pub delivery: Delivery<'a>,
    /// From the durable ledger for this exact occurrence, never inferred from the inbox state.
    pub duplicate_suppression_evidence: Option<i64>,
}

pub fn delivery_history<'a>(
    owner: i64,
    observed_at: i64,
    entries: &[Entry<'a>],
) -> Result<Vec<Entry<'a>>, &'static str> {
    if owner < 0 || !(0..=253_402_300_799).contains(&observed_at) || entries.len() > 128 {
        return Err("invalid delivery history scope");
    }
    let (mut notifications, mut occurrences) = (BTreeSet::new(), BTreeSet::new());
    for e in entries {
        let n = e.notification;
        validate_inbox_record(n)?;
        if n.owner_agent != owner
            || !notifications.insert(n.id)
            || e.source_revision <= 0
            || !(0..=n.recorded_at).contains(&e.occurrence_at)
            || n.recorded_at > observed_at
            || !occurrences.insert((
                n.source_kind as u8,
                n.source_id,
                e.source_revision,
                e.occurrence_at,
            ))
            || e.duplicate_suppression_evidence.is_some_and(|id| id <= 0)
        {
            return Err("invalid or duplicate occurrence evidence");
        }
        let (receipt, delivered_at, ack) = match e.delivery {
            Delivery::Queued | Delivery::Unknown => continue,
            Delivery::Delivered { receipt, at } => (receipt, at, None),
            Delivery::Acknowledged {
                receipt,
                delivered_at,
                at,
            } => (receipt, delivered_at, Some(at)),
        };
        if !(n.recorded_at..=observed_at).contains(&delivered_at)
            || ack.is_some_and(|at| !(delivered_at..=observed_at).contains(&at))
        {
            return Err("invalid delivery chronology");
        }
        use DeliveryState::*;
        let current = ReminderDelivery {
            id: n.id,
            state: Queued,
            evidence: None,
        };
        let current = transition_delivery(current, Queued, Displayed, Some(receipt))?;
        if ack.is_some() {
            transition_delivery(current, Displayed, Acknowledged, None)?;
        }
    }
    let mut rows = entries.to_vec();
    rows.sort_unstable_by_key(|e| (e.notification.recorded_at, e.notification.id));
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification_inbox_record::{InboxState, SourceKind};
    const E: Entry<'_> = Entry {
        notification: InboxRecord {
            id: 3,
            owner_agent: 0,
            source_kind: SourceKind::Routine,
            source_id: 4,
            title: "Briefing",
            body: "Local summary",
            recorded_at: 10,
            revision: 2,
            state: InboxState::Read,
        },
        source_revision: 6,
        occurrence_at: 9,
        delivery: Delivery::Unknown,
        duplicate_suppression_evidence: Some(8),
    };
    const RECEIPT: DisplayEvidence<'_> = DisplayEvidence {
        reminder_id: 3,
        receipt_id: "local-proof",
    };
    #[test]
    fn preserves_unknown_and_explicitly_recorded_receipt() {
        assert_eq!(delivery_history(0, 20, &[E]), Ok(vec![E]));
        let ack = Entry {
            delivery: Delivery::Acknowledged {
                receipt: RECEIPT,
                delivered_at: 12,
                at: 13,
            },
            ..E
        };
        assert_eq!(delivery_history(0, 20, &[ack]), Ok(vec![ack]));
    }
    #[test]
    fn rejects_duplicate_occurrences_and_foreign_or_future_receipts() {
        let duplicate = Entry {
            notification: InboxRecord {
                id: 4,
                ..E.notification
            },
            ..E
        };
        assert!(delivery_history(0, 20, &[duplicate, E]).is_err());
        for (receipt, at) in [
            (
                DisplayEvidence {
                    reminder_id: 8,
                    ..RECEIPT
                },
                12,
            ),
            (RECEIPT, 21),
        ] {
            let row = Entry {
                delivery: Delivery::Delivered { receipt, at },
                ..E
            };
            assert!(delivery_history(0, 20, &[row]).is_err());
        }
    }
}
