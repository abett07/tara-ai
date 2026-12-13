//! Pure desktop session transition policy; a status is not an authorization grant.
//!
//! The existing native viewer's HumanControl -> ReadOnly release only restores
//! fixture observation. It does not resume semantic agent actions. SR-049's exact
//! reviewed handoff contract is separate and remains blocked on worker evidence.

#[path = "browser_takeover_review.rs"]
pub mod takeover_review;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    Disconnected,
    Connecting,
    ReadOnly,
    TakeoverRequested,
    HumanControl,
    Closed,
    Unknown,
}

/// Manual takeover requires a current owner grant and a preceding request.
/// Unknown state can be closed, but never used as a starting point for resumption.
pub fn can_transition(from: SessionStatus, to: SessionStatus, owner_granted: bool) -> bool {
    use SessionStatus::*;
    if to == HumanControl && !owner_granted {
        return false;
    }
    if from == to {
        return true;
    }
    matches!(
        (from, to),
        (Disconnected, Connecting | Closed)
            | (Connecting, Disconnected | ReadOnly | Unknown | Closed)
            | (
                ReadOnly,
                TakeoverRequested | Disconnected | Unknown | Closed
            )
            | (
                TakeoverRequested,
                HumanControl | ReadOnly | Disconnected | Unknown | Closed
            )
            | (HumanControl, ReadOnly | Disconnected | Unknown | Closed)
            | (Unknown, Closed)
    )
}

#[cfg(test)]
mod tests {
    use super::{SessionStatus::*, *};

    #[test]
    fn takeover_requires_request_then_owner_grant() {
        assert!(can_transition(Disconnected, Connecting, false));
        assert!(can_transition(Connecting, ReadOnly, false));
        assert!(can_transition(ReadOnly, TakeoverRequested, false));
        assert!(!can_transition(ReadOnly, HumanControl, true));
        assert!(!can_transition(TakeoverRequested, HumanControl, false));
        assert!(can_transition(TakeoverRequested, HumanControl, true));
        assert!(!can_transition(HumanControl, HumanControl, false));
        assert!(can_transition(HumanControl, ReadOnly, false));
    }

    #[test]
    fn unknown_and_closed_do_not_resume_even_with_grant() {
        for target in [
            Disconnected,
            Connecting,
            ReadOnly,
            TakeoverRequested,
            HumanControl,
        ] {
            assert!(!can_transition(Unknown, target, true));
            assert!(!can_transition(Closed, target, true));
        }
        assert!(can_transition(Unknown, Closed, false));
        assert!(!can_transition(Closed, Unknown, false));
        assert!(can_transition(Closed, Closed, false));
    }

    #[test]
    fn read_only_release_is_not_semantic_agent_resume() {
        assert!(can_transition(HumanControl, ReadOnly, true));
        assert_eq!(
            takeover_review::native_request(takeover_review::Handoff::ResumeAgent),
            Err(takeover_review::BLOCKED)
        );
    }
}
