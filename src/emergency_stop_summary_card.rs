//! Display individual stop outcomes; local pause is not provider cancellation.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    LocalScheduler,
    Browser,
    Provider,
    Connector,
    Application,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Unknown,
    LocalStopped { evidence_id: i64 },
    ClosureObserved { evidence_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub owner: i64,
    pub stop_id: i64,
    pub action_id: i64,
    pub capability: Capability,
    pub state: State,
}

pub fn stop_summary(owner: i64, stop_id: i64, rows: &[Row]) -> Result<Vec<Row>, &'static str> {
    if owner < 0 || stop_id <= 0 || rows.len() > 128 {
        return Err("invalid stop scope");
    }
    let mut ordered = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for &r in rows {
        if r.owner != owner
            || r.stop_id != stop_id
            || r.action_id <= 0
            || !ids.insert((r.capability, r.action_id))
        {
            return Err("invalid or duplicated stop row");
        }
        match r.state {
            State::LocalStopped { evidence_id }
                if evidence_id <= 0 || r.capability != Capability::LocalScheduler =>
            {
                return Err("local stop evidence cannot label another capability");
            }
            State::ClosureObserved { evidence_id } if evidence_id <= 0 => {
                return Err("missing closure evidence");
            }
            _ => {}
        }
        ordered.insert((r.capability, r.action_id), r);
    }
    Ok(ordered.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const L: Row = Row {
        owner: 0,
        stop_id: 1,
        action_id: 2,
        capability: Capability::LocalScheduler,
        state: State::LocalStopped { evidence_id: 4 },
    };
    #[test]
    fn provider_unknown_stays_unknown_next_to_local_stop() {
        let remote = Row {
            capability: Capability::Provider,
            action_id: 3,
            state: State::Unknown,
            ..L
        };
        assert_eq!(stop_summary(0, 1, &[remote, L]), Ok(vec![L, remote]));
        assert_eq!(stop_summary(0, 1, &[]), Ok(vec![]));
    }
    #[test]
    fn rejects_cross_scope_and_unbacked_closure() {
        let false_stop = Row {
            capability: Capability::Provider,
            ..L
        };
        let false_close = Row {
            state: State::ClosureObserved { evidence_id: 0 },
            ..L
        };
        assert!(stop_summary(0, 1, &[false_stop]).is_err());
        assert!(stop_summary(0, 1, &[false_close]).is_err());
        assert!(stop_summary(1, 1, &[L]).is_err());
    }
}
