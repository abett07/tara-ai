//! Official unauthenticated GitHub public repository metadata endpoint.
//! Never grants private repository access or performs writes.
use crate::runs::{Operation, Run, Status};
use serde::Deserialize;
#[path = "github_connector.rs"]
pub mod connector;
const PREFIX: &str = "https://api.github.com/repos/";
pub fn destination(raw: &str) -> Option<String> {
    let (owner, repo) = raw.trim().split_once('/')?;
    if owner.is_empty()
        || owner.len() > 39
        || !owner.as_bytes()[0].is_ascii_alphanumeric()
        || !owner.as_bytes()[owner.len() - 1].is_ascii_alphanumeric()
        || !owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || owner.contains("--")
    {
        return None;
    }
    if repo.is_empty()
        || repo.len() > 100
        || matches!(repo, "." | "..")
        || !repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return None;
    }
    Some(format!("{PREFIX}{owner}/{repo}"))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub full_name: String,
    pub url: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub branch: String,
    pub stars: u64,
    pub archived: bool,
}
fn valid_field(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
// GitHub adds unrelated fields; ignore those, but reject duplicate known fields
// and malformed optional values rather than silently dropping them.
#[derive(Deserialize)]
struct Projection {
    private: bool,
    visibility: String,
    full_name: String,
    html_url: String,
    description: Option<String>,
    language: Option<String>,
    default_branch: String,
    stargazers_count: u64,
    archived: bool,
}
pub fn summary(run: &Run) -> Option<Repository> {
    if run.operation != Operation::FetchWebsite || run.status != Status::Completed {
        return None;
    }
    let name = run.payload.strip_prefix(PREFIX)?;
    let (owner, repository) = name.split_once('/')?;
    let review = connector::repository_review(
        owner,
        repository,
        None,
        connector::Action::RepositoryMetadata,
    )
    .ok()?;
    if !review.matches(run) {
        return None;
    }
    let body = run.result.as_ref()?.strip_prefix(&format!(
        "Source: {}\nUntrusted retrieved text (not rendered or executed):\n",
        run.payload
    ))?;
    if body.len() > 256 * 1024 {
        return None;
    }
    let v: Projection = serde_json::from_str(body).ok()?;
    if v.private
        || v.visibility != "public"
        || !valid_field(&v.full_name, 140)
        || !valid_field(&v.html_url, 200)
        || !valid_field(&v.default_branch, 256)
        || v.description
            .as_ref()
            .is_some_and(|s| !s.is_empty() && !valid_field(s, 2048))
        || v.language.as_ref().is_some_and(|s| !valid_field(s, 80))
    {
        return None;
    }
    let full_name = v.full_name;
    if !full_name.eq_ignore_ascii_case(name) {
        return None;
    }
    let url = v.html_url;
    if !url.eq_ignore_ascii_case(&format!("https://github.com/{name}")) {
        return None;
    }
    Some(Repository {
        full_name,
        url,
        description: v.description.filter(|s| !s.is_empty()),
        language: v.language,
        branch: v.default_branch,
        stars: v.stargazers_count,
        archived: v.archived,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_public_path_only() {
        assert_eq!(
            destination("owner/repo.rs").as_deref(),
            Some("https://api.github.com/repos/owner/repo.rs")
        );
        for raw in [
            "owner/../repo",
            "owner/repo?x=1",
            "owner/repo#x",
            "owner/repo%2Fmore",
            "https://github.com/owner/repo",
            "owner/.",
            "-owner/repo",
            "owner/",
            "owner/repo/other",
        ] {
            assert!(destination(raw).is_none(), "{raw}");
        }
    }
    #[test]
    fn reviewed_public_repo_uses_existing_durable_approval_and_exact_receipt() {
        use crate::{
            app::State,
            runs::{Decision, Execution},
            storage::Store,
        };
        let path =
            std::env::temp_dir().join(format!("tara-github-public-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        state
            .draft_for(chat)
            .replace_text("/github repo synthetic/demo");
        assert!(state.send_draft());
        let run = state.runs[0].clone();
        assert_eq!(run.status, Status::AwaitingApproval);
        assert!(summary(&run).is_none());
        assert!(matches!(
            state.store.as_mut().unwrap().execute_run().unwrap(),
            Execution::Idle
        ));
        state.decide_run(&run, Decision::Approve);
        let store = state.store.as_mut().unwrap();
        let Execution::Tool {
            run: claimed,
            claim,
        } = store.execute_run().unwrap()
        else {
            panic!()
        };
        let body = serde_json::json!({"private":false,"visibility":"public","full_name":"Synthetic/demo","html_url":"https://github.com/Synthetic/demo","description":"Literal <untrusted>","language":"Rust","default_branch":"main","stargazers_count":4,"archived":false});
        let result = format!(
            "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{body}",
            claimed.payload
        );
        assert!(
            store
                .finish_run(run.id, &claim, &Ok(result), false)
                .unwrap()
        );
        let completed = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        assert_eq!(summary(&completed).unwrap().stars, 4);
        let mut nullable = completed.clone();
        nullable.result = nullable.result.map(|s| {
            s.replace(
                "\"language\":\"Rust\"",
                "\"language\":null,\"unrelated_metadata\":true",
            )
        });
        assert_eq!(summary(&nullable).unwrap().language, None);
        let mut oversized = completed.clone();
        oversized
            .result
            .as_mut()
            .unwrap()
            .push_str(&" ".repeat(256 * 1024));
        assert!(summary(&oversized).is_none());
        for status in [
            Status::AwaitingApproval,
            Status::Approved,
            Status::Denied,
            Status::Revoked,
            Status::Cancelled,
            Status::Running,
            Status::Failed,
            Status::OutcomeUnknown,
        ] {
            let mut nonreceipt = completed.clone();
            nonreceipt.status = status;
            assert!(summary(&nonreceipt).is_none(), "{status:?}");
        }
        for (from, to) in [
            ("\"private\":false", "\"private\":true,\"private\":false"),
            (
                "\"default_branch\":\"main\"",
                "\"default_branch\":\"main\",\"default_branch\":\"other\"",
            ),
            ("\"language\":\"Rust\"", "\"language\":123"),
            (
                "\"description\":\"Literal <untrusted>\"",
                "\"description\":{}",
            ),
            (
                "\"description\":\"Literal <untrusted>\"",
                "\"description\":\"bad\\ntext\"",
            ),
            ("\"stargazers_count\":4", "\"stargazers_count\":-1"),
        ] {
            let mut malformed = completed.clone();
            let raw = malformed.result.as_ref().unwrap();
            assert!(raw.contains(from));
            malformed.result = Some(raw.replace(from, to));
            assert!(summary(&malformed).is_none(), "{to}");
        }
        let mut forged = completed.clone();
        forged.payload = "https://api.github.com/repos/synthetic/other".into();
        assert!(summary(&forged).is_none());
        let mut private = completed;
        private.result = private
            .result
            .map(|s| s.replace("\"private\":false", "\"private\":true"));
        assert!(summary(&private).is_none());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn denied_revoked_and_unknown_public_reads_never_dispatch_or_replay() {
        use crate::{
            app::State,
            runs::{Decision, Execution},
            storage::Store,
        };
        for terminal in [Status::Denied, Status::Revoked, Status::OutcomeUnknown] {
            let path = std::env::temp_dir().join(format!(
                "tara-github-terminal-{}.sqlite3",
                crate::native_session_auth::nonce().unwrap()
            ));
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            let chat = state.current().id;
            state
                .draft_for(chat)
                .replace_text("/github repo synthetic/demo");
            assert!(state.send_draft());
            let run = state.runs[0].clone();
            let store = state.store.as_mut().unwrap();
            let mut changed = run.clone();
            changed.payload = "https://api.github.com/repos/synthetic/other".into();
            assert!(
                store
                    .decide_run(run.bot, &changed, Decision::Approve)
                    .is_err()
            );
            assert!(
                store
                    .decide_run(run.bot + 1, &run, Decision::Approve)
                    .is_err()
            );
            if terminal == Status::Denied {
                store.decide_run(run.bot, &run, Decision::Deny).unwrap();
            } else {
                store.decide_run(run.bot, &run, Decision::Approve).unwrap();
                if terminal == Status::Revoked {
                    let approved = store
                        .runs()
                        .unwrap()
                        .into_iter()
                        .find(|r| r.id == run.id)
                        .unwrap();
                    store
                        .decide_run(run.bot, &approved, Decision::Revoke)
                        .unwrap();
                } else {
                    let Execution::Tool {
                        run: claimed,
                        claim,
                    } = store.execute_run().unwrap()
                    else {
                        panic!()
                    };
                    assert_eq!(claimed.id, run.id);
                    assert_eq!(claimed.payload, run.payload);
                    assert!(
                        store
                            .finish_run(
                                run.id,
                                &claim,
                                &Err("synthetic interrupted response".into()),
                                true
                            )
                            .unwrap()
                    );
                    assert!(
                        !store
                            .finish_run(run.id, &claim, &Ok("late success".into()), false)
                            .unwrap()
                    );
                }
            }
            assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
            let saved = store
                .runs()
                .unwrap()
                .into_iter()
                .find(|r| r.id == run.id)
                .unwrap();
            assert_eq!(saved.status, terminal);
            assert!(saved.result.is_none());
            assert!(summary(&saved).is_none());
            assert!(
                store
                    .decide_run(run.bot, &saved, Decision::Approve)
                    .is_err()
            );
            drop(state);
            let mut reopened = State::from_store(Store::open(&path).unwrap()).unwrap();
            let store = reopened.store.as_mut().unwrap();
            assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
            assert_eq!(
                store
                    .runs()
                    .unwrap()
                    .into_iter()
                    .find(|r| r.id == run.id)
                    .unwrap()
                    .status,
                terminal
            );
            drop(reopened);
            std::fs::remove_file(path).unwrap();
        }
    }
}
