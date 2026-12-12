//! Classify per-capability stop evidence without claiming cancellation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    LocalQueue,
    Browser,
    Provider,
    Connector,
    ExternalSubmission,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    PendingLocal,
    RunningLocal,
    RemoteDispatched,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub owner: i64,
    pub stop_id: i64,
    pub stop_revision: i64,
    pub action_id: i64,
    pub capability: Capability,
    pub dispatch: Dispatch,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    LocalPauseObserved(i64),
    VerifiedClosure(i64),
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub action: Action,
    pub observation: Observation,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    PendingLocal { pause_observed: bool },
    UnknownExternalOutcome,
    ClosureObserved { external_outcome_unknown: bool },
    Unknown,
}

pub fn classify_stop(action: Action, evidence: Option<Evidence>) -> Result<Outcome, &'static str> {
    if action.owner < 0
        || [action.stop_id, action.stop_revision, action.action_id]
            .iter()
            .any(|&id| id <= 0)
        || (action.capability == Capability::LocalQueue
            && action.dispatch == Dispatch::RemoteDispatched)
    {
        return Err("invalid stop scope");
    }
    let mut paused = false;
    if let Some(e) = evidence {
        if e.action != action {
            return Err("evidence belongs to another stop or capability");
        }
        match e.observation {
            Observation::VerifiedClosure(id) if id > 0 => {
                return Ok(Outcome::ClosureObserved {
                    external_outcome_unknown: action.capability != Capability::LocalQueue
                        && matches!(
                            action.dispatch,
                            Dispatch::RemoteDispatched | Dispatch::Unknown
                        ),
                });
            }
            Observation::LocalPauseObserved(id)
                if id > 0 && action.dispatch == Dispatch::PendingLocal =>
            {
                paused = true
            }
            Observation::Unknown => {}
            _ => return Err("invalid stop evidence"),
        }
    }
    Ok(match action.dispatch {
        Dispatch::PendingLocal => Outcome::PendingLocal {
            pause_observed: paused,
        },
        Dispatch::RemoteDispatched => Outcome::UnknownExternalOutcome,
        _ => Outcome::Unknown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Action = Action {
        owner: 0,
        stop_id: 1,
        stop_revision: 2,
        action_id: 3,
        capability: Capability::Provider,
        dispatch: Dispatch::RemoteDispatched,
    };
    #[test]
    fn remote_closure_never_establishes_remote_cancellation() {
        assert_eq!(classify_stop(A, None), Ok(Outcome::UnknownExternalOutcome));
        let e = Evidence {
            action: A,
            observation: Observation::VerifiedClosure(1),
        };
        assert_eq!(
            classify_stop(A, Some(e)),
            Ok(Outcome::ClosureObserved {
                external_outcome_unknown: true
            })
        );
        let bad = Evidence {
            observation: Observation::LocalPauseObserved(3),
            ..e
        };
        assert!(classify_stop(A, Some(bad)).is_err());
    }
    #[test]
    fn local_pause_preserves_pending_and_cannot_be_reused_across_stop_revisions() {
        let action = Action {
            dispatch: Dispatch::PendingLocal,
            ..A
        };
        let e = Evidence {
            action,
            observation: Observation::LocalPauseObserved(4),
        };
        assert_eq!(
            classify_stop(action, Some(e)),
            Ok(Outcome::PendingLocal {
                pause_observed: true
            })
        );
        assert!(
            classify_stop(
                Action {
                    stop_revision: 3,
                    ..action
                },
                Some(e)
            )
            .is_err()
        );
    }
}
