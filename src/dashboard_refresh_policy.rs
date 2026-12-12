//! Classifies a reviewed local refresh snapshot; no polling, connector I/O,
//! writes or implicit approval. Caller still checks pins when refreshing.

use crate::widget_refresh_state::{RefreshFlag, RefreshState, classify_refresh};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshPin {
    pub owner_agent: i64,
    pub widget_id: i64,
    pub source_id: i64,
    pub source_revision: i64,
    pub config_revision: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    Disabled,
    ApprovedLocalOnly,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshPolicy {
    pub reviewed_pin: RefreshPin,
    pub interval_seconds: i64,
    pub approval: Approval,
    pub paused: bool,
    pub last_success: Option<i64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshDecision {
    Fresh,
    Due,
    Paused,
    Stale,
    Disabled,
}

pub fn review_refresh(
    now: i64,
    current: RefreshPin,
    policy: RefreshPolicy,
) -> Result<RefreshDecision, &'static str> {
    let valid = |p: RefreshPin| {
        p.owner_agent >= 0
            && p.widget_id > 0
            && p.source_id > 0
            && p.source_revision > 0
            && p.config_revision > 0
    };
    let pin = policy.reviewed_pin;
    if now < 0
        || policy.last_success.is_some_and(|t| t < 0)
        || !valid(current)
        || !valid(pin)
        || (current.owner_agent, current.widget_id) != (pin.owner_agent, pin.widget_id)
    {
        return Err("invalid refresh identity or timestamp");
    }
    let timing = classify_refresh(
        now,
        policy.last_success,
        policy.interval_seconds,
        RefreshFlag::Idle,
    )?;
    Ok(if policy.approval == Approval::Disabled {
        RefreshDecision::Disabled
    } else if pin != current {
        RefreshDecision::Stale
    } else if policy.paused {
        RefreshDecision::Paused
    } else {
        match timing {
            RefreshState::Fresh => RefreshDecision::Fresh,
            RefreshState::Due => RefreshDecision::Due,
            _ => RefreshDecision::Stale,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const PIN: RefreshPin = RefreshPin {
        owner_agent: 0,
        widget_id: 3,
        source_id: 5,
        source_revision: 2,
        config_revision: 7,
    };
    const POLICY: RefreshPolicy = RefreshPolicy {
        reviewed_pin: PIN,
        interval_seconds: 60,
        approval: Approval::ApprovedLocalOnly,
        paused: false,
        last_success: Some(20),
    };
    #[test]
    fn checks_expiry_and_does_not_assume_missing_baseline() {
        assert_eq!(review_refresh(79, PIN, POLICY), Ok(RefreshDecision::Fresh));
        assert_eq!(review_refresh(80, PIN, POLICY), Ok(RefreshDecision::Due));
        assert_eq!(
            review_refresh(
                80,
                PIN,
                RefreshPolicy {
                    last_success: None,
                    ..POLICY
                }
            ),
            Ok(RefreshDecision::Stale)
        );
        assert_eq!(
            review_refresh(
                80,
                PIN,
                RefreshPolicy {
                    paused: true,
                    ..POLICY
                }
            ),
            Ok(RefreshDecision::Paused)
        );
    }
    #[test]
    fn only_committed_local_approval_and_exact_revisions_can_be_due() {
        assert_eq!(
            review_refresh(
                80,
                PIN,
                RefreshPolicy {
                    approval: Approval::Disabled,
                    ..POLICY
                }
            ),
            Ok(RefreshDecision::Disabled)
        );
        assert_eq!(
            review_refresh(
                80,
                RefreshPin {
                    source_revision: 3,
                    ..PIN
                },
                POLICY
            ),
            Ok(RefreshDecision::Stale)
        );
        assert_eq!(
            review_refresh(
                80,
                RefreshPin {
                    config_revision: 8,
                    ..PIN
                },
                POLICY
            ),
            Ok(RefreshDecision::Stale)
        );
        assert!(
            review_refresh(
                80,
                RefreshPin {
                    owner_agent: 1,
                    ..PIN
                },
                POLICY
            )
            .is_err()
        );
        assert!(
            review_refresh(
                80,
                PIN,
                RefreshPolicy {
                    interval_seconds: 59,
                    ..POLICY
                }
            )
            .is_err()
        );
        assert!(review_refresh(19, PIN, POLICY).is_err());
    }
}
