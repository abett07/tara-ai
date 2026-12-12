//! Plain text observed page details; never a page renderer or action input.

use crate::browser_observation_revision::{ObservationRef, validate_observation};
use crate::browser_profile_identity::validate_origin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin<'a> {
    Https(&'a str),
    SyntheticLoopback { port: u16 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    Current,
    Stale,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedPage<'a> {
    pub reference: ObservationRef<'a>,
    pub origin: Origin<'a>,
    pub title: Option<&'a str>,
    pub field_labels: &'a [&'a str],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservationCard<'a> {
    pub page: ObservedPage<'a>,
    pub freshness: Freshness,
}

pub fn observation_card<'a>(
    owner: i64,
    selected_session: i64,
    page: ObservedPage<'a>,
    current: Option<ObservationRef<'_>>,
) -> Result<ObservationCard<'a>, &'static str> {
    validate_observation(owner, page.reference, page.reference)?;
    if page.reference.session_id != selected_session {
        return Err("page belongs to another session");
    }
    match page.origin {
        Origin::Https(origin) => validate_origin(origin)?,
        Origin::SyntheticLoopback { port: 0 } => return Err("invalid fixture port"),
        Origin::SyntheticLoopback { .. } => {}
    }
    let text =
        |s: &str, max| s.len() <= max && !s.trim().is_empty() && !s.chars().any(char::is_control);
    if page.title.is_some_and(|t| !text(t, 200))
        || page.field_labels.len() > 64
        || page.field_labels.iter().any(|f| !text(f, 160))
    {
        return Err("invalid page title or field labels");
    }
    let freshness = match current {
        None => Freshness::Unknown,
        Some(c) => {
            validate_observation(owner, c, c)?;
            if c.session_id != selected_session {
                return Err("current evidence is for another session");
            }
            if c == page.reference {
                Freshness::Current
            } else {
                Freshness::Stale
            }
        }
    };
    Ok(ObservationCard { page, freshness })
}

#[cfg(test)]
mod tests {
    use super::*;
    const REF: ObservationRef<'_> = ObservationRef {
        owner_agent: 0,
        session_id: 2,
        page_id: 3,
        navigation_sequence: 4,
        observation_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    const P: ObservedPage<'_> = ObservedPage {
        reference: REF,
        origin: Origin::SyntheticLoopback { port: 8090 },
        title: Some("<literal>"),
        field_labels: &["Required field"],
    };
    #[test]
    fn keeps_title_literal_and_marks_stale_or_missing_evidence() {
        let card = observation_card(0, 2, P, Some(REF)).unwrap();
        assert_eq!(
            (card.page.title, card.freshness),
            (Some("<literal>"), Freshness::Current)
        );
        let later = ObservationRef {
            navigation_sequence: 5,
            ..REF
        };
        assert_eq!(
            observation_card(0, 2, P, Some(later)).unwrap().freshness,
            Freshness::Stale
        );
        assert_eq!(
            observation_card(0, 2, P, None).unwrap().freshness,
            Freshness::Unknown
        );
    }
    #[test]
    fn rejects_cross_owner_session_and_secret_bearing_origin() {
        assert!(observation_card(1, 2, P, None).is_err());
        assert!(observation_card(0, 3, P, None).is_err());
        let bad = ObservedPage {
            origin: Origin::Https("https://example.test/?secret=data"),
            ..P
        };
        assert!(observation_card(0, 2, bad, None).is_err());
    }
}
