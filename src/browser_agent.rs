//! P0 M2 browser-agent policy: default-deny egress, isolated sessions, exact
//! reviewed actions and bounded structured observations.
//!
//! This module is deliberately transport-free. It does not launch a browser,
//! resolve DNS or execute a request. A worker must revalidate every fence at
//! claim time, enforce the resolved-address policy in the network boundary, and
//! return fresh post-action evidence. A review, card or screenshot is not
//! authorization.

use serde::{Deserialize, Serialize};

pub const REVIEW_SECONDS: u64 = 300;
pub const MAX_URL: usize = 2048;
pub const MAX_TITLE: usize = 200;
pub const MAX_TEXT: usize = 4000;
pub const MAX_LINKS: usize = 50;
pub const MAX_SELECTOR: usize = 128;
pub const MAX_INPUT: usize = 2000;
pub const MAX_VIEWPORT: (u16, u16) = (1280, 720);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedUrl {
    pub origin: String,
    pub path: String,
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_nonce(value: &str) -> bool {
    is_sha256(value)
}

fn safe_text(value: &str, max: usize) -> bool {
    value.len() <= max
        && value
            .chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\t'))
}

/// Parse a strict HTTPS URL with no query, fragment, credentials, explicit
/// non-default port, IP literal, localhost or alternate numeric spelling.
/// The returned origin is canonical and suitable for exact allowlist matching.
pub fn parse_https_url(raw: &str) -> Result<AuthorizedUrl, &'static str> {
    if raw.is_empty() || raw.len() > MAX_URL || !raw.starts_with("https://") {
        return Err("only bounded HTTPS URLs are supported");
    }
    let rest = &raw["https://".len()..];
    if rest.contains('?') || rest.contains('#') || rest.contains('@') || rest.is_empty() {
        return Err("query, fragment and credentials are not supported");
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.len() > 253 {
        return Err("invalid authority");
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => {
            if port != "443" {
                return Err("only HTTPS port 443 is supported");
            }
            (host, 443)
        }
        None => (authority, 443),
    };
    let display =
        crate::browser_destination::display_destination(crate::browser_destination::Destination {
            hostname: host,
            port,
            path,
        })?;
    Ok(AuthorizedUrl {
        origin: display.origin,
        path: display.path.to_owned(),
    })
}

/// An explicitly reviewed set of exact HTTPS origins. Empty is deny-all.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EgressPolicy {
    pub allowed_origins: Vec<String>,
}

impl EgressPolicy {
    pub fn deny_all() -> Self {
        Self::default()
    }

    pub fn with_origins(origins: &[&str]) -> Result<Self, &'static str> {
        if origins.len() > 16 {
            return Err("at most 16 external origins may be allowlisted");
        }
        let mut allowed = Vec::new();
        for raw in origins {
            let parsed = parse_https_url(&format!("{}/", raw.trim_end_matches('/')))?;
            if parsed.path != "/" {
                return Err("allowlist entries must be exact origins");
            }
            if !allowed.contains(&parsed.origin) {
                allowed.push(parsed.origin);
            }
        }
        Ok(Self {
            allowed_origins: allowed,
        })
    }

    /// Default deny. An exact public HTTPS origin must have been reviewed; the
    /// network boundary must still resolve and pin addresses per connection.
    pub fn authorize(&self, url: &str) -> Result<AuthorizedUrl, &'static str> {
        let parsed = parse_https_url(url)?;
        if !self
            .allowed_origins
            .iter()
            .any(|origin| origin == &parsed.origin)
        {
            return Err("egress denied: origin is not allowlisted");
        }
        Ok(parsed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Connecting,
    Active,
    HumanControl,
    Paused,
    Closed,
    Unknown,
}

impl SessionState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting",
            Self::Active => "Agent control",
            Self::HumanControl => "Human takeover",
            Self::Paused => "Paused",
            Self::Closed => "Closed",
            Self::Unknown => "Unknown — stop",
        }
    }

    fn agent_may_act(self) -> bool {
        matches!(self, Self::Active)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub url: String,
    pub title: String,
    pub text: String,
    pub links: Vec<String>,
    pub observed_at: u64,
    pub document_revision: u64,
    pub digest: String,
}

impl Observation {
    pub fn build(
        url: &str,
        title: &str,
        text: &str,
        links: Vec<String>,
        observed_at: u64,
        document_revision: u64,
    ) -> Result<Self, &'static str> {
        let observation = Self {
            url: url.to_owned(),
            title: title.to_owned(),
            text: text.to_owned(),
            links,
            observed_at,
            document_revision,
            digest: String::new(),
        };
        observation.validate_shape()?;
        let digest = observation.compute_digest();
        Ok(Self {
            digest,
            ..observation
        })
    }

    fn compute_digest(&self) -> String {
        let canonical = serde_json::to_vec(&(
            &self.url,
            &self.title,
            &self.text,
            &self.links,
            self.observed_at,
            self.document_revision,
        ))
        .unwrap_or_default();
        crate::library::digest(&canonical)
    }

    fn validate_shape(&self) -> Result<(), &'static str> {
        if self.url.is_empty()
            || self.url.len() > MAX_URL
            || !(self.url == "about:blank" || self.url.starts_with("https://"))
        {
            return Err("invalid observed URL");
        }
        if self.url.starts_with("https://") {
            parse_https_url(&self.url)?;
        }
        if !safe_text(&self.title, MAX_TITLE) || !safe_text(&self.text, MAX_TEXT) {
            return Err("observation text is not bounded");
        }
        if self.links.len() > MAX_LINKS {
            return Err("too many observed links");
        }
        for link in &self.links {
            parse_https_url(link)?;
        }
        if self.document_revision == 0 || self.observed_at == 0 {
            return Err("observation revision or time is invalid");
        }
        Ok(())
    }

    pub fn verify(&self) -> Result<(), &'static str> {
        self.validate_shape()?;
        if !is_sha256(&self.digest) || self.digest != self.compute_digest() {
            return Err("observation digest mismatch");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: u64,
    pub owner: i64,
    pub agent: i64,
    pub generation: u64,
    pub created: u64,
    pub expires: u64,
    pub state: SessionState,
    pub observation: Option<Observation>,
}

impl Session {
    pub fn new(
        id: u64,
        owner: i64,
        agent: i64,
        generation: u64,
        created: u64,
        ttl: u64,
    ) -> Result<Self, &'static str> {
        if id == 0
            || owner < 0
            || agent <= 0
            || generation == 0
            || created == 0
            || !(30..=3600).contains(&ttl)
        {
            return Err("invalid session identity or lifetime");
        }
        let expires = created.checked_add(ttl).ok_or("invalid session expiry")?;
        Ok(Self {
            id,
            owner,
            agent,
            generation,
            created,
            expires,
            state: SessionState::Connecting,
            observation: None,
        })
    }

    pub fn is_live(&self, now: u64) -> bool {
        now >= self.created
            && now < self.expires
            && matches!(
                self.state,
                SessionState::Connecting
                    | SessionState::Active
                    | SessionState::HumanControl
                    | SessionState::Paused
            )
    }

    pub fn activate(&mut self, now: u64, observation: Observation) -> Result<(), &'static str> {
        if self.state != SessionState::Connecting || !self.is_live(now) {
            return Err("session cannot become active");
        }
        observation.verify()?;
        self.observation = Some(observation);
        self.state = SessionState::Active;
        Ok(())
    }

    pub fn observe(&mut self, now: u64, observation: Observation) -> Result<(), &'static str> {
        if !self.is_live(now) || !self.state.agent_may_act() {
            return Err("agent observation is not permitted");
        }
        observation.verify()?;
        let previous = self
            .observation
            .as_ref()
            .ok_or("session has no baseline observation")?;
        if observation.document_revision != previous.document_revision.saturating_add(1) {
            return Err("observation revision did not advance exactly once");
        }
        self.observation = Some(observation);
        Ok(())
    }

    pub fn takeover(&mut self, now: u64) -> Result<(), &'static str> {
        if !self.is_live(now) || self.state != SessionState::Active {
            return Err("takeover is not available");
        }
        self.state = SessionState::HumanControl;
        Ok(())
    }

    pub fn release(&mut self, now: u64) -> Result<(), &'static str> {
        if !self.is_live(now) || self.state != SessionState::HumanControl {
            return Err("release is not available");
        }
        self.state = SessionState::Active;
        Ok(())
    }

    pub fn pause(&mut self, now: u64) -> Result<(), &'static str> {
        if !self.is_live(now) || self.state != SessionState::Active {
            return Err("pause is not available");
        }
        self.state = SessionState::Paused;
        Ok(())
    }

    pub fn resume_from_pause(&mut self, now: u64) -> Result<(), &'static str> {
        if !self.is_live(now) || self.state != SessionState::Paused {
            return Err("resume is not available");
        }
        self.state = SessionState::Active;
        Ok(())
    }

    pub fn close(&mut self) {
        self.state = SessionState::Closed;
        self.observation = None;
    }

    pub fn expire(&mut self, now: u64) {
        if now >= self.expires {
            self.close();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind")]
pub enum Action {
    Navigate { url: String },
    Observe,
    Click { x: u16, y: u16 },
    Type { selector: String, text: String },
}

impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Navigate { .. } => "Navigate",
            Self::Observe => "Observe page",
            Self::Click { .. } => "Click",
            Self::Type { .. } => "Type",
        }
    }

    pub fn validate(&self, policy: &EgressPolicy) -> Result<(), &'static str> {
        match self {
            Self::Navigate { url } => {
                policy.authorize(url)?;
            }
            Self::Observe => {}
            Self::Click { x, y } => {
                if *x >= MAX_VIEWPORT.0 || *y >= MAX_VIEWPORT.1 {
                    return Err("click is outside the bounded viewport");
                }
            }
            Self::Type { selector, text } => {
                if selector.is_empty()
                    || selector.len() > MAX_SELECTOR
                    || !selector.bytes().all(|b| {
                        b.is_ascii_alphanumeric()
                            || matches!(
                                b,
                                b'#' | b'.'
                                    | b'_'
                                    | b'-'
                                    | b'['
                                    | b']'
                                    | b'='
                                    | b'"'
                                    | b'\''
                                    | b' '
                                    | b'>'
                            )
                    })
                {
                    return Err("selector is not in the bounded grammar");
                }
                if !safe_text(text, MAX_INPUT) {
                    return Err("input value is not bounded");
                }
            }
        }
        Ok(())
    }

    pub fn digest(&self) -> String {
        crate::library::digest(&serde_json::to_vec(self).unwrap_or_default())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewState {
    Pending,
    Approved,
    Claimed,
    Denied,
    Expired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub owner: i64,
    pub agent: i64,
    pub session: u64,
    pub generation: u64,
    pub before: String,
    pub action: Action,
    pub reviewed_at: u64,
    pub expires: u64,
    pub nonce: String,
    state: ReviewState,
}

impl Review {
    pub fn propose(
        session: &Session,
        now: u64,
        action: Action,
        policy: &EgressPolicy,
        nonce: &str,
    ) -> Result<Self, &'static str> {
        if !session.is_live(now) || !session.state.agent_may_act() {
            return Err("session is not under live agent control");
        }
        let observation = session
            .observation
            .as_ref()
            .ok_or("session has no verified observation")?;
        observation.verify()?;
        action.validate(policy)?;
        if !valid_nonce(nonce) {
            return Err("review nonce is invalid");
        }
        let expires = now
            .checked_add(REVIEW_SECONDS)
            .ok_or("review expiry overflow")?
            .min(session.expires);
        if expires <= now {
            return Err("review window unavailable");
        }
        Ok(Self {
            owner: session.owner,
            agent: session.agent,
            session: session.id,
            generation: session.generation,
            before: observation.digest.clone(),
            action,
            reviewed_at: now,
            expires,
            nonce: nonce.to_owned(),
            state: ReviewState::Pending,
        })
    }

    pub fn state(&self) -> ReviewState {
        self.state
    }

    fn live(&self, now: u64) -> Result<(), &'static str> {
        if matches!(
            self.state,
            ReviewState::Denied | ReviewState::Claimed | ReviewState::Expired
        ) {
            return Err("review is no longer available");
        }
        if now < self.reviewed_at || now >= self.expires {
            return Err("review expired");
        }
        Ok(())
    }

    pub fn validate_against(
        &self,
        session: &Session,
        now: u64,
        policy: &EgressPolicy,
    ) -> Result<(), &'static str> {
        self.live(now)?;
        if !session.is_live(now) || !session.state.agent_may_act() {
            return Err("session is no longer available");
        }
        if (session.id, session.owner, session.agent, session.generation)
            != (self.session, self.owner, self.agent, self.generation)
        {
            return Err("review does not match the current session");
        }
        let observation = session
            .observation
            .as_ref()
            .ok_or("session has no verified observation")?;
        observation.verify()?;
        if observation.digest != self.before {
            return Err("page changed after review");
        }
        self.action.validate(policy)
    }

    pub fn approve(
        &mut self,
        session: &Session,
        now: u64,
        policy: &EgressPolicy,
    ) -> Result<(), &'static str> {
        if self.state != ReviewState::Pending {
            return Err("review is not pending");
        }
        self.validate_against(session, now, policy)?;
        self.state = ReviewState::Approved;
        Ok(())
    }

    pub fn claim(
        &mut self,
        session: &Session,
        now: u64,
        policy: &EgressPolicy,
    ) -> Result<Claim, &'static str> {
        if self.state != ReviewState::Approved {
            return Err("review is not approved");
        }
        self.validate_against(session, now, policy)?;
        self.state = ReviewState::Claimed;
        Ok(Claim {
            owner: self.owner,
            agent: self.agent,
            session: self.session,
            generation: self.generation,
            action: self.action.clone(),
            claimed_at: now,
            nonce: self.nonce.clone(),
        })
    }

    pub fn deny(&mut self) {
        if matches!(self.state, ReviewState::Pending | ReviewState::Approved) {
            self.state = ReviewState::Denied;
        }
    }

    pub fn expire(&mut self, now: u64) {
        if now >= self.expires && matches!(self.state, ReviewState::Pending | ReviewState::Approved)
        {
            self.state = ReviewState::Expired;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub owner: i64,
    pub agent: i64,
    pub session: u64,
    pub generation: u64,
    pub action: Action,
    pub claimed_at: u64,
    pub nonce: String,
}

/// Fresh worker-owned post-action evidence. A matching request is not proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionResult {
    pub claim: Claim,
    pub success: bool,
    pub after: Observation,
    pub receipt: String,
}

impl ActionResult {
    pub fn verify(&self, claim: &Claim, now: u64) -> Result<(), &'static str> {
        if self.claim != *claim
            || claim.owner < 0
            || claim.agent <= 0
            || claim.session == 0
            || claim.generation == 0
            || claim.claimed_at == 0
            || claim.claimed_at > now
            || !valid_nonce(&claim.nonce)
        {
            return Err("result does not match the consumed claim");
        }
        self.after.verify()?;
        if self.after.observed_at < claim.claimed_at || self.after.observed_at > now {
            return Err("result observation time is not after the claim");
        }
        if self.receipt.len() > 128 || self.receipt.is_empty() {
            return Err("result receipt is not bounded");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_700_000_000;
    const NONCE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn observation(revision: u64) -> Observation {
        Observation::build(
            "about:blank",
            "Synthetic session",
            "A bounded synthetic page. No website was contacted.",
            vec![],
            NOW,
            revision,
        )
        .unwrap()
    }

    fn session() -> Session {
        let mut s = Session::new(1, 0, 7, 3, NOW, 600).unwrap();
        s.activate(NOW + 1, observation(1)).unwrap();
        s
    }

    #[test]
    fn egress_is_default_deny_and_exact_origin_only() {
        let policy = EgressPolicy::with_origins(&["https://Docs.Example.com"]).unwrap();
        assert_eq!(
            policy.authorize("https://docs.example.com/a/safe").unwrap(),
            AuthorizedUrl {
                origin: "https://docs.example.com".into(),
                path: "/a/safe".into()
            }
        );
        for denied in [
            "http://docs.example.com/a",
            "https://docs.example.com:8443/a",
            "https://evil.example.com/a",
            "https://docs.example.com.evil.test/a",
            "https://sub.docs.example.com/a",
            "https://docs.example.com/a?token=1",
            "https://docs.example.com/a#fragment",
            "https://user@docs.example.com/a",
        ] {
            assert!(policy.authorize(denied).is_err(), "{denied}");
        }
        assert!(
            EgressPolicy::deny_all()
                .authorize("https://docs.example.com/a")
                .is_err()
        );
    }

    #[test]
    fn egress_rejects_internal_aliases_ips_and_bad_allowlists() {
        let policy = EgressPolicy::with_origins(&["https://docs.example.com"]).unwrap();
        for denied in [
            "https://127.0.0.1/a",
            "https://127.1/a",
            "https://0x7f000001/a",
            "https://localhost/a",
            "https://localhost./a",
            "https://[::1]/a",
            "https://169.254.169.254/a",
            "https://metadata.google.internal/a",
            "https://a.local/a",
            "https://example/a",
        ] {
            assert!(policy.authorize(denied).is_err(), "{denied}");
        }
        for bad in [
            "docs.example.com",
            "http://docs.example.com",
            "https://docs.example.com/path",
            "https://docs.example.com:80",
        ] {
            assert!(EgressPolicy::with_origins(&[bad]).is_err(), "{bad}");
        }
        assert!(EgressPolicy::with_origins(&["https://a.example"; 17]).is_err());
    }

    #[test]
    fn observation_digest_and_bounds_are_enforced() {
        let o = observation(1);
        assert!(o.verify().is_ok());
        let mut tampered = o.clone();
        tampered.text.push_str(" changed");
        assert!(tampered.verify().is_err());
        assert!(
            Observation::build(
                "https://docs.example.com/a",
                "t",
                &"x".repeat(MAX_TEXT + 1),
                vec![],
                NOW,
                1
            )
            .is_err()
        );
        assert!(
            Observation::build(
                "https://docs.example.com/a",
                "t",
                "x",
                vec!["https://docs.example.com/a".into(); MAX_LINKS + 1],
                NOW,
                1
            )
            .is_err()
        );
    }

    #[test]
    fn reviewed_action_requires_live_agent_session_and_exact_observation() {
        let policy = EgressPolicy::deny_all();
        let mut s = session();
        let mut review = Review::propose(&s, NOW + 2, Action::Observe, &policy, NONCE).unwrap();
        review.approve(&s, NOW + 3, &policy).unwrap();
        let claim = review.claim(&s, NOW + 4, &policy).unwrap();
        assert_eq!(claim.action, Action::Observe);
        assert!(review.claim(&s, NOW + 4, &policy).is_err(), "one use");
        assert_eq!(review.state(), ReviewState::Claimed);
        s.takeover(NOW + 5).unwrap();
        assert!(Review::propose(&s, NOW + 6, Action::Observe, &policy, NONCE).is_err());
        s.release(NOW + 7).unwrap();
        let mut stale = Review::propose(&s, NOW + 8, Action::Observe, &policy, NONCE).unwrap();
        s.observe(NOW + 9, observation(2)).unwrap();
        assert!(
            stale.approve(&s, NOW + 10, &policy).is_err(),
            "page changed"
        );
    }

    #[test]
    fn navigation_requires_allowlist_and_expiry_is_enforced() {
        let policy = EgressPolicy::with_origins(&["https://docs.example.com"]).unwrap();
        let s = session();
        let action = Action::Navigate {
            url: "https://docs.example.com/a".into(),
        };
        let mut review = Review::propose(&s, NOW + 2, action, &policy, NONCE).unwrap();
        let mut expired = review.clone();
        expired.expire(NOW + REVIEW_SECONDS + 2);
        assert_eq!(expired.state(), ReviewState::Expired);
        assert!(expired.approve(&s, NOW + 3, &policy).is_err());
        review.approve(&s, NOW + 3, &policy).unwrap();
        assert!(review.claim(&s, NOW + REVIEW_SECONDS + 2, &policy).is_err());
    }

    #[test]
    fn click_and_type_are_bounded_and_selectors_are_restricted() {
        let policy = EgressPolicy::deny_all();
        for action in [
            Action::Click {
                x: MAX_VIEWPORT.0,
                y: 1,
            },
            Action::Click {
                x: 1,
                y: MAX_VIEWPORT.1,
            },
            Action::Type {
                selector: "input\nbody".into(),
                text: "x".into(),
            },
            Action::Type {
                selector: "#field".into(),
                text: "x".repeat(MAX_INPUT + 1),
            },
        ] {
            assert!(action.validate(&policy).is_err(), "{action:?}");
        }
        assert!(Action::Click { x: 32, y: 64 }.validate(&policy).is_ok());
        assert!(
            Action::Type {
                selector: "#field[name='q']".into(),
                text: "bounded".into()
            }
            .validate(&policy)
            .is_ok()
        );
    }

    #[test]
    fn session_lifecycle_expiry_and_control_fences() {
        let mut s = session();
        assert!(s.is_live(NOW + 1));
        s.pause(NOW + 2).unwrap();
        assert!(s.observe(NOW + 3, observation(2)).is_err());
        s.resume_from_pause(NOW + 4).unwrap();
        s.observe(NOW + 5, observation(2)).unwrap();
        s.expire(NOW + 601);
        assert_eq!(s.state, SessionState::Closed);
        assert!(s.observation.is_none());
        assert!(!s.is_live(NOW + 601));
        let mut reversed = Session::new(2, 0, 7, 1, NOW, 60).unwrap();
        assert!(reversed.activate(NOW - 1, observation(1)).is_err());
    }

    #[test]
    fn result_requires_fresh_observation_and_matching_claim() {
        let policy = EgressPolicy::deny_all();
        let s = session();
        let mut review = Review::propose(&s, NOW + 2, Action::Observe, &policy, NONCE).unwrap();
        review.approve(&s, NOW + 3, &policy).unwrap();
        let claim = review.claim(&s, NOW + 4, &policy).unwrap();
        let result = ActionResult {
            claim: claim.clone(),
            success: true,
            after: Observation::build(
                "about:blank",
                "Synthetic session",
                "A bounded synthetic page. No website was contacted.",
                vec![],
                NOW + 5,
                1,
            )
            .unwrap(),
            receipt: "local-fixture-receipt".into(),
        };
        assert!(result.verify(&claim, NOW + 5).is_ok());
        let mut wrong = result.clone();
        wrong.claim.agent = 8;
        assert!(wrong.verify(&claim, NOW + 5).is_err());
        let mut stale = result.clone();
        stale.after.observed_at = NOW;
        assert!(stale.verify(&claim, NOW + 5).is_err());
    }

    #[test]
    fn invalid_nonce_and_session_identity_are_rejected() {
        let policy = EgressPolicy::deny_all();
        let s = session();
        assert!(Review::propose(&s, NOW + 2, Action::Observe, &policy, "").is_err());
        assert!(
            Review::propose(
                &s,
                NOW + 2,
                Action::Observe,
                &policy,
                "A".repeat(64).as_str()
            )
            .is_err()
        );
        for (id, owner, agent, generation, ttl) in [
            (0, 0, 1, 1, 60),
            (1, -1, 1, 1, 60),
            (1, 0, 0, 1, 60),
            (1, 0, 1, 0, 60),
            (1, 0, 1, 1, 1),
            (1, 0, 1, 1, 3601),
        ] {
            assert!(Session::new(id, owner, agent, generation, NOW, ttl).is_err());
        }
    }
}
