//! Check claim-time Gmail metadata review expiry and pause/grant revisions.
use crate::browser_observation_revision::is_sha256;
use crate::connector_scope_review::Scope;
use crate::gmail_metadata_request_contract::{Request, validate_inbox_plan};
use crate::profile_pause_generation_fence::Pause;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub owner: i64,
    pub id: i64,
    pub revision: i64,
    pub active: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review<'a> {
    pub grant: Grant,
    pub review_id: i64,
    pub issued_at: i64,
    pub expires_at: i64,
    pub pause_revision: i64,
    pub plan_sha256: &'a str,
    pub approved: bool,
    pub consumed: bool,
}

/// Run beside the actual transactional one-time claim; this does not create it.
pub fn validate_metadata_review(
    now: i64,
    pause: Pause,
    current: Grant,
    plan_sha256: &str,
    approved: Review<'_>,
    scopes: &[Scope<'_>],
    list: Request<'_>,
) -> Result<(), &'static str> {
    if current.owner < 0
        || current.id <= 0
        || current.revision <= 0
        || !current.active
        || current != approved.grant
        || approved.review_id <= 0
        || approved.issued_at < 0
        || now < approved.issued_at
        || now >= approved.expires_at
        || !approved.approved
        || approved.consumed
        || pause.revision < 0
        || pause.paused
        || pause.revision != approved.pause_revision
        || !is_sha256(plan_sha256)
        || plan_sha256 != approved.plan_sha256
    {
        return Err("invalid, expired, consumed or stale Gmail review");
    }
    validate_inbox_plan(scopes, list, &[], &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connector_capability_meta::CapabilityAccess;
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const G: Grant = Grant {
        owner: 0,
        id: 1,
        revision: 2,
        active: true,
    };
    const P: Pause = Pause {
        revision: 5,
        paused: false,
    };
    const R: Review<'_> = Review {
        grant: G,
        review_id: 3,
        issued_at: 1,
        expires_at: 10,
        pause_revision: 5,
        plan_sha256: SHA,
        approved: true,
        consumed: false,
    };
    const L: Request<'_> = Request {
        method: "GET",
        message_id: None,
        parameters: &[
            ("labelIds", "INBOX"),
            ("maxResults", "5"),
            ("includeSpamTrash", "false"),
            ("fields", "messages(id),nextPageToken"),
        ],
    };
    const S: &[Scope<'_>] = &[Scope {
        id: "https://www.googleapis.com/auth/gmail.metadata",
        access: CapabilityAccess::Read,
    }];
    #[test]
    fn exact_expiry_and_pause_resume_fence() {
        assert_eq!(validate_metadata_review(9, P, G, SHA, R, S, L), Ok(()));
        assert!(validate_metadata_review(10, P, G, SHA, R, S, L).is_err());
        assert!(validate_metadata_review(9, Pause { revision: 7, ..P }, G, SHA, R, S, L).is_err());
    }
    #[test]
    fn rejects_stale_grant_altered_request_and_consumed_review() {
        assert!(validate_metadata_review(9, P, Grant { revision: 3, ..G }, SHA, R, S, L).is_err());
        assert!(
            validate_metadata_review(
                9,
                P,
                G,
                SHA,
                R,
                S,
                Request {
                    method: "POST",
                    ..L
                }
            )
            .is_err()
        );
        assert!(
            validate_metadata_review(
                9,
                P,
                G,
                SHA,
                Review {
                    consumed: true,
                    ..R
                },
                S,
                L
            )
            .is_err()
        );
    }
}
