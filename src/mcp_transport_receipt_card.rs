//! Read-only projection of typed MCP tool-call transport observations.
use crate::mcp_response_envelope::{Envelope, ResponseKey, ResultState, response_envelope};
use crate::mcp_wire_projection_diff::{FieldEvidence, ProjectionKey, projection_diff};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    NotObserved,
    Stateless,
    // Local generation, never the remote session token.
    Generation(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<'a> {
    pub tool: ProjectionKey<'a>,
    pub request: ResponseKey,
    pub attempts: Option<u8>,
    pub session: Session,
    pub transport_response_observed: bool,
    pub envelope: Option<Envelope>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Unknown,
    ApplicationError,
    VerifiedToolResult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransportCard<'a> {
    pub tool: ProjectionKey<'a>,
    pub request_id: u64,
    pub attempts: Option<u8>,
    pub session: Session,
    pub transport_response_observed: bool,
    pub outcome: Outcome,
}

pub fn transport_card<'a>(
    owner: i64,
    reviewed: ProjectionKey<'a>,
    expected: ResponseKey,
    observed: Observation<'_>,
) -> Result<TransportCard<'a>, &'static str> {
    projection_diff(reviewed, observed.tool, FieldEvidence::Unchecked)?;
    if reviewed.tool.server.owner_agent != owner
        || expected.server != reviewed.tool.server
        || expected != observed.request
        || expected.request_id == 0
        || observed
            .attempts
            .is_some_and(|n| n > 16 || (n == 0 && observed.transport_response_observed))
        || observed.session == Session::Generation(0)
    {
        return Err("invalid transport observation scope");
    }
    let outcome = match observed
        .envelope
        .map(|e| response_envelope(expected, e))
        .transpose()?
    {
        None | Some(ResultState::TransportUnknown) => Outcome::Unknown,
        Some(ResultState::ApplicationError(_)) if observed.transport_response_observed => {
            Outcome::ApplicationError
        }
        Some(ResultState::VerifiedResult(_)) if observed.transport_response_observed => {
            Outcome::VerifiedToolResult
        }
        _ => return Err("tool result lacks transport observation"),
    };
    Ok(TransportCard {
        tool: reviewed,
        request_id: expected.request_id,
        attempts: observed.attempts,
        session: observed.session,
        transport_response_observed: observed.transport_response_observed,
        outcome,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_response_envelope::MessageEvidence;
    use crate::mcp_schema_revision::{ServerKey, ToolRevision};
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const SERVER: ServerKey = ServerKey {
        owner_agent: 0,
        server_id: 2,
        config_revision: 1,
    };
    const KEY: ResponseKey = ResponseKey {
        server: SERVER,
        request_id: 5,
    };
    const TOOL: ProjectionKey<'_> = ProjectionKey {
        tool: ToolRevision {
            server: SERVER,
            exact_name: "lookup",
            input_schema_sha256: SHA,
        },
        sdk_revision_id: 1,
        raw_definition_sha256: SHA,
        typed_projection_sha256: SHA,
    };
    const OBSERVED: Observation<'_> = Observation {
        tool: TOOL,
        request: KEY,
        attempts: None,
        session: Session::Stateless,
        transport_response_observed: true,
        envelope: None,
    };
    #[test]
    fn observed_transport_is_not_a_verified_tool_result() {
        let card = transport_card(0, TOOL, KEY, OBSERVED).unwrap();
        assert_eq!(card.outcome, Outcome::Unknown);
        assert_eq!(card.attempts, None);
        let proof = ResultState::VerifiedResult(MessageEvidence {
            evidence_id: 7,
            bytes: 50,
            content_items: 1,
        });
        let recorded = Observation {
            envelope: Some(Envelope {
                key: KEY,
                state: proof,
            }),
            ..OBSERVED
        };
        assert_eq!(
            transport_card(0, TOOL, KEY, recorded).unwrap().outcome,
            Outcome::VerifiedToolResult
        );
    }
    #[test]
    fn rejects_wrong_scope_and_contradictory_attempt_data() {
        assert!(transport_card(9, TOOL, KEY, OBSERVED).is_err());
        assert!(
            transport_card(
                0,
                TOOL,
                KEY,
                Observation {
                    attempts: Some(0),
                    ..OBSERVED
                }
            )
            .is_err()
        );
        let shifted = ResponseKey {
            request_id: 6,
            ..KEY
        };
        assert!(
            transport_card(
                0,
                TOOL,
                KEY,
                Observation {
                    request: shifted,
                    ..OBSERVED
                }
            )
            .is_err()
        );
    }
}
