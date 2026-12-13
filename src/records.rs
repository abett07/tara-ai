//! Agent-owned, source-grounded public record ingestion. A completed reviewed
//! retrieval is data, never authority. Explicit save is atomic and idempotent.
use crate::runs::{self, Operation, Run, Status};
use reqwest::Url;
use rusqlite::{Connection, Transaction, params};
use serde_json::Value;

const MAX_RECORDS: usize = 200;
const MAX_OWNED: i64 = 2000;
const MAX_OBSERVATIONS: i64 = 10000;
const MAX_BATCHES: i64 = 2000;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub adapter: &'static str,
    pub board: String,
    pub url: String,
}
fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn workable_account(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.as_bytes()[s.len() - 1].is_ascii_alphanumeric()
}
impl Source {
    pub fn command(raw: &str) -> Option<Self> {
        let (adapter, board) = raw.split_once(' ')?;
        if !slug(board) {
            return None;
        }
        let (adapter, url) = match adapter {
            "greenhouse" => (
                "greenhouse",
                format!("https://boards-api.greenhouse.io/v1/boards/{board}/jobs"),
            ),
            "lever" => (
                "lever",
                format!("https://api.lever.co/v0/postings/{board}?mode=json"),
            ),
            "lever-eu" => (
                "lever-eu",
                format!("https://api.eu.lever.co/v0/postings/{board}?mode=json"),
            ),
            "ashby" => (
                "ashby",
                format!("https://api.ashbyhq.com/posting-api/job-board/{board}"),
            ),
            "workable" if workable_account(board) => (
                "workable",
                format!("https://www.workable.com/api/accounts/{board}"),
            ),
            _ => return None,
        };
        Some(Self {
            adapter,
            board: board.into(),
            url,
        })
    }
    pub fn from_url(raw: &str) -> Option<Self> {
        let u = Url::parse(raw).ok()?;
        let (adapter, board) = match u.host_str()? {
            "boards-api.greenhouse.io" => (
                "greenhouse",
                u.path()
                    .strip_prefix("/v1/boards/")?
                    .strip_suffix("/jobs")?,
            ),
            "api.lever.co" => ("lever", u.path().strip_prefix("/v0/postings/")?),
            "api.eu.lever.co" => ("lever-eu", u.path().strip_prefix("/v0/postings/")?),
            "api.ashbyhq.com" => ("ashby", u.path().strip_prefix("/posting-api/job-board/")?),
            "www.workable.com" => ("workable", u.path().strip_prefix("/api/accounts/")?),
            _ => return None,
        };
        let source = Self::command(&format!("{adapter} {board}"))?;
        (source.url == raw).then_some(source)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Posting {
    external_id: String,
    title: String,
    location: String,
    url: String,
    hash: String,
    description: Option<String>,
    description_excerpt: bool,
}
fn digest(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn field(v: &Value, max: usize, required: bool) -> rusqlite::Result<String> {
    let s = v.as_str().ok_or_else(invalid)?.trim();
    if s.len() > max || s.chars().any(char::is_control) || (required && s.is_empty()) {
        return Err(invalid());
    }
    Ok(s.into())
}
fn workable_posting(
    source: &Source,
    v: &Value,
) -> rusqlite::Result<(String, String, String, String)> {
    let id = field(&v["shortcode"], 80, true)?;
    if !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(invalid());
    }
    let title = field(&v["title"], 512, true)?;
    // Missing location is unknown. Telecommuting/workplace_type never invent
    // a location or imply that the employer hires in a particular country.
    let mut parts = Vec::new();
    for key in ["city", "state", "country"] {
        if let Some(value) = v.get(key).filter(|v| !v.is_null()) {
            let part = field(value, 512, false)?;
            if !part.is_empty() {
                parts.push(part);
            }
        }
    }
    let location = parts.join(", ");
    if location.len() > 512 {
        return Err(invalid());
    }
    // Prefer the supplied public listing, falling back only when absent.
    // Never manufacture a listing URL or follow application/redirect URLs.
    let value = v
        .get("url")
        .filter(|v| !v.is_null())
        .unwrap_or(&v["shortlink"]);
    let raw = field(value, 2048, true)?;
    let url = crate::tools::website(&raw).ok_or_else(invalid)?;
    if url.as_str() != raw
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    let path = url.path().strip_suffix('/').unwrap_or(url.path());
    let short = format!("/j/{id}");
    let board_job = format!("/{}/j/{id}", source.board);
    let legacy = format!("{}.workable.com", source.board);
    let safe = match url.host_str() {
        Some("apply.workable.com") => path == short || path == board_job,
        Some(host) if host == legacy => {
            path == short || path.strip_prefix("/jobs/").is_some_and(slug)
        }
        _ => false,
    };
    if !safe {
        return Err(invalid());
    }
    Ok((id, title, location, raw))
}
// Plain-text fields only. No HTML stripping, rendering or guessed content.
fn plain_description(adapter: &str, v: &Value) -> (Option<String>, bool) {
    let key = match adapter {
        "ashby" | "lever" | "lever-eu" => "descriptionPlain",
        _ => return (None, false),
    };
    let Some(text) = v
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (None, false);
    };
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return (None, false);
    }
    let mut end = text.len().min(4096);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (Some(text[..end].to_owned()), end < text.len())
}
fn parse(source: &Source, body: &str) -> rusqlite::Result<Vec<Posting>> {
    if body.len() > 256 * 1024 {
        return Err(invalid());
    }
    let v: Value = serde_json::from_str(body).map_err(|_| invalid())?;
    if source.adapter == "ashby" && v["apiVersion"] != "1" {
        return Err(invalid());
    }
    let rows = if matches!(source.adapter, "greenhouse" | "workable" | "ashby") {
        v["jobs"].as_array()
    } else {
        v.as_array()
    }
    .ok_or_else(invalid)?;
    if rows.len() > MAX_RECORDS {
        return Err(invalid());
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for v in rows {
        if !v.is_object() {
            return Err(invalid());
        }
        if source.adapter == "ashby" {
            match v["isListed"].as_bool() {
                Some(false) => continue,
                Some(true) => {}
                None => return Err(invalid()),
            }
        }
        let (external_id, title, location, url) = if source.adapter == "greenhouse" {
            (
                v["id"]
                    .as_u64()
                    .filter(|id| *id > 0)
                    .ok_or_else(invalid)?
                    .to_string(),
                field(&v["title"], 512, true)?,
                field(&v["location"]["name"], 512, false)?,
                field(&v["absolute_url"], 2048, true)?,
            )
        } else if source.adapter == "ashby" {
            let raw = field(&v["jobUrl"], 2048, true)?;
            let url = crate::tools::website(&raw).ok_or_else(invalid)?;
            let prefix = format!("/{}/", source.board);
            let id = url.path().strip_prefix(&prefix).ok_or_else(invalid)?;
            if url.host_str() != Some("jobs.ashbyhq.com")
                || url.as_str() != raw
                || url.query().is_some()
                || url.fragment().is_some()
                || url.port().is_some()
                || !slug(id)
            {
                return Err(invalid());
            }
            let location = match v.get("location") {
                None | Some(Value::Null) => String::new(),
                Some(value) => field(value, 512, false)?,
            };
            (id.to_owned(), field(&v["title"], 512, true)?, location, raw)
        } else if source.adapter == "workable" {
            workable_posting(source, v)?
        } else {
            let location = match v["categories"].get("location") {
                Some(loc) => field(loc, 512, false)?,
                None => String::new(),
            };
            (
                field(&v["id"], 128, true)?,
                field(&v["text"], 512, true)?,
                location,
                field(&v["hostedUrl"], 2048, true)?,
            )
        };
        if !slug(&external_id)
            || !seen.insert(external_id.clone())
            || crate::tools::website(&url).is_none()
        {
            return Err(invalid());
        }
        // Store links as inert text, not automatic navigation. Board token is
        // source identity, not an inferred or verified employer name.
        let (description, description_excerpt) = plain_description(source.adapter, v);
        out.push(Posting {
            external_id,
            title,
            location,
            url,
            hash: digest(v.to_string().as_bytes()),
            description,
            description_excerpt,
        });
    }
    Ok(out)
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS source_batches(
      run_id INTEGER PRIMARY KEY REFERENCES agent_runs(id),bot_id INTEGER NOT NULL,
      adapter TEXT NOT NULL,board TEXT NOT NULL,source_url TEXT NOT NULL,
      body_sha256 TEXT NOT NULL CHECK(length(body_sha256)=64),
      completed_seq INTEGER NOT NULL UNIQUE REFERENCES agent_run_events(seq),
      fetched_at TEXT NOT NULL,saved_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,record_count INTEGER NOT NULL CHECK(record_count BETWEEN 0 AND 200)
    );
    CREATE TABLE IF NOT EXISTS source_records(
      id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,kind TEXT NOT NULL CHECK(kind='job'),
      adapter TEXT NOT NULL,board TEXT NOT NULL,external_id TEXT NOT NULL,
      UNIQUE(bot_id,kind,adapter,board,external_id)
    );
    CREATE TABLE IF NOT EXISTS source_observations(
      id INTEGER PRIMARY KEY,record_id INTEGER NOT NULL REFERENCES source_records(id),
      run_id INTEGER NOT NULL REFERENCES source_batches(run_id),title TEXT NOT NULL,
      location TEXT NOT NULL,url TEXT NOT NULL,raw_sha256 TEXT NOT NULL CHECK(length(raw_sha256)=64),
      UNIQUE(record_id,run_id)
    );
    CREATE INDEX IF NOT EXISTS source_observation_lookup ON source_observations(record_id,run_id DESC);
    CREATE TABLE IF NOT EXISTS source_job_descriptions(record_id INTEGER NOT NULL,run_id INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(length(body)<=4096),excerpt INTEGER NOT NULL CHECK(excerpt IN (0,1)),
    PRIMARY KEY(record_id,run_id),FOREIGN KEY(record_id,run_id) REFERENCES source_observations(record_id,run_id));")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub bot: i64,
    pub adapter: String,
    pub board: String,
    pub external_id: String,
    pub title: String,
    pub location: String,
    pub url: String,
    pub run: i64,
    pub source: String,
    pub fetched_at: String,
    pub saved_at: String,
    pub description: Option<String>,
    pub description_excerpt: bool,
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Record>> {
    let mut q=c.prepare("SELECT r.id,r.bot_id,r.adapter,r.board,r.external_id,o.title,o.location,o.url,o.run_id,b.source_url,b.fetched_at,b.saved_at,d.body,COALESCE(d.excerpt,0)
      FROM source_records r JOIN source_observations o ON o.record_id=r.id
      JOIN source_batches b ON b.run_id=o.run_id AND b.bot_id=r.bot_id
      LEFT JOIN source_job_descriptions d ON d.record_id=o.record_id AND d.run_id=o.run_id
      WHERE r.bot_id=? AND o.run_id=(SELECT o2.run_id FROM source_observations o2 JOIN source_batches b2 ON b2.run_id=o2.run_id WHERE o2.record_id=r.id ORDER BY b2.completed_seq DESC LIMIT 1)
      ORDER BY b.completed_seq DESC,r.id DESC")?;
    q.query_map([bot], |r| {
        Ok(Record {
            id: r.get(0)?,
            bot: r.get(1)?,
            adapter: r.get(2)?,
            board: r.get(3)?,
            external_id: r.get(4)?,
            title: r.get(5)?,
            location: r.get(6)?,
            url: r.get(7)?,
            run: r.get(8)?,
            source: r.get(9)?,
            fetched_at: r.get(10)?,
            saved_at: r.get(11)?,
            description: r.get(12)?,
            description_excerpt: r.get(13)?,
        })
    })?
    .collect()
}
/// Verify the exact current saved observation against its already-approved,
/// completed retrieval and recorded local ingestion hashes. No new fetch.
pub fn verified_observation(c: &Connection, bot: i64, r: &Record) -> rusqlite::Result<i64> {
    if r.bot != bot || r.id <= 0 || r.run <= 0 || !list(c, bot)?.contains(r) {
        return Err(invalid());
    }
    let run = runs::find(c, r.run)?.ok_or_else(invalid)?;
    if run.bot != bot
        || run.operation != Operation::FetchWebsite
        || run.status != Status::Completed
        || !runs::owner_exists(c, bot, run.chat)?
        || !runs::approval_matches(c, &run)?
    {
        return Err(invalid());
    }
    let source = Source::from_url(&run.payload).ok_or_else(invalid)?;
    if source.adapter != r.adapter || source.board != r.board || source.url != r.source {
        return Err(invalid());
    }
    let prefix = format!(
        "Source: {}\nUntrusted retrieved text (not rendered or executed):\n",
        source.url
    );
    let body = run
        .result
        .as_deref()
        .and_then(|v| v.strip_prefix(&prefix))
        .ok_or_else(invalid)?;
    let postings = parse(&source, body)?;
    let p = postings
        .iter()
        .find(|p| p.external_id == r.external_id)
        .ok_or_else(invalid)?;
    let (id,raw_hash,body_hash,count,completed):(i64,String,String,i64,bool)=c.query_row("SELECT o.id,o.raw_sha256,b.body_sha256,b.record_count,EXISTS(SELECT 1 FROM agent_run_events e WHERE e.seq=b.completed_seq AND e.run_id=b.run_id AND e.event='completed' AND e.recorded_at=b.fetched_at) FROM source_observations o JOIN source_batches b ON b.run_id=o.run_id WHERE o.record_id=? AND o.run_id=? AND b.bot_id=? AND b.adapter=? AND b.board=? AND b.source_url=?",params![r.id,r.run,bot,r.adapter,r.board,r.source],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?)))?;
    if id <= 0
        || !completed
        || count != postings.len() as i64
        || raw_hash != p.hash
        || body_hash != digest(body.as_bytes())
        || p.title != r.title
        || p.location != r.location
        || p.url != r.url
        || p.description != r.description
        || p.description_excerpt != r.description_excerpt
    {
        return Err(invalid());
    }
    Ok(id)
}
pub fn saved(c: &Connection, bot: i64) -> rusqlite::Result<Vec<i64>> {
    let mut q = c.prepare("SELECT run_id FROM source_batches WHERE bot_id=?")?;
    q.query_map([bot], |r| r.get(0))?.collect()
}
pub fn save(tx: &Transaction<'_>, bot: i64, snapshot: &Run) -> rusqlite::Result<usize> {
    let current = runs::find(tx, snapshot.id)?.ok_or_else(invalid)?;
    if &current != snapshot
        || current.bot != bot
        || current.operation != Operation::FetchWebsite
        || current.status != Status::Completed
        || !runs::owner_exists(tx, bot, current.chat)?
        || !runs::approval_matches(tx, &current)?
    {
        return Err(invalid());
    }
    let source = Source::from_url(&current.payload).ok_or_else(invalid)?;
    let prefix = format!(
        "Source: {}\nUntrusted retrieved text (not rendered or executed):\n",
        source.url
    );
    let body = current
        .result
        .as_deref()
        .and_then(|s| s.strip_prefix(&prefix))
        .ok_or_else(invalid)?;
    let postings = parse(&source, body)?;
    let already: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_batches WHERE run_id=?)",
        [current.id],
        |r| r.get(0),
    )?;
    if already {
        return Err(invalid());
    }
    let counts:(i64,i64,i64)=tx.query_row("SELECT (SELECT count(*) FROM source_records WHERE bot_id=?1),(SELECT count(*) FROM source_observations o JOIN source_records r ON r.id=o.record_id WHERE r.bot_id=?1),(SELECT count(*) FROM source_batches WHERE bot_id=?1)",[bot],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if counts.1 + postings.len() as i64 > MAX_OBSERVATIONS || counts.2 >= MAX_BATCHES {
        return Err(invalid());
    }
    let (completed_seq,fetched_at):(i64,String)=tx.query_row("SELECT seq,recorded_at FROM agent_run_events WHERE run_id=? AND event='completed' ORDER BY seq DESC LIMIT 1",[current.id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    tx.execute("INSERT INTO source_batches(run_id,bot_id,adapter,board,source_url,body_sha256,record_count,completed_seq,fetched_at) VALUES(?,?,?,?,?,?,?,?,?)",params![current.id,bot,source.adapter,source.board,source.url,digest(body.as_bytes()),postings.len(),completed_seq,fetched_at])?;
    let mut owned = counts.0;
    for p in &postings {
        owned+=tx.execute("INSERT INTO source_records(bot_id,kind,adapter,board,external_id) VALUES(?,'job',?,?,?) ON CONFLICT(bot_id,kind,adapter,board,external_id) DO NOTHING",params![bot,source.adapter,source.board,p.external_id])? as i64;
        if owned > MAX_OWNED {
            return Err(invalid());
        }
        let id:i64=tx.query_row("SELECT id FROM source_records WHERE bot_id=? AND kind='job' AND adapter=? AND board=? AND external_id=?",params![bot,source.adapter,source.board,p.external_id],|r|r.get(0))?;
        tx.execute("INSERT INTO source_observations(record_id,run_id,title,location,url,raw_sha256) VALUES(?,?,?,?,?,?)",params![id,current.id,p.title,p.location,p.url,p.hash])?;
        if let Some(description) = &p.description {
            tx.execute("INSERT INTO source_job_descriptions(record_id,run_id,body,excerpt) VALUES(?,?,?,?)",params![id,current.id,description,p.description_excerpt])?;
        }
    }
    runs::event(tx, current.id, "source_records_saved")?;
    Ok(postings.len())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn workable_job() -> Value {
        json!({"title":"Engineer", "code":"ENG-1", "shortcode":"AB12CD",
            "country":"US", "state":"Illinois", "city":"Chicago",
            "department":"Engineering", "telecommuting":false,
            "published_on":"2026-12-12", "created_at":"2026-12-11",
            "url":"https://apply.workable.com/demo/j/AB12CD/",
            "application_url":"https://apply.workable.com/demo/j/AB12CD/apply/",
            "shortlink":"https://apply.workable.com/j/AB12CD", "workplace_type":"on_site"})
    }
    fn workable_body(job: Value) -> String {
        json!({"name":"Demo", "description":"Public board", "jobs":[job]}).to_string()
    }
    #[test]
    fn workable_sources_are_fixed_canonical_account_endpoints() {
        let source = Source::command("workable demo-team").unwrap();
        assert_eq!(
            source.url,
            "https://www.workable.com/api/accounts/demo-team"
        );
        assert_eq!(Source::from_url(&source.url), Some(source));
        for account in [
            "",
            "../demo",
            "demo/x",
            "demo?x",
            "demo_team",
            "Demo",
            "-demo",
            "demo-",
            &"a".repeat(64),
        ] {
            assert!(Source::command(&format!("workable {account}")).is_none());
        }
        for url in [
            "http://www.workable.com/api/accounts/demo",
            "https://www.workable.com/api/accounts/demo?details=true",
            "https://www.workable.com/api/accounts/demo/",
            "https://www.workable.com/api/accounts/demo#x",
            "https://user@www.workable.com/api/accounts/demo",
            "https://www.workable.com.evil.invalid/api/accounts/demo",
        ] {
            assert!(Source::from_url(url).is_none(), "{url}");
        }
    }
    #[test]
    fn workable_public_jobs_preserve_supplied_identity_and_location() {
        let source = Source::command("workable demo").unwrap();
        let mut job = workable_job();
        let rows = parse(&source, &workable_body(job.clone())).unwrap();
        assert_eq!(rows[0].external_id, "AB12CD");
        assert_eq!(rows[0].title, "Engineer");
        assert_eq!(rows[0].location, "Chicago, Illinois, US");
        assert_eq!(rows[0].url, job["url"].as_str().unwrap());
        job["url"] = json!("https://demo.workable.com/jobs/12345");
        assert!(parse(&source, &workable_body(job.clone())).is_ok());
        job.as_object_mut().unwrap().remove("url");
        for key in ["city", "state", "country"] {
            job[key] = Value::Null;
        }
        job["telecommuting"] = json!(true);
        job["workplace_type"] = json!("remote");
        let rows = parse(&source, &workable_body(job)).unwrap();
        assert_eq!(rows[0].location, "");
        assert_eq!(rows[0].url, "https://apply.workable.com/j/AB12CD");
        assert!(
            parse(&source, r#"{"name":"Demo","description":"","jobs":[]}"#)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn workable_rejects_malformed_unbounded_and_duplicate_batches() {
        let source = Source::command("workable demo").unwrap();
        for body in ["{", "[]", "{}", r#"{"jobs":null}"#, r#"{"jobs":[null]}"#] {
            assert!(parse(&source, body).is_err(), "{body}");
        }
        for (key, value) in [
            ("shortcode", json!("")),
            ("shortcode", json!("a/b")),
            ("shortcode", json!(12)),
            ("title", json!(null)),
            ("city", json!({"name":"Chicago"})),
            ("state", json!("bad\nvalue")),
            ("title", json!("x".repeat(513))),
        ] {
            let mut job = workable_job();
            job[key] = value;
            assert!(parse(&source, &workable_body(job)).is_err(), "{key}");
        }
        let job = workable_job();
        assert!(
            parse(
                &source,
                &json!({"jobs":[job.clone(),job.clone()]}).to_string()
            )
            .is_err()
        );
        assert!(
            parse(
                &source,
                &json!({"jobs":vec![job; MAX_RECORDS + 1]}).to_string()
            )
            .is_err()
        );
        assert!(parse(&source, &" ".repeat(256 * 1024 + 1)).is_err());
    }
    #[test]
    fn workable_rejects_unsafe_or_unrelated_public_destinations() {
        let source = Source::command("workable demo").unwrap();
        for url in [
            "http://apply.workable.com/j/AB12CD",
            "https://apply.workable.com/j/OTHER",
            "https://apply.workable.com/other/j/AB12CD/",
            "https://apply.workable.com/demo/j/AB12CD/apply/",
            "https://apply.workable.com/j/AB12CD?redirect=https://evil.invalid",
            "https://apply.workable.com/j/AB12CD#fragment",
            "https://apply.workable.com:8443/j/AB12CD",
            "https://user@apply.workable.com/j/AB12CD",
            "https://apply.workable.com.evil.invalid/j/AB12CD",
            "https://other.workable.com/jobs/123",
            "https://demo.workable.com/redirect",
            "https://demo.workable.com/jobs/a/b",
            "https://evil.invalid/job",
            "javascript:alert(1)",
        ] {
            let mut job = workable_job();
            job["url"] = json!(url);
            // A valid shortlink must not rescue an unsafe supplied listing URL.
            assert!(parse(&source, &workable_body(job)).is_err(), "{url}");
        }
    }
    #[test]
    fn ashby_public_source_is_bounded_listed_and_canonical() {
        let source = Source::command("ashby synthetic-board").unwrap();
        assert_eq!(Source::from_url(&source.url), Some(source.clone()));
        let job = json!({"title":"Synthetic Rust engineer","jobUrl":"https://jobs.ashbyhq.com/synthetic-board/job-1","location":"Remote","isListed":true});
        let body = |jobs: Value| json!({"apiVersion":"1","jobs":jobs}).to_string();
        assert_eq!(
            parse(&source, &body(json!([job.clone()]))).unwrap()[0].external_id,
            "job-1"
        );
        let mut unlisted = job.clone();
        unlisted["isListed"] = json!(false);
        assert!(parse(&source, &body(json!([unlisted]))).unwrap().is_empty());
        assert!(parse(&source, &body(json!([job.clone(), job.clone()]))).is_err());
        assert!(parse(&source, &body(json!(vec![job.clone(); 201]))).is_err());
        for bad in [
            "https://jobs.ashbyhq.com/other/job-1",
            "https://evil.invalid/synthetic-board/job-1",
            "https://jobs.ashbyhq.com/synthetic-board/job-1?redirect=x",
        ] {
            let mut bad_job = job.clone();
            bad_job["jobUrl"] = json!(bad);
            assert!(parse(&source, &body(json!([bad_job]))).is_err());
        }
        let mut missing = job.clone();
        missing.as_object_mut().unwrap().remove("isListed");
        assert!(parse(&source, &body(json!([missing]))).is_err());
        assert!(Source::from_url(&(source.url + "?includeCompensation=true")).is_none());
    }

    #[test]
    fn descriptions_are_plain_bounded_scoped_and_latest_only() {
        let (path, mut state) = fixture("description");
        let job = |desc: Value| json!({"apiVersion":"1","jobs":[{"title":"Engineer","jobUrl":"https://jobs.ashbyhq.com/synthetic/job-1","isListed":true,"descriptionPlain":desc}]});
        let run = completed_fixture(
            &mut state,
            "/jobs ashby synthetic",
            &job(json!("Rust and SQL required.\nRemote.")),
        );
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let first = store.source_records(0).unwrap().remove(0);
        assert_eq!(
            first.description.as_deref(),
            Some("Rust and SQL required.\nRemote.")
        );
        assert!(!first.description_excerpt);
        assert!(store.source_records(1).unwrap().is_empty());
        let run = completed_fixture(
            &mut state,
            "/jobs ashby synthetic",
            &job(json!("é".repeat(3000))),
        );
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let second = store.source_records(0).unwrap().remove(0);
        assert_eq!(first.id, second.id);
        assert_ne!(first.run, second.run);
        assert_eq!(second.description.unwrap().len(), 4096);
        assert!(second.description_excerpt);
        let run = completed_fixture(&mut state, "/jobs ashby synthetic", &job(Value::Null));
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        assert!(store.source_records(0).unwrap()[0].description.is_none());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn ashby_enters_existing_approval_and_source_record_pipeline() {
        let (path, mut state) = fixture("ashby");
        let body = json!({"apiVersion":"1","jobs":[{"title":"Synthetic Engineer","jobUrl":"https://jobs.ashbyhq.com/synthetic/job-1","isListed":true}]});
        let run = completed_fixture(&mut state, "/jobs ashby synthetic", &body);
        let store = state.store.as_mut().unwrap();
        assert!(store.save_source(1, &run).is_err());
        store.save_source(0, &run).unwrap();
        assert!(store.save_source(0, &run).is_err());
        let records = store.source_records(0).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].title, "Synthetic Engineer");
        assert!(store.source_records(1).unwrap().is_empty());
        drop(state);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn strict_sources_and_payloads() {
        for raw in [
            "greenhouse ../x",
            "lever a/b",
            "lever a?x=1",
            "unknown demo",
            "lever demo extra",
        ] {
            assert!(Source::command(raw).is_none(), "{raw}");
        }
        for raw in [
            "http://api.lever.co/v0/postings/demo?mode=json",
            "https://api.lever.co/v0/postings/demo?mode=json&x=1",
            "https://api.lever.co.evil.example/v0/postings/demo?mode=json",
        ] {
            assert!(Source::from_url(raw).is_none());
        }
        let gh = Source::command("greenhouse demo").unwrap();
        assert_eq!(Source::from_url(&gh.url), Some(gh.clone()));
        let one = json!({"id":1,"title":"Engineer","location":{"name":"Remote"},"absolute_url":"https://example.com/job"});
        assert_eq!(
            parse(&gh, &json!({"jobs":[one.clone()]}).to_string()).unwrap()[0].external_id,
            "1"
        );
        assert!(parse(&gh, &json!({"jobs":[one.clone(),one]}).to_string()).is_err());
        let lever = Source::command("lever-eu demo").unwrap();
        assert_eq!(parse(&lever,&json!([{"id":"a-b","text":"Developer","categories":{},"hostedUrl":"https://example.com/j"}]).to_string()).unwrap()[0].location,"");
        assert!(
            parse(
                &lever,
                &json!([{"id":"a","text":"x","hostedUrl":"javascript:alert(1)"}]).to_string()
            )
            .is_err()
        );
        assert!(parse(&gh, "{\"jobs\":[]}").unwrap().is_empty());
    }
    fn fixture(label: &str) -> (std::path::PathBuf, crate::app::State) {
        let path = std::env::temp_dir().join(format!(
            "tara-records-{label}-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        (path, state)
    }
    fn completed_fixture(state: &mut crate::app::State, command: &str, json: &Value) -> Run {
        let chat = state.current().id;
        state.draft_for(chat).replace_text(command);
        assert!(state.send_draft());
        let run = state.runs[0].clone();
        assert_eq!(run.status, Status::AwaitingApproval);
        assert!(state.store.as_mut().unwrap().save_source(0, &run).is_err());
        state.decide_run(&run, runs::Decision::Approve);
        let store = state.store.as_mut().unwrap();
        let runs::Execution::Tool {
            run: claimed,
            claim,
        } = store.execute_run().unwrap()
        else {
            panic!("expected a tool claim")
        };
        assert_eq!(claimed.id, run.id);
        let result = format!(
            "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{}",
            run.payload, json
        );
        assert!(
            store
                .finish_run(run.id, &claim, &Ok(result), false)
                .unwrap()
        );
        store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap()
    }
    #[test]
    fn candidate_resume_and_application_draft_are_versioned_scoped_and_restart_safe() {
        let (path, mut state) = fixture("job-prep");
        let posting = json!({"id":17,"title":"Engineer","location":{"name":"Remote"},"absolute_url":"https://example.com/job"});
        let run = completed_fixture(
            &mut state,
            "/jobs greenhouse demo",
            &json!({"jobs":[posting]}),
        );
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let record = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; crate::job_store::LABELS.len()] = Default::default();
        assert!(store.save_candidate(None, facts.clone()).is_err());
        facts[0] = "Synthetic Candidate".into();
        facts[2] = "Rust".into();
        store.save_candidate(None, facts.clone()).unwrap();
        let v1 = store.job_snapshot(0).unwrap().candidate.unwrap().id;
        store.save_candidate(Some(v1), facts.clone()).unwrap();
        assert_eq!(store.job_snapshot(0).unwrap().candidate.unwrap().id, v1);
        facts[2] = "Rust, SQLite".into();
        store.save_candidate(Some(v1), facts.clone()).unwrap();
        assert!(store.save_candidate(Some(v1), facts.clone()).is_err());
        let v2 = store.job_snapshot(0).unwrap().candidate.unwrap().id;
        assert!(v2 > v1);
        // Only an explicitly imported, owner-matched local text file may be used.
        let resume_path = path.with_extension("resume.txt");
        std::fs::write(&resume_path, "Synthetic resume, no personal information").unwrap();
        store
            .import_library(0, crate::library::read(&resume_path, false).unwrap())
            .unwrap();
        let file = store.library(0).unwrap()[0].id;
        assert!(store.select_job_resume(1, file).is_err());
        store.select_job_resume(0, file).unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap();
        assert!(resume.available);
        assert!(store.job_snapshot(1).unwrap().resume.is_none());
        assert!(store.prepare_job(0, &record, v1, resume.id).is_err());
        assert!(store.prepare_job(1, &record, v2, resume.id).is_err());
        let mut fake = record.clone();
        fake.url = "https://example.invalid/changed".into();
        assert!(store.prepare_job(0, &fake, v2, resume.id).is_err());
        store.prepare_job(0, &record, v2, resume.id).unwrap();
        assert!(store.prepare_job(0, &record, v2, resume.id).is_err());
        let draft = store.job_snapshot(0).unwrap().drafts.remove(0);
        assert_eq!(draft.status, crate::jobs::Status::Queued);
        assert_eq!(draft.source_run, run.id);
        assert_eq!(draft.candidate_version, v2);
        assert_eq!(draft.resume_version, resume.id);
        assert!(store.job_snapshot(1).unwrap().drafts.is_empty());
        assert!(store.cancel_job(1, &draft).is_err());
        // Removing the library file invalidates the current resume reference, but
        // preserves the draft and its immutable historical IDs.
        store.remove_library(0, file).unwrap();
        assert!(!store.job_snapshot(0).unwrap().resume.unwrap().available);
        drop(state);
        // Simulate a populated 5719a1f workspace before the additive field migration.
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("DROP TABLE job_field_reviews;").unwrap();
        drop(db);
        let mut state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = state.store.as_mut().unwrap();
        let saved = store.job_snapshot(0).unwrap();
        assert_eq!(saved.candidate.unwrap().facts, facts);
        assert!(!saved.resume.unwrap().available);
        assert_eq!(saved.drafts, vec![draft.clone()]);
        assert_eq!(store.runs().unwrap().len(), 1);
        store.cancel_job(0, &draft).unwrap();
        assert!(store.cancel_job(0, &draft).is_err());
        drop(state);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        assert_eq!(
            state
                .store
                .as_ref()
                .unwrap()
                .job_snapshot(0)
                .unwrap()
                .drafts[0]
                .status,
            crate::jobs::Status::Cancelled
        );
        drop(state);
        let _ = std::fs::remove_file(&resume_path);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn saved_job_match_inspection_exact_source_candidate_visibility_and_scope() {
        use crate::{job_match as m, job_store as j};
        let (path, mut state) = fixture("match-evidence");
        let run = completed_fixture(
            &mut state,
            "/jobs lever demo",
            &json!([{"id":"fixture","text":"Rust Engineer","descriptionPlain":"Rust, SQL and C++.","categories":{},"hostedUrl":"https://example.com/job"}]),
        );
        let chat = state.current().id;
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let record = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; j::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Candidate".into();
        facts[2] = "Rust, SQL; C++; rust; Python".into();
        store.save_candidate(None, facts.clone()).unwrap();
        let candidate = j::candidate(store.connection()).unwrap().unwrap();
        let e = m::inspect(store.connection(), 0, chat, &record, candidate.id).unwrap();
        assert_eq!(
            e.rows
                .iter()
                .map(|r| (r.skill.as_str(), r.evidence))
                .collect::<Vec<_>>(),
            [
                ("Rust", m::Coverage::Both),
                ("SQL", m::Coverage::Description),
                ("C++", m::Coverage::Description),
                ("Python", m::Coverage::NotFound)
            ]
        );
        assert!(m::inspect(store.connection(), 1, chat, &record, candidate.id).is_err());
        assert!(m::inspect(store.connection(), 0, chat + 1, &record, candidate.id).is_err());
        store
            .connection()
            .execute(
                "UPDATE source_job_descriptions SET body='Python' WHERE record_id=?",
                [record.id],
            )
            .unwrap();
        let tampered = store.source_records(0).unwrap().remove(0);
        assert!(m::inspect(store.connection(), 0, chat, &tampered, candidate.id).is_err());
        store
            .connection()
            .execute(
                "UPDATE source_job_descriptions SET body=? WHERE record_id=?",
                params![record.description, record.id],
            )
            .unwrap();
        assert_eq!(
            m::inspect(store.connection(), 0, chat, &record, candidate.id).unwrap(),
            e
        );
        store
            .intelligence_write(|tx| {
                crate::job_saved::set(tx, 0, &record, Default::default(), true)
            })
            .unwrap();
        assert!(m::inspect(store.connection(), 0, chat, &record, candidate.id).is_err());
        let v = crate::job_saved::list(store.connection(), 0).unwrap()[&record.id];
        store
            .intelligence_write(|tx| crate::job_saved::set(tx, 0, &record, v, false))
            .unwrap();
        facts[2] = "Python".into();
        store.save_candidate(Some(candidate.id), facts).unwrap();
        assert!(m::inspect(store.connection(), 0, chat, &record, candidate.id).is_err());
        let current = j::candidate(store.connection()).unwrap().unwrap();
        assert_eq!(
            m::inspect(store.connection(), 0, chat, &record, current.id)
                .unwrap()
                .rows[0]
                .evidence,
            m::Coverage::NotFound
        );
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn reviewed_job_visibility_exact_scope_observation_and_replay() {
        use crate::{job_saved as v, job_store as j};
        let (path, mut state) = fixture("job-visibility-review");
        let run = completed_fixture(
            &mut state,
            "/jobs lever demo",
            &json!([{"id":"fixture","text":"Engineer","categories":{},"hostedUrl":"https://example.com/job"}]),
        );
        let chat = state.current().id;
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let record = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; j::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Candidate".into();
        store.save_candidate(None, facts).unwrap();
        let version = store.job_snapshot(0).unwrap().candidate.unwrap().id;
        let resume_path = path.with_extension("resume.txt");
        std::fs::write(&resume_path, "Synthetic resume").unwrap();
        store
            .import_library(0, crate::library::read(&resume_path, false).unwrap())
            .unwrap();
        let file = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, file).unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap().id;
        store.prepare_job(0, &record, version, resume).unwrap();
        let draft = store.job_snapshot(0).unwrap().drafts.remove(0);
        assert!(
            v::preview(
                store.connection(),
                1,
                chat,
                &record,
                v::Visibility::default(),
                true
            )
            .is_err()
        );
        assert!(
            v::preview(
                store.connection(),
                0,
                chat + 1,
                &record,
                v::Visibility::default(),
                true
            )
            .is_err()
        );
        state.open_library();
        state.review_job_visibility(0, &record, v::Visibility::default(), true);
        let (old, token, _) = state.job_visibility_review.clone().unwrap();
        assert!(v::visible(state.store.as_ref().unwrap().connection(), 0, record.id).unwrap());
        state.confirm_job_visibility("wrong");
        assert!(state.job_visibility_review.is_some());
        state.job_visibility_review.as_mut().unwrap().2 = std::time::Instant::now();
        state.confirm_job_visibility(&token);
        assert!(state.job_visibility_review.is_none());
        state.review_job_visibility(0, &record, v::Visibility::default(), true);
        let token = state.job_visibility_review.as_ref().unwrap().1.clone();
        state.show_chat();
        state.open_library();
        state.confirm_job_visibility(&token);
        assert!(v::visible(state.store.as_ref().unwrap().connection(), 0, record.id).unwrap());
        state.review_job_visibility(0, &record, v::Visibility::default(), true);
        let token = state.job_visibility_review.as_ref().unwrap().1.clone();
        state.confirm_job_visibility(&token);
        let store = state.store.as_mut().unwrap();
        assert!(!v::visible(store.connection(), 0, record.id).unwrap());
        assert_eq!(store.job_snapshot(0).unwrap().drafts, [draft.clone()]);
        assert_eq!(store.source_records(0).unwrap(), [record.clone()]);
        let current = v::list(store.connection(), 0).unwrap()[&record.id];
        let restore = v::preview(store.connection(), 0, chat, &record, current, false).unwrap();
        store
            .intelligence_write(|tx| v::confirm(tx, 0, chat, &restore))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| v::confirm(tx, 0, chat, &old))
                .is_err()
        );
        let before = v::list(store.connection(), 0).unwrap()[&record.id];
        let pending = v::preview(store.connection(), 0, chat, &record, before, true).unwrap();
        store.connection().execute("UPDATE source_observations SET title='Changed fixture observation' WHERE record_id=?",[record.id]).unwrap();
        assert!(
            store
                .intelligence_write(|tx| v::confirm(tx, 0, chat, &pending))
                .is_err()
        );
        store
            .connection()
            .execute(
                "UPDATE source_observations SET title=? WHERE record_id=?",
                rusqlite::params![record.title, record.id],
            )
            .unwrap();
        drop(state);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = state.store.as_ref().unwrap();
        assert!(v::visible(store.connection(), 0, record.id).unwrap());
        assert_eq!(store.job_snapshot(0).unwrap().drafts, [draft]);
        assert_eq!(store.source_records(0).unwrap(), [record]);
        assert_eq!(store.runs().unwrap().len(), 1);
        drop(state);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(resume_path).unwrap();
    }
    #[test]
    fn job_data_rights_exact_review_and_dependency_fences() {
        use crate::job_store::{self as j, RemovalKind as K};
        let (path, mut state) = fixture("job-rights");
        let run = completed_fixture(
            &mut state,
            "/jobs lever demo",
            &json!([{"id":"fixture","text":"Engineer","categories":{},"hostedUrl":"https://example.com/job"}]),
        );
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let source = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; j::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Candidate".into();
        store.save_candidate(None, facts.clone()).unwrap();
        let first = store.job_snapshot(0).unwrap().candidate.unwrap().id;
        let stale = j::removal(store.connection(), 0, K::CandidateHistory).unwrap();
        facts[0] = "Updated Candidate".into();
        store.save_candidate(Some(first), facts).unwrap();
        assert!(
            store
                .intelligence_write(|tx| j::remove_reviewed(tx, 0, &stale))
                .is_err()
        );
        let version = store.job_snapshot(0).unwrap().candidate.unwrap().id;
        let resume_path = path.with_extension("resume.txt");
        std::fs::write(&resume_path, "Synthetic resume").unwrap();
        store
            .import_library(0, crate::library::read(&resume_path, false).unwrap())
            .unwrap();
        let file = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, file).unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap();
        store.prepare_job(0, &source, version, resume.id).unwrap();
        let d = store.job_snapshot(0).unwrap().drafts.remove(0);
        assert!(j::removal(store.connection(), 0, K::CandidateHistory).is_err());
        assert!(j::removal(store.connection(), 0, K::ResumeSelections).is_err());
        assert!(j::removal(store.connection(), 0, K::CancelledDraft(d.id)).is_err());
        store.cancel_job(0, &d).unwrap();
        let r = j::removal(store.connection(), 0, K::CancelledDraft(d.id)).unwrap();
        assert!(
            store
                .intelligence_write(|tx| j::remove_reviewed(tx, 1, &r))
                .is_err()
        );
        store
            .intelligence_write(|tx| j::remove_reviewed(tx, 0, &r))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| j::remove_reviewed(tx, 0, &r))
                .is_err()
        );
        for kind in [K::ResumeSelections, K::CandidateHistory] {
            let r = j::removal(store.connection(), 0, kind).unwrap();
            store
                .intelligence_write(|tx| j::remove_reviewed(tx, 0, &r))
                .unwrap();
        }
        drop(state);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = state.store.as_ref().unwrap();
        let snap = store.job_snapshot(0).unwrap();
        assert!(snap.candidate.is_none() && snap.resume.is_none() && snap.drafts.is_empty());
        assert_eq!(store.library(0).unwrap()[0].id, file);
        assert_eq!(store.source_records(0).unwrap()[0], source);
        assert_eq!(store.runs().unwrap().len(), 1);
        drop(state);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(resume_path).unwrap();
    }
    #[test]
    fn job_recovery_rebinds_exact_inputs_and_clears_prior_review() {
        use crate::job_store::{self as j, FieldAction as A};
        let (path, mut state) = fixture("job-recovery");
        let run = completed_fixture(
            &mut state,
            "/jobs lever demo",
            &json!([{"id":"fixture","text":"Engineer","categories":{},"hostedUrl":"https://example.com/job"}]),
        );
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let source = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; j::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Candidate".into();
        store.save_candidate(None, facts.clone()).unwrap();
        let v1 = store.job_snapshot(0).unwrap().candidate.unwrap().id;
        let resume_path = path.with_extension("resume.txt");
        std::fs::write(&resume_path, "Synthetic resume").unwrap();
        store
            .import_library(0, crate::library::read(&resume_path, false).unwrap())
            .unwrap();
        let file = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, file).unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap();
        store.prepare_job(0, &source, v1, resume.id).unwrap();
        let draft = |s: &crate::storage::Store| s.job_snapshot(0).unwrap().drafts.remove(0);
        let d = draft(store);
        assert!(j::recovery(store.connection(), 0, &d).is_err());
        store
            .change_job_fields(
                0,
                &d,
                A::Add {
                    key: "Name".into(),
                    required: true,
                },
            )
            .unwrap();
        let d = draft(store);
        store
            .change_job_fields(
                0,
                &d,
                A::Answer {
                    key: "Name".into(),
                    answer: "Old answer".into(),
                },
            )
            .unwrap();
        let d = draft(store);
        store
            .change_job_fields(0, &d, A::Confirm { key: "Name".into() })
            .unwrap();
        let d = draft(store);
        store.change_job_fields(0, &d, A::Review).unwrap();
        let old = draft(store);
        assert!(old.field_review.reviewed);
        facts[0] = "Revised synthetic candidate".into();
        store.save_candidate(Some(v1), facts.clone()).unwrap();
        let reviewed = j::recovery(store.connection(), 0, &old).unwrap();
        assert!(
            store
                .intelligence_write(|tx| j::recover(tx, 1, &reviewed))
                .is_err()
        );
        store
            .intelligence_write(|tx| j::recover(tx, 0, &reviewed))
            .unwrap();
        let now = draft(store);
        assert!(now.field_review.fields.is_empty() && !now.field_review.reviewed);
        assert!(now.field_review.revision > old.field_review.revision);
        assert_ne!(now.candidate_version, old.candidate_version);
        assert!(
            store
                .intelligence_write(|tx| j::recover(tx, 0, &reviewed))
                .is_err()
        );
        store.cancel_job(0, &now).unwrap();
        let cancelled = draft(store);
        let r = j::recovery(store.connection(), 0, &cancelled).unwrap();
        store
            .intelligence_write(|tx| j::recover(tx, 0, &r))
            .unwrap();
        drop(state);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let s = state.store.as_ref().unwrap();
        assert_eq!(draft(s).status, crate::jobs::Status::Queued);
        assert_eq!(
            s.connection()
                .query_row("SELECT count(*) FROM job_preparation_revisions", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap(),
            2
        );
        drop(state);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(resume_path).unwrap();
    }
    #[test]
    fn profile_copy_is_exact_scoped_unconfirmed_and_never_overwrites() {
        use crate::job_store::{FieldAction as A, profile_fact};
        let (path, mut state) = fixture("profile-copy");
        let run = completed_fixture(
            &mut state,
            "/jobs lever demo",
            &json!([{"id":"fixture","text":"Engineer","categories":{},"hostedUrl":"https://example.com/job"}]),
        );
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let source = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; crate::job_store::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Candidate".into();
        facts[2] = "Rust".into();
        store.save_candidate(None, facts.clone()).unwrap();
        let profile = store.job_snapshot(0).unwrap().candidate.unwrap();
        assert!(profile_fact("Are you authorized to work?", &profile).is_none());
        assert!(profile_fact("Email", &profile).is_none());
        let resume_path = path.with_extension("resume.txt");
        std::fs::write(&resume_path, "Synthetic resume").unwrap();
        store
            .import_library(0, crate::library::read(&resume_path, false).unwrap())
            .unwrap();
        let file = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, file).unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap();
        store
            .prepare_job(0, &source, profile.id, resume.id)
            .unwrap();
        let draft = |store: &crate::storage::Store| store.job_snapshot(0).unwrap().drafts.remove(0);
        let d = draft(store);
        store
            .change_job_fields(
                0,
                &d,
                A::Add {
                    key: "Full name".into(),
                    required: true,
                },
            )
            .unwrap();
        let d = draft(store);
        let copy = |value: &str| A::CopyProfileFact {
            key: "Full name".into(),
            candidate_version: profile.id,
            expected: value.into(),
        };
        assert!(
            store
                .change_job_fields(1, &d, copy("Synthetic Candidate"))
                .is_err()
        );
        assert!(
            store
                .change_job_fields(0, &d, copy("Invented name"))
                .is_err()
        );
        store
            .change_job_fields(0, &d, copy("Synthetic Candidate"))
            .unwrap();
        let d = draft(store);
        assert_eq!(
            d.field_review.fields[0].answer.as_deref(),
            Some("Synthetic Candidate")
        );
        assert!(!d.field_review.fields[0].confirmed);
        assert!(!d.field_review.reviewed);
        assert!(
            store
                .change_job_fields(0, &d, copy("Synthetic Candidate"))
                .is_err()
        );
        assert!(store.change_job_fields(0, &d, A::Review).is_err());
        store
            .change_job_fields(
                0,
                &d,
                A::Confirm {
                    key: "Full name".into(),
                },
            )
            .unwrap();
        let d = draft(store);
        store.change_job_fields(0, &d, A::Review).unwrap();
        assert!(draft(store).field_review.reviewed);
        drop(state);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(resume_path).unwrap();
    }
    #[test]
    fn durable_manual_fields_require_confirmations_and_reject_stale_snapshots() {
        use crate::job_store::FieldAction as A;
        let (path, mut state) = fixture("job-fields");
        let run = completed_fixture(
            &mut state,
            "/jobs lever demo",
            &json!([{"id":"fixture","text":"Engineer","categories":{},"hostedUrl":"https://example.com/job"}]),
        );
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &run).unwrap();
        let source = store.source_records(0).unwrap().remove(0);
        let mut facts: [String; crate::job_store::LABELS.len()] = Default::default();
        facts[0] = "Synthetic Candidate".into();
        store.save_candidate(None, facts.clone()).unwrap();
        let candidate = store.job_snapshot(0).unwrap().candidate.unwrap().id;
        let resume_path = path.with_extension("resume.txt");
        std::fs::write(&resume_path, "Synthetic resume").unwrap();
        store
            .import_library(0, crate::library::read(&resume_path, false).unwrap())
            .unwrap();
        let file = store.library(0).unwrap()[0].id;
        store.select_job_resume(0, file).unwrap();
        let resume = store.job_snapshot(0).unwrap().resume.unwrap().id;
        store.prepare_job(0, &source, candidate, resume).unwrap();
        let draft = |store: &crate::storage::Store| store.job_snapshot(0).unwrap().drafts.remove(0);
        let original = draft(store);
        let inputs = store.job_snapshot(0).unwrap();
        let profile = inputs.candidate.unwrap();
        let resume_snapshot = inputs.resume.unwrap();
        use crate::job_store::pinned_inputs_match;
        assert!(pinned_inputs_match(
            &original,
            Some(&profile),
            Some(&resume_snapshot),
            std::slice::from_ref(&source)
        ));
        let mut changed_profile = profile.clone();
        changed_profile.id += 1;
        assert!(!pinned_inputs_match(
            &original,
            Some(&changed_profile),
            Some(&resume_snapshot),
            std::slice::from_ref(&source)
        ));
        let mut unavailable_resume = resume_snapshot.clone();
        unavailable_resume.available = false;
        assert!(!pinned_inputs_match(
            &original,
            Some(&profile),
            Some(&unavailable_resume),
            std::slice::from_ref(&source)
        ));
        let mut new_source = source.clone();
        new_source.run += 1;
        assert!(!pinned_inputs_match(
            &original,
            Some(&profile),
            Some(&resume_snapshot),
            &[new_source]
        ));
        assert!(store.change_job_fields(0, &original, A::Review).is_err());
        let add = |key: &str, required| A::Add {
            key: key.into(),
            required,
        };
        assert!(
            store
                .change_job_fields(1, &original, add("Experience", true))
                .is_err()
        );
        assert!(
            store
                .change_job_fields(0, &original, add("", true))
                .is_err()
        );
        store
            .change_job_fields(0, &original, add("Experience", true))
            .unwrap();
        let first = draft(store);
        assert_eq!(first.field_review.missing(), 1);
        assert!(
            store
                .change_job_fields(0, &original, add("Stale", true))
                .is_err()
        );
        assert!(
            store
                .change_job_fields(0, &first, add("experience", false))
                .is_err()
        );
        assert!(store.change_job_fields(0, &first, A::Review).is_err());
        let confirm = |key: &str| A::Confirm { key: key.into() };
        let answer = |key: &str, value: &str| A::Answer {
            key: key.into(),
            answer: value.into(),
        };
        assert!(
            store
                .change_job_fields(0, &first, confirm("Experience"))
                .is_err()
        );
        assert!(
            store
                .change_job_fields(0, &first, answer("Experience", &"x".repeat(2049)))
                .is_err()
        );
        store
            .change_job_fields(0, &first, answer("Experience", "Three years"))
            .unwrap();
        let unconfirmed = draft(store);
        assert_eq!(unconfirmed.field_review.missing(), 1);
        assert!(store.change_job_fields(0, &unconfirmed, A::Review).is_err());
        store
            .change_job_fields(0, &unconfirmed, confirm("Experience"))
            .unwrap();
        let confirmed = draft(store);
        assert!(confirmed.field_review.ready());
        store
            .change_job_fields(0, &confirmed, add("Portfolio", false))
            .unwrap();
        let optional = draft(store);
        assert!(optional.field_review.ready());
        store
            .change_job_fields(0, &optional, answer("Portfolio", "https://example.invalid"))
            .unwrap();
        let optional_answer = draft(store);
        assert!(!optional_answer.field_review.ready());
        assert!(
            store
                .change_job_fields(0, &optional_answer, A::Review)
                .is_err()
        );
        store
            .change_job_fields(0, &optional_answer, confirm("Portfolio"))
            .unwrap();
        let ready = draft(store);
        store.change_job_fields(0, &ready, A::Review).unwrap();
        let reviewed = draft(store);
        assert!(reviewed.field_review.reviewed);
        assert!(store.change_job_fields(0, &reviewed, A::Review).is_err());
        assert!(
            store
                .change_job_fields(0, &reviewed, confirm("Portfolio"))
                .is_err()
        );
        assert!(store.cancel_job(0, &ready).is_err());
        assert!(store.job_snapshot(1).unwrap().drafts.is_empty());
        drop(state);
        let mut state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = state.store.as_mut().unwrap();
        assert_eq!(draft(store), reviewed);
        store
            .change_job_fields(0, &reviewed, answer("Experience", "Four years"))
            .unwrap();
        let changed = draft(store);
        assert!(!changed.field_review.reviewed);
        assert_eq!(changed.field_review.missing(), 1);
        store
            .change_job_fields(0, &changed, confirm("Experience"))
            .unwrap();
        let ready_again = draft(store);
        // A new candidate revision prevents a final local review of pinned old inputs.
        facts[2] = "New skills".into();
        store.save_candidate(Some(candidate), facts).unwrap();
        assert!(store.change_job_fields(0, &ready_again, A::Review).is_err());
        store.remove_library(0, file).unwrap();
        assert!(store.change_job_fields(0, &ready_again, A::Review).is_err());
        store.cancel_job(0, &ready_again).unwrap();
        let cancelled = draft(store);
        assert_eq!(cancelled.status, crate::jobs::Status::Cancelled);
        assert!(
            store
                .change_job_fields(0, &cancelled, add("Extra", true))
                .is_err()
        );
        assert_eq!(store.runs().unwrap().len(), 1);
        drop(state);
        let _ = std::fs::remove_file(&resume_path);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn job_storage_additive_migration_preserves_existing_source_observations() {
        let (path, mut state) = fixture("job-migration");
        let run = completed_fixture(
            &mut state,
            "/jobs lever demo",
            &json!([{"id":"fixture","text":"Engineer","categories":{},"hostedUrl":"https://example.com/job"}]),
        );
        state.store.as_mut().unwrap().save_source(0, &run).unwrap();
        let records = state.store.as_ref().unwrap().source_records(0).unwrap();
        drop(state);
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("DROP TABLE job_candidate_extractions; DROP TABLE job_field_reviews; DROP TABLE job_application_drafts; DROP TABLE job_resume_versions; DROP TABLE job_candidate_versions;").unwrap();
        drop(db);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = state.store.as_ref().unwrap();
        assert_eq!(store.source_records(0).unwrap(), records);
        assert!(store.job_snapshot(0).unwrap().candidate.is_none());
        assert!(store.job_snapshot(0).unwrap().drafts.is_empty());
        drop(state);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn owned_records_are_atomic_deduplicated_and_preserve_observations() {
        let (path, mut state) = fixture("dedup");
        let posting = json!({"id":17,"title":"Engineer","location":{"name":"Remote"},"absolute_url":"https://example.com/job"});
        let first = completed_fixture(
            &mut state,
            "/jobs greenhouse demo",
            &json!({"jobs":[posting.clone()]}),
        );
        let store = state.store.as_mut().unwrap();
        assert!(store.save_source(1, &first).is_err());
        let mut altered = first.clone();
        altered.payload.push_str("?different");
        assert!(store.save_source(0, &altered).is_err());
        assert_eq!(store.save_source(0, &first).unwrap(), 1);
        assert!(store.save_source(0, &first).is_err());
        let id = store.source_records(0).unwrap()[0].id;
        let mut changed = posting.clone();
        changed["title"] = json!("Senior Engineer");
        let second = completed_fixture(
            &mut state,
            "/jobs greenhouse demo",
            &json!({"jobs":[changed]}),
        );
        let store = state.store.as_mut().unwrap();
        assert_eq!(store.save_source(0, &second).unwrap(), 1);
        let rec = store.source_records(0).unwrap();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].id, id);
        assert_eq!(rec[0].title, "Senior Engineer");
        assert_eq!(rec[0].run, second.id);
        assert_eq!(rec[0].source, second.payload);
        assert!(store.source_records(1).unwrap().is_empty());
        let bad = completed_fixture(
            &mut state,
            "/jobs greenhouse demo",
            &json!({"jobs":[posting,{"id":18,"title":"missing destination"}]}),
        );
        let store = state.store.as_mut().unwrap();
        assert!(store.save_source(0, &bad).is_err());
        let c = store.connection();
        assert_eq!(
            c.query_row("SELECT count(*) FROM source_observations", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM source_batches", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        drop(state);
        let store = crate::storage::Store::open(&path).unwrap();
        assert_eq!(store.source_records(0).unwrap()[0].id, id);
        assert_eq!(store.saved_sources(0).unwrap().len(), 2);
        assert_eq!(
            store
                .connection()
                .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                    .get::<_, i64>(
                    0
                ))
                .unwrap(),
            0
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn older_sources_saved_later_do_not_replace_newer_observations() {
        let (path, mut state) = fixture("order");
        let p = |title: &str| json!({"jobs":[{"id":17,"title":title,"location":{"name":"Remote"},"absolute_url":"https://example.com/job"}]});
        let first = completed_fixture(&mut state, "/jobs greenhouse demo", &p("Older"));
        let second = completed_fixture(&mut state, "/jobs greenhouse demo", &p("Newer"));
        let store = state.store.as_mut().unwrap();
        store.save_source(0, &second).unwrap();
        store.save_source(0, &first).unwrap();
        assert_eq!(store.source_records(0).unwrap()[0].title, "Newer");
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn same_second_out_of_order_completion_uses_event_sequence() {
        let (path, mut state) = fixture("completion-order");
        let chat = state.current().id;
        state.draft_for(chat).replace_text("/jobs greenhouse demo");
        assert!(state.send_draft());
        let lower = state.runs[0].clone();
        state.draft_for(chat).replace_text("/jobs greenhouse demo");
        assert!(state.send_draft());
        let higher = state.runs[0].clone();
        assert!(lower.id < higher.id);
        let store = state.store.as_mut().unwrap();
        for (proposal, title) in [(&higher, "Completed first"), (&lower, "Completed last")] {
            store
                .decide_run(0, proposal, runs::Decision::Approve)
                .unwrap();
            let runs::Execution::Tool { run, claim } = store.execute_run().unwrap() else {
                panic!("expected tool claim")
            };
            assert_eq!(run.id, proposal.id);
            let body = json!({"jobs":[{"id":17,"title":title,"location":{"name":"Remote"},"absolute_url":"https://example.com/job"}]});
            let result = format!(
                "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{body}",
                run.payload
            );
            assert!(
                store
                    .finish_run(run.id, &claim, &Ok(result), false)
                    .unwrap()
            );
        }
        // Deterministic fixture: both completion times share the same second.
        store.connection().execute("UPDATE agent_run_events SET recorded_at='2026-12-11 00:00:00' WHERE event='completed'",[]).unwrap();
        let all = store.runs().unwrap();
        for id in [lower.id, higher.id] {
            store
                .save_source(0, all.iter().find(|r| r.id == id).unwrap())
                .unwrap();
        }
        let records = store.source_records(0).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].run, lower.id);
        assert_eq!(records[0].title, "Completed last");
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
}
