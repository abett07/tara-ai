//! Opaque browser observation identity. No DOM access.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservationRef<'a> {
    pub owner_agent: i64,
    pub session_id: i64,
    pub page_id: i64,
    pub navigation_sequence: u64,
    pub observation_sha256: &'a str,
}

pub fn is_sha256(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The caller compares a reference in the reviewed action against the latest
/// authoritative observation at claim time; digest syntax is not verification.
pub fn validate_observation(
    expected_owner: i64,
    current: ObservationRef<'_>,
    reference: ObservationRef<'_>,
) -> Result<(), &'static str> {
    if expected_owner < 0
        || current.owner_agent != expected_owner
        || current.session_id <= 0
        || current.page_id <= 0
        || current.navigation_sequence == 0
        || !is_sha256(current.observation_sha256)
        || current != reference
    {
        return Err("wrong owner or stale or malformed observation reference");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const O: ObservationRef<'_> = ObservationRef {
        owner_agent: 0,
        session_id: 1,
        page_id: 2,
        navigation_sequence: 3,
        observation_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };
    #[test]
    fn requires_exact_current_page_navigation_and_observation() {
        assert_eq!(validate_observation(0, O, O), Ok(()));
        for current in [
            ObservationRef { page_id: 4, ..O },
            ObservationRef {
                navigation_sequence: 4,
                ..O
            },
            ObservationRef {
                observation_sha256: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
                ..O
            },
        ] {
            assert!(validate_observation(0, current, O).is_err());
        }
    }
    #[test]
    fn rejects_same_reference_with_bad_owner_or_invalid_digest() {
        assert!(validate_observation(1, O, O).is_err());
        let bad = ObservationRef {
            observation_sha256: "not-a-digest",
            ..O
        };
        assert!(validate_observation(0, bad, bad).is_err());
    }
}
