//! SR-045 fixture-only review/claim contract. No browser I/O or permission grant.
//!
//! Integration must persist the immutable proposal and transitions atomically,
//! authenticate the approving owner, and supply fresh worker-owned evidence at
//! proposal, approval, claim and completion. Never reconstruct Approved/Unknown
//! from a request or resume a claim after restart. Unknown is consumed, not retry.
//! Offline flags/schema digests are assertions to check against the actual worker;
//! this module does not establish enforcing confinement or real-site acceptance.

use crate::browser_input_event::{
    FixtureAction, FixtureElement, Viewport, validate_fixture_action,
};
use crate::browser_observation_revision::{ObservationRef, is_sha256, validate_observation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixtureScope<'a> {
    pub observation: ObservationRef<'a>,
    pub fixture_id: i64,
    pub schema_sha256: &'a str,
    pub lease_id: i64,
    /// Fresh runtime incarnation; never reuse after reopening or reconnecting.
    pub generation: u64,
    pub document_revision: u64,
    pub control_revision: u64,
    pub pause_revision: u64,
    pub lease_started: u64,
    pub lease_until: u64,
}

/// Trusted adapter snapshot, never deserialize these assertions from model input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixtureSession<'a> {
    pub scope: FixtureScope<'a>,
    pub viewport: Viewport,
    pub elements: &'a [FixtureElement],
    pub url: &'a str,
    pub offline: bool,
    pub egress_blocked: bool,
    pub scripts_blocked: bool,
    pub service_workers_blocked: bool,
    pub schema_verified: bool,
    pub agent_control: bool,
    pub paused: bool,
    /// Check the original process-local monotonic deadline, including completion.
    pub monotonic_live: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposalId<'a> {
    pub action_id: i64,
    pub request_id: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionState {
    PendingReview,
    Approved,
    DispatchedUnknown,
    VerifiedSuccess,
    VerifiedFailure,
    Denied,
}

/// No mutable action access and no Clone: a local claim consumes approval once.
/// Durable cross-process replay protection belongs to the lead's claim ledger.
#[derive(Debug)]
pub struct ReviewedAction<'a> {
    id: ProposalId<'a>,
    session: FixtureSession<'a>,
    action: FixtureAction,
    last_transition: u64,
    review_until: u64,
    state: ActionState,
    result: Option<crate::browser_action_receipt::ReviewedResult<'a>>,
}

fn live(owner: i64, s: FixtureSession<'_>, now: u64) -> Result<(), &'static str> {
    let scope = s.scope;
    validate_observation(owner, scope.observation, scope.observation)?;
    if scope.fixture_id <= 0
        || !is_sha256(scope.schema_sha256)
        || scope.lease_id <= 0
        || scope.generation == 0
        || scope.document_revision == 0
        || scope.control_revision == 0
        || scope.lease_started == 0
        || scope.lease_until <= scope.lease_started
        || scope.lease_until - scope.lease_started > 60
        || now < scope.lease_started
        || now >= scope.lease_until
        || !s.monotonic_live
        || s.url != "about:blank"
        || !s.offline
        || !s.egress_blocked
        || !s.scripts_blocked
        || !s.service_workers_blocked
        || !s.schema_verified
        || !s.agent_control
        || s.paused
    {
        return Err("fixture isolation, controller or lease unavailable");
    }
    Ok(())
}

impl<'a> ReviewedAction<'a> {
    pub fn propose(
        owner: i64,
        id: ProposalId<'a>,
        session: FixtureSession<'a>,
        action: FixtureAction,
        now: u64,
    ) -> Result<Self, &'static str> {
        live(owner, session, now)?;
        if id.action_id <= 0
            || id.request_id.len() != 32
            || !id
                .request_id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid action/request identity");
        }
        validate_fixture_action(session.viewport, session.elements, &action)?;
        Ok(Self {
            id,
            session,
            action,
            last_transition: now,
            review_until: now.saturating_add(300).min(session.scope.lease_until),
            state: ActionState::PendingReview,
            result: None,
        })
    }

    pub fn id(&self) -> ProposalId<'a> {
        self.id
    }
    pub fn scope(&self) -> FixtureScope<'a> {
        self.session.scope
    }
    pub fn action(&self) -> &FixtureAction {
        &self.action
    }
    pub fn session(&self) -> FixtureSession<'a> {
        self.session
    }
    pub fn state(&self) -> ActionState {
        self.state
    }

    pub(crate) fn revalidate(
        &self,
        owner: i64,
        current: FixtureSession<'_>,
        now: u64,
    ) -> Result<(), &'static str> {
        live(owner, current, now)?;
        if current != self.session || now < self.last_transition || now >= self.review_until {
            return Err("stale, foreign or changed reviewed fixture action");
        }
        validate_fixture_action(current.viewport, current.elements, &self.action)
    }

    /// Call only from the authenticated owner approval hook for this exact
    /// displayed proposal. Provider/tool grants and takeover are not approval.
    pub fn approve(
        &mut self,
        owner: i64,
        current: FixtureSession<'_>,
        now: u64,
    ) -> Result<(), &'static str> {
        if self.state != ActionState::PendingReview {
            return Err("action is not awaiting review");
        }
        if let Err(e) = self.revalidate(owner, current, now) {
            self.state = ActionState::Denied;
            return Err(e);
        }
        self.last_transition = now;
        self.state = ActionState::Approved;
        Ok(())
    }

    /// Commit this transition in the same transaction as durable one-use claim,
    /// before worker I/O. The worker must independently revalidate before input.
    pub fn claim(
        &mut self,
        owner: i64,
        current: FixtureSession<'_>,
        now: u64,
    ) -> Result<(), &'static str> {
        if self.state != ActionState::Approved {
            return Err("action lacks unused approval");
        }
        if let Err(e) = self.revalidate(owner, current, now) {
            self.state = ActionState::Denied;
            return Err(e);
        }
        self.last_transition = now;
        self.state = ActionState::DispatchedUnknown;
        Ok(())
    }

    /// Revocation never implies an already dispatched action was recalled.
    pub fn deny(&mut self) {
        if matches!(
            self.state,
            ActionState::PendingReview | ActionState::Approved
        ) {
            self.state = ActionState::Denied;
        }
    }

    pub fn result(&self) -> Option<&crate::browser_action_receipt::ReviewedResult<'a>> {
        self.result.as_ref()
    }

    pub(crate) fn record_verified(
        &mut self,
        result: crate::browser_action_receipt::ReviewedResult<'a>,
    ) -> Result<(), &'static str> {
        if self.state != ActionState::DispatchedUnknown {
            return Err("action is not an unresolved claim");
        }
        self.state = if result.success {
            ActionState::VerifiedSuccess
        } else {
            ActionState::VerifiedFailure
        };
        self.result = Some(result);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::browser_input_event::{FixtureField, FixtureTarget, FixtureValue, TargetBounds};
    pub(crate) const HASH: &str =
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const fn element(target: FixtureTarget, x: u32) -> FixtureElement {
        FixtureElement {
            target,
            bounds: TargetBounds {
                x,
                y: 10,
                width: 20,
                height: 20,
            },
            visible: true,
            enabled: true,
        }
    }
    pub(crate) const ELEMENTS: [FixtureElement; 6] = [
        element(FixtureTarget::Name, 0),
        element(FixtureTarget::Experience, 30),
        element(FixtureTarget::Reviewed, 60),
        element(FixtureTarget::ValidateButton, 90),
        element(FixtureTarget::InertButton, 120),
        element(FixtureTarget::ScrollArea, 150),
    ];
    pub(crate) const SESSION: FixtureSession<'static> = FixtureSession {
        scope: FixtureScope {
            observation: ObservationRef {
                owner_agent: 0,
                session_id: 1,
                page_id: 2,
                navigation_sequence: 1,
                observation_sha256: HASH,
            },
            fixture_id: 1,
            schema_sha256: HASH,
            lease_id: 3,
            generation: 1,
            document_revision: 4,
            control_revision: 1,
            pause_revision: 0,
            lease_started: 100,
            lease_until: 160,
        },
        viewport: Viewport {
            width: 640,
            height: 360,
        },
        elements: &ELEMENTS,
        url: "about:blank",
        offline: true,
        egress_blocked: true,
        scripts_blocked: true,
        service_workers_blocked: true,
        schema_verified: true,
        agent_control: true,
        paused: false,
        monotonic_live: true,
    };
    pub(crate) fn proposal() -> ReviewedAction<'static> {
        ReviewedAction::propose(
            0,
            ProposalId {
                action_id: 7,
                request_id: "0123456789abcdef0123456789abcdef",
            },
            SESSION,
            FixtureAction::Click {
                target: FixtureTarget::InertButton,
            },
            110,
        )
        .unwrap()
    }

    #[test]
    fn one_use_review_claim_and_terminal_transitions() {
        let mut p = proposal();
        assert!(p.claim(0, SESSION, 111).is_err());
        assert_eq!(p.state(), ActionState::PendingReview);
        p.approve(0, SESSION, 111).unwrap();
        assert!(p.approve(0, SESSION, 112).is_err());
        p.claim(0, SESSION, 112).unwrap();
        assert!(p.claim(0, SESSION, 113).is_err());
        p.deny();
        assert_eq!(p.state(), ActionState::DispatchedUnknown);
        assert!(p.approve(0, SESSION, 114).is_err());
        assert!(p.result().is_none());
        let mut denied = proposal();
        denied.deny();
        assert!(denied.approve(0, SESSION, 111).is_err());
    }

    #[test]
    fn rejects_each_changed_authority_and_cannot_restore_approval() {
        let s = SESSION.scope;
        let o = s.observation;
        for scope in [
            FixtureScope {
                observation: ObservationRef {
                    owner_agent: 1,
                    ..o
                },
                ..s
            },
            FixtureScope {
                observation: ObservationRef { session_id: 9, ..o },
                ..s
            },
            FixtureScope {
                observation: ObservationRef { page_id: 9, ..o },
                ..s
            },
            FixtureScope {
                observation: ObservationRef {
                    navigation_sequence: 2,
                    ..o
                },
                ..s
            },
            FixtureScope {
                observation: ObservationRef {
                    observation_sha256: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
                    ..o
                },
                ..s
            },
            FixtureScope { fixture_id: 2, ..s },
            FixtureScope {
                schema_sha256: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
                ..s
            },
            FixtureScope { lease_id: 4, ..s },
            FixtureScope { generation: 2, ..s },
            FixtureScope {
                document_revision: 5,
                ..s
            },
            FixtureScope {
                control_revision: 2,
                ..s
            },
            FixtureScope {
                pause_revision: 2,
                ..s
            },
            FixtureScope {
                lease_until: 159,
                ..s
            },
        ] {
            let mut p = proposal();
            p.approve(0, SESSION, 111).unwrap();
            assert!(
                p.claim(0, FixtureSession { scope, ..SESSION }, 112)
                    .is_err()
            );
            assert_eq!(p.state(), ActionState::Denied);
            assert!(p.claim(0, SESSION, 113).is_err());
        }
    }

    #[test]
    fn fails_closed_on_isolation_takeover_expiry_and_external_locations() {
        for current in [
            FixtureSession {
                offline: false,
                ..SESSION
            },
            FixtureSession {
                egress_blocked: false,
                ..SESSION
            },
            FixtureSession {
                scripts_blocked: false,
                ..SESSION
            },
            FixtureSession {
                service_workers_blocked: false,
                ..SESSION
            },
            FixtureSession {
                schema_verified: false,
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
                monotonic_live: false,
                ..SESSION
            },
            FixtureSession {
                url: "https://fixture.invalid",
                ..SESSION
            },
            FixtureSession {
                url: "https://example.com",
                ..SESSION
            },
        ] {
            let mut p = proposal();
            assert!(p.approve(0, current, 111).is_err());
        }
        for now in [99, 109, 160, u64::MAX] {
            let mut p = proposal();
            assert!(p.approve(0, SESSION, now).is_err());
        }
        assert!(proposal().approve(1, SESSION, 111).is_err());
    }

    #[test]
    fn rejects_invalid_proposals_and_clock_regression_between_transitions() {
        let original = proposal();
        for id in [
            ProposalId {
                action_id: 0,
                ..original.id()
            },
            ProposalId {
                request_id: "",
                ..original.id()
            },
            ProposalId {
                request_id: "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
                ..original.id()
            },
        ] {
            assert!(
                ReviewedAction::propose(0, id, SESSION, original.action().clone(), 110).is_err()
            );
        }
        for scope in [
            FixtureScope {
                lease_until: 161,
                ..SESSION.scope
            },
            FixtureScope {
                lease_until: 100,
                ..SESSION.scope
            },
            FixtureScope {
                lease_started: 0,
                ..SESSION.scope
            },
            FixtureScope {
                schema_sha256: "bad",
                ..SESSION.scope
            },
            FixtureScope {
                generation: 0,
                ..SESSION.scope
            },
            FixtureScope {
                document_revision: 0,
                ..SESSION.scope
            },
        ] {
            assert!(
                ReviewedAction::propose(
                    0,
                    original.id(),
                    FixtureSession { scope, ..SESSION },
                    original.action().clone(),
                    110
                )
                .is_err()
            );
        }
        let mut p = proposal();
        p.approve(0, SESSION, 115).unwrap();
        assert!(p.claim(0, SESSION, 114).is_err());
        assert_eq!(p.state(), ActionState::Denied);
    }

    #[test]
    fn all_supported_actions_are_semantic_bounded_and_fixture_only() {
        use FixtureTarget::*;
        use FixtureValue::*;
        for action in [
            FixtureAction::Click {
                target: ValidateButton,
            },
            FixtureAction::Type {
                target: Name,
                value: SyntheticName,
            },
            FixtureAction::Scroll {
                target: ScrollArea,
                delta_y: -600,
            },
            FixtureAction::FillForm {
                fields: vec![
                    FixtureField {
                        target: Name,
                        value: SyntheticName,
                    },
                    FixtureField {
                        target: Experience,
                        value: ThreeYears,
                    },
                    FixtureField {
                        target: Reviewed,
                        value: Checked(true),
                    },
                ],
            },
        ] {
            assert!(validate_fixture_action(SESSION.viewport, &ELEMENTS, &action).is_ok());
        }
        for action in [
            FixtureAction::Click { target: Name },
            FixtureAction::Type {
                target: Experience,
                value: SyntheticName,
            },
            FixtureAction::Type {
                target: Name,
                value: ThreeYears,
            },
            FixtureAction::Scroll {
                target: InertButton,
                delta_y: 1,
            },
            FixtureAction::Scroll {
                target: ScrollArea,
                delta_y: 601,
            },
            FixtureAction::Scroll {
                target: ScrollArea,
                delta_y: 0,
            },
            FixtureAction::FillForm { fields: vec![] },
            FixtureAction::FillForm {
                fields: vec![
                    FixtureField {
                        target: Name,
                        value: SyntheticName
                    };
                    2
                ],
            },
        ] {
            assert!(validate_fixture_action(SESSION.viewport, &ELEMENTS, &action).is_err());
        }
        for change in 0..5 {
            let mut elements = ELEMENTS;
            match change {
                0 => elements[4].visible = false,
                1 => elements[4].enabled = false,
                2 => elements[4].bounds.x = u32::MAX,
                3 => elements[4].bounds.width = 0,
                _ => elements[0] = elements[4],
            }
            assert!(
                validate_fixture_action(SESSION.viewport, &elements, proposal().action()).is_err()
            );
        }
        let mut p = proposal();
        assert!(
            p.approve(
                0,
                FixtureSession {
                    elements: &ELEMENTS[..4],
                    ..SESSION
                },
                111
            )
            .is_err()
        );
    }
}
