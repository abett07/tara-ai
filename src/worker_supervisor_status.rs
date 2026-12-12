//! Evidence-only supervisor status; does not change run outcomes or retry.

use crate::worker_reconciliation_review::{RecordedOutcome, WorkerIdentity, WorkerSnapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerEvidence {
    Heartbeat { observed_at: i64, expires_at: i64 },
    Stopped { observed_at: i64, evidence_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub identity: WorkerIdentity,
    pub evidence: WorkerEvidence,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupervisorStatus {
    Running,
    Stopped,
    Unknown,
}

pub fn supervisor_status(
    run: WorkerSnapshot,
    now: i64,
    observed: Option<Observation>,
) -> Result<SupervisorStatus, &'static str> {
    let id = run.identity;
    if id.agent_id < 0 || id.run_id <= 0 || id.lease_id <= 0 || now < 0 {
        return Err("invalid worker scope or clock");
    }
    let Some(o) = observed else {
        return Ok(SupervisorStatus::Unknown);
    };
    if o.identity != id {
        return Err("evidence belongs to another lease or worker");
    }
    let valid = |observed_at| (0..=now).contains(&observed_at);
    match o.evidence {
        WorkerEvidence::Heartbeat {
            observed_at,
            expires_at,
        } if valid(observed_at) && expires_at > observed_at => Ok(
            if now < expires_at && run.outcome == RecordedOutcome::Running {
                SupervisorStatus::Running
            } else {
                SupervisorStatus::Unknown
            },
        ),
        WorkerEvidence::Stopped {
            observed_at,
            evidence_id,
        } if valid(observed_at) && evidence_id > 0 => Ok(SupervisorStatus::Stopped),
        _ => Err("invalid supervisor timestamp or proof"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: WorkerIdentity = WorkerIdentity {
        run_id: 2,
        lease_id: 4,
        agent_id: 0,
    };
    const RUN: WorkerSnapshot = WorkerSnapshot {
        identity: ID,
        outcome: RecordedOutcome::Running,
    };
    const BEAT: Observation = Observation {
        identity: ID,
        evidence: WorkerEvidence::Heartbeat {
            observed_at: 3,
            expires_at: 8,
        },
    };
    #[test]
    fn expiry_and_absence_are_unknown_not_stopped() {
        assert_eq!(
            supervisor_status(RUN, 7, Some(BEAT)),
            Ok(SupervisorStatus::Running)
        );
        assert_eq!(
            supervisor_status(RUN, 8, Some(BEAT)),
            Ok(SupervisorStatus::Unknown)
        );
        assert_eq!(
            supervisor_status(RUN, 8, None),
            Ok(SupervisorStatus::Unknown)
        );
    }
    #[test]
    fn requires_exact_scoped_stop_evidence_without_rewriting_run() {
        let run = WorkerSnapshot {
            outcome: RecordedOutcome::Unknown,
            ..RUN
        };
        let stop = Observation {
            evidence: WorkerEvidence::Stopped {
                observed_at: 8,
                evidence_id: 1,
            },
            ..BEAT
        };
        assert_eq!(
            supervisor_status(run, 9, Some(stop)),
            Ok(SupervisorStatus::Stopped)
        );
        let other = Observation {
            identity: WorkerIdentity { lease_id: 5, ..ID },
            ..stop
        };
        assert!(supervisor_status(run, 9, Some(other)).is_err());
        assert!(supervisor_status(run, 7, Some(stop)).is_err());
    }
}
