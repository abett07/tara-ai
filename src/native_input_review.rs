//! Validates exact native-session input metadata. No raw text, password input
//! or dispatch. The worker must revalidate session and consume the sequence atomically.

use crate::browser_input_event::{InputEvent, Viewport, validate_input};
use crate::desktop_session_status::SessionStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputIdentity<'a> {
    pub session_id: &'a str,
    pub owner_agent: i64,
    pub sequence: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputSession<'a> {
    pub expected: InputIdentity<'a>,
    pub status: SessionStatus,
    pub owner_granted: bool,
    pub viewport: Viewport,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputReview<'a> {
    pub identity: InputIdentity<'a>,
    pub event: InputEvent,
}

pub fn validate_input_review(
    current: InputSession<'_>,
    review: InputReview<'_>,
) -> Result<(), &'static str> {
    let key = current.expected;
    if key != review.identity
        || key.owner_agent < 0
        || key.sequence == 0
        || key.session_id.is_empty()
        || key.session_id.len() > 96
        || !key
            .session_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        || current.status != SessionStatus::HumanControl
        || !current.owner_granted
    {
        return Err("stale or ungranted human input review");
    }
    validate_input(current.viewport, review.event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_input_event::{MouseButton, NavigationKey};
    const ID: InputIdentity<'_> = InputIdentity {
        session_id: "fixture-1",
        owner_agent: 0,
        sequence: 8,
    };
    const SESSION: InputSession<'_> = InputSession {
        expected: ID,
        status: SessionStatus::HumanControl,
        owner_granted: true,
        viewport: Viewport {
            width: 640,
            height: 360,
        },
    };
    const REVIEW: InputReview<'_> = InputReview {
        identity: ID,
        event: InputEvent::Key(NavigationKey::Tab),
    };
    #[test]
    fn requires_exact_human_session_identity_and_sequence() {
        assert_eq!(validate_input_review(SESSION, REVIEW), Ok(()));
        for identity in [
            InputIdentity { sequence: 7, ..ID },
            InputIdentity {
                owner_agent: 2,
                ..ID
            },
            InputIdentity {
                session_id: "other",
                ..ID
            },
        ] {
            assert!(validate_input_review(SESSION, InputReview { identity, ..REVIEW }).is_err());
        }
        assert!(
            validate_input_review(
                InputSession {
                    status: SessionStatus::ReadOnly,
                    ..SESSION
                },
                REVIEW
            )
            .is_err()
        );
        assert!(
            validate_input_review(
                InputSession {
                    owner_granted: false,
                    ..SESSION
                },
                REVIEW
            )
            .is_err()
        );
    }
    #[test]
    fn rejects_bad_pointer_metadata_even_in_granted_session() {
        for (x, button) in [
            (640.0, MouseButton::Left),
            (f64::NAN, MouseButton::Left),
            (1.0, MouseButton::Right),
        ] {
            assert!(
                validate_input_review(
                    SESSION,
                    InputReview {
                        event: InputEvent::Click { x, y: 1.0, button },
                        ..REVIEW
                    }
                )
                .is_err()
            );
        }
    }
}
