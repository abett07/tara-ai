//! Validates inert connector capability metadata, never credentials or grants.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityAccess {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectorCapability<'a> {
    pub stable_id: &'a str,
    pub display_name: &'a str,
    pub access: CapabilityAccess,
    pub scopes: &'a [&'a str],
    pub description: &'a str,
}

/// IDs and scopes are bounded ASCII tokens, with case-sensitive identity.
/// Scope names may contain ':' and '/' as inert metadata, not as parsed URLs.
pub fn validate_capability(capability: &ConnectorCapability<'_>) -> Result<(), &'static str> {
    let id = capability.stable_id.as_bytes();
    if id.is_empty()
        || id.len() > 64
        || !id[0].is_ascii_alphanumeric()
        || !id
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err("invalid stable capability ID");
    }
    let valid_text =
        |s: &str, max| s.len() <= max && !s.trim().is_empty() && !s.chars().any(char::is_control);
    if !valid_text(capability.display_name, 80) || !valid_text(capability.description, 1024) {
        return Err("display name and description must be bounded printable text");
    }
    if capability.scopes.len() > 16 {
        return Err("more than 16 scopes");
    }
    let mut seen = BTreeSet::new();
    for &scope in capability.scopes {
        if scope.is_empty()
            || scope.len() > 64
            || !scope
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'/'))
            || !seen.insert(scope)
        {
            return Err("scope names must be bounded, valid and unique");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const VALID: ConnectorCapability<'_> = ConnectorCapability {
        stable_id: "calendar.events",
        display_name: "Événements",
        access: CapabilityAccess::Read,
        scopes: &["calendar:read", "https://fixture.invalid/calendar.read"],
        description: "List visible event records.",
    };

    #[test]
    fn accepts_read_and_write_descriptors_without_implying_any_grant() {
        assert_eq!(validate_capability(&VALID), Ok(()));
        assert_eq!(
            validate_capability(&ConnectorCapability {
                access: CapabilityAccess::Write,
                scopes: &[],
                ..VALID
            }),
            Ok(())
        );
    }

    #[test]
    fn rejects_duplicate_and_malformed_scope_names() {
        for scopes in [
            &["read", "read"][..],
            &[""][..],
            &["read\n"][..],
            &["a b"][..],
            &["a"; 17][..],
        ] {
            assert!(validate_capability(&ConnectorCapability { scopes, ..VALID }).is_err());
        }
        assert!(
            validate_capability(&ConnectorCapability {
                scopes: &[&"x".repeat(65)],
                ..VALID
            })
            .is_err()
        );
    }

    #[test]
    fn rejects_invalid_ids_titles_and_descriptions() {
        for stable_id in ["", ".a", "a/b", "a\n", &"a".repeat(65)] {
            assert!(validate_capability(&ConnectorCapability { stable_id, ..VALID }).is_err());
        }
        for display_name in [" ", "Calendar\n", &"é".repeat(41)] {
            assert!(
                validate_capability(&ConnectorCapability {
                    display_name,
                    ..VALID
                })
                .is_err()
            );
        }
        for description in [" ", "Description\0", &"a".repeat(1025)] {
            assert!(
                validate_capability(&ConnectorCapability {
                    description,
                    ..VALID
                })
                .is_err()
            );
        }
    }
}
