//! Project connection status from an exact configuration revision and external
//! observation supplied by the caller. No token inspection, network or grants.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectorIdentity {
    pub id: i64,
    pub revision: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    Verified { valid_until: i64 },
    Revoked,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionEvidence {
    pub identity: ConnectorIdentity,
    pub observed_at: i64,
    pub observation: Observation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    Unconfigured,
    ConfiguredUnverified,
    Verified,
    Expired,
    Revoked,
    Unknown,
}

pub fn connection_status(
    identity: ConnectorIdentity,
    configured: bool,
    now: i64,
    evidence: Option<ConnectionEvidence>,
) -> Result<ConnectionStatus, &'static str> {
    use ConnectionStatus::*;
    if identity.id <= 0 || identity.revision <= 0 || now < 0 {
        return Err("invalid connector identity or time");
    }
    let Some(e) = evidence else {
        return Ok(if configured {
            ConfiguredUnverified
        } else {
            Unconfigured
        });
    };
    if e.identity != identity || !(0..=now).contains(&e.observed_at) {
        return Err("stale connector evidence or invalid timestamp");
    }
    Ok(match e.observation {
        Observation::Revoked => Revoked,
        Observation::Unknown if configured => Unknown,
        Observation::Verified { valid_until } if configured && valid_until > e.observed_at => {
            if now < valid_until { Verified } else { Expired }
        }
        _ => return Err("inconsistent connection evidence"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: ConnectorIdentity = ConnectorIdentity { id: 3, revision: 2 };
    const E: ConnectionEvidence = ConnectionEvidence {
        identity: ID,
        observed_at: 10,
        observation: Observation::Verified { valid_until: 20 },
    };
    #[test]
    fn separates_configuration_from_verified_and_keeps_terminal_states() {
        use ConnectionStatus::*;
        assert_eq!(connection_status(ID, false, 15, None), Ok(Unconfigured));
        assert_eq!(
            connection_status(ID, true, 15, None),
            Ok(ConfiguredUnverified)
        );
        assert_eq!(connection_status(ID, true, 19, Some(E)), Ok(Verified));
        assert_eq!(connection_status(ID, true, 20, Some(E)), Ok(Expired));
        assert_eq!(
            connection_status(
                ID,
                false,
                20,
                Some(ConnectionEvidence {
                    observation: Observation::Revoked,
                    ..E
                })
            ),
            Ok(Revoked)
        );
        assert_eq!(
            connection_status(
                ID,
                true,
                20,
                Some(ConnectionEvidence {
                    observation: Observation::Unknown,
                    ..E
                })
            ),
            Ok(Unknown)
        );
    }
    #[test]
    fn rejects_stale_future_and_invalid_observations() {
        assert!(
            connection_status(ConnectorIdentity { revision: 3, ..ID }, true, 15, Some(E)).is_err()
        );
        assert!(connection_status(ID, true, 9, Some(E)).is_err());
        assert!(connection_status(ID, false, 15, Some(E)).is_err());
        assert!(
            connection_status(
                ID,
                true,
                15,
                Some(ConnectionEvidence {
                    observation: Observation::Verified { valid_until: 10 },
                    ..E
                })
            )
            .is_err()
        );
    }
}
