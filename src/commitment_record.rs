//! Reviewed commitment transitions. Load and match the authoritative snapshot
//! before persisting; attention_input adapts valid records to the existing ranker.

use crate::commitment_attention::Commitment;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitmentKey {
    pub id: i64,
    pub agent: i64,
    pub source_chat: i64,
    pub revision: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitmentState {
    Open,
    Resolved,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitmentAction {
    Resolve,
    Cancel,
    Reopen,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitmentRecord {
    pub key: CommitmentKey,
    pub statement: String,
    pub due: Option<i64>,
    pub state: CommitmentState,
}

pub fn validate_commitment(record: &CommitmentRecord) -> Result<(), &'static str> {
    let key = record.key;
    if key.id <= 0 || key.agent < 0 || key.source_chat <= 0 || key.revision <= 0 {
        return Err("invalid commitment key");
    }
    if record.statement.len() > 240
        || record.statement.trim().is_empty()
        || record.statement.chars().any(char::is_control)
    {
        return Err("invalid commitment statement");
    }
    Ok(())
}

/// A task result never implies any of these transitions.
pub fn transition_commitment(
    current: &CommitmentRecord,
    expected: CommitmentKey,
    action: CommitmentAction,
) -> Result<CommitmentRecord, &'static str> {
    validate_commitment(current)?;
    if current.key != expected {
        return Err("stale commitment or wrong identity");
    }
    use CommitmentState::*;
    let state = match (current.state, action) {
        (Open, CommitmentAction::Resolve) => Resolved,
        (Open, CommitmentAction::Cancel) => Cancelled,
        (Resolved | Cancelled, CommitmentAction::Reopen) => Open,
        _ => return Err("invalid commitment state transition"),
    };
    let revision = current
        .key
        .revision
        .checked_add(1)
        .ok_or("commitment revision overflow")?;
    Ok(CommitmentRecord {
        key: CommitmentKey {
            revision,
            ..current.key
        },
        state,
        ..current.clone()
    })
}

pub fn attention_input(record: &CommitmentRecord) -> Result<Commitment, &'static str> {
    validate_commitment(record)?;
    Ok(Commitment {
        id: record.key.id,
        unresolved: record.state == CommitmentState::Open,
        due: record.due,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commitment_attention::rank_commitments;
    fn record() -> CommitmentRecord {
        CommitmentRecord {
            key: CommitmentKey {
                id: 3,
                agent: 0,
                source_chat: 8,
                revision: 1,
            },
            statement: "Confirm receipt".into(),
            due: Some(5),
            state: CommitmentState::Open,
        }
    }

    #[test]
    fn explicit_terminal_and_reopen_transitions_drive_attention() {
        let m = record();
        for action in [CommitmentAction::Resolve, CommitmentAction::Cancel] {
            let terminal = transition_commitment(&m, m.key, action).unwrap();
            assert!(
                rank_commitments(10, &[attention_input(&terminal).unwrap()])
                    .unwrap()
                    .is_empty()
            );
            assert!(transition_commitment(&terminal, terminal.key, action).is_err());
            let reopened =
                transition_commitment(&terminal, terminal.key, CommitmentAction::Reopen).unwrap();
            assert_eq!(
                reopened.key,
                CommitmentKey {
                    revision: 3,
                    ..m.key
                }
            );
            assert_eq!(
                rank_commitments(10, &[attention_input(&reopened).unwrap()]).unwrap()[0].id,
                3
            );
        }
    }

    #[test]
    fn rejects_wrong_chat_owner_revision_and_malformed_records() {
        let mut m = record();
        for key in [
            CommitmentKey {
                source_chat: 9,
                ..m.key
            },
            CommitmentKey { agent: 1, ..m.key },
            CommitmentKey { id: 2, ..m.key },
            CommitmentKey {
                revision: 2,
                ..m.key
            },
        ] {
            assert!(transition_commitment(&m, key, CommitmentAction::Resolve).is_err());
        }
        m.key.revision = i64::MAX;
        assert!(transition_commitment(&m, m.key, CommitmentAction::Resolve).is_err());
        m.statement.push('\n');
        assert!(attention_input(&m).is_err());
    }
}
