//! Official unauthenticated GitHub public repository metadata endpoint.
//! Never grants private repository access or performs writes.
use crate::runs::{Operation, Run, Status};
use serde_json::Value;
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
fn field(v: &Value, key: &str, max: usize) -> Option<String> {
    let s = v.get(key)?.as_str()?;
    (!s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
        .then(|| s.to_owned())
}
pub fn summary(run: &Run) -> Option<Repository> {
    if run.operation != Operation::FetchWebsite || run.status != Status::Completed {
        return None;
    }
    let name = run.payload.strip_prefix(PREFIX)?;
    if destination(name).as_deref() != Some(run.payload.as_str()) {
        return None;
    }
    let body = run.result.as_ref()?.strip_prefix(&format!(
        "Source: {}\nUntrusted retrieved text (not rendered or executed):\n",
        run.payload
    ))?;
    if body.len() > 256 * 1024 {
        return None;
    }
    let v: Value = serde_json::from_str(body).ok()?;
    if v.get("private")?.as_bool() != Some(false) || v.get("visibility")?.as_str() != Some("public")
    {
        return None;
    }
    let full_name = field(&v, "full_name", 140)?;
    if !full_name.eq_ignore_ascii_case(name) {
        return None;
    }
    let url = field(&v, "html_url", 200)?;
    if !url.eq_ignore_ascii_case(&format!("https://github.com/{name}")) {
        return None;
    }
    Some(Repository {
        full_name,
        url,
        description: field(&v, "description", 2048),
        language: field(&v, "language", 80),
        branch: field(&v, "default_branch", 256)?,
        stars: v.get("stargazers_count")?.as_u64()?,
        archived: v.get("archived")?.as_bool()?,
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
}
