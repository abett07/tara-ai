//! SR-049 bounded fixture handoff contract, NOT a browser controller.
//!
//! Lead integration: route both native requests through `native_request` while
//! worker acceptance is missing. Display BLOCKED; create no run/claim/transport.
//! The model below is inert until connected to authenticated worker evidence.
//! Persist review, approval, control fence and one-use claim atomically before
//! I/O, serialized with A5 action claims. Fence the old controller immediately;
//! both controllers remain denied until an exact acknowledgement is verified.
//! Refuse handoff with in-flight/unknown input; never replay it to reconcile.
//! A handoff consumes old A5 approvals: control_revision advances exactly once.
//! Resuming control grants no input permission and cannot revive old actions.
//!
//! Evidence fields are adapter assertions, never model/command supplied proof.
//! Current worker lacks accepted manifest, durable claims and enforcing isolation.
//! On restart call `interrupt`, retain unresolved durable claims, mint a fresh
//! session generation and obtain new observation/review; never reconstruct an
//! approval from a request. Same-process monotonic evidence cannot survive restart.
//!
//! Lead native acceptance (not executed here): invoke both exact directions in a
//! disposable workspace, inspect BLOCKED and unchanged run/claim counts, reopen
//! and repeat. Keep existing human fixture release visibly ReadOnly. Separately
//! authorized real-browser acceptance must establish process/egress isolation,
//! trusted manifest/ledger, concurrent controller exclusion, exact acknowledgement,
//! fresh resume review, and pause/revoke/expiry/restart/late-result denial. A frame,
//! unit fixture, successful release or inspector tree cannot satisfy those gates.

use crate::browser_observation_revision::{is_sha256, validate_observation};
use crate::browser_reviewed_actions::{FixtureSession, ProposalId};

pub const BLOCKED: &str = "Blocked: browser takeover/resume has no accepted worker manifest, durable exclusive-controller claim ledger or verified enforcing isolation. Read-only release is not agent automation. No handoff proposal, run, transport or input dispatched. SR-049 remains Partial.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handoff {
    TakeoverByOwner,
    ResumeAgent,
}

/// Native denial hook. No configurable boolean can enable browser authority.
pub fn native_request(_request: Handoff) -> Result<(), &'static str> {
    Err(BLOCKED)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    Agent,
    Owner,
    ReadOnly,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot<'a> {
    /// Uses A5's exact owner/session/page/observation/fixture/schema/lease,
    /// generation, document/control/pause revisions and monotonic evidence.
    pub session: FixtureSession<'a>,
    pub controller: Controller,
    /// Advance on revoke AND regrant; restoring a grant cannot revive review.
    pub authorization_revision: u64,
    pub revoked: bool,
    /// Includes unresolved input claims, not just a currently busy thread.
    pub input_pending_or_unknown: bool,
    pub accepted_manifest: bool,
    pub durable_claim_ledger: bool,
    pub enforcing_isolation: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewState {
    PendingReview,
    Approved,
    ClaimedUnknown,
    Verified,
    Denied,
}

/// Local single-use state only; no Clone and no reconstruction API. Cross-process
/// exclusivity/replay prevention requires the lead's durable writer transaction.
#[derive(Debug)]
pub struct Review<'a> {
    id: ProposalId<'a>,
    request: Handoff,
    before: Snapshot<'a>,
    state: ReviewState,
    last_transition: u64,
    expires: u64,
    interrupted: bool,
}

fn live(owner: i64, s: Snapshot<'_>, now: u64) -> Result<(), &'static str> {
    let f = s.session;
    let scope = f.scope;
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
        || !f.monotonic_live
        || f.paused
        || f.url != "about:blank"
        || !f.offline
        || !f.egress_blocked
        || !f.scripts_blocked
        || !f.service_workers_blocked
        || !f.schema_verified
        || s.authorization_revision == 0
        || s.revoked
        || s.input_pending_or_unknown
        || !s.accepted_manifest
        || !s.durable_claim_ledger
        || !s.enforcing_isolation
        || !matches!(s.controller, Controller::Agent | Controller::Owner)
        || f.agent_control != (s.controller == Controller::Agent)
    {
        return Err("handoff evidence, exclusive controller or live lease unavailable");
    }
    Ok(())
}

impl<'a> Review<'a> {
    pub fn propose(
        owner: i64,
        id: ProposalId<'a>,
        request: Handoff,
        before: Snapshot<'a>,
        now: u64,
    ) -> Result<Self, &'static str> {
        live(owner, before, now)?;
        if id.action_id <= 0
            || before
                .session
                .scope
                .control_revision
                .checked_add(1)
                .is_none()
            || id.request_id.len() != 32
            || !id
                .request_id
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            || before.controller
                != match request {
                    Handoff::TakeoverByOwner => Controller::Agent,
                    Handoff::ResumeAgent => Controller::Owner,
                }
        {
            return Err("invalid request identity or handoff direction");
        }
        Ok(Self {
            id,
            request,
            before,
            state: ReviewState::PendingReview,
            last_transition: now,
            expires: now
                .saturating_add(300)
                .min(before.session.scope.lease_until),
            interrupted: false,
        })
    }

    pub fn state(&self) -> ReviewState {
        self.state
    }
    pub fn id(&self) -> ProposalId<'a> {
        self.id
    }
    pub fn request(&self) -> Handoff {
        self.request
    }
    pub fn before(&self) -> Snapshot<'a> {
        self.before
    }

    fn revalidate(&self, owner: i64, current: Snapshot<'_>, now: u64) -> Result<(), &'static str> {
        live(owner, current, now)?;
        if current != self.before || now < self.last_transition || now >= self.expires {
            return Err("stale, foreign or expired exact handoff review");
        }
        Ok(())
    }

    /// Authenticated owner approval of the displayed exact direction and snapshot.
    /// Human release, provider authorization and prior input approval do not count.
    pub fn approve(
        &mut self,
        owner: i64,
        current: Snapshot<'_>,
        now: u64,
    ) -> Result<(), &'static str> {
        self.advance(
            ReviewState::PendingReview,
            ReviewState::Approved,
            owner,
            current,
            now,
        )
    }

    /// Commit ClaimedUnknown plus the exclusive control fence and request ID under
    /// the SAME writer lock as A5 action claims, BEFORE worker I/O. An unknown
    /// handoff leaves both controllers fenced, even if a later read shows a page.
    pub fn claim(
        &mut self,
        owner: i64,
        current: Snapshot<'_>,
        now: u64,
    ) -> Result<(), &'static str> {
        self.advance(
            ReviewState::Approved,
            ReviewState::ClaimedUnknown,
            owner,
            current,
            now,
        )
    }

    fn advance(
        &mut self,
        from: ReviewState,
        to: ReviewState,
        owner: i64,
        current: Snapshot<'_>,
        now: u64,
    ) -> Result<(), &'static str> {
        if self.state != from {
            return Err("handoff lacks unused exact review/approval");
        }
        if let Err(e) = self.revalidate(owner, current, now) {
            self.state = ReviewState::Denied;
            return Err(e);
        }
        self.state = to;
        self.last_transition = now;
        Ok(())
    }

    /// Expected worker acknowledgement: same verified document/session/lease and
    /// authorization, new exclusive controller, control revision exactly +1.
    /// No implicit renewal, navigation, observation change or lease extension.
    pub fn expected_after(&self) -> Snapshot<'a> {
        let mut after = self.before;
        after.controller = match self.request {
            Handoff::TakeoverByOwner => Controller::Owner,
            Handoff::ResumeAgent => Controller::Agent,
        };
        after.session.agent_control = after.controller == Controller::Agent;
        after.session.scope.control_revision += 1;
        after
    }

    /// Supply independently authenticated worker readback and exact claim ID;
    /// `expected_after()` is an expectation, never evidence to pass to this hook.
    /// A failed/late acknowledgement stays unknown, consumed and non-replayable.
    pub fn complete(
        &mut self,
        owner: i64,
        id: ProposalId<'_>,
        after: Snapshot<'_>,
        now: u64,
    ) -> Result<(), &'static str> {
        if self.state != ReviewState::ClaimedUnknown || self.interrupted {
            return Err("handoff is not an unresolved claim");
        }
        live(owner, after, now)?;
        if id != self.id
            || after != self.expected_after()
            || now < self.last_transition
            || now >= self.expires
        {
            return Err("unverified, foreign, stale or late handoff acknowledgement");
        }
        self.state = ReviewState::Verified;
        self.last_transition = now;
        Ok(())
    }

    /// Pause/revoke/restart invalidates undispatched review. Already claimed
    /// outcomes remain unknown; neither denial nor stop recalls worker effects.
    pub fn interrupt(&mut self) {
        self.interrupted = true;
        if matches!(
            self.state,
            ReviewState::PendingReview | ReviewState::Approved
        ) {
            self.state = ReviewState::Denied;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_reviewed_actions::tests::SESSION;

    const ID: ProposalId<'_> = ProposalId {
        action_id: 51,
        request_id: "0123456789abcdef0123456789abcdef",
    };
    const BEFORE: Snapshot<'_> = Snapshot {
        session: SESSION,
        controller: Controller::Agent,
        authorization_revision: 1,
        revoked: false,
        input_pending_or_unknown: false,
        accepted_manifest: true,
        durable_claim_ledger: true,
        enforcing_isolation: true,
    };

    fn review() -> Review<'static> {
        Review::propose(0, ID, Handoff::TakeoverByOwner, BEFORE, 110).unwrap()
    }

    #[test]
    fn exclusive_takeover_and_separately_reviewed_resume_advance_a5_fence() {
        let mut r = review();
        assert!(r.claim(0, BEFORE, 111).is_err());
        assert!(r.complete(0, ID, r.expected_after(), 111).is_err());
        r.approve(0, BEFORE, 111).unwrap();
        r.claim(0, BEFORE, 112).unwrap();
        let human = r.expected_after();
        r.complete(0, ID, human, 113).unwrap();
        assert_eq!(r.state(), ReviewState::Verified);
        assert!(!human.session.agent_control);
        assert!(r.claim(0, BEFORE, 114).is_err());
        assert!(r.complete(0, ID, human, 114).is_err());
        let mut resume = Review::propose(
            0,
            ProposalId {
                action_id: 52,
                request_id: "abcdef0123456789abcdef0123456789",
            },
            Handoff::ResumeAgent,
            human,
            114,
        )
        .unwrap();
        assert!(resume.claim(0, human, 115).is_err());
        resume.approve(0, human, 115).unwrap();
        resume.claim(0, human, 116).unwrap();
        let agent = resume.expected_after();
        resume.complete(0, resume.id(), agent, 117).unwrap();
        assert_eq!(
            agent.session.scope.control_revision,
            BEFORE.session.scope.control_revision + 2
        );
        assert_eq!(
            agent.session.scope.generation,
            BEFORE.session.scope.generation
        );
        assert!(agent.session.agent_control);
        // Old A5 snapshots compare unequal after a full owner/agent cycle.
        assert_ne!(agent.session, BEFORE.session);
        assert_eq!(native_request(Handoff::TakeoverByOwner), Err(BLOCKED));
        assert_eq!(native_request(Handoff::ResumeAgent), Err(BLOCKED));
    }

    #[test]
    fn every_exact_scope_field_is_rechecked_before_claim_and_completion() {
        // Mutating identity, lease or any A5 authority revision invalidates review.
        for field in 0..16 {
            let mut changed = BEFORE;
            let s = &mut changed.session.scope;
            match field {
                0 => s.observation.owner_agent += 1,
                1 => s.observation.session_id += 1,
                2 => s.observation.page_id += 1,
                3 => s.observation.navigation_sequence += 1,
                4 => {
                    s.observation.observation_sha256 =
                        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                }
                5 => s.fixture_id += 1,
                6 => {
                    s.schema_sha256 =
                        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                }
                7 => s.lease_id += 1,
                8 => s.generation += 1,
                9 => s.document_revision += 1,
                10 => s.control_revision += 1,
                11 => s.pause_revision += 1,
                12 => s.lease_started += 1,
                13 => s.lease_until -= 1,
                14 => changed.authorization_revision += 1,
                _ => changed.controller = Controller::Owner,
            }
            let mut r = review();
            r.approve(0, BEFORE, 111).unwrap();
            assert!(r.claim(0, changed, 112).is_err(), "field {field}");
            assert_eq!(r.state(), ReviewState::Denied);
            assert!(r.claim(0, BEFORE, 113).is_err());
            assert!(r.complete(0, ID, r.expected_after(), 113).is_err());
            let mut r = review();
            r.approve(0, BEFORE, 111).unwrap();
            r.claim(0, BEFORE, 112).unwrap();
            // Preserve the mutated scope, but supply the intended new controller.
            changed.controller = Controller::Owner;
            changed.session.agent_control = false;
            changed.session.scope.control_revision += 1;
            // Field 15 only mutated the controller; test wrong controller instead.
            if field == 15 {
                changed.controller = Controller::Agent;
            }
            assert!(r.complete(0, ID, changed, 113).is_err(), "field {field}");
            assert_eq!(r.state(), ReviewState::ClaimedUnknown);
            assert!(r.claim(0, BEFORE, 114).is_err());
        }
    }

    #[test]
    fn missing_evidence_pause_revoke_unknown_input_and_read_only_never_enable() {
        for field in 0..13 {
            let mut s = BEFORE;
            match field {
                0 => s.accepted_manifest = false,
                1 => s.durable_claim_ledger = false,
                2 => s.enforcing_isolation = false,
                3 => s.revoked = true,
                4 => s.session.paused = true,
                5 => s.session.monotonic_live = false,
                6 => s.input_pending_or_unknown = true,
                7 => s.controller = Controller::ReadOnly,
                8 => s.controller = Controller::Unknown,
                9 => s.session.offline = false,
                10 => s.session.egress_blocked = false,
                11 => s.session.schema_verified = false,
                _ => s.session.scope.control_revision = u64::MAX,
            }
            assert!(Review::propose(0, ID, Handoff::TakeoverByOwner, s, 110).is_err());
            let mut r = review();
            assert!(r.approve(0, s, 111).is_err());
            assert_eq!(r.state(), ReviewState::Denied);
            assert!(r.approve(0, BEFORE, 112).is_err());
        }
        assert!(Review::propose(0, ID, Handoff::ResumeAgent, BEFORE, 110).is_err());
    }

    #[test]
    fn expiry_clock_regression_foreign_ack_and_restart_never_replay() {
        for now in [99, 109, 160, u64::MAX] {
            let mut r = review();
            assert!(r.approve(0, BEFORE, now).is_err());
            assert_eq!(r.state(), ReviewState::Denied);
        }
        for now in [111, 160, u64::MAX] {
            let mut r = review();
            r.approve(0, BEFORE, 111).unwrap();
            r.claim(0, BEFORE, 112).unwrap();
            assert!(r.complete(0, ID, r.expected_after(), now).is_err());
            r.interrupt();
            assert_eq!(r.state(), ReviewState::ClaimedUnknown);
            assert!(r.claim(0, BEFORE, 113).is_err());
            assert!(r.complete(0, ID, r.expected_after(), 113).is_err());
        }
        let mut r = review();
        r.approve(0, BEFORE, 111).unwrap();
        r.claim(0, BEFORE, 112).unwrap();
        assert!(r.complete(1, ID, r.expected_after(), 113).is_err());
        assert!(
            r.complete(
                0,
                ProposalId {
                    action_id: 52,
                    ..ID
                },
                r.expected_after(),
                113
            )
            .is_err()
        );
        assert_eq!(r.state(), ReviewState::ClaimedUnknown);
        for approved in [false, true] {
            let mut r = review();
            if approved {
                r.approve(0, BEFORE, 111).unwrap();
            }
            r.interrupt();
            assert_eq!(r.state(), ReviewState::Denied);
            assert!(r.approve(0, BEFORE, 112).is_err());
        }
    }

    #[test]
    fn missing_authority_at_completion_stays_unknown_and_consumed() {
        for field in 0..9 {
            let mut r = review();
            r.approve(0, BEFORE, 111).unwrap();
            r.claim(0, BEFORE, 112).unwrap();
            let mut after = r.expected_after();
            match field {
                0 => after.revoked = true,
                1 => after.session.paused = true,
                2 => after.session.monotonic_live = false,
                3 => after.accepted_manifest = false,
                4 => after.durable_claim_ledger = false,
                5 => after.enforcing_isolation = false,
                6 => after.input_pending_or_unknown = true,
                7 => after.authorization_revision += 1,
                _ => after.session.scope.pause_revision += 1,
            }
            assert!(r.complete(0, ID, after, 113).is_err());
            assert_eq!(r.state(), ReviewState::ClaimedUnknown);
            assert!(r.claim(0, BEFORE, 114).is_err());
            r.interrupt();
            assert!(r.complete(0, ID, r.expected_after(), 115).is_err());
        }
    }

    #[test]
    fn malformed_identity_and_overflow_cannot_create_review() {
        for id in [
            ProposalId { action_id: 0, ..ID },
            ProposalId {
                request_id: "",
                ..ID
            },
            ProposalId {
                request_id: "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
                ..ID
            },
        ] {
            assert!(Review::propose(0, id, Handoff::TakeoverByOwner, BEFORE, 110).is_err());
        }
        assert!(Review::propose(1, ID, Handoff::TakeoverByOwner, BEFORE, 110).is_err());
        let mut before = BEFORE;
        before.session.scope.control_revision = u64::MAX;
        assert!(Review::propose(0, ID, Handoff::TakeoverByOwner, before, 110).is_err());
        before.session.scope.control_revision = u64::MAX - 1;
        let mut r = Review::propose(0, ID, Handoff::TakeoverByOwner, before, 110).unwrap();
        r.approve(0, before, 111).unwrap();
        r.claim(0, before, 112).unwrap();
        r.complete(0, ID, r.expected_after(), 113).unwrap();
        assert_eq!(r.expected_after().session.scope.control_revision, u64::MAX);
    }
}
