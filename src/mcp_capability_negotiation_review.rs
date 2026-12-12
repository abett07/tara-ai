//! Classify an observed initialization. Advertisement never grants a tool call.
use crate::mcp_schema_revision::ServerKey;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    pub server: ServerKey,
    pub initialize_request_id: u64,
    pub protocol: &'a str,
    pub wants_tools: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Initialization<'a> {
    pub server: ServerKey,
    pub initialize_request_id: u64,
    pub session_generation: u64,
    pub protocol: &'a str,
    pub advertised: &'a [&'a str],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Negotiation<'a> {
    pub protocol: &'a str,
    pub session_generation: u64,
    pub requested_tools_advertised: bool,
    pub unsupported_or_unrequested: Vec<&'a str>,
}

/// `supported_protocols` is supplied by the installed adapter. No fallback
/// version or additional protocol flow is inferred here.
pub fn review_negotiation<'a>(
    requested: Request<'_>,
    observed: Initialization<'a>,
    supported_protocols: &[&str],
) -> Result<Negotiation<'a>, &'static str> {
    let valid_version = |s: &str| {
        s.len() == 10
            && s.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 4 | 7) {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
    };
    if !requested.server.is_valid()
        || requested.server != observed.server
        || requested.initialize_request_id == 0
        || requested.initialize_request_id != observed.initialize_request_id
        || observed.session_generation == 0
        || !valid_version(requested.protocol)
        || requested.protocol != observed.protocol
        || supported_protocols.len() > 8
        || !supported_protocols.contains(&observed.protocol)
        || observed.advertised.len() > 32
    {
        return Err("invalid or incompatible initialization observation");
    }
    let mut unique = BTreeSet::new();
    let mut unsupported_or_unrequested = Vec::new();
    let mut requested_tools_advertised = false;
    for &name in observed.advertised {
        if !(1..=64).contains(&name.len())
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || !unique.insert(name)
        {
            return Err("malformed or repeated advertised capability");
        }
        if name == "tools" && requested.wants_tools {
            requested_tools_advertised = true;
        } else {
            unsupported_or_unrequested.push(name);
        }
    }
    Ok(Negotiation {
        protocol: observed.protocol,
        session_generation: observed.session_generation,
        requested_tools_advertised,
        unsupported_or_unrequested,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const VERSION: &str = "2025-11-25";
    const REQUEST: Request<'_> = Request {
        server: ServerKey {
            owner_agent: 0,
            server_id: 1,
            config_revision: 1,
        },
        initialize_request_id: 5,
        protocol: VERSION,
        wants_tools: true,
    };
    const OBS: Initialization<'_> = Initialization {
        server: REQUEST.server,
        initialize_request_id: 5,
        session_generation: 1,
        protocol: VERSION,
        advertised: &["tools", "sampling", "elicitation", "resources"],
    };
    #[test]
    fn reports_tools_separately_from_unapproved_flows() {
        let n = review_negotiation(REQUEST, OBS, &[VERSION]).unwrap();
        assert!(n.requested_tools_advertised);
        assert_eq!(
            n.unsupported_or_unrequested,
            ["sampling", "elicitation", "resources"]
        );
        assert!(
            !review_negotiation(
                REQUEST,
                Initialization {
                    advertised: &[],
                    ..OBS
                },
                &[VERSION]
            )
            .unwrap()
            .requested_tools_advertised
        );
    }
    #[test]
    fn rejects_changed_version_session_and_duplicate_caps() {
        for o in [
            Initialization {
                protocol: "2025-06-18",
                ..OBS
            },
            Initialization {
                session_generation: 0,
                ..OBS
            },
            Initialization {
                advertised: &["tools", "tools"],
                ..OBS
            },
        ] {
            assert!(review_negotiation(REQUEST, o, &[VERSION]).is_err());
        }
        assert!(review_negotiation(REQUEST, OBS, &["2025-06-18"]).is_err());
    }
}
