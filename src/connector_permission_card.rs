//! Display stored scope records separately from verified connection status.

use crate::connector_connection_status::{
    ConnectionEvidence, ConnectionStatus, ConnectorIdentity, connection_status,
};
use crate::connector_scope_review::{Scope, review_scopes};

#[derive(Debug, PartialEq, Eq)]
pub struct PermissionCard<'a> {
    pub status: ConnectionStatus,
    pub requested: Vec<Scope<'a>>,
    /// Recorded grants, not an authorization decision.
    pub recorded_grants: Vec<Scope<'a>>,
    pub missing_from_record: Vec<Scope<'a>>,
}

pub fn permission_card<'a>(
    identity: ConnectorIdentity,
    configured: bool,
    now: i64,
    evidence: Option<ConnectionEvidence>,
    requested: &[Scope<'a>],
    granted: &[Scope<'a>],
    catalog: &[Scope<'a>],
) -> Result<PermissionCard<'a>, &'static str> {
    let status = connection_status(identity, configured, now, evidence)?;
    let delta = review_scopes(granted, requested, catalog)?;
    let mut requested = requested.to_vec();
    let mut recorded_grants = granted.to_vec();
    requested.sort_unstable_by_key(|s| s.id);
    recorded_grants.sort_unstable_by_key(|s| s.id);
    Ok(PermissionCard {
        status,
        requested,
        recorded_grants,
        missing_from_record: delta.added,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connector_capability_meta::CapabilityAccess;
    use crate::connector_connection_status::Observation;
    const ID: ConnectorIdentity = ConnectorIdentity { id: 3, revision: 1 };
    const READ: Scope<'_> = Scope {
        id: "mail.read",
        access: CapabilityAccess::Read,
    };
    const WRITE: Scope<'_> = Scope {
        id: "mail.draft",
        access: CapabilityAccess::Write,
    };
    #[test]
    fn shows_missing_scope_without_inferring_a_live_connection() {
        let card =
            permission_card(ID, true, 2, None, &[READ, WRITE], &[READ], &[READ, WRITE]).unwrap();
        assert_eq!(card.status, ConnectionStatus::ConfiguredUnverified);
        assert_eq!(card.recorded_grants, vec![READ]);
        assert_eq!(card.missing_from_record, vec![WRITE]);
    }
    #[test]
    fn keeps_expiry_and_rejects_wrong_revision_or_unknown_scope() {
        let proof = ConnectionEvidence {
            identity: ID,
            observed_at: 1,
            observation: Observation::Verified { valid_until: 2 },
        };
        let card = permission_card(ID, true, 2, Some(proof), &[READ], &[READ], &[READ]).unwrap();
        assert_eq!(card.status, ConnectionStatus::Expired);
        assert!(
            permission_card(
                ConnectorIdentity { revision: 2, ..ID },
                true,
                2,
                Some(proof),
                &[READ],
                &[],
                &[READ]
            )
            .is_err()
        );
        assert!(permission_card(ID, true, 2, None, &[WRITE], &[], &[READ]).is_err());
    }
}
