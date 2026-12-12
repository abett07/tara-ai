//! Report bounded advertised capabilities without trusting or authorizing a server.
use crate::mcp_schema_revision::ServerKey;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<'a> {
    pub server: ServerKey,
    pub protocol: Option<&'a str>,
    /// None is unobserved, unlike a received empty capabilities record.
    pub advertised: Option<&'a [&'a str]>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolStatus {
    Missing,
    ObservedMatch,
    Unsupported,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolsStatus {
    MissingObservation,
    NotAdvertised,
    Advertised,
    AdvertisedWithUnsupportedProtocol,
}
#[derive(Debug, PartialEq, Eq)]
pub struct NegotiationCard<'a> {
    pub server: ServerKey,
    pub requested_protocol: &'a str,
    pub observed_protocol: Option<&'a str>,
    pub protocol_status: ProtocolStatus,
    pub tools: ToolsStatus,
    /// Advertised but not enabled by this client.
    pub unsupported_advertisements: Vec<&'a str>,
}

pub fn negotiation_card<'a>(
    selected: ServerKey,
    requested_protocol: &'a str,
    observed: Observation<'a>,
) -> Result<NegotiationCard<'a>, &'static str> {
    let identifier = |s: &str| {
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b))
    };
    if !selected.is_valid()
        || selected != observed.server
        || !identifier(requested_protocol)
        || observed.protocol.is_some_and(|p| !identifier(p))
    {
        return Err("invalid negotiation identity");
    }
    let protocol_status = match observed.protocol {
        None => ProtocolStatus::Missing,
        Some(p) if p == requested_protocol => ProtocolStatus::ObservedMatch,
        Some(_) => ProtocolStatus::Unsupported,
    };
    let mut capabilities = BTreeSet::new();
    if let Some(rows) = observed.advertised {
        if rows.len() > 32
            || rows
                .iter()
                .any(|&s| !identifier(s) || !capabilities.insert(s))
        {
            return Err("invalid or duplicate capability label");
        }
    }
    let tools = match (
        observed.advertised,
        capabilities.remove("tools"),
        protocol_status,
    ) {
        (None, _, _) => ToolsStatus::MissingObservation,
        (_, false, _) => ToolsStatus::NotAdvertised,
        (_, true, ProtocolStatus::ObservedMatch) => ToolsStatus::Advertised,
        (_, true, _) => ToolsStatus::AdvertisedWithUnsupportedProtocol,
    };
    Ok(NegotiationCard {
        server: selected,
        requested_protocol,
        observed_protocol: observed.protocol,
        protocol_status,
        tools,
        unsupported_advertisements: capabilities.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const SERVER: ServerKey = ServerKey {
        owner_agent: 0,
        server_id: 2,
        config_revision: 9,
    };
    const REQ: &str = "2025-11-25";
    #[test]
    fn shows_other_capabilities_as_unsupported_and_preserves_version_mismatch() {
        let obs = Observation {
            server: SERVER,
            protocol: Some("2025-03-26"),
            advertised: Some(&["sampling", "tools", "elicitation"]),
        };
        let card = negotiation_card(SERVER, REQ, obs).unwrap();
        assert_eq!(card.protocol_status, ProtocolStatus::Unsupported);
        assert_eq!(card.tools, ToolsStatus::AdvertisedWithUnsupportedProtocol);
        assert_eq!(card.unsupported_advertisements, ["elicitation", "sampling"]);
        assert_eq!(
            negotiation_card(
                SERVER,
                REQ,
                Observation {
                    protocol: Some(REQ),
                    ..obs
                }
            )
            .unwrap()
            .tools,
            ToolsStatus::Advertised
        );
    }
    #[test]
    fn differentiates_missing_and_empty_advertisements_and_rejects_duplicates() {
        let obs = Observation {
            server: SERVER,
            protocol: None,
            advertised: None,
        };
        assert_eq!(
            negotiation_card(SERVER, REQ, obs).unwrap().tools,
            ToolsStatus::MissingObservation
        );
        assert_eq!(
            negotiation_card(
                SERVER,
                REQ,
                Observation {
                    advertised: Some(&[]),
                    ..obs
                }
            )
            .unwrap()
            .tools,
            ToolsStatus::NotAdvertised
        );
        assert!(
            negotiation_card(
                SERVER,
                REQ,
                Observation {
                    advertised: Some(&["tools", "tools"]),
                    ..obs
                }
            )
            .is_err()
        );
    }
}
