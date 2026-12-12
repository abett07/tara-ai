//! Validates a connector action preview against a specific capability and
//! permitted scope catalog. It accepts data categories, never actual values.

use crate::browser_destination::{Destination, display_destination};
use crate::connector_capability_meta::{ConnectorCapability, validate_capability};
use crate::connector_scope_review::{Scope, review_scopes};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DataCategory {
    Profile,
    Contact,
    Calendar,
    File,
    Message,
    Task,
    Location,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disclosure<'a> {
    None,
    Categories(&'a [DataCategory]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionReview<'a> {
    pub connector_id: i64,
    pub capability_id: &'a str,
    pub scope: Scope<'a>,
    pub disclosure: Disclosure<'a>,
    pub target: Destination<'a>,
}

pub fn validate_action_review(
    expected_connector_id: i64,
    capability: &ConnectorCapability<'_>,
    allowed_scopes: &[Scope<'_>],
    review: ActionReview<'_>,
) -> Result<(), &'static str> {
    validate_capability(capability)?;
    if expected_connector_id <= 0
        || review.connector_id != expected_connector_id
        || review.capability_id != capability.stable_id
        || review.scope.access != capability.access
        || !capability.scopes.contains(&review.scope.id)
    {
        return Err("action does not match the connector capability");
    }
    review_scopes(&[], &[review.scope], allowed_scopes)?;
    display_destination(review.target)?;
    if let Disclosure::Categories(categories) = review.disclosure {
        if categories.is_empty()
            || categories.len() > 7
            || categories.iter().collect::<BTreeSet<_>>().len() != categories.len()
        {
            return Err("invalid or duplicate disclosure categories");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connector_capability_meta::CapabilityAccess::{Read, Write};
    const CAP: ConnectorCapability<'_> = ConnectorCapability {
        stable_id: "notes.read",
        display_name: "Read notes",
        access: Read,
        scopes: &["notes:view"],
        description: "Reads selected notes.",
    };
    const REVIEW: ActionReview<'_> = ActionReview {
        connector_id: 2,
        capability_id: "notes.read",
        scope: Scope {
            id: "notes:view",
            access: Read,
        },
        disclosure: Disclosure::Categories(&[DataCategory::File]),
        target: Destination {
            hostname: "notes.example.org",
            port: 443,
            path: "/records",
        },
    };

    #[test]
    fn requires_exact_capability_and_read_write_class() {
        let scope = REVIEW.scope;
        assert_eq!(validate_action_review(2, &CAP, &[scope], REVIEW), Ok(()));
        assert!(validate_action_review(3, &CAP, &[scope], REVIEW).is_err());
        assert!(validate_action_review(2, &CAP, &[], REVIEW).is_err());
        let altered = Scope {
            access: Write,
            ..scope
        };
        assert!(
            validate_action_review(
                2,
                &CAP,
                &[altered],
                ActionReview {
                    scope: altered,
                    ..REVIEW
                }
            )
            .is_err()
        );
        assert!(
            validate_action_review(
                2,
                &CAP,
                &[scope],
                ActionReview {
                    capability_id: "other",
                    ..REVIEW
                }
            )
            .is_err()
        );
    }

    #[test]
    fn requires_explicit_valid_disclosure_and_destination() {
        let bad = ActionReview {
            disclosure: Disclosure::Categories(&[DataCategory::File; 2]),
            ..REVIEW
        };
        assert!(validate_action_review(2, &CAP, &[REVIEW.scope], bad).is_err());
        let target = Destination {
            path: "/bad?query",
            ..REVIEW.target
        };
        assert!(
            validate_action_review(2, &CAP, &[REVIEW.scope], ActionReview { target, ..REVIEW })
                .is_err()
        );
    }
}
