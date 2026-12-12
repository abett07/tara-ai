//! Local inbox read state is separate from delivery and the source task state.
//! Caller applies the returned snapshot only after rechecking scope and revision.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Reminder,
    Routine,
    Commitment,
    Run,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxState {
    Unread,
    Read,
    Dismissed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InboxRecord<'a> {
    pub id: i64,
    pub owner_agent: i64,
    pub source_kind: SourceKind,
    pub source_id: i64,
    pub title: &'a str,
    pub body: &'a str,
    pub recorded_at: i64,
    pub revision: i64,
    pub state: InboxState,
}

pub fn validate_inbox_record(r: InboxRecord<'_>) -> Result<(), &'static str> {
    let text = |s: &str, max, multiline| {
        s.len() <= max
            && !s.trim().is_empty()
            && !s
                .chars()
                .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
    };
    if r.id <= 0
        || r.owner_agent < 0
        || r.source_id <= 0
        || r.recorded_at < 0
        || r.revision <= 0
        || !text(r.title, 120, false)
        || !text(r.body, 2000, true)
    {
        return Err("invalid inbox record");
    }
    Ok(())
}

pub fn transition_inbox<'a>(
    current: InboxRecord<'a>,
    expected: InboxRecord<'_>,
    state: InboxState,
) -> Result<InboxRecord<'a>, &'static str> {
    validate_inbox_record(current)?;
    use InboxState::*;
    if current != expected
        || !matches!(
            (current.state, state),
            (Unread, Read | Dismissed) | (Read, Unread | Dismissed)
        )
    {
        return Err("stale record or invalid transition");
    }
    let revision = current
        .revision
        .checked_add(1)
        .ok_or("inbox revision overflow")?;
    Ok(InboxRecord {
        revision,
        state,
        ..current
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use InboxState::*;
    const INBOX: InboxRecord<'_> = InboxRecord {
        id: 1,
        owner_agent: 0,
        source_kind: SourceKind::Reminder,
        source_id: 5,
        title: "Review",
        body: "A supplied note.\nSecond line.",
        recorded_at: 5,
        revision: 1,
        state: Unread,
    };
    #[test]
    fn read_unread_and_dismiss_preserve_source() {
        let read = transition_inbox(INBOX, INBOX, Read).unwrap();
        assert_eq!(
            read,
            InboxRecord {
                state: Read,
                revision: 2,
                ..INBOX
            }
        );
        let unread = transition_inbox(read, read, Unread).unwrap();
        let dismissed = transition_inbox(unread, unread, Dismissed).unwrap();
        assert!(transition_inbox(dismissed, dismissed, Unread).is_err());
    }
    #[test]
    fn rejects_invalid_stale_and_overflowing_snapshots() {
        for expected in [
            InboxRecord {
                revision: 2,
                ..INBOX
            },
            InboxRecord {
                owner_agent: 1,
                ..INBOX
            },
            InboxRecord {
                source_id: 1,
                ..INBOX
            },
        ] {
            assert!(transition_inbox(INBOX, expected, Read).is_err());
        }
        assert!(
            validate_inbox_record(InboxRecord {
                title: "\tReview",
                ..INBOX
            })
            .is_err()
        );
        let max = InboxRecord {
            revision: i64::MAX,
            ..INBOX
        };
        assert!(transition_inbox(max, max, Read).is_err());
    }
}
