//! Local connector grant snapshots. Recheck the exact snapshot in the authorized
//! Store transaction. Revoking this record does not contact an external service.

use crate::connector_scope_review::{Scope, review_scopes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantState {
    Active,
    Revoked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectorGrant<'a> {
    pub id: i64,
    pub connector_id: i64,
    pub owner_agent: i64,
    pub revision: i64,
    pub state: GrantState,
    pub scopes: &'a [Scope<'a>],
}

pub fn validate_grant(grant: ConnectorGrant<'_>) -> Result<(), &'static str> {
    if grant.id <= 0
        || grant.connector_id <= 0
        || grant.owner_agent < 0
        || grant.revision <= 0
        || grant.scopes.is_empty()
    {
        return Err("invalid connector grant identity or empty scopes");
    }
    // Validate recorded scopes as a removal; retired scopes remain revocable.
    review_scopes(grant.scopes, &[], &[]).map(|_| ())
}

pub fn revoke_grant<'a>(
    current: ConnectorGrant<'a>,
    expected: ConnectorGrant<'_>,
) -> Result<ConnectorGrant<'a>, &'static str> {
    validate_grant(current)?;
    if current != expected || current.state != GrantState::Active {
        return Err("stale or already revoked grant");
    }
    let revision = current
        .revision
        .checked_add(1)
        .ok_or("grant revision overflow")?;
    Ok(ConnectorGrant {
        revision,
        state: GrantState::Revoked,
        ..current
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connector_capability_meta::CapabilityAccess;
    const SCOPE: Scope<'_> = Scope {
        id: "events.read",
        access: CapabilityAccess::Read,
    };
    const GRANT: ConnectorGrant<'_> = ConnectorGrant {
        id: 1,
        connector_id: 2,
        owner_agent: 0,
        revision: 1,
        state: GrantState::Active,
        scopes: &[SCOPE],
    };

    #[test]
    fn requires_exact_review_preserves_history_and_never_reopens() {
        let revoked = revoke_grant(GRANT, GRANT).unwrap();
        assert_eq!(
            revoked,
            ConnectorGrant {
                revision: 2,
                state: GrantState::Revoked,
                ..GRANT
            }
        );
        assert!(revoke_grant(revoked, revoked).is_err());
        assert!(
            revoke_grant(
                GRANT,
                ConnectorGrant {
                    owner_agent: 1,
                    ..GRANT
                }
            )
            .is_err()
        );
        assert!(
            revoke_grant(
                GRANT,
                ConnectorGrant {
                    revision: 2,
                    ..GRANT
                }
            )
            .is_err()
        );
        assert!(
            revoke_grant(
                GRANT,
                ConnectorGrant {
                    scopes: &[],
                    ..GRANT
                }
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_duplicate_invalid_or_overflowing_records() {
        assert!(validate_grant(ConnectorGrant { id: 0, ..GRANT }).is_err());
        assert!(
            validate_grant(ConnectorGrant {
                scopes: &[SCOPE, SCOPE],
                ..GRANT
            })
            .is_err()
        );
        assert!(
            validate_grant(ConnectorGrant {
                scopes: &[Scope {
                    id: "bad\n",
                    ..SCOPE
                }],
                ..GRANT
            })
            .is_err()
        );
        let max = ConnectorGrant {
            revision: i64::MAX,
            ..GRANT
        };
        assert!(revoke_grant(max, max).is_err());
    }
}
