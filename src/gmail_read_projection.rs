//! Validate read-only Gmail display metadata against its exact source receipt.

use crate::browser_observation_revision::is_sha256;
use crate::connector_response_provenance::{
    ResponseIdentity, ResponseReceipt, ResponseStatus, response_status,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Message<'a> {
    pub id: &'a str,
    pub sender: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub snippet: Option<&'a str>,
    pub received_at: Option<i64>,
    pub unread: Option<bool>,
}
#[derive(Clone, Copy)]
pub struct ReadEvidence<'a> {
    pub response: ResponseReceipt<'a>,
    pub message_id: &'a str,
    pub projection_sha256: &'a str,
}

/// The adapter computes the projection digest over all fields, including null
/// values and the exact ID, using a versioned canonical encoding.
pub fn validate_gmail_projection<'a>(
    expected: ResponseIdentity<'_>,
    requested_at: i64,
    now: i64,
    projection_sha256: &str,
    message: Message<'a>,
    evidence: ReadEvidence<'_>,
) -> Result<Message<'a>, &'static str> {
    if expected.provider != "gmail"
        || expected.operation != "read"
        || response_status(expected, requested_at, now, Some(evidence.response))?
            != ResponseStatus::VerifiedSuccess
        || !(1..=128).contains(&message.id.len())
        || !message
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || message.id != evidence.message_id
        || !is_sha256(projection_sha256)
        || projection_sha256 != evidence.projection_sha256
    {
        return Err("Gmail read lacks exact verified source evidence");
    }
    let text =
        |s: Option<&str>, max| s.is_none_or(|s| s.len() <= max && !s.chars().any(char::is_control));
    if !text(message.sender, 320)
        || message.sender.is_some_and(|x| x.trim().is_empty())
        || !text(message.subject, 512)
        || !text(message.snippet, 1024)
        || message
            .received_at
            .is_some_and(|t| !(0..=now.min(253_402_300_799)).contains(&t))
    {
        return Err("invalid Gmail projection metadata");
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connector_response_provenance::Observed;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const ID: ResponseIdentity<'_> = ResponseIdentity {
        provider: "gmail",
        operation: "read",
        account_id: "synthetic",
        request_id: "read-1",
    };
    const E: ReadEvidence<'_> = ReadEvidence {
        response: ResponseReceipt {
            identity: ID,
            recorded_at: 2,
            observed: Observed::VerifiedSuccess("fixture-response"),
        },
        message_id: "abc",
        projection_sha256: SHA,
    };
    const M: Message<'_> = Message {
        id: "abc",
        sender: None,
        subject: Some("<literal>"),
        snippet: None,
        received_at: None,
        unread: None,
    };
    #[test]
    fn preserves_missing_metadata_and_exact_plain_text() {
        assert!(validate_gmail_projection(ID, 1, 3, SHA, M, E).ok() == Some(M));
        let bad = Message {
            sender: Some("bad\nsender"),
            ..M
        };
        assert!(validate_gmail_projection(ID, 1, 3, SHA, bad, E).is_err());
    }
    #[test]
    fn rejects_changed_message_digest_or_unknown_receipt() {
        let unknown = ResponseReceipt {
            observed: Observed::Unknown,
            ..E.response
        };
        for evidence in [
            ReadEvidence {
                response: unknown,
                ..E
            },
            ReadEvidence {
                message_id: "different",
                ..E
            },
            ReadEvidence {
                projection_sha256: "",
                ..E
            },
        ] {
            assert!(validate_gmail_projection(ID, 1, 3, SHA, M, evidence).is_err());
        }
    }
}
