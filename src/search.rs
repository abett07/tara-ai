//! Explicit public search proposals through the trusted local MCP bridge.
//! No candidate facts or other context are implicitly included.
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};
pub const ENDPOINT: &str = "http://127.0.0.1:8766/mcp";
pub fn proposal(mode: &str, query: &str) -> Option<String> {
    let query = query.trim();
    if !matches!(mode, "jobs" | "scout" | "web")
        || query.is_empty()
        || query.len() > 512
        || query.chars().any(char::is_control)
    {
        return None;
    }
    let definition: Value =
        serde_json::from_str(include_str!("../assets/tools/search-definition.json")).ok()?;
    Some(json!({"endpoint":ENDPOINT,"name":"search_public","arguments":{"mode":mode,"query":query},"definition":definition}).to_string())
}
/// Native cache policy is part of the immutable approval, never an
/// upstream search argument. Old payloads remain valid and uncached.
pub fn job_proposal(query: &str, refresh: bool) -> Option<String> {
    let mut v: Value = serde_json::from_str(&proposal("jobs", query)?).ok()?;
    v["cache_policy"] = json!(if refresh { "refresh" } else { "prefer" });
    Some(v.to_string())
}
pub fn cache_transport(v: &Value) -> Option<(Value, bool)> {
    let refresh = match v["cache_policy"].as_str()? {
        "prefer" => false,
        "refresh" => true,
        _ => return None,
    };
    let query = v["arguments"]["query"].as_str()?;
    if serde_json::from_str::<Value>(&job_proposal(query, refresh)?)
        .ok()?
        .ne(v)
    {
        return None;
    }
    Some((
        serde_json::from_str(&proposal("jobs", query)?).ok()?,
        refresh,
    ))
}
pub fn cache_policy(run: &crate::runs::Run) -> Option<bool> {
    if run.operation != crate::runs::Operation::McpCall {
        return None;
    }
    let v: Value = serde_json::from_str(&run.payload).ok()?;
    cache_transport(&v).map(|(_, refresh)| refresh)
}
fn canonical(run: &crate::runs::Run) -> Option<Value> {
    if run.operation != crate::runs::Operation::McpCall {
        return None;
    }
    let v: Value = serde_json::from_str(&run.payload).ok()?;
    if v.get("cache_policy").is_some() {
        return cache_transport(&v).map(|(base, _)| base);
    }
    let mode = v["arguments"]["mode"].as_str()?;
    let query = v["arguments"]["query"].as_str()?;
    if serde_json::from_str::<Value>(&proposal(mode, query)?).ok()? != v {
        return None;
    }
    Some(v)
}
/// Exact immutable public-search preview, never interpret an unrelated MCP call.
pub fn approved_query(run: &crate::runs::Run) -> Option<(String, String)> {
    let v = canonical(run)?;
    Some((
        v["arguments"]["mode"].as_str()?.into(),
        v["arguments"]["query"].as_str()?.into(),
    ))
}
/// Recognize only this pinned search tool and its typed completed result.
pub fn results(run: &crate::runs::Run) -> Option<Vec<Hit>> {
    use crate::runs::{Operation, Status};
    if run.operation != Operation::McpCall || run.status != Status::Completed {
        return None;
    }
    let (mode, query) = approved_query(run)?;
    let mode = mode.as_str();
    let query = query.as_str();
    let output: Value = serde_json::from_str(run.result.as_deref()?).ok()?;
    let data = &output["structuredContent"];
    if output["isError"] == true
        || data["source"] != "local SearXNG"
        || data["mode"] != mode
        || data["query"] != query
    {
        return None;
    }
    let list = data["results"].as_array()?;
    if list.len() > 20 {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    list.iter()
        .map(|hit| {
            let title = hit["title"].as_str()?;
            let raw = hit["url"].as_str()?;
            let snippet = hit["snippet"].as_str()?;
            let url = crate::tools::website(raw)?;
            let host = url.host_str()?;
            if !seen.insert(raw)
                || (mode == "jobs"
                    && !matches!(
                        host,
                        "job-boards.greenhouse.io"
                            | "boards.greenhouse.io"
                            | "jobs.lever.co"
                            | "jobs.eu.lever.co"
                            | "apply.workable.com"
                            | "jobs.ashbyhq.com"
                            | "wellfound.com"
                    ))
                || url.port_or_known_default() != Some(443)
                || url.fragment().is_some()
                || !host.contains('.')
                || host.parse::<std::net::IpAddr>().is_ok()
                || title.is_empty()
                || title.len() > 960
                || snippet.len() > 2400
                || raw.len() > 2048
                || title.chars().any(char::is_control)
                || snippet.chars().any(char::is_control)
            {
                return None;
            }
            let board = if mode == "jobs" {
                board_command(&url)
            } else {
                None
            };
            Some(Hit {
                title: title.into(),
                url: raw.into(),
                snippet: snippet.into(),
                board,
            })
        })
        .collect()
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub board: Option<String>,
}
fn board_command(url: &reqwest::Url) -> Option<String> {
    if url.host_str() == Some("apply.workable.com") {
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        let path = url.path().strip_suffix('/').unwrap_or(url.path());
        let parts: Vec<_> = path.strip_prefix('/')?.split('/').collect();
        let board = *parts.first()?;
        // Global /j/SHORTCODE links contain no account identity. Only a board
        // root or the documented account-scoped job path can propose a fetch.
        if matches!(board, "j" | "api" | "accounts")
            || !(parts.len() == 1
                || (parts.len() == 3
                    && parts[1] == "j"
                    && !parts[2].is_empty()
                    && parts[2].len() <= 80
                    && parts[2].bytes().all(|b| b.is_ascii_alphanumeric())))
        {
            return None;
        }
        let source = crate::records::Source::command(&format!("workable {board}"))?;
        return Some(format!("/jobs {} {}", source.adapter, source.board));
    }
    if url.host_str()? == "jobs.ashbyhq.com" {
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
        {
            return None;
        }
        let parts: Vec<_> = url
            .path()
            .strip_prefix('/')?
            .trim_end_matches('/')
            .split('/')
            .collect();
        if !(1..=2).contains(&parts.len())
            || parts.iter().any(|part| {
                part.is_empty()
                    || part.len() > 80
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
        {
            return None;
        }
        let source = crate::records::Source::command(&format!("ashby {}", parts[0]))?;
        return Some(format!("/jobs {} {}", source.adapter, source.board));
    }
    let adapter = match url.host_str()? {
        "job-boards.greenhouse.io" | "boards.greenhouse.io" => "greenhouse",
        "jobs.lever.co" => "lever",
        "jobs.eu.lever.co" => "lever-eu",
        _ => return None,
    };
    let mut segments = url.path_segments()?;
    let board = segments.next()?;
    let source = crate::records::Source::command(&format!("{adapter} {board}"))?;
    Some(format!("/jobs {} {}", source.adapter, source.board))
}
const TTL: u64 = 6 * 60 * 60;
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS job_search_cache(
       bot_id INTEGER NOT NULL, cache_key TEXT NOT NULL CHECK(length(cache_key)=64),
       origin_run INTEGER NOT NULL REFERENCES agent_runs(id),
       fetched_at INTEGER NOT NULL CHECK(fetched_at>=0),
       result_sha256 TEXT NOT NULL CHECK(length(result_sha256)=64),
       PRIMARY KEY(bot_id,cache_key)
    );",
    )
}
fn key(run: &crate::runs::Run) -> Option<String> {
    cache_policy(run)?;
    Some(crate::library::digest(
        canonical(run)?.to_string().as_bytes(),
    ))
}
fn complete_remote(run: &crate::runs::Run) -> Option<Value> {
    results(run)?;
    let output: Value = serde_json::from_str(run.result.as_deref()?).ok()?;
    let d = &output["structuredContent"];
    let (mode, query) = approved_query(run)?;
    let effective = format!(
        "({query}) (site:job-boards.greenhouse.io OR site:boards.greenhouse.io OR site:jobs.lever.co OR site:jobs.eu.lever.co OR site:apply.workable.com OR site:wellfound.com)"
    );
    if mode != "jobs"
        || d["effective_query"] != effective
        || d["unresponsive_engine_count"].as_u64() != Some(0)
        || d["retrieved_at"]
            .as_str()
            .is_none_or(|v| v.is_empty() || v.len() > 64 || v.chars().any(char::is_control))
        || output.get("tara_cache").is_some()
    {
        return None;
    }
    Some(output)
}
/// Store a bounded pointer to a complete, genuinely dispatched and approved
/// result. Failed, partial and locally reused runs never extend freshness.
pub fn remember(tx: &Transaction<'_>, run: &crate::runs::Run, at: u64) -> rusqlite::Result<()> {
    let Some(key) = key(run) else {
        return Ok(());
    };
    if complete_remote(run).is_none() || !crate::runs::approval_matches(tx, run)? {
        return Ok(());
    }
    let digest = crate::library::digest(run.result.as_ref().unwrap().as_bytes());
    tx.execute(
        "DELETE FROM job_search_cache WHERE fetched_at<=? OR fetched_at>?",
        params![at.saturating_sub(TTL), at],
    )?;
    tx.execute("INSERT INTO job_search_cache(bot_id,cache_key,origin_run,fetched_at,result_sha256) VALUES(?,?,?,?,?)
        ON CONFLICT(bot_id,cache_key) DO UPDATE SET origin_run=excluded.origin_run,fetched_at=excluded.fetched_at,result_sha256=excluded.result_sha256",params![run.bot,key,run.id,at,digest])?;
    tx.execute("DELETE FROM job_search_cache WHERE bot_id=? AND cache_key NOT IN (SELECT cache_key FROM job_search_cache WHERE bot_id=? ORDER BY fetched_at DESC,origin_run DESC LIMIT 128)",params![run.bot,run.bot])?;
    tx.execute("DELETE FROM job_search_cache WHERE rowid NOT IN (SELECT rowid FROM job_search_cache ORDER BY fetched_at DESC,origin_run DESC LIMIT 512)",[])?;
    Ok(())
}
pub fn cached(
    tx: &Transaction<'_>,
    run: &crate::runs::Run,
    at: u64,
) -> rusqlite::Result<Option<String>> {
    if cache_policy(run) != Some(false) {
        return Ok(None);
    }
    let Some(key) = key(run) else {
        return Ok(None);
    };
    let row=tx.query_row("SELECT origin_run,fetched_at,result_sha256 FROM job_search_cache WHERE bot_id=? AND cache_key=?",params![run.bot,key],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,u64>(1)?,r.get::<_,String>(2)?))).optional()?;
    let Some((origin, stamp, digest)) = row else {
        return Ok(None);
    };
    if at < stamp || at - stamp >= TTL {
        return Ok(None);
    }
    let Some(prior) = crate::runs::find(tx, origin)? else {
        return Ok(None);
    };
    if prior.bot != run.bot
        || prior.id >= run.id
        || self::key(&prior).as_deref() != Some(&key)
        || !crate::runs::owner_exists(tx, prior.bot, prior.chat)?
        || !crate::runs::approval_matches(tx, &prior)?
        || prior
            .result
            .as_ref()
            .is_none_or(|r| crate::library::digest(r.as_bytes()) != digest)
    {
        return Ok(None);
    }
    let Some(mut result) = complete_remote(&prior) else {
        return Ok(None);
    };
    result["tara_cache"] = json!({"origin_run":origin,"fetched_at":stamp,"age_seconds":at-stamp});
    Ok(Some(result.to_string()))
}
/// Only native completed cache runs carry this reserved result marker.
pub fn cache_label(run: &crate::runs::Run) -> Option<String> {
    if cache_policy(run) != Some(false) || run.status != crate::runs::Status::Completed {
        return None;
    }
    let v: Value = serde_json::from_str(run.result.as_deref()?).ok()?;
    let c = &v["tara_cache"];
    let origin = c["origin_run"].as_i64()?;
    let age = c["age_seconds"].as_u64()?;
    if origin <= 0 || origin >= run.id || age >= TTL {
        return None;
    }
    Some(format!(
        "Reused approved local search #{} · {} min old at reuse · no new search dispatched",
        origin,
        age / 60
    ))
}
pub fn reserved_result_marker(raw: &str) -> bool {
    serde_json::from_str::<Value>(raw).is_ok_and(|v| v.get("tara_cache").is_some())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn board_discovery_never_uses_untrusted_url_as_tool_target() {
        for (url, expected) in [
            (
                "https://job-boards.greenhouse.io/demo/jobs/123?ref=search",
                Some("/jobs greenhouse demo"),
            ),
            (
                "https://jobs.lever.co/demo/fixture",
                Some("/jobs lever demo"),
            ),
            (
                "https://jobs.eu.lever.co/demo/fixture",
                Some("/jobs lever-eu demo"),
            ),
            ("https://jobs.lever.co.evil.invalid/demo/fixture", None),
            ("https://jobs.lever.co/a%2Fb/fixture", None),
            (
                "https://apply.workable.com/demo",
                Some("/jobs workable demo"),
            ),
            (
                "https://apply.workable.com/demo-team/",
                Some("/jobs workable demo-team"),
            ),
            (
                "https://apply.workable.com/demo/j/AB12CD/?ref=search",
                Some("/jobs workable demo"),
            ),
            ("https://apply.workable.com/j/AB12CD", None),
            ("https://apply.workable.com/j/", None),
            ("https://apply.workable.com/", None),
            ("https://apply.workable.com/demo/jobs/AB12CD", None),
            ("https://apply.workable.com/demo/j/AB12CD/apply", None),
            ("https://apply.workable.com/demo/j/a%2Fb", None),
            ("https://apply.workable.com/de%6Do", None),
            ("https://apply.workable.com/demo_team", None),
            ("https://apply.workable.com/api/accounts/demo", None),
            ("https://apply.workable.com.evil.invalid/demo", None),
            ("https://user@apply.workable.com/demo", None),
            ("https://apply.workable.com:8443/demo", None),
            ("http://apply.workable.com/demo", None),
            ("https://apply.workable.com/demo#j/AB12CD", None),
            ("https://wellfound.com/company/demo/jobs", None),
        ] {
            assert_eq!(
                board_command(&reqwest::Url::parse(url).unwrap()).as_deref(),
                expected
            );
        }
    }
    #[test]
    fn ashby_discovery_is_an_inert_exact_board_handoff() {
        for url in [
            "https://jobs.ashbyhq.com/synthetic",
            "https://jobs.ashbyhq.com/synthetic/job-1",
        ] {
            assert_eq!(
                board_command(&reqwest::Url::parse(url).unwrap()).as_deref(),
                Some("/jobs ashby synthetic")
            );
        }
        for url in [
            "https://jobs.ashbyhq.com.evil.invalid/synthetic",
            "https://user@jobs.ashbyhq.com/synthetic",
            "https://jobs.ashbyhq.com/synthetic/job/apply",
            "https://jobs.ashbyhq.com/synthetic?redirect=x",
            "https://jobs.ashbyhq.com/synthetic/a%2Fb",
        ] {
            assert!(board_command(&reqwest::Url::parse(url).unwrap()).is_none());
        }
    }

    #[test]
    fn search_proposal_pins_scope_and_definition() {
        let raw = proposal("jobs", " Rust engineer ").unwrap();
        let payload: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(payload["endpoint"], ENDPOINT);
        assert_eq!(
            payload["arguments"],
            json!({"mode":"jobs","query":"Rust engineer"})
        );
        assert_eq!(payload["definition"]["name"], "search_public");
        assert!(crate::tools::valid(crate::runs::Operation::McpCall, &raw));
        assert!(proposal("scout", "public B2B engineering").is_some());
        assert!(proposal("web", "Rust docs").is_some());
        assert!(proposal("unknown", "x").is_none());
        assert!(proposal("jobs", " ").is_none());
        assert!(proposal("jobs", "x\ny").is_none());
        assert!(proposal("jobs", &"x".repeat(513)).is_none());
    }
}
