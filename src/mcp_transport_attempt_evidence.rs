//! Reconcile trusted counters for one call. No transport or retry policy is implemented here.
use crate::mcp_response_envelope::{Envelope, ResponseKey, ResultState, response_envelope};
use crate::mcp_wire_projection_diff::{FieldEvidence, ProjectionKey, projection_diff};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallPin<'a> {
    pub projection: ProjectionKey<'a>,
    pub request: ResponseKey,
    pub session_generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation<'a> {
    pub call: CallPin<'a>,
    pub attempts: u8,
    pub reinitializations: u8,
    pub redirects: u8,
    pub retries: u8,
    pub response: Option<Envelope>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    NoAttemptObserved,
    OutcomeUnknown,
    ApplicationError,
    VerifiedResult,
}

pub fn validate_transport_attempt(
    reviewed: CallPin<'_>,
    observed: Observation<'_>,
) -> Result<Outcome, &'static str> {
    projection_diff(
        reviewed.projection,
        observed.call.projection,
        FieldEvidence::Unchecked,
    )?;
    if reviewed != observed.call
        || reviewed.request.server != reviewed.projection.tool.server
        || reviewed.request.request_id == 0
        || reviewed.session_generation == 0
        || observed.attempts > 1
        || observed.reinitializations != 0
        || observed.redirects != 0
        || observed.retries != 0
    {
        return Err("unreviewed call, session change or extra transport action");
    }
    match (observed.attempts, observed.response) {
        (0, None) => Ok(Outcome::NoAttemptObserved),
        (1, None) => Ok(Outcome::OutcomeUnknown),
        (1, Some(envelope)) => Ok(match response_envelope(reviewed.request, envelope)? {
            ResultState::TransportUnknown => Outcome::OutcomeUnknown,
            ResultState::ApplicationError(_) => Outcome::ApplicationError,
            ResultState::VerifiedResult(_) => Outcome::VerifiedResult,
        }),
        _ => Err("response without a recorded attempt"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_response_envelope::MessageEvidence;
    use crate::mcp_schema_revision::{ServerKey, ToolRevision};

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SERVER: ServerKey = ServerKey {
        owner_agent: 0,
        server_id: 1,
        config_revision: 2,
    };
    const PIN: CallPin<'_> = CallPin {
        projection: ProjectionKey {
            tool: ToolRevision {
                server: SERVER,
                exact_name: "inspect",
                input_schema_sha256: HASH,
            },
            sdk_revision_id: 1,
            raw_definition_sha256: HASH,
            typed_projection_sha256: HASH,
        },
        request: ResponseKey {
            server: SERVER,
            request_id: 3,
        },
        session_generation: 4,
    };
    const OBS: Observation<'_> = Observation {
        call: PIN,
        attempts: 1,
        reinitializations: 0,
        redirects: 0,
        retries: 0,
        response: None,
    };

    #[test]
    fn one_attempt_needs_valid_result_evidence() {
        assert_eq!(
            validate_transport_attempt(PIN, OBS),
            Ok(Outcome::OutcomeUnknown)
        );
        let envelope = Envelope {
            key: PIN.request,
            state: ResultState::VerifiedResult(MessageEvidence {
                evidence_id: 1,
                bytes: 12,
                content_items: 1,
            }),
        };
        assert_eq!(
            validate_transport_attempt(
                PIN,
                Observation {
                    response: Some(envelope),
                    ..OBS
                }
            ),
            Ok(Outcome::VerifiedResult)
        );
        let wrong = Envelope {
            key: ResponseKey {
                request_id: 4,
                ..PIN.request
            },
            ..envelope
        };
        assert!(
            validate_transport_attempt(
                PIN,
                Observation {
                    response: Some(wrong),
                    ..OBS
                }
            )
            .is_err()
        );
        assert!(
            validate_transport_attempt(
                PIN,
                Observation {
                    response: Some(envelope),
                    attempts: 0,
                    ..OBS
                }
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_extra_actions_or_changed_raw_binding() {
        let altered = CallPin {
            projection: ProjectionKey {
                raw_definition_sha256: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                ..PIN.projection
            },
            ..PIN
        };
        for obs in [
            Observation { attempts: 2, ..OBS },
            Observation { retries: 1, ..OBS },
            Observation {
                redirects: 1,
                ..OBS
            },
            Observation {
                reinitializations: 1,
                ..OBS
            },
            Observation {
                call: CallPin {
                    session_generation: 5,
                    ..PIN
                },
                ..OBS
            },
            Observation {
                call: altered,
                ..OBS
            },
        ] {
            assert!(validate_transport_attempt(PIN, obs).is_err());
        }
    }
}
