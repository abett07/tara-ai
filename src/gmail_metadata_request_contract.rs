//! Check the fixed first-page Gmail headers plan; no transport or token access.

use crate::connector_capability_meta::CapabilityAccess;
use crate::connector_response_provenance::ResponseIdentity;
use crate::connector_scope_review::{Scope, review_scopes};
use crate::gmail_read_projection::{Message, ReadEvidence, validate_gmail_projection};
use std::collections::BTreeSet;

pub const GRANT: Scope<'_> = Scope {
    id: "https://www.googleapis.com/auth/gmail.metadata",
    access: CapabilityAccess::Read,
};
pub const LIST: &[(&str, &str)] = &[
    ("labelIds", "INBOX"),
    ("maxResults", "5"),
    ("includeSpamTrash", "false"),
    ("fields", "messages(id),nextPageToken"),
];
pub const ITEM: &[(&str, &str)] = &[
    ("format", "metadata"),
    ("metadataHeaders", "From"),
    ("metadataHeaders", "Subject"),
    (
        "fields",
        "id,labelIds,internalDate,payload(headers(name,value))",
    ),
];

#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub method: &'a str,
    pub message_id: Option<&'a str>,
    pub parameters: &'a [(&'a str, &'a str)],
}

fn exact(r: Request<'_>, expected: &[(&str, &str)]) -> bool {
    r.method == "GET"
        && r.parameters.len() == expected.len()
        && expected.iter().all(|pair| r.parameters.contains(pair))
}

/// IDs come from the bounded first response, not search or pagination.
/// Use the existing response/projection validator separately on returned data.
pub fn validate_inbox_plan(
    grants: &[Scope<'_>],
    list: Request<'_>,
    first_page_ids: &[&str],
    reads: &[Request<'_>],
) -> Result<(), &'static str> {
    let scopes = review_scopes(grants, &[GRANT], &[GRANT])?;
    if !scopes.added.is_empty()
        || !scopes.removed.is_empty()
        || list.message_id.is_some()
        || !exact(list, LIST)
        || first_page_ids.len() > 5
        || reads.len() != first_page_ids.len()
    {
        return Err("unapproved Gmail scope or inbox plan");
    }
    let mut unique = BTreeSet::new();
    for (&id, &read) in first_page_ids.iter().zip(reads) {
        if !(1..=128).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || !unique.insert(id)
            || read.message_id != Some(id)
            || !exact(read, ITEM)
        {
            return Err("invalid ID or non-metadata request");
        }
    }
    Ok(())
}

/// The inbox contract is stricter than a general read projection: no snippets.
pub fn validate_header_receipt<'a>(
    expected: ResponseIdentity<'_>,
    requested_at: i64,
    now: i64,
    digest: &str,
    row: Message<'a>,
    receipt: ReadEvidence<'_>,
) -> Result<Message<'a>, &'static str> {
    if row.snippet.is_some() {
        return Err("inbox header receipt contains a snippet");
    }
    validate_gmail_projection(expected, requested_at, now, digest, row, receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    const L: Request<'_> = Request {
        method: "GET",
        message_id: None,
        parameters: LIST,
    };
    const R: Request<'_> = Request {
        method: "GET",
        message_id: Some("msg1"),
        parameters: ITEM,
    };
    #[test]
    fn accepts_only_reviewed_inbox_and_exact_first_page_ids() {
        assert_eq!(validate_inbox_plan(&[GRANT], L, &["msg1"], &[R]), Ok(()));
        assert!(validate_inbox_plan(&[GRANT], L, &["different"], &[R]).is_err());
        assert!(validate_inbox_plan(&[GRANT], L, &["msg1"; 6], &[R; 6]).is_err());
    }
    #[test]
    fn rejects_search_next_page_write_body_attachment_and_excess_scope() {
        for pair in [
            ("q", "keyword"),
            ("pageToken", "second"),
            ("fields", "payload(body,parts)"),
        ] {
            let mut params = LIST.to_vec();
            params[3] = pair;
            let l = Request {
                parameters: &params,
                ..L
            };
            assert!(validate_inbox_plan(&[GRANT], l, &[], &[]).is_err());
        }
        let post = Request {
            method: "POST",
            ..R
        };
        assert!(validate_inbox_plan(&[GRANT], L, &["msg1"], &[post]).is_err());
        let broader = Scope {
            id: "gmail.readonly",
            ..GRANT
        };
        assert!(validate_inbox_plan(&[GRANT, broader], L, &["msg1"], &[R]).is_err());
    }
    #[test]
    fn reuses_read_provenance_without_allowing_snippets() {
        use crate::connector_response_provenance::{Observed, ResponseReceipt};
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let id = ResponseIdentity {
            provider: "gmail",
            operation: "read",
            account_id: "mock",
            request_id: "r1",
        };
        let row = Message {
            id: "msg1",
            sender: None,
            subject: None,
            snippet: None,
            received_at: None,
            unread: None,
        };
        let receipt = ReadEvidence {
            response: ResponseReceipt {
                identity: id,
                recorded_at: 2,
                observed: Observed::VerifiedSuccess("fixture"),
            },
            message_id: "msg1",
            projection_sha256: digest,
        };
        assert!(validate_header_receipt(id, 1, 3, digest, row, receipt).is_ok());
        let bad = Message {
            snippet: Some("unreviewed body"),
            ..row
        };
        assert!(validate_header_receipt(id, 1, 3, digest, bad, receipt).is_err());
    }
}
