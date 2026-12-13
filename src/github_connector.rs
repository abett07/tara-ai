//! SR-164: typed entry contract over existing reviewed boundaries, not a grant.
//!
//! Registration: included by github_public; no lib/registry/migration change.
//! State hook: repository_review -> existing `/github repo OWNER/REPO` proposal,
//! exact FetchWebsite review -> decide_run -> execute_parallel_run -> tools::invoke ->
//! finish_run -> github_public::summary. Preserve selected bot/chat, registered
//! operation restrictions, host restriction, preflight and pause fences.
//! Account hook: account_review -> propose_connector_read ->
//! approve_connector_read -> execute_connector_read with the independently
//! consented transient Session. The backend owns binding/revision, scope, pause,
//! single-use claim, expiry, receipt validation and local revocation. Never use
//! FetchWebsite/MCP as a fallback for an unsupported authenticated action.
//!
//! No transport is added here. Existing public text retrieval is 256 KiB/25 s,
//! public pinned IPv4 HTTPS, no redirects/proxy/auth; identity transport is fixed
//! GET /user, 64 KiB/15 s and no OAuth scopes. Projection is untrusted historical
//! data, never execution authority or proof of current connection. Unknown
//! outcomes require reconciliation, never automatic retry; local revocation
//! cannot recall an external effect or prove remote revocation.
//!
//! SR-164 remains P: ref/file/private repository/account mutations have neither
//! registered operations nor suitable consent/transport. Separately authorized
//! live acceptance must exercise exact native review, deny (zero requests),
//! approved bounded public retrieval, no-scope identity, changed grant/pause,
//! revoke/restart and interrupted unknown/no replay in a disposable workspace.
//! Lead must run locked offline all-target/focused/full gates first; independent
//! Muse per-ID verdict and real provider acceptance are separate gates.

use crate::{
    connector_backend::{self as backend, Grant, Review},
    runs::{Operation, Run},
};
use rusqlite::Connection;

/// Unsupported intents have explicit denials, not a generic URL or method slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    RepositoryMetadata,
    AccountIdentity,
    ReadRef,
    WriteRepository,
    WriteAccount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
    InvalidTarget,
    UnsupportedAction,
    UnsupportedRef,
    GrantUnavailable,
}

/// Exact inert metadata; none of these fields authorizes dispatch. Metadata is
/// repository-wide: absence of a ref is explicit and never means a pinned read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryReview {
    owner: String,
    repository: String,
    destination: String,
}
impl RepositoryReview {
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn repository(&self) -> &str {
        &self.repository
    }
    pub fn reference(&self) -> Option<&str> {
        None
    }
    pub fn action(&self) -> Action {
        Action::RepositoryMetadata
    }
    pub fn operation(&self) -> Operation {
        Operation::FetchWebsite
    }
    pub fn method(&self) -> &'static str {
        "GET"
    }
    pub fn destination(&self) -> &str {
        &self.destination
    }
    /// Shape/identity check only. Approval and ownership must come from Store;
    /// callers must never dispatch a manually constructed Run from this check.
    pub fn matches(&self, run: &Run) -> bool {
        run.operation == self.operation() && run.payload == self.destination
    }
}

pub fn repository_review(
    owner: &str,
    repository: &str,
    reference: Option<&str>,
    action: Action,
) -> Result<RepositoryReview, Denial> {
    if action != Action::RepositoryMetadata {
        return Err(Denial::UnsupportedAction);
    }
    if reference.is_some() {
        return Err(Denial::UnsupportedRef);
    }
    // Components must be exact: destination's chat convenience trimming must
    // not normalize the identity shown in an approval.
    if owner.len() > 39
        || repository.len() > 100
        || owner.trim() != owner
        || repository.trim() != repository
    {
        return Err(Denial::InvalidTarget);
    }
    let destination =
        super::destination(&format!("{owner}/{repository}")).ok_or(Denial::InvalidTarget)?;
    Ok(RepositoryReview {
        owner: owner.into(),
        repository: repository.into(),
        destination,
    })
}

/// Returns the backend's exact durable review, including its existing literal
/// disclosure; no parallel approval, token access or new permission model.
pub fn account_review(
    db: &Connection,
    owner: i64,
    grant: &Grant,
    action: Action,
) -> Result<Review, Denial> {
    if action != Action::AccountIdentity {
        return Err(Denial::UnsupportedAction);
    }
    let review = backend::preview(db, owner, grant).map_err(|_| Denial::GrantUnavailable)?;
    if review.capability != "github.public-profile.read"
        || review.method != "GET"
        || review.destination != "https://api.github.com/user"
    {
        return Err(Denial::GrantUnavailable);
    }
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, connector_oauth::Session, storage::Store};

    #[test]
    fn exact_repository_contract_has_no_ref_or_write_fallback() {
        let r =
            repository_review("Synthetic", "demo.rs", None, Action::RepositoryMetadata).unwrap();
        assert_eq!(r.owner(), "Synthetic");
        assert_eq!(r.repository(), "demo.rs");
        assert_eq!(r.reference(), None);
        assert_eq!(r.action(), Action::RepositoryMetadata);
        assert_eq!(r.method(), "GET");
        assert_eq!(r.operation(), Operation::FetchWebsite);
        assert_eq!(
            r.destination(),
            "https://api.github.com/repos/Synthetic/demo.rs"
        );
        for action in [
            Action::ReadRef,
            Action::WriteRepository,
            Action::WriteAccount,
            Action::AccountIdentity,
        ] {
            assert_eq!(
                repository_review("Synthetic", "demo.rs", None, action),
                Err(Denial::UnsupportedAction)
            );
        }
        for reference in ["", "main", "refs/heads/main", "0123456789abcdef"] {
            assert_eq!(
                repository_review(
                    "Synthetic",
                    "demo.rs",
                    Some(reference),
                    Action::RepositoryMetadata
                ),
                Err(Denial::UnsupportedRef)
            );
        }
        for (owner, repo) in [
            (" Synthetic", "demo"),
            ("Synthetic", "demo "),
            ("Synthetic", "demo/issues"),
            ("other/account", "demo"),
            ("Synthetic", "demo?ref=main"),
        ] {
            assert_eq!(
                repository_review(owner, repo, None, Action::RepositoryMetadata),
                Err(Denial::InvalidTarget)
            );
        }
    }

    #[test]
    fn account_contract_uses_exact_backend_approval_and_revocation() {
        let path = std::env::temp_dir().join(format!(
            "tara-github-contract-{}.sqlite3",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let owner = state.active_bot_id();
        let store = state.store.as_mut().unwrap();
        let session = Session::synthetic();
        let grant = store.register_connector(owner, &session).unwrap();
        let r = account_review(store.connection(), owner, &grant, Action::AccountIdentity).unwrap();
        assert_eq!(r, store.connector_preview(owner, &grant).unwrap());
        assert_eq!(r.grant, grant);
        assert_eq!(r.capability, "github.public-profile.read");
        assert_eq!(r.method, "GET");
        assert_eq!(r.destination, "https://api.github.com/user");
        assert_eq!(
            r.disclosure,
            "Public GitHub user ID and login; no private fields, files or repository access"
        );
        assert_eq!(
            account_review(
                store.connection(),
                owner + 1,
                &grant,
                Action::AccountIdentity
            ),
            Err(Denial::GrantUnavailable)
        );
        assert_eq!(
            account_review(store.connection(), owner, &grant, Action::WriteAccount),
            Err(Denial::UnsupportedAction)
        );
        let id = store.propose_connector_read(owner, &r).unwrap();
        let mut changed = r.clone();
        changed.destination.push_str("/repos");
        assert!(store.approve_connector_read(owner, id, &changed).is_err());
        changed = r.clone();
        changed.disclosure.push(' ');
        assert!(store.approve_connector_read(owner, id, &changed).is_err());
        store.approve_connector_read(owner, id, &r).unwrap();
        store.revoke_connector(owner, &grant).unwrap();
        assert_eq!(
            account_review(store.connection(), owner, &grant, Action::AccountIdentity),
            Err(Denial::GrantUnavailable)
        );
        assert!(store.propose_connector_read(owner, &r).is_err());
        assert!(store.approve_connector_read(owner, id, &r).is_err());
        let receipt = store.connector_read_result(owner, id).unwrap();
        assert_eq!(receipt.status, "cancelled");
        assert!(receipt.public_projection.is_none());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
}
