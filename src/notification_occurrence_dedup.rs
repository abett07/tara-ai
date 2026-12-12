//! Deduplication identity for a revisioned source occurrence, not a delivery API.
use crate::notification_inbox_record::{InboxRecord, SourceKind, validate_inbox_record};
use crate::reminder_delivery_state::{DeliveryState, ReminderDelivery, transition_delivery};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub owner_agent: i64,
    pub kind: SourceKind,
    pub source_id: i64,
    pub source_revision: i64,
    pub occurrence_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup<'a> {
    NotRecorded,
    Unavailable,
    Recorded {
        key: Key,
        inbox: InboxRecord<'a>,
        delivery: ReminderDelivery<'a>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    New,
    AlreadyQueued,
    AlreadyDelivered,
    Suppressed,
    Unknown,
    Stale,
}

/// Caller derives `current` from the authoritative source/occurrence and
/// supplies the exact-key lookup; only storage can atomically deduplicate.
pub fn dedup_notification(
    current: Key,
    requested: Key,
    lookup: Lookup<'_>,
) -> Result<Decision, &'static str> {
    if current.owner_agent < 0
        || current.source_id <= 0
        || current.source_revision <= 0
        || current.occurrence_at < 0
    {
        return Err("invalid notification identity");
    }
    if current != requested {
        return Ok(Decision::Stale);
    }
    let (key, inbox, delivery) = match lookup {
        Lookup::NotRecorded => return Ok(Decision::New),
        Lookup::Unavailable => return Ok(Decision::Unknown),
        Lookup::Recorded {
            key,
            inbox,
            delivery,
        } => (key, inbox, delivery),
    };
    validate_inbox_record(inbox)?;
    if key != current
        || inbox.owner_agent != current.owner_agent
        || inbox.source_kind != current.kind
        || inbox.source_id != current.source_id
        || inbox.id != delivery.id
    {
        return Err("notification lookup returned mismatched evidence");
    }
    use DeliveryState::*;
    // Use the existing state machine to validate receipt shape without saving a transition.
    let validation_target = match delivery.state {
        Dismissed if delivery.evidence.is_none() => None,
        Dismissed => Some(ReminderDelivery {
            state: Displayed,
            ..delivery
        }),
        _ => Some(delivery),
    };
    if let Some(evidence) = validation_target {
        transition_delivery(evidence, evidence.state, Dismissed, None)?;
    }
    Ok(match delivery.state {
        Queued => Decision::AlreadyQueued,
        Displayed | Acknowledged => Decision::AlreadyDelivered,
        Dismissed if delivery.evidence.is_some() => Decision::AlreadyDelivered,
        Dismissed => Decision::Suppressed,
        Unknown => Decision::Unknown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification_inbox_record::InboxState;
    use crate::reminder_delivery_state::DisplayEvidence;

    const K: Key = Key {
        owner_agent: 0,
        kind: SourceKind::Routine,
        source_id: 9,
        source_revision: 2,
        occurrence_at: 71,
    };
    const INBOX: InboxRecord<'_> = InboxRecord {
        id: 3,
        owner_agent: 0,
        source_kind: K.kind,
        source_id: 9,
        title: "Briefing",
        body: "Review project",
        recorded_at: 72,
        revision: 4,
        state: InboxState::Read,
    };

    #[test]
    fn distinguishes_new_unavailable_and_stale_source_revision() {
        assert_eq!(
            dedup_notification(K, K, Lookup::NotRecorded),
            Ok(Decision::New)
        );
        assert_eq!(
            dedup_notification(K, K, Lookup::Unavailable),
            Ok(Decision::Unknown)
        );
        assert_eq!(
            dedup_notification(
                K,
                Key {
                    source_revision: 1,
                    ..K
                },
                Lookup::NotRecorded
            ),
            Ok(Decision::Stale)
        );
    }
    #[test]
    fn read_flag_is_not_delivery_and_bad_receipts_fail_closed() {
        let queued = ReminderDelivery {
            id: 3,
            state: DeliveryState::Queued,
            evidence: None,
        };
        let lookup = |delivery| Lookup::Recorded {
            key: K,
            inbox: INBOX,
            delivery,
        };
        assert_eq!(
            dedup_notification(K, K, lookup(queued)),
            Ok(Decision::AlreadyQueued)
        );
        let displayed = ReminderDelivery {
            state: DeliveryState::Displayed,
            ..queued
        };
        assert!(dedup_notification(K, K, lookup(displayed)).is_err());
        let delivered = ReminderDelivery {
            evidence: Some(DisplayEvidence {
                reminder_id: 3,
                receipt_id: "local-1",
            }),
            ..displayed
        };
        assert_eq!(
            dedup_notification(K, K, lookup(delivered)),
            Ok(Decision::AlreadyDelivered)
        );
        assert!(
            dedup_notification(
                K,
                K,
                Lookup::Recorded {
                    key: K,
                    inbox: InboxRecord {
                        owner_agent: 1,
                        ..INBOX
                    },
                    delivery: delivered
                }
            )
            .is_err()
        );
    }
}
