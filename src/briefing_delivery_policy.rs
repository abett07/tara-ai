//! Local inbox delivery projection. The caller must deduplicate by the exact
//! occurrence key in persistent storage. Unknown is never a delivery candidate.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OccurrenceKey {
    pub schedule_id: i64,
    pub owner_agent: i64,
    pub occurrence: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryChannel {
    LocalInbox,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedState {
    Pending,
    Delivered { inbox_id: i64 },
    Unknown,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryRecord {
    pub key: OccurrenceKey,
    pub channel: DeliveryChannel,
    pub state: RecordedState,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryProjection {
    NotRecorded,
    Pending,
    AlreadyDelivered { inbox_id: i64 },
    NeedsReconciliation,
    Cancelled,
}

pub fn project_delivery(
    expected: OccurrenceKey,
    channel: DeliveryChannel,
    recorded: Option<DeliveryRecord>,
) -> Result<DeliveryProjection, &'static str> {
    if expected.schedule_id <= 0 || expected.owner_agent < 0 || expected.occurrence < 0 {
        return Err("invalid occurrence identity");
    }
    let Some(r) = recorded else {
        return Ok(DeliveryProjection::NotRecorded);
    };
    if r.key != expected || r.channel != channel {
        return Err("record belongs to a different occurrence");
    }
    Ok(match r.state {
        RecordedState::Pending => DeliveryProjection::Pending,
        RecordedState::Delivered { inbox_id } if inbox_id > 0 => {
            DeliveryProjection::AlreadyDelivered { inbox_id }
        }
        RecordedState::Delivered { .. } => return Err("missing inbox delivery identity"),
        RecordedState::Unknown => DeliveryProjection::NeedsReconciliation,
        RecordedState::Cancelled => DeliveryProjection::Cancelled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: OccurrenceKey = OccurrenceKey {
        schedule_id: 1,
        owner_agent: 0,
        occurrence: 10,
    };
    const CHANNEL: DeliveryChannel = DeliveryChannel::LocalInbox;
    #[test]
    fn keeps_known_duplicate_unknown_and_cancelled_distinct() {
        for (state, want) in [
            (RecordedState::Pending, DeliveryProjection::Pending),
            (
                RecordedState::Delivered { inbox_id: 4 },
                DeliveryProjection::AlreadyDelivered { inbox_id: 4 },
            ),
            (
                RecordedState::Unknown,
                DeliveryProjection::NeedsReconciliation,
            ),
            (RecordedState::Cancelled, DeliveryProjection::Cancelled),
        ] {
            assert_eq!(
                project_delivery(
                    KEY,
                    CHANNEL,
                    Some(DeliveryRecord {
                        key: KEY,
                        channel: CHANNEL,
                        state
                    })
                ),
                Ok(want)
            );
        }
        assert_eq!(
            project_delivery(KEY, CHANNEL, None),
            Ok(DeliveryProjection::NotRecorded)
        );
    }
    #[test]
    fn rejects_stale_identity_and_missing_delivery_evidence() {
        let given = DeliveryRecord {
            key: KEY,
            channel: CHANNEL,
            state: RecordedState::Delivered { inbox_id: 4 },
        };
        assert!(
            project_delivery(
                OccurrenceKey {
                    occurrence: 11,
                    ..KEY
                },
                CHANNEL,
                Some(given)
            )
            .is_err()
        );
        assert!(
            project_delivery(
                OccurrenceKey {
                    owner_agent: 1,
                    ..KEY
                },
                CHANNEL,
                Some(given)
            )
            .is_err()
        );
        assert!(
            project_delivery(
                KEY,
                CHANNEL,
                Some(DeliveryRecord {
                    state: RecordedState::Delivered { inbox_id: 0 },
                    ..given
                })
            )
            .is_err()
        );
    }
}
