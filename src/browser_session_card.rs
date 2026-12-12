//! Display-only projection of an authorized native Computer session.

use crate::browser_destination::{Destination, display_destination};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionPhase {
    Active,
    Paused,
    Unknown,
    Closed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    Agent,
    Owner,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionCard<'a> {
    pub session_id: i64,
    pub owner_agent: i64,
    pub phase: SessionPhase,
    pub controlling_actor: Option<Actor>,
    /// Supplied origin observation, not necessarily a live page.
    pub observed_origin: Option<&'a str>,
}

pub fn session_card(
    expected_owner: i64,
    card: SessionCard<'_>,
) -> Result<SessionCard<'_>, &'static str> {
    if expected_owner < 0 || card.session_id <= 0 || card.owner_agent != expected_owner {
        return Err("invalid session or owner");
    }
    if (card.phase == SessionPhase::Active) != card.controlling_actor.is_some() {
        return Err("actor does not match recorded session phase");
    }
    if let Some(origin) = card.observed_origin {
        let hostname = origin
            .strip_prefix("https://")
            .ok_or("expected HTTPS origin")?;
        if display_destination(Destination {
            hostname,
            port: 443,
            path: "/",
        })?
        .origin
            != origin
        {
            return Err("expected canonical origin, not a URL");
        }
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ACTIVE: SessionCard<'_> = SessionCard {
        session_id: 2,
        owner_agent: 0,
        phase: SessionPhase::Active,
        controlling_actor: Some(Actor::Owner),
        observed_origin: Some("https://example.test"),
    };
    #[test]
    fn keeps_recorded_actor_origin_and_unknown_state() {
        assert_eq!(session_card(0, ACTIVE), Ok(ACTIVE));
        let unknown = SessionCard {
            phase: SessionPhase::Unknown,
            controlling_actor: None,
            observed_origin: None,
            ..ACTIVE
        };
        assert_eq!(session_card(0, unknown), Ok(unknown));
    }
    #[test]
    fn rejects_mismatched_actor_owner_and_origins_with_private_url_parts() {
        assert!(session_card(1, ACTIVE).is_err());
        assert!(
            session_card(
                0,
                SessionCard {
                    phase: SessionPhase::Closed,
                    ..ACTIVE
                }
            )
            .is_err()
        );
        for origin in [
            "https://u@example.test",
            "https://example.test/?token=x",
            "https://example.test:443",
            "https://example.test/",
        ] {
            assert!(
                session_card(
                    0,
                    SessionCard {
                        observed_origin: Some(origin),
                        ..ACTIVE
                    }
                )
                .is_err()
            );
        }
    }
}
