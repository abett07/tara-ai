//! Render recorded occurrence events only. Consuming a claim does not prove execution.
use crate::routine_run_history::{Event, EventKind, run_history};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub owner_agent: i64,
    pub routine_id: i64,
    pub deployment_revision: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptState {
    Pending,
    Approved { approval_id: i64 },
    Consumed { claim_id: i64 },
    Completed { evidence_id: i64 },
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub scope: Scope,
    pub sequence: i64,
    pub occurrence_at: i64,
    pub recorded_at: i64,
    pub state: AttemptState,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub observation: Observation,
    /// Terminal/claimed occurrence evidence is not replay permission.
    pub no_replay: bool,
}

pub fn occurrence_attempt_history(
    scope: Scope,
    observations: &[Observation],
) -> Result<Vec<Row>, &'static str> {
    if observations.len() > 128 || scope.deployment_revision <= 0 {
        return Err("invalid occurrence history revision or size");
    }
    let mut events = Vec::with_capacity(observations.len());
    let mut input = BTreeMap::new();
    for &o in observations {
        if o.scope != scope || input.insert(o.sequence, o).is_some() {
            return Err("duplicate or cross-scope observation");
        }
        let kind = match o.state {
            AttemptState::Pending => EventKind::Scheduled,
            AttemptState::Approved { approval_id } => EventKind::Approved { approval_id },
            AttemptState::Consumed { claim_id } if claim_id > 0 => EventKind::Scheduled,
            AttemptState::Completed { evidence_id } => EventKind::Completed { evidence_id },
            AttemptState::Unknown => EventKind::OutcomeUnknown,
            _ => return Err("missing claim evidence"),
        };
        events.push(Event {
            owner_agent: scope.owner_agent,
            routine_id: scope.routine_id,
            sequence: o.sequence,
            occurrence_at: o.occurrence_at,
            recorded_at: o.recorded_at,
            kind,
        });
    }
    let ordered = run_history(scope.owner_agent, scope.routine_id, &events)?;
    Ok(ordered
        .into_iter()
        .map(|event| {
            let observation = input[&event.sequence];
            Row {
                observation,
                no_replay: matches!(
                    observation.state,
                    AttemptState::Consumed { .. }
                        | AttemptState::Completed { .. }
                        | AttemptState::Unknown
                ),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Scope = Scope {
        owner_agent: 0,
        routine_id: 1,
        deployment_revision: 4,
    };
    const FIRST: Observation = Observation {
        scope: S,
        sequence: 2,
        occurrence_at: 20,
        recorded_at: 10,
        state: AttemptState::Pending,
    };
    #[test]
    fn orders_supplied_rows_without_turning_claim_or_unknown_into_completion() {
        let consumed = Observation {
            sequence: 5,
            recorded_at: 20,
            state: AttemptState::Consumed { claim_id: 2 },
            ..FIRST
        };
        let unknown = Observation {
            sequence: 6,
            recorded_at: 20,
            state: AttemptState::Unknown,
            ..FIRST
        };
        let rows = occurrence_attempt_history(S, &[unknown, consumed, FIRST]).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.observation).collect::<Vec<_>>(),
            [FIRST, consumed, unknown]
        );
        assert_eq!(
            rows.iter().map(|r| r.no_replay).collect::<Vec<_>>(),
            [false, true, true]
        );
    }
    #[test]
    fn rejects_duplicate_sequences_stale_revision_and_missing_claim() {
        assert!(occurrence_attempt_history(S, &[FIRST, FIRST]).is_err());
        let old = Scope {
            deployment_revision: 3,
            ..S
        };
        assert!(occurrence_attempt_history(old, &[FIRST]).is_err());
        let bad = Observation {
            state: AttemptState::Consumed { claim_id: 0 },
            ..FIRST
        };
        assert!(occurrence_attempt_history(S, &[bad]).is_err());
    }
}
