//! History of offline fixture markers only, never real authenticated sessions.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Created,
    Restored,
    Revoked,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub owner: i64,
    pub generation: &'a str,
    pub sequence: i64,
    pub observed_at: i64,
    pub operation: Operation,
    pub evidence_id: i64,
}
#[derive(Debug, PartialEq, Eq)]
pub struct History<'a> {
    pub generation: &'a str,
    pub observed_events: Vec<Event<'a>>,
}

pub fn fixture_history<'a>(
    owner: i64,
    generation: &'a str,
    events: &[Event<'a>],
) -> Result<History<'a>, &'static str> {
    if owner < 0
        || generation.len() != 32
        || !generation
            .bytes()
            .all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
        || events.len() > 128
    {
        return Err("invalid synthetic profile scope");
    }
    let mut ordered = BTreeMap::new();
    for &e in events {
        if e.owner != owner
            || e.generation != generation
            || e.sequence <= 0
            || e.observed_at < 0
            || e.evidence_id <= 0
            || ordered.insert(e.sequence, e).is_some()
        {
            return Err("invalid or foreign fixture history event");
        }
    }
    Ok(History {
        generation,
        observed_events: ordered.into_values().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: &str = "0123456789abcdef0123456789abcdef";
    const E: Event<'_> = Event {
        owner: 0,
        generation: G,
        sequence: 1,
        observed_at: 9,
        operation: Operation::Created,
        evidence_id: 3,
    };
    #[test]
    fn shows_observed_events_without_reconstructing_full_history() {
        let end = Event {
            sequence: 3,
            operation: Operation::Revoked,
            ..E
        };
        assert_eq!(
            fixture_history(0, G, &[end, E]).unwrap().observed_events,
            [E, end]
        );
        assert!(
            fixture_history(0, G, &[])
                .unwrap()
                .observed_events
                .is_empty()
        );
    }
    #[test]
    fn rejects_foreign_generation_and_duplicate_or_missing_evidence() {
        assert!(fixture_history(0, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", &[E]).is_err());
        assert!(fixture_history(0, G, &[E, E]).is_err());
        assert!(
            fixture_history(
                0,
                G,
                &[Event {
                    evidence_id: 0,
                    ..E
                }]
            )
            .is_err()
        );
    }
}
