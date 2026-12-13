//! Bind a receipt to one recorded action and its original observation.

use crate::browser_observation_revision::{ObservationRef, validate_observation};
use crate::browser_receipt_state::{Observation, ReceiptState, classify_receipt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionBinding<'a> {
    pub action_id: i64,
    pub observation: ObservationRef<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionReceipt<'a> {
    pub action: ActionBinding<'a>,
    pub evidence: Observation<'a>,
}

/// The first binding is historical, from the authoritative action record.
/// Receipt shape is not authenticity; there is no input dispatch or retry.
pub fn action_receipt(
    owner: i64,
    recorded: ActionBinding<'_>,
    receipt: ActionReceipt<'_>,
) -> Result<ReceiptState, &'static str> {
    if recorded.action_id != receipt.action.action_id {
        return Err("receipt is for a different action");
    }
    validate_observation(owner, recorded.observation, receipt.action.observation)?;
    classify_receipt(recorded.action_id, receipt.evidence)
}

/// Worker-observed result for the exact immutable proposal. Populate only from
/// authenticated fixture transport and independently checked post-action DOM;
/// a matching digest or repeated action description alone is not authenticity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedResult<'a> {
    pub id: crate::browser_reviewed_actions::ProposalId<'a>,
    pub scope: crate::browser_reviewed_actions::FixtureScope<'a>,
    pub action: crate::browser_input_event::FixtureAction,
    pub receipt_id: &'a str,
    pub success: bool,
    pub after: ObservationRef<'a>,
    pub document_revision: u64,
    pub url: &'a str,
    pub result_sha256: &'a str,
    /// Exact field values read back after typing/filling, empty for click/scroll.
    pub fields: Vec<crate::browser_input_event::FixtureField>,
}

/// Reconcile only an unresolved, consumed claim. Recheck the live claim authority
/// before accepting post-action evidence; stale/foreign/late evidence leaves the
/// action unknown and consumed. Store the full result immutably, never retry.
/// `current` must be a fresh authoritative post-action snapshot, not an echo of
/// the request. Only its observation digest/document revision may advance; all
/// other authority and the bounded static fixture manifest remain unchanged.
pub fn reviewed_action_receipt<'a>(
    owner: i64,
    action: &mut crate::browser_reviewed_actions::ReviewedAction<'a>,
    current: crate::browser_reviewed_actions::FixtureSession<'_>,
    result: ReviewedResult<'a>,
    now: u64,
) -> Result<(), &'static str> {
    use crate::browser_input_event::{FixtureAction, FixtureField};
    use crate::browser_observation_revision::is_sha256;
    use crate::browser_reviewed_actions::ActionState;
    if action.state() != ActionState::DispatchedUnknown {
        return Err("result lacks an unresolved consumed claim");
    }
    let before = action.scope().observation;
    validate_observation(owner, current.scope.observation, result.after)?;
    if current.scope.document_revision != result.document_revision {
        return Err("result differs from authoritative post-action document");
    }
    action.revalidate(
        owner,
        crate::browser_reviewed_actions::FixtureSession {
            scope: crate::browser_reviewed_actions::FixtureScope {
                observation: before,
                document_revision: action.scope().document_revision,
                ..current.scope
            },
            ..current
        },
        now,
    )?;
    if result.id != action.id()
        || result.scope != action.scope()
        || &result.action != action.action()
        || result.url != "about:blank"
        || result.after.owner_agent != before.owner_agent
        || result.after.session_id != before.session_id
        || result.after.page_id != before.page_id
        || result.after.navigation_sequence != before.navigation_sequence
        || !is_sha256(result.after.observation_sha256)
        || !is_sha256(result.result_sha256)
        || result.document_revision < action.scope().document_revision
    {
        return Err("result changed reviewed action, document or origin");
    }
    let receipt = crate::browser_receipt_state::Receipt {
        action_id: result.id.action_id,
        receipt_id: result.receipt_id,
    };
    classify_receipt(
        result.id.action_id,
        if result.success {
            Observation::VerifiedSuccess(receipt)
        } else {
            Observation::VerifiedFailure(receipt)
        },
    )?;
    // A verified success must include exact semantic field readback. Failure
    // preserves actual partial observations without asserting the requested edit.
    if result.success {
        let expected = match action.action() {
            FixtureAction::Type { target, value } => vec![FixtureField {
                target: *target,
                value: *value,
            }],
            FixtureAction::FillForm { fields } => fields.clone(),
            _ => vec![],
        };
        if result.fields != expected {
            return Err("fixture field readback differs from review");
        }
    }
    // Bound even failed partial readback and reject duplicated/unsupported fields.
    if !result.fields.is_empty() {
        crate::browser_input_event::validate_fixture_action(
            current.viewport,
            current.elements,
            &FixtureAction::FillForm {
                fields: result.fields.clone(),
            },
        )?;
    }
    action.record_verified(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_receipt_state::Receipt;
    const A: ActionBinding<'_> = ActionBinding {
        action_id: 7,
        observation: ObservationRef {
            owner_agent: 0,
            session_id: 1,
            page_id: 2,
            navigation_sequence: 3,
            observation_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        },
    };
    #[test]
    fn unknown_is_unchanged_and_success_requires_bound_receipt() {
        let unknown = ActionReceipt {
            action: A,
            evidence: Observation::DispatchedUnknown,
        };
        assert_eq!(
            action_receipt(0, A, unknown),
            Ok(ReceiptState::DispatchedUnknown)
        );
        let known = ActionReceipt {
            evidence: Observation::VerifiedSuccess(Receipt {
                action_id: 7,
                receipt_id: "fixture",
            }),
            ..unknown
        };
        assert_eq!(
            action_receipt(0, A, known),
            Ok(ReceiptState::VerifiedSuccess)
        );
        let mismatch = ActionReceipt {
            evidence: Observation::VerifiedFailure(Receipt {
                action_id: 8,
                receipt_id: "fixture",
            }),
            ..known
        };
        assert!(action_receipt(0, A, mismatch).is_err());
    }
    #[test]
    fn rejects_cross_owner_action_and_page() {
        let r = ActionReceipt {
            action: A,
            evidence: Observation::DispatchedUnknown,
        };
        assert!(action_receipt(1, A, r).is_err());
        assert!(action_receipt(0, ActionBinding { action_id: 9, ..A }, r).is_err());
        let changed = ObservationRef {
            page_id: 88,
            ..A.observation
        };
        assert!(
            action_receipt(
                0,
                ActionBinding {
                    observation: changed,
                    ..A
                },
                r
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod reviewed_tests {
    use super::*;
    use crate::browser_input_event::{FixtureAction, FixtureField, FixtureTarget, FixtureValue};
    use crate::browser_reviewed_actions::tests::{HASH, SESSION, proposal};
    use crate::browser_reviewed_actions::{ActionState, FixtureSession, ReviewedAction};

    fn evidence(p: &ReviewedAction<'static>) -> ReviewedResult<'static> {
        ReviewedResult {
            id: p.id(),
            scope: p.scope(),
            action: p.action().clone(),
            receipt_id: "synthetic-receipt-1",
            success: true,
            after: p.scope().observation,
            document_revision: p.scope().document_revision,
            url: "about:blank",
            result_sha256: HASH,
            fields: vec![],
        }
    }
    fn claimed() -> ReviewedAction<'static> {
        let mut p = proposal();
        p.approve(0, SESSION, 111).unwrap();
        p.claim(0, SESSION, 112).unwrap();
        p
    }

    #[test]
    fn records_exact_immutable_result_once_and_keeps_failure_terminal() {
        for success in [false, true] {
            let mut p = claimed();
            let r = ReviewedResult {
                success,
                ..evidence(&p)
            };
            reviewed_action_receipt(0, &mut p, SESSION, r.clone(), 113).unwrap();
            assert_eq!(p.result(), Some(&r));
            assert_eq!(
                p.state(),
                if success {
                    ActionState::VerifiedSuccess
                } else {
                    ActionState::VerifiedFailure
                }
            );
            assert!(reviewed_action_receipt(0, &mut p, SESSION, r, 114).is_err());
            assert!(p.claim(0, SESSION, 114).is_err());
        }
        let mut p = proposal();
        let r = evidence(&p);
        assert!(reviewed_action_receipt(0, &mut p, SESSION, r, 113).is_err());
        assert_eq!(p.state(), ActionState::PendingReview);
    }

    #[test]
    fn rejects_foreign_mutated_navigation_and_missing_result_evidence() {
        for change in 0..17 {
            let mut p = claimed();
            let mut r = evidence(&p);
            match change {
                0 => r.id.action_id += 1,
                1 => r.id.request_id = "ffffffffffffffffffffffffffffffff",
                2 => r.scope.lease_id += 1,
                3 => r.scope.document_revision += 1,
                4 => {
                    r.action = FixtureAction::Scroll {
                        target: FixtureTarget::ScrollArea,
                        delta_y: 1,
                    }
                }
                5 => r.after.owner_agent += 1,
                6 => r.after.session_id += 1,
                7 => r.after.page_id += 1,
                8 => r.after.navigation_sequence += 1,
                9 => r.after.observation_sha256 = "bad",
                10 => r.document_revision -= 1,
                11 => r.url = "https://example.com",
                12 => r.result_sha256 = "bad",
                13 => r.receipt_id = "",
                15 => {
                    r.after.observation_sha256 =
                        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                }
                16 => r.document_revision += 1,
                _ => r.fields.push(FixtureField {
                    target: FixtureTarget::Name,
                    value: FixtureValue::SyntheticName,
                }),
            }
            assert!(
                reviewed_action_receipt(0, &mut p, SESSION, r, 113).is_err(),
                "mutation {change}"
            );
            assert_eq!(p.state(), ActionState::DispatchedUnknown);
            assert!(p.result().is_none());
        }
    }

    #[test]
    fn late_expired_takeover_paused_or_foreign_results_stay_unknown() {
        for current in [
            FixtureSession {
                monotonic_live: false,
                ..SESSION
            },
            FixtureSession {
                agent_control: false,
                ..SESSION
            },
            FixtureSession {
                paused: true,
                ..SESSION
            },
            FixtureSession {
                scope: crate::browser_reviewed_actions::FixtureScope {
                    control_revision: 2,
                    ..SESSION.scope
                },
                ..SESSION
            },
            FixtureSession {
                scope: crate::browser_reviewed_actions::FixtureScope {
                    pause_revision: 2,
                    ..SESSION.scope
                },
                ..SESSION
            },
            FixtureSession {
                scope: crate::browser_reviewed_actions::FixtureScope {
                    generation: 2,
                    ..SESSION.scope
                },
                ..SESSION
            },
        ] {
            let mut p = claimed();
            let r = evidence(&p);
            assert!(reviewed_action_receipt(0, &mut p, current, r, 113).is_err());
            assert_eq!(p.state(), ActionState::DispatchedUnknown);
        }
        for (owner, now) in [(1, 113), (0, 160), (0, 109), (0, 111)] {
            let mut p = claimed();
            let r = evidence(&p);
            assert!(reviewed_action_receipt(owner, &mut p, SESSION, r, now).is_err());
            assert_eq!(p.state(), ActionState::DispatchedUnknown);
        }
    }

    #[test]
    fn typing_and_form_success_require_exact_field_readback() {
        let fields = vec![
            FixtureField {
                target: FixtureTarget::Name,
                value: FixtureValue::SyntheticName,
            },
            FixtureField {
                target: FixtureTarget::Experience,
                value: FixtureValue::ThreeYears,
            },
            FixtureField {
                target: FixtureTarget::Reviewed,
                value: FixtureValue::Checked(true),
            },
        ];
        for (action, expected) in [
            (
                FixtureAction::Type {
                    target: FixtureTarget::Name,
                    value: FixtureValue::SyntheticName,
                },
                fields[..1].to_vec(),
            ),
            (
                FixtureAction::FillForm {
                    fields: fields.clone(),
                },
                fields,
            ),
        ] {
            let mut p = ReviewedAction::propose(0, proposal().id(), SESSION, action, 110).unwrap();
            p.approve(0, SESSION, 111).unwrap();
            p.claim(0, SESSION, 112).unwrap();
            let mut r = evidence(&p);
            assert!(reviewed_action_receipt(0, &mut p, SESSION, r.clone(), 113).is_err());
            r.fields = expected;
            r.document_revision += 1;
            r.after.observation_sha256 =
                "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
            let after = FixtureSession {
                scope: crate::browser_reviewed_actions::FixtureScope {
                    observation: r.after,
                    document_revision: r.document_revision,
                    ..SESSION.scope
                },
                ..SESSION
            };
            assert!(reviewed_action_receipt(0, &mut p, SESSION, r.clone(), 114).is_err());
            reviewed_action_receipt(0, &mut p, after, r.clone(), 114).unwrap();
            assert_eq!(p.result(), Some(&r));
        }
    }
}
