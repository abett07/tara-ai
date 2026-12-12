//! Typed MCP receipt metadata after protocol decoding, never a wire parser.

use crate::mcp_schema_revision::ServerKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponseKey {
    pub server: ServerKey,
    pub request_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageEvidence {
    pub evidence_id: i64,
    pub bytes: usize,
    pub content_items: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultState {
    TransportUnknown,
    ApplicationError(MessageEvidence),
    VerifiedResult(MessageEvidence),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub key: ResponseKey,
    pub state: ResultState,
}

/// Supply typed evidence only after existing decoding and result validation.
/// Even an application error does not prove the absence of side effects.
pub fn response_envelope(
    expected: ResponseKey,
    envelope: Envelope,
) -> Result<ResultState, &'static str> {
    if !expected.server.is_valid() || expected.request_id == 0 || expected != envelope.key {
        return Err("invalid or unexpected MCP response scope");
    }
    match envelope.state {
        ResultState::ApplicationError(m) | ResultState::VerifiedResult(m) => {
            if m.evidence_id <= 0
                || !(1..=2 * 1024 * 1024).contains(&m.bytes)
                || m.content_items > 256
            {
                return Err("missing or excessive MCP response evidence");
            }
        }
        ResultState::TransportUnknown => {}
    }
    Ok(envelope.state)
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: ResponseKey = ResponseKey {
        server: ServerKey {
            owner_agent: 0,
            server_id: 1,
            config_revision: 2,
        },
        request_id: 5,
    };
    const M: MessageEvidence = MessageEvidence {
        evidence_id: 9,
        bytes: 57,
        content_items: 0,
    };
    #[test]
    fn keeps_unknown_application_error_and_result_distinct() {
        for state in [
            ResultState::TransportUnknown,
            ResultState::ApplicationError(M),
            ResultState::VerifiedResult(M),
        ] {
            assert_eq!(
                response_envelope(KEY, Envelope { key: KEY, state }),
                Ok(state)
            );
        }
    }
    #[test]
    fn rejects_wrong_request_and_out_of_bound_metadata() {
        let state = ResultState::ApplicationError(MessageEvidence {
            content_items: 257,
            ..M
        });
        assert!(response_envelope(KEY, Envelope { key: KEY, state }).is_err());
        let key = ResponseKey {
            request_id: 6,
            ..KEY
        };
        assert!(
            response_envelope(
                KEY,
                Envelope {
                    key,
                    state: ResultState::TransportUnknown
                }
            )
            .is_err()
        );
    }
}
