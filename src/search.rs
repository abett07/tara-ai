//! Explicit public search proposals through the trusted local MCP bridge.
//! No candidate facts or other context are implicitly included.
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
/// Exact immutable public-search preview, never interpret an unrelated MCP call.
pub fn approved_query(run: &crate::runs::Run) -> Option<(String, String)> {
    if run.operation != crate::runs::Operation::McpCall {
        return None;
    }
    let v: Value = serde_json::from_str(&run.payload).ok()?;
    let mode = v["arguments"]["mode"].as_str()?;
    let query = v["arguments"]["query"].as_str()?;
    if serde_json::from_str::<Value>(&proposal(mode, query)?).ok()? != v {
        return None;
    }
    Some((mode.into(), query.into()))
}
/// Recognize only this pinned search tool and its typed completed result.
pub fn results(run: &crate::runs::Run) -> Option<Vec<Hit>> {
    use crate::runs::{Operation, Status};
    if run.operation != Operation::McpCall || run.status != Status::Completed {
        return None;
    }
    let payload: Value = serde_json::from_str(&run.payload).ok()?;
    let mode = payload["arguments"]["mode"].as_str()?;
    let query = payload["arguments"]["query"].as_str()?;
    if serde_json::from_str::<Value>(&proposal(mode, query)?).ok()? != payload {
        return None;
    }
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
    list.iter()
        .map(|hit| {
            let title = hit["title"].as_str()?;
            let raw = hit["url"].as_str()?;
            let snippet = hit["snippet"].as_str()?;
            let url = crate::tools::website(raw)?;
            let host = url.host_str()?;
            if url.port_or_known_default() != Some(443)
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
            ("https://apply.workable.com/demo", None),
        ] {
            assert_eq!(
                board_command(&reqwest::Url::parse(url).unwrap()).as_deref(),
                expected
            );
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
