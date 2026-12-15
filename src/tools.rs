//! Explicitly reviewed local tools. No model output is executable.
//! MCP is a restricted 2025-11-25 Streamable HTTP client for trusted loopback
//! servers. No credentials, arbitrary command execution, redirects, or sampling.
use crate::runs::Operation;
use reqwest::{Client, Url};
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicU8, Ordering},
    time::Duration,
};
const LIMIT: usize = 256 * 1024;
const VERSION: &str = "2025-11-25";
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub fn website(raw: &str) -> Option<Url> {
    if raw.len() > 4096 || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let u = Url::parse(raw).ok()?;
    (u.scheme() == "https"
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then_some(u)
}
fn public_web(raw: &str) -> Option<Url> {
    let u = website(raw)?;
    let host = u.host_str()?;
    // DNS-name HTTPS only. No IP literals, custom ports, fragment, or
    // credentials. DNS results will be checked and pinned before the request.
    if u.port_or_known_default() != Some(443)
        || u.fragment().is_some()
        || host.parse::<std::net::IpAddr>().is_ok()
        || host.contains(['[', ']', ':'])
        || !host.contains('.')
        || host.ends_with(".local")
        || host.ends_with(".localhost")
    {
        return None;
    }
    Some(u)
}
/// Exact registered website destination identity. URL parser normalizes
/// IDNA, case and IP literals; DNS trailing dots do not create new identities.
pub(crate) fn website_host(op: Operation, raw: &str) -> Option<String> {
    let url = match op {
        Operation::OpenWebsite => website(raw)?,
        Operation::FetchWebsite => public_web(raw)?,
        _ => return None,
    };
    let host = url.host_str()?.trim_end_matches('.');
    (!host.is_empty() && host.len() <= 253).then(|| host.to_owned())
}
fn public_v4(ip: std::net::Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    // Conservative exclusion of non-global, documentation, benchmarking,
    // multicast, link-local, private and carrier-grade ranges.
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && (b == 168 || b == 0 || b == 88 && c == 99))
        || (a == 198 && (b == 18 || b == 19 || b == 51 && c == 100))
        || (a == 203 && b == 0 && c == 113))
}
async fn public_text(mut response: reqwest::Response) -> Result<String, String> {
    if !response.status().is_success() {
        return Err(format!(
            "Website HTTP {}; no completed retrieval.",
            response.status().as_u16()
        ));
    }
    let media = response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    if !matches!(media, "text/plain" | "text/html" | "application/json") {
        return Err("Website returned unsupported media. Text, HTML and JSON only.".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Website retrieval interrupted.")?
    {
        if chunk.len() > LIMIT.saturating_sub(bytes.len()) {
            return Err("Website exceeds the 256 KiB text limit.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(bytes).map_err(|_| "Website is not valid UTF-8 text.")?;
    if text.trim().is_empty() {
        return Err("Website returned no text.".into());
    }
    Ok(text)
}
async fn fetch_public(raw: &str, dispatch: &AtomicU8) -> Result<String, String> {
    use std::net::{SocketAddr, ToSocketAddrs};
    let url =
        public_web(raw).ok_or("Only public DNS-name HTTPS websites on port 443 are supported.")?;
    let host = url.host_str().unwrap().to_owned();
    let lookup = host.clone();
    let addresses = tokio::time::timeout(
        Duration::from_secs(8),
        tokio::task::spawn_blocking(move || {
            (lookup.as_str(), 443)
                .to_socket_addrs()
                .map(|v| v.collect::<Vec<_>>())
        }),
    )
    .await
    .map_err(|_| "DNS timed out.")?
    .map_err(|_| "DNS worker failed.")?
    .map_err(|_| "Could not resolve website.")?;
    let mut pinned = Vec::new();
    for address in addresses {
        if let SocketAddr::V4(v) = address {
            if !public_v4(*v.ip()) {
                return Err("Website resolved to a nonpublic address; retrieval blocked.".into());
            }
            pinned.push(address);
        }
    }
    if pinned.is_empty() || pinned.len() > 32 {
        return Err("No supported bounded public IPv4 destination.".into());
    }
    // No environment proxy, credential headers, redirect or connection to
    // a second DNS result. TLS still verifies the original DNS hostname.
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(&host, &pinned)
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| "Could not initialize website reader.")?;
    dispatch.store(1, Ordering::Release);
    let response = client
        .get(url.clone())
        .header("Accept", "text/plain, text/html, application/json")
        .header("Accept-Encoding", "identity")
        .header("User-Agent", "T.A.R.A/0.1 approved public text reader")
        .send()
        .await
        .map_err(|_| "Website request failed; outcome unknown.")?;
    let body = public_text(response).await?;
    Ok(format!(
        "Source: {url}\nUntrusted retrieved text (not rendered or executed):\n{body}"
    ))
}
fn endpoint(raw: &str) -> Option<Url> {
    let u = Url::parse(raw).ok()?;
    (u.scheme() == "http"
        && u.host_str() == Some("127.0.0.1")
        && u.port().is_some()
        && u.path() == "/mcp"
        && u.username().is_empty()
        && u.password().is_none()
        && u.query().is_none()
        && u.fragment().is_none())
    .then_some(u)
}
pub(crate) fn app_id(value: &str) -> Option<&'static str> {
    match value {
        "calculator" => Some("org.gnome.Calculator"),
        "text-editor" => Some("org.gnome.TextEditor"),
        "files" => Some("org.gnome.Nautilus"),
        _ => None,
    }
}
pub fn valid_definition(tool: &Value) -> bool {
    // Typed SDK validation is additive. Keep the full raw reviewed definition,
    // including extensions that a typed roundtrip might discard.
    serde_json::from_value::<rmcp::model::Tool>(tool.clone()).is_ok()
        && tool.is_object()
        && tool["name"].as_str().is_some_and(valid_tool_name)
        && tool["inputSchema"].is_object()
        && tool["inputSchema"]["type"] == "object"
        && tool.to_string().len() <= 3072
}
pub(crate) fn valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-/".contains(&c))
}
fn mcp_payload(raw: &str) -> Option<(Url, String, Value, Option<Value>)> {
    let mut v: Value = serde_json::from_str(raw).ok()?;
    if v.get("cache_policy").is_some() {
        v = crate::search::cache_transport(&v)?.0;
    }
    let o = v.as_object()?;
    if o.len() != 3 && o.len() != 4 {
        return None;
    }
    let url = match endpoint(v["endpoint"].as_str()?) {
        Some(u) => u,
        None if v["endpoint"].as_str() == Some(crate::composio_rest::REST_ENDPOINT) => {
            Url::parse(crate::composio_rest::REST_ENDPOINT).ok()?
        }
        None => return None,
    };
    let name = v["name"].as_str()?;
    if !valid_tool_name(name) || !v["arguments"].is_object() {
        return None;
    }
    if url.as_str() == crate::composio_rest::REST_ENDPOINT
        && !crate::composio_adapter::rest_definition_matches(
            name,
            &v["arguments"],
            o.get("definition"),
        )
    {
        return None;
    }
    let definition = if let Some(def) = o.get("definition") {
        if !valid_definition(def) || def["name"] != name {
            return None;
        }
        Some(def.clone())
    } else {
        if o.len() != 3 {
            return None;
        }
        None
    };
    Some((url, name.into(), v["arguments"].clone(), definition))
}
/// Use the same validated transport parser for restriction identity as execution,
/// including cache-wrapped calls. Never perform discovery or network I/O here.
pub(crate) fn mcp_endpoint(op: Operation, raw: &str) -> Option<String> {
    match op {
        Operation::McpList => endpoint(raw).map(|v| v.to_string()),
        Operation::McpCall => mcp_payload(raw).map(|(v, _, _, _)| v.to_string()),
        _ => None,
    }
}
pub(crate) fn mcp_identity(raw: &str) -> Option<(String, String)> {
    mcp_payload(raw).map(|(url, name, _, _)| (url.to_string(), name))
}
fn delegate_payload(raw: &str) -> Option<(i64, i64, &str)> {
    let (target, task) = raw.split_once(' ')?;
    let (bot, chat) = target.split_once('/')?;
    let (bot, chat) = (bot.parse::<i64>().ok()?, chat.parse::<i64>().ok()?);
    let task = task.trim();
    (bot >= 0 && chat >= 0 && !task.is_empty() && task.len() <= 3000).then_some((bot, chat, task))
}
// Raw proposal and exact stored snapshot use the same recipient identity.
pub(crate) fn delegate_identity(raw: &str) -> Option<(i64, i64)> {
    if let Some((bot, chat, _)) = delegate_payload(raw) {
        return Some((bot, chat));
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    if v.as_object()?.len() != 3 {
        return None;
    }
    let bot = v["recipient_bot"].as_i64()?;
    let chat = v["recipient_chat"].as_i64()?;
    let task = v["task"].as_str()?;
    (bot >= 0 && chat >= 0 && !task.is_empty() && task.trim() == task && task.len() <= 3000)
        .then_some((bot, chat))
}
pub fn valid(op: Operation, raw: &str) -> bool {
    match op {
        Operation::ReadLibrary => raw.parse::<i64>().is_ok_and(|id| id > 0),
        Operation::OpenWebsite => website(raw).is_some(),
        Operation::FetchWebsite => public_web(raw).is_some(),
        Operation::OpenApp => app_id(raw).is_some(),
        Operation::McpList => endpoint(raw).is_some(),
        Operation::McpCall => mcp_payload(raw).is_some(),
        Operation::Delegate => delegate_payload(raw).is_some(),
        _ => false,
    }
}
fn digest(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn library(
    tx: &rusqlite::Transaction<'_>,
    bot: i64,
    id: i64,
) -> rusqlite::Result<(String, Vec<u8>)> {
    tx.query_row(
        "SELECT name,body FROM local_library WHERE id=? AND bot_id=? AND kind='text'",
        rusqlite::params![id, bot],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}
pub fn snapshot(
    tx: &rusqlite::Transaction<'_>,
    bot: i64,
    op: Operation,
    raw: &str,
) -> rusqlite::Result<String> {
    if !valid(op, raw) {
        return Err(invalid());
    }
    Ok(match op {
        Operation::ReadLibrary => {
            let id = raw.parse::<i64>().map_err(|_| invalid())?;
            let (name, bytes) = library(tx, bot, id)?;
            json!({"id":id,"name":name,"sha256":digest(&bytes)}).to_string()
        }
        Operation::Delegate => {
            let (target, chat, task) = delegate_payload(raw).ok_or_else(invalid)?;
            if target == bot || !crate::runs::owner_exists(tx, target, chat)? {
                return Err(invalid());
            }
            json!({"recipient_bot":target,"recipient_chat":chat,"task":task}).to_string()
        }
        Operation::OpenWebsite => website(raw).ok_or_else(invalid)?.to_string(),
        Operation::FetchWebsite => public_web(raw).ok_or_else(invalid)?.to_string(),
        Operation::McpList => endpoint(raw).ok_or_else(invalid)?.to_string(),
        Operation::McpCall => {
            let (url, name, args, definition) = mcp_payload(raw).ok_or_else(invalid)?;
            let mut payload = json!({"endpoint":url.as_str(),"name":name,"arguments":args});
            if let Some(def) = definition {
                payload["definition"] = def;
            }
            let original: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
            if let Some(policy) = original.get("cache_policy") {
                payload["cache_policy"] = policy.clone();
            }
            payload.to_string()
        }
        _ => raw.to_owned(),
    })
}
/// Atomically read an immutable imported snapshot or create an awaiting recipient
/// proposal. The delegate transfers only the explicitly approved task text.
pub fn local(
    tx: &rusqlite::Transaction<'_>,
    run: &crate::runs::Run,
) -> rusqlite::Result<Option<String>> {
    let v: Value = serde_json::from_str(&run.payload).map_err(|_| invalid())?;
    match run.operation {
        Operation::ReadLibrary => {
            let id = v["id"].as_i64().ok_or_else(invalid)?;
            let Ok((name, bytes)) = library(tx, run.bot, id) else {
                return Ok(None);
            };
            if v["name"] != name
                || v["sha256"] != digest(&bytes)
                || bytes.len() > crate::library::MAX_TEXT
            {
                return Ok(None);
            }
            Ok(String::from_utf8(bytes).ok())
        }
        Operation::Delegate => {
            let bot = v["recipient_bot"].as_i64().ok_or_else(invalid)?;
            let chat = v["recipient_chat"].as_i64().ok_or_else(invalid)?;
            let task = v["task"].as_str().ok_or_else(invalid)?;
            if bot == run.bot || !crate::runs::owner_exists(tx, bot, chat)? {
                return Ok(None);
            }
            let child = crate::runs::insert_proposal(tx, bot, chat, Operation::Reason, task, None)?;
            crate::coordinator::link_handoff(tx, run, &child)?;
            Ok(Some(format!(
                "Recipient agent #{bot}, conversation #{chat}: proposal #{} awaits separate approval. No private source context transferred.",
                child.id
            )))
        }
        _ => Err(invalid()),
    }
}
/// Explicit native save-picker export. Never replace an existing file/link.
pub fn export_new(path: &std::path::Path, body: &str) -> Result<(), String> {
    export_bytes_new(path, body.as_bytes())
}
pub fn export_bytes_new(path: &std::path::Path, body: &[u8]) -> Result<(), String> {
    use std::io::Write;
    if body.len() > 2 * 1024 * 1024 {
        return Err("Export exceeds the local 2 MiB limit.".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Could not create a new file. Existing files are never overwritten.")?;
    file.write_all(body)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Export failed; the newly created file may be incomplete.".into())
}
/// G3 execution seam: an approved OpenWebsite runs in the isolated
/// bubblewrap browser worker (exact-origin egress allowlist,
/// deny-by-default proxy, custody ledger, marker receipt), never the
/// system launcher / user default browser. Settings are reloaded and
/// the exact origin revalidated at execution, so a staging-time pin
/// cannot survive an allowlist, review or sandbox change between
/// stage and approve (TOCTOU). Any failure is fail-closed: no
/// fallback launch exists on this path.
fn dispatch_open_website(payload: &str, dispatch: &AtomicU8) -> Result<String, String> {
    let settings = crate::browser_dispatch::browser_settings_path()
        .and_then(|path| crate::browser_dispatch::load_browser_settings(&path))?;
    dispatch_open_website_with(payload, &settings, dispatch, |cfg, action| {
        crate::browser_dispatch::dispatch_browser_action(cfg, action)
    })
}

fn dispatch_open_website_with<F>(
    payload: &str,
    settings: &crate::browser_dispatch::BrowserSettings,
    dispatch: &AtomicU8,
    run_worker: F,
) -> Result<String, String>
where
    F: FnOnce(
        &crate::browser_dispatch::BrowserDispatchConfig,
        &crate::browser_dispatch::BrowserDispatchAction,
    ) -> Result<crate::browser_dispatch::BrowserDispatchStatus, String>,
{
    // Revalidate the approved payload itself: https only, no
    // credentials, query or fragment (exact staged destination).
    let url = website(payload)
        .filter(|u| u.query().is_none() && u.fragment().is_none())
        .ok_or("Invalid HTTPS destination.")?;
    let host = url.host_str().ok_or("Invalid HTTPS destination.")?;
    let origin = match url.port() {
        Some(port) => format!("https://{host}:{port}"),
        None => format!("https://{host}"),
    };
    let origin = crate::browser_worker::normalize_allowed_origin(&origin)
        .ok_or("denied: website origin is not an exact https origin (fail closed)")?;
    if !matches!(
        settings.config.worker.sandbox,
        crate::browser_worker::SandboxMode::Bubblewrap { .. }
    ) {
        return Err(
            "denied: open website requires the bubblewrap browser worker (fail closed); no website was opened."
                .into(),
        );
    }
    if !crate::browser_worker::origin_allowlisted(&settings.allowed_origins, &origin, url.as_str())
    {
        return Err(format!(
            "denied: origin {origin} is not in the browser egress allowlist at execution (fail closed); no website was opened."
        ));
    }
    let marker = settings
        .allowed_origin_markers
        .get(&origin)
        .ok_or_else(|| {
            format!(
                "denied: no result marker configured for {origin} (fail closed); no website was opened."
            )
        })?
        .clone();
    // Ephemeral per-run custody identity/profile; never the user
    // browser profile and no credential is read or passed. invoke()
    // carries no owner/bot/run id, so identity follows the existing
    // dispatch_from_settings convention ("owner") plus a unique
    // session; threading the real run id is a follow-up, not invented
    // here.
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let unique = format!(
        "{}-{}-{}",
        std::process::id(),
        stamp,
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let action = crate::browser_dispatch::BrowserDispatchAction {
        owner: "owner".into(),
        agent: "open-website".into(),
        session: format!("open-website-{unique}"),
        profile: format!("open-website-{unique}"),
        origin: origin.clone(),
        url: url.to_string(),
        marker,
    };
    // All denials above leave dispatch at 0 (nothing dispatched).
    // From here the worker claim/spawn is imminent and the outcome
    // may be unknown on error, so may_have_dispatched must be true.
    dispatch.store(1, Ordering::Release);
    let status = run_worker(&settings.config, &action)?;
    if !status.marker_found {
        return Err(format!(
            "Browser worker finished without the expected marker for {origin}; website outcome not verified. {}",
            status.ui_message
        ));
    }
    Ok(status.ui_message)
}

fn launch(op: Operation, payload: &str, dispatch: &AtomicU8) -> Result<String, String> {
    if op == Operation::OpenWebsite {
        return dispatch_open_website(payload, dispatch);
    }
    let (program, arg): (&str, String) = match op {
        Operation::OpenApp => (
            "/usr/bin/gtk-launch",
            app_id(payload)
                .ok_or("Unsupported desktop application.")?
                .into(),
        ),
        _ => return Err("Unsupported launcher.".into()),
    };
    use std::process::{Command, Stdio};
    let child = Command::new(program)
        .env_clear()
        .envs(crate::services::chatgpt::runtime::desktop_environment(
            std::env::vars_os(),
        ))
        .arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not start the approved desktop launcher.")?;
    dispatch.store(1, Ordering::Release);
    // A launch receipt only certifies process creation, not browser navigation,
    // page load, application readiness, or any remote action.
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(
        "System launcher started. Actual application readiness or website outcome is unverified."
            .into(),
    )
}
struct Session {
    client: Client,
    url: Url,
    id: Option<reqwest::header::HeaderValue>,
}
impl Session {
    async fn post(
        &self,
        body: Value,
        request_id: Option<u64>,
        dispatch: &AtomicU8,
    ) -> Result<(Value, Option<reqwest::header::HeaderValue>), String> {
        let mut request = self
            .client
            .post(self.url.clone())
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", VERSION)
            .json(&body);
        if let Some(id) = &self.id {
            request = request.header("Mcp-Session-Id", id);
        }
        dispatch.store(1, Ordering::Release);
        let mut response = request
            .send()
            .await
            .map_err(|_| "MCP transport failed; remote outcome unknown.")?;
        if !response.status().is_success() {
            return Err(format!(
                "MCP HTTP {}; remote outcome not established.",
                response.status().as_u16()
            ));
        }
        let mut session_headers = response.headers().get_all("Mcp-Session-Id").iter();
        let session = session_headers.next().cloned();
        if session_headers.next().is_some()
            || self
                .id
                .as_ref()
                .zip(session.as_ref())
                .is_some_and(|(a, b)| a != b)
        {
            return Err("MCP session identifier changed or repeated.".into());
        }

        if let Some(id) = &session
            && (id.as_bytes().len() > 256
                || id.as_bytes().is_empty()
                || !id.as_bytes().iter().all(|b| (0x21..=0x7e).contains(b)))
        {
            return Err("Invalid MCP session identifier.".into());
        }
        if request_id.is_none() {
            return if response.status().as_u16() == 202 {
                Ok((Value::Null, session))
            } else {
                Err("MCP notification not acknowledged.".into())
            };
        }
        let id = request_id.unwrap();
        let media = response
            .headers()
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "MCP reply interrupted.")?
        {
            if chunk.len() > LIMIT.saturating_sub(bytes.len()) {
                return Err("MCP response exceeds 256 KiB.".into());
            }
            bytes.extend_from_slice(&chunk);
            if media == "text/event-stream"
                && let Some(packet) = sse_reply(&bytes, id)?
            {
                return Ok((packet, session));
            }
        }
        if media != "application/json" {
            return Err("MCP response lacks a complete JSON-RPC result.".into());
        }
        let packet: Value =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid MCP JSON response.")?;
        Ok((rpc_result(packet, id)?, session))
    }
}
fn rpc_result(packet: Value, id: u64) -> Result<Value, String> {
    if packet["jsonrpc"] != "2.0"
        || packet["id"].as_u64() != Some(id)
        || packet.get("method").is_some()
    {
        return Err("Unexpected MCP message or server request.".into());
    }
    if packet.get("error").is_some() {
        return Err("MCP server reported an RPC error; side effects not assumed absent.".into());
    }
    packet
        .get("result")
        .cloned()
        .filter(Value::is_object)
        .ok_or_else(|| "MCP result missing.".into())
}
fn sse_reply(bytes: &[u8], id: u64) -> Result<Option<Value>, String> {
    // Only complete events; preserve split UTF-8 and CRLF. No server requests
    // or callbacks, and never execute instructions found in tool output.
    let text = match std::str::from_utf8(bytes) {
        Ok(v) => v,
        Err(e) if e.error_len().is_none() => return Ok(None),
        Err(_) => return Err("Invalid MCP UTF-8.".into()),
    };
    let normalized = text.replace("\r\n", "\n");
    let mut events = normalized.split("\n\n").peekable();
    while let Some(event) = events.next() {
        if events.peek().is_none() {
            break;
        }
        let data = event
            .lines()
            .filter_map(|line| {
                line.strip_prefix("data:")
                    .map(|v| v.strip_prefix(' ').unwrap_or(v))
            })
            .collect::<Vec<_>>()
            .join("\n");
        if data.is_empty() {
            continue;
        }
        let packet: Value = serde_json::from_str(&data).map_err(|_| "Invalid MCP event.")?;
        if packet.get("id").is_none() && packet.get("method").is_some() {
            continue;
        }
        return rpc_result(packet, id).map(Some);
    }
    Ok(None)
}
// The supported 2025-11-25 CallToolResult shape. Returned media and
// resource links remain inert JSON; no rendering, decoding to files or fetch.
fn optional_field(v: &Value, key: &str, check: impl FnOnce(&Value) -> bool) -> bool {
    v.get(key).is_none_or(check)
}
fn base64_data(v: &Value) -> bool {
    use base64::Engine;
    v.as_str()
        .is_some_and(|s| base64::engine::general_purpose::STANDARD.decode(s).is_ok())
}
fn annotations(v: &Value) -> bool {
    v.is_object()
        && optional_field(v, "audience", |a| {
            a.as_array().is_some_and(|a| {
                a.iter()
                    .all(|r| matches!(r.as_str(), Some("user" | "assistant")))
            })
        })
        && optional_field(v, "priority", |p| {
            p.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n))
        })
        && optional_field(v, "lastModified", Value::is_string)
}
fn uri(v: &Value) -> bool {
    v.as_str().is_some_and(|s| Url::parse(s).is_ok())
}
fn resource(v: &Value) -> bool {
    v.is_object()
        && uri(&v["uri"])
        && optional_field(v, "mimeType", Value::is_string)
        && optional_field(v, "_meta", Value::is_object)
        && match (v.get("text"), v.get("blob")) {
            (Some(text), None) => text.is_string(),
            (None, Some(blob)) => base64_data(blob),
            _ => false,
        }
}
fn content_block(v: &Value) -> bool {
    if !v.is_object()
        || !optional_field(v, "annotations", annotations)
        || !optional_field(v, "_meta", Value::is_object)
    {
        return false;
    }
    match v["type"].as_str() {
        Some("text") => v["text"].is_string(),
        Some("image" | "audio") => {
            base64_data(&v["data"]) && v["mimeType"].as_str().is_some_and(|s| !s.trim().is_empty())
        }
        Some("resource") => resource(&v["resource"]),
        Some("resource_link") => {
            uri(&v["uri"])
                && v["name"].is_string()
                && ["title", "description", "mimeType"]
                    .iter()
                    .all(|k| optional_field(v, k, Value::is_string))
                && optional_field(v, "size", |n| n.as_u64().is_some())
                && optional_field(v, "icons", |icons| {
                    icons.as_array().is_some_and(|items| {
                        items.iter().all(|icon| {
                            icon.is_object()
                                && uri(&icon["src"])
                                && optional_field(icon, "mimeType", Value::is_string)
                                && optional_field(icon, "sizes", |s| {
                                    s.as_array().is_some_and(|a| a.iter().all(Value::is_string))
                                })
                                && optional_field(icon, "theme", |t| {
                                    matches!(t.as_str(), Some("light" | "dark"))
                                })
                        })
                    })
                })
        }
        _ => false,
    }
}
fn validate_tool_result(result: &Value) -> Result<(), String> {
    if !result.is_object()
        || !optional_field(result, "isError", Value::is_boolean)
        || !optional_field(result, "structuredContent", Value::is_object)
        || !optional_field(result, "_meta", Value::is_object)
        || !result["content"]
            .as_array()
            .is_some_and(|items| items.iter().all(content_block))
    {
        return Err("Malformed MCP tool result; external effects may have occurred.".into());
    }
    if serde_json::from_value::<rmcp::model::CallToolResult>(result.clone()).is_err() {
        return Err("SDK rejected the MCP result; external effects may have occurred.".into());
    }
    if result["isError"] == true {
        return Err("MCP tool reported an error; inspect the server before retrying.".into());
    }
    Ok(())
}
// The official SDK owns the client lifecycle and request scheduling.
// The custom HTTP backend preserves raw reviewed schemas/results, rejects
// extra methods/recovery and applies the existing bounded wire reader.
mod sdk_transport {
    use super::*;
    use reqwest::header::{HeaderName, HeaderValue};
    use rmcp::{
        ClientLifecycleMode, ClientServiceExt,
        model::{
            CallToolRequestParams, CallToolResponse, ClientConfig, ClientJsonRpcMessage,
            PaginatedRequestParams, ProtocolVersion, ServerJsonRpcMessage,
        },
        transport::{
            StreamableHttpClientTransport,
            common::client_side_sse::NeverRetry,
            streamable_http_client::{
                SseError, StreamableHttpClient, StreamableHttpClientTransportConfig,
                StreamableHttpError, StreamableHttpPostResponse,
            },
        },
    };
    use std::{
        collections::{BTreeSet, HashMap},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };
    type Error = StreamableHttpError<std::io::Error>;
    fn fail() -> Error {
        Error::Client(std::io::Error::other(
            "Reviewed MCP wire rejected request or response",
        ))
    }
    struct Wire {
        session: Session,
        phase: u8,
        op: Operation,
        name: String,
        args: Value,
        definition: Option<Value>,
        catalog: Vec<Value>,
        names: BTreeSet<String>,
        cursors: BTreeSet<String>,
        cursor: Option<String>,
        pages: usize,
        size: usize,
        raw_result: Option<Value>,
        error: Option<String>,
    }
    #[derive(Clone)]
    struct Backend {
        wire: Arc<tokio::sync::Mutex<Wire>>,
        dispatch: Arc<AtomicU8>,
        stop: Arc<AtomicBool>,
    }
    impl Backend {
        async fn send(
            &self,
            uri: Arc<str>,
            message: ClientJsonRpcMessage,
            session: Option<Arc<str>>,
            auth: Option<String>,
            headers: HashMap<HeaderName, HeaderValue>,
        ) -> Result<StreamableHttpPostResponse, String> {
            let mut w = self.wire.lock().await;
            if self.stop.load(Ordering::Acquire)
                || uri.as_ref() != w.session.url.as_str()
                || auth.is_some()
                || session.as_deref() != w.session.id.as_ref().and_then(|s| s.to_str().ok())
                || headers
                    .get("mcp-protocol-version")
                    .is_some_and(|v| v != VERSION)
            {
                return Err("MCP session or destination changed.".into());
            }
            let mut body =
                serde_json::to_value(message).map_err(|_| "SDK request encoding rejected.")?;
            let method = body["method"]
                .as_str()
                .ok_or("Unrequested SDK message.")?
                .to_owned();
            let id = body["id"].as_u64();
            // SDK adds its own progress metadata. 2025-11-25 does not
            // require it; our one-shot wire deliberately supports no
            // progress callbacks or extra client capabilities.
            if matches!(method.as_str(), "tools/list" | "tools/call") {
                if let Some(params) = body.get_mut("params").and_then(Value::as_object_mut) {
                    if let Some(meta) = params.remove("_meta") {
                        if !meta.as_object().is_some_and(|m| {
                            m.iter().all(|(k, v)| match k.as_str() {
                                "progressToken" => {
                                    v.as_u64().is_some()
                                        || v.as_str().is_some_and(|s| {
                                            s.len() <= 128 && !s.chars().any(char::is_control)
                                        })
                                }
                                "io.modelcontextprotocol/protocolVersion" => v == VERSION,
                                "io.modelcontextprotocol/clientCapabilities" => v == &json!({}),
                                _ => false,
                            })
                        }) {
                            return Err("Unrequested SDK metadata rejected.".into());
                        }
                    }
                }
            }
            match method.as_str() {
                "initialize"
                    if w.phase == 0
                        && id.is_some()
                        && body["params"]["protocolVersion"] == VERSION
                        && body["params"]["capabilities"] == json!({}) =>
                {
                    w.phase = 1;
                }
                "notifications/initialized" if w.phase == 1 && id.is_none() => {
                    w.phase = 2;
                }
                "tools/list"
                    if w.phase == 2
                        && id.is_some()
                        && (w.op == Operation::McpList || w.definition.is_some())
                        && w.pages < 8
                        && (w.pages == 0 || w.cursor.is_some()) =>
                {
                    let expected = w
                        .cursor
                        .as_ref()
                        .map_or_else(|| json!({}), |c| json!({"cursor":c}));
                    if body.get("params").is_none() {
                        body["params"] = json!({});
                    }
                    if body["params"] != expected {
                        return Err("SDK pagination request changed.".into());
                    }
                    w.pages += 1;
                }
                "tools/call" if w.phase == 2 && w.op == Operation::McpCall && id.is_some() => {
                    if body["params"] != json!({"name":w.name,"arguments":w.args}) {
                        return Err(
                            "SDK call projection changed approved arguments; no call sent.".into(),
                        );
                    }
                    if w.definition.as_ref().is_some_and(|def| {
                        w.pages == 0 || w.cursor.is_some() || !w.catalog.iter().any(|t| t == def)
                    }) {
                        return Err("MCP definition changed or is missing. No tools/call sent; rediscover and review.".into());
                    }
                    w.phase = 3;
                }
                _ => return Err("Unrequested MCP SDK action or replay rejected.".into()),
            }
            if self.stop.load(Ordering::Acquire) {
                return Err("MCP operation stopped.".into());
            }
            let (raw, session) = w.session.post(body, id, &self.dispatch).await?;
            if method == "initialize" {
                if raw["protocolVersion"] != VERSION || !raw["capabilities"]["tools"].is_object() {
                    return Err("MCP protocol or tool capability is unsupported.".into());
                }
                w.session.id = session.clone();
            }
            if method == "notifications/initialized" {
                return Ok(StreamableHttpPostResponse::Accepted);
            }
            if method == "tools/list" {
                let list = raw["tools"].as_array().ok_or("Invalid MCP catalog page.")?;
                for t in list {
                    if !valid_definition(t)
                        || w.catalog.len() >= 64
                        || !w.names.insert(t["name"].as_str().unwrap().to_owned())
                    {
                        return Err("Invalid, duplicated or oversized MCP tool catalog.".into());
                    }
                    w.size += t.to_string().len();
                    if w.size > LIMIT - 1024 {
                        return Err("Combined MCP catalog exceeds response limit.".into());
                    }
                    w.catalog.push(t.clone());
                }
                w.cursor = match raw.get("nextCursor") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(c))
                        if !c.is_empty()
                            && c.len() <= 512
                            && !c.chars().any(char::is_control)
                            && w.cursors.insert(c.clone()) =>
                    {
                        Some(c.clone())
                    }
                    _ => return Err("Invalid or repeated MCP pagination cursor.".into()),
                };
            }
            if method == "tools/call" {
                validate_tool_result(&raw)?;
                w.raw_result = Some(raw.clone());
            }
            let packet: ServerJsonRpcMessage = serde_json::from_value(
                json!({"jsonrpc":"2.0","id":id.ok_or("Missing SDK request ID.")?,"result":raw}),
            )
            .map_err(|_| "SDK rejected raw reply.")?;
            Ok(StreamableHttpPostResponse::Json(
                packet,
                session.and_then(|v| v.to_str().ok().map(str::to_owned)),
            ))
        }
    }
    impl StreamableHttpClient for Backend {
        type Error = std::io::Error;
        async fn post_message(
            &self,
            uri: Arc<str>,
            message: ClientJsonRpcMessage,
            session_id: Option<Arc<str>>,
            auth_header: Option<String>,
            custom_headers: HashMap<HeaderName, HeaderValue>,
        ) -> Result<StreamableHttpPostResponse, Error> {
            match self
                .send(uri, message, session_id, auth_header, custom_headers)
                .await
            {
                Ok(v) => Ok(v),
                Err(e) => {
                    self.wire.lock().await.error = Some(e);
                    Err(fail())
                }
            }
        }
        async fn delete_session(
            &self,
            _: Arc<str>,
            _: Arc<str>,
            _: Option<String>,
            _: HashMap<HeaderName, HeaderValue>,
        ) -> Result<(), Error> {
            Err(Error::ServerDoesNotSupportDeleteSession)
        }
        async fn get_stream(
            &self,
            _: Arc<str>,
            _: Option<Arc<str>>,
            _: Option<String>,
            _: Option<String>,
            _: HashMap<HeaderName, HeaderValue>,
        ) -> Result<futures::stream::BoxStream<'static, Result<sse_stream::Sse, SseError>>, Error>
        {
            Err(Error::ServerDoesNotSupportSse)
        }
    }
    // Closing/cancelling this outer request fences the SDK's worker; no
    // subsequent wire dispatch is allowed even if a service future survives.
    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    pub async fn run(
        op: Operation,
        url: Url,
        name: String,
        args: Value,
        definition: Option<Value>,
        dispatch: Arc<AtomicU8>,
    ) -> Result<String, String> {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "Could not initialize MCP transport.")?;
        let stop = Arc::new(AtomicBool::new(false));
        let _guard = Stop(stop.clone());
        let need_list = op == Operation::McpList || definition.is_some();
        let wire = Arc::new(tokio::sync::Mutex::new(Wire {
            session: Session {
                client,
                url: url.clone(),
                id: None,
            },
            phase: 0,
            op,
            name: name.clone(),
            args: args.clone(),
            definition,
            catalog: Vec::new(),
            names: BTreeSet::new(),
            cursors: BTreeSet::new(),
            cursor: None,
            pages: 0,
            size: 0,
            raw_result: None,
            error: None,
        }));
        let backend = Backend {
            wire: wire.clone(),
            dispatch,
            stop: stop.clone(),
        };
        let mut cfg = StreamableHttpClientTransportConfig::with_uri(url.as_str().to_owned())
            .max_concurrent_requests(1)
            .max_json_response_size(LIMIT)
            .max_sse_event_size(LIMIT)
            .max_error_response_size(0)
            .reinit_on_expired_session(false);
        cfg.retry_config = Arc::new(NeverRetry::default());
        let transport = StreamableHttpClientTransport::with_client(backend, cfg);
        let result = tokio::time::timeout(Duration::from_secs(55), async {
            let service = ClientConfig::default()
                .with_protocol_version(ProtocolVersion::V_2025_11_25)
                .serve_with_lifecycle(transport, ClientLifecycleMode::Initialize)
                .await
                .map_err(|_| "SDK initialization failed.")?;
            let result = async {
                if need_list {
                    let mut cursor = None;
                    for i in 0..8 {
                        let page = service
                            .list_tools(Some(PaginatedRequestParams::default().with_cursor(cursor)))
                            .await
                            .map_err(|_| "SDK catalog request failed.")?;
                        cursor = page.next_cursor;
                        if cursor.is_none() {
                            break;
                        }
                        if i == 7 {
                            return Err(
                                "MCP catalog exceeds eight pages; no partial catalog used.",
                            );
                        }
                    }
                    if op == Operation::McpList {
                        return Ok(json!({"tools":wire.lock().await.catalog}).to_string());
                    }
                }
                let params = CallToolRequestParams::new(name)
                    .with_arguments(args.as_object().ok_or("Invalid MCP arguments.")?.clone());
                let r = service
                    .call_tool_once(params)
                    .await
                    .map_err(|_| "SDK tool call failed; no automatic retry.")?;
                if !matches!(r, CallToolResponse::Complete(_)) {
                    return Err("Unsupported SDK follow-up result.");
                }
                wire.lock()
                    .await
                    .raw_result
                    .as_ref()
                    .map(Value::to_string)
                    .ok_or("Raw MCP reply unavailable.")
            }
            .await;
            stop.store(true, Ordering::Release);
            let _ = tokio::time::timeout(Duration::from_secs(2), service.cancel()).await;
            result
        })
        .await;
        match result {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(wire
                .lock()
                .await
                .error
                .clone()
                .unwrap_or_else(|| e.to_owned())),
            Err(_) => Err("MCP deadline exceeded; no automatic retry.".into()),
        }
    }
}
pub async fn invoke(
    op: Operation,
    payload: &str,
    dispatch: &std::sync::Arc<AtomicU8>,
) -> Result<String, String> {
    if op == Operation::FetchWebsite {
        return fetch_public(payload, dispatch).await;
    }
    if op == Operation::OpenWebsite {
        let payload = payload.to_owned();
        let dispatch = dispatch.clone();
        return tokio::task::spawn_blocking(move || dispatch_open_website(&payload, &dispatch))
            .await
            .map_err(|_| "Browser worker task failed; website outcome unknown.".to_string())?;
    }
    if op == Operation::OpenApp {
        return launch(op, payload, dispatch);
    }
    let (url, name, args, definition) = match op {
        Operation::McpList => (
            endpoint(payload).ok_or("Invalid local MCP endpoint.")?,
            String::new(),
            Value::Null,
            None,
        ),
        Operation::McpCall => mcp_payload(payload).ok_or("Invalid MCP call.")?,
        _ => return Err("Unregistered tool.".into()),
    };
    if url.as_str() == crate::composio_adapter::OFFLINE_FIXTURE_ENDPOINT {
        return Err("Synthetic Composio identity is not a network endpoint.".into());
    }
    if url.as_str() == crate::composio_rest::REST_ENDPOINT {
        if op != Operation::McpCall {
            return Err("Composio REST identity is read-call only.".into());
        }
        return crate::composio_rest::execute_payload(payload, dispatch).await;
    }
    sdk_transport::run(op, url, name, args, definition, dispatch.clone()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g3_settings(
        allowed: &[&str],
        markers: &[(&str, &str)],
        bubblewrap: bool,
    ) -> crate::browser_dispatch::BrowserSettings {
        crate::browser_dispatch::BrowserSettings {
            config: crate::browser_dispatch::BrowserDispatchConfig {
                ledger_path: std::path::PathBuf::from("/tmp/g3-test-ledger.db"),
                worker: crate::browser_worker::WorkerConfig {
                    chromium: std::path::PathBuf::from("/opt/chromium/chrome"),
                    profile_root: std::path::PathBuf::from("/tmp/g3-test-profiles"),
                    expected_manifest_sha256: "a".repeat(64),
                    manifest_public_key_hex: "b".repeat(64),
                    manifest_signature_hex: "c".repeat(128),
                    signer_epoch: 1,
                    sandbox: if bubblewrap {
                        crate::browser_worker::SandboxMode::Bubblewrap {
                            bwrap: std::path::PathBuf::from("/usr/bin/bwrap"),
                        }
                    } else {
                        crate::browser_worker::SandboxMode::Chromium
                    },
                    allowed_origins: allowed.iter().map(|s| s.to_string()).collect(),
                    max_dom_bytes: 1024,
                    timeout: Duration::from_secs(5),
                },
                allowed_origins: allowed.iter().map(|s| s.to_string()).collect(),
            },
            allowed_origins: allowed.iter().map(|s| s.to_string()).collect(),
            allowed_origin_markers: markers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            fixture_origin: "https://127.0.0.1".into(),
            fixture_url: "http://127.0.0.1:18134/fixture".into(),
            fixture_marker: "M".into(),
        }
    }

    fn g3_status(marker_found: bool) -> crate::browser_dispatch::BrowserDispatchStatus {
        crate::browser_dispatch::BrowserDispatchStatus {
            state: if marker_found {
                "completed".into()
            } else {
                "completed-marker-missing".into()
            },
            generation: 1,
            marker_found,
            exit_code: Some(0),
            ui_message: format!(
                "Browser worker: marker_found={marker_found}, result_digest=0123456789ab; no credential used."
            ),
        }
    }

    #[test]
    fn g3_pinned_origin_reroutes_to_worker_and_requires_marker() {
        let settings = g3_settings(
            &["https://example.com"],
            &[("https://example.com", "Example Domain")],
            true,
        );
        let dispatch = AtomicU8::new(0);
        let seen = std::cell::RefCell::new(None);
        let out = dispatch_open_website_with(
            "https://example.com/",
            &settings,
            &dispatch,
            |_cfg, action| {
                *seen.borrow_mut() = Some((
                    action.origin.clone(),
                    action.url.clone(),
                    action.marker.clone(),
                    action.profile.clone(),
                ));
                Ok(g3_status(true))
            },
        )
        .unwrap();
        assert!(out.contains("marker_found=true"), "{out}");
        assert_eq!(dispatch.load(Ordering::Acquire), 1);
        let (origin, url, marker, profile) = seen.into_inner().unwrap();
        assert_eq!(origin, "https://example.com");
        assert_eq!(url, "https://example.com/");
        assert_eq!(marker, "Example Domain");
        assert!(profile.starts_with("open-website-"), "{profile}");
    }

    #[test]
    fn g3_unpinned_origin_denied_at_execution_no_spawn() {
        // Includes the stage->approve mutation case: origin pinned at
        // staging, allowlist empty by execution time.
        for allowed in [&["https://example.com"][..], &[][..]] {
            let settings = g3_settings(allowed, &[], true);
            let dispatch = AtomicU8::new(0);
            let err = dispatch_open_website_with(
                "https://example.org/",
                &settings,
                &dispatch,
                |_cfg, _action| panic!("worker must not spawn for unpinned origin"),
            )
            .unwrap_err();
            assert!(err.contains("allowlist"), "{err}");
            assert_eq!(dispatch.load(Ordering::Acquire), 0);
        }
    }

    #[test]
    fn g3_non_bubblewrap_or_missing_marker_fails_closed_no_spawn() {
        let no_bwrap = g3_settings(
            &["https://example.com"],
            &[("https://example.com", "Example Domain")],
            false,
        );
        let no_marker = g3_settings(&["https://example.com"], &[], true);
        for settings in [&no_bwrap, &no_marker] {
            let dispatch = AtomicU8::new(0);
            let err = dispatch_open_website_with(
                "https://example.com/",
                settings,
                &dispatch,
                |_cfg, _action| panic!("worker must not spawn when fail-closed"),
            )
            .unwrap_err();
            assert!(err.contains("fail closed"), "{err}");
            assert_eq!(dispatch.load(Ordering::Acquire), 0);
        }
    }

    #[test]
    fn g3_marker_missing_is_failure_not_completion() {
        let settings = g3_settings(
            &["https://example.com"],
            &[("https://example.com", "Example Domain")],
            true,
        );
        let dispatch = AtomicU8::new(0);
        let err = dispatch_open_website_with(
            "https://example.com/",
            &settings,
            &dispatch,
            |_cfg, _action| Ok(g3_status(false)),
        )
        .unwrap_err();
        assert!(err.contains("without the expected marker"), "{err}");
        // Worker did dispatch: outcome-unknown semantics stay set.
        assert_eq!(dispatch.load(Ordering::Acquire), 1);
    }

    #[test]
    fn g3_invalid_payloads_denied_before_worker() {
        let settings = g3_settings(
            &["https://example.com"],
            &[("https://example.com", "Example Domain")],
            true,
        );
        for bad in [
            "http://example.com/",
            "https://user:pass@example.com/",
            "https://example.com/?q=1",
            "https://example.com/#frag",
            "https://sub.example.com/",
            "https://example.com:8443/",
        ] {
            let dispatch = AtomicU8::new(0);
            assert!(
                dispatch_open_website_with(bad, &settings, &dispatch, |_cfg, _action| {
                    panic!("worker must not spawn for {bad}")
                })
                .is_err(),
                "{bad}"
            );
            assert_eq!(dispatch.load(Ordering::Acquire), 0, "{bad}");
        }
    }
    #[test]
    fn sdk_projection_never_replaces_exact_raw_review() {
        let raw =
            json!({"name":"fixture","inputSchema":{"type":"object"},"futureExtension":{"value":7}});
        assert!(valid_definition(&raw));
        let typed: rmcp::model::Tool = serde_json::from_value(raw.clone()).unwrap();
        assert_ne!(serde_json::to_value(typed).unwrap(), raw);
        assert!(validate_tool_result(&json!({"content":[],"resultType":"inputRequired"})).is_err());
        assert!(!valid_definition(
            &json!({"name":"fixture","inputSchema":{"type":"object"},"description":12})
        ));
    }
    #[test]
    fn public_reader_blocks_private_network_and_non_https_targets() {
        for raw in [
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://localhost/",
            "http://example.com/",
            "https://example.com:444/",
            "https://thing.local/",
            "https://user@example.com/",
            "https://example.com/#fragment",
        ] {
            assert!(public_web(raw).is_none(), "{raw}");
        }
        assert!(public_web("https://example.com/").is_some());
        for ip in [
            "0.0.0.0",
            "10.0.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "198.18.0.1",
            "192.0.2.1",
            "203.0.113.1",
            "224.1.1.1",
        ] {
            assert!(!public_v4(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_v4("93.184.216.34".parse().unwrap()));
    }
    #[test]
    fn exported_results_never_overwrite_existing_files() {
        let root = std::env::temp_dir().join(format!("tara-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let path = root.join("result.txt");
        export_new(&path, "approved fixture").unwrap();
        assert!(export_new(&path, "overwrite").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "approved fixture");
        #[cfg(unix)]
        {
            let link = root.join("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(export_new(&link, "overwrite").is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn destinations_and_rpc_are_strict() {
        for bad in [
            "file:///tmp/x",
            "javascript:alert(1)",
            "http://example.com",
            "https://user:password@example.com",
            "https://example.com/\n",
        ] {
            assert!(website(bad).is_none());
        }
        for bad in [
            "http://localhost:123/mcp",
            "http://127.0.0.1/mcp",
            "http://127.0.0.1:123/other",
            "http://127.0.0.1:123/mcp?secret=1",
            "http://169.254.169.254:80/mcp",
        ] {
            assert!(endpoint(bad).is_none());
        }
        assert!(endpoint("http://127.0.0.1:12345/mcp").is_some());
        assert!(!valid(Operation::OpenApp, "sh -c echo"));
        assert!(rpc_result(json!({"jsonrpc":"2.0","id":3,"result":{}}), 2).is_err());
        assert!(
            sse_reply(b"data: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n", 2)
                .unwrap()
                .is_none()
        );
        assert!(
            sse_reply(b"data: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n\n", 2)
                .unwrap()
                .is_some()
        );
    }
    #[test]
    fn bound_mcp_call_rechecks_definition_before_sending() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        for (changed, paged, duplicate, failure) in [
            (false, false, false, 0),
            (true, false, false, 0),
            (false, true, false, 0),
            (true, true, false, 0),
            (false, true, true, 0),
            (false, false, false, 404),
            (false, false, false, 307),
            (false, false, false, 413),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let def = json!({"name":"echo","description":"Fixture","inputSchema":{"type":"object"},"futureExtension":{"revision":7}});
            let definition = def.clone();
            let worker = std::thread::spawn(move || {
                let count = if changed || duplicate { 3 } else { 4 } + usize::from(paged);
                listener.set_nonblocking(true).unwrap();
                for i in 0..count {
                    let deadline = std::time::Instant::now() + Duration::from_secs(4);
                    let (mut socket, _) = loop {
                        match listener.accept() {
                            Ok(v) => break v,
                            Err(e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    && std::time::Instant::now() < deadline =>
                            {
                                std::thread::sleep(Duration::from_millis(10))
                            }
                            Err(e) => panic!("Fixture did not receive expected request {i}: {e}"),
                        }
                    };
                    socket.set_nonblocking(false).unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(4)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut socket);
                    let mut length = 0;
                    let mut line = String::new();
                    loop {
                        line.clear();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                            length = n.trim().parse().unwrap();
                        }
                    }
                    let mut bytes = vec![0; length];
                    reader.read_exact(&mut bytes).unwrap();
                    let v: Value = serde_json::from_slice(&bytes).unwrap();
                    let method = v["method"].as_str().unwrap();
                    let result = match i {
                        0 => {
                            assert_eq!(method, "initialize");
                            json!({"protocolVersion":VERSION,"capabilities":{"tools":{}},"serverInfo":{"name":"synthetic-test","version":"1"}})
                        }
                        1 => {
                            assert_eq!(method, "notifications/initialized");
                            write!(socket,"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                            continue;
                        }
                        2 => {
                            assert_eq!(method, "tools/list");
                            assert_eq!(v["params"], json!({}));
                            if paged {
                                let mut first = definition.clone();
                                if !duplicate {
                                    first["name"] = json!("other");
                                }
                                json!({"tools":[first],"nextCursor":"opaque-token"})
                            } else {
                                let mut def = definition.clone();
                                if changed {
                                    def["description"] = json!("Changed");
                                }
                                json!({"tools":[def]})
                            }
                        }
                        3 if paged => {
                            assert_eq!(method, "tools/list");
                            assert_eq!(v["params"], json!({"cursor":"opaque-token"}));
                            let mut def = definition.clone();
                            if changed {
                                def["description"] = json!("Changed");
                            }
                            json!({"tools":[def]})
                        }
                        3 | 4 => {
                            assert_eq!(method, "tools/call");
                            assert_eq!(
                                v["params"],
                                json!({"name":"echo","arguments":{"text":"approved"}})
                            );
                            match failure {
                                404 => {
                                    write!(socket,"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                                    continue;
                                }
                                307 => {
                                    write!(socket,"HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{addr}/mcp\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                                    continue;
                                }
                                413 => {
                                    json!({"content":[{"type":"text","text":"x".repeat(300_000)}]})
                                }
                                _ => json!({"content":[{"type":"text","text":"approved"}]}),
                            }
                        }
                        _ => unreachable!(),
                    };
                    let body = json!({"jsonrpc":"2.0","id":v["id"],"result":result}).to_string();
                    let sent = write!(
                        socket,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    if failure != 413 {
                        sent.unwrap();
                    }
                }
                listener.set_nonblocking(true).unwrap();
                std::thread::sleep(Duration::from_millis(50));
                assert!(listener.accept().is_err(), "unexpected extra request");
            });
            let payload=json!({"endpoint":format!("http://{addr}/mcp"),"name":"echo","arguments":{"text":"approved"},"definition":def}).to_string();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let result = rt.block_on(invoke(
                Operation::McpCall,
                &payload,
                &std::sync::Arc::new(AtomicU8::new(0)),
            ));
            worker.join().unwrap();
            assert_eq!(result.is_err(), changed || duplicate || failure != 0);
            if changed {
                assert!(result.unwrap_err().contains("No tools/call sent"));
            } else if duplicate {
                assert!(result.unwrap_err().contains("duplicated"));
            }
        }
    }
    #[test]
    fn result_shape_requires_typed_content_and_error_indicator() {
        for bad in [
            json!({"content":[],"isError":"false"}),
            json!({"content":[],"isError":null}),
            json!({"content":[{}]}),
            json!({"content":[{"type":"text","text":42}]}),
            json!({"content":[{"type":"unknown","text":"x"}]}),
            json!({"content":[{"type":"image","mimeType":"image/png","data":"%%%"}]}),
            json!({"content":[{"type":"resource","resource":{"uri":"file:///x"}}]}),
            json!({"content":[{"type":"resource_link","uri":"file:///x"}]}),
            json!({"content":[],"structuredContent":[]}),
            json!({"structuredContent":{"x":1}}),
            json!({"content":[],"isError":true}),
            json!({"content":[{"type":"text","text":"x","annotations":{"priority":4}}]}),
        ] {
            assert!(validate_tool_result(&bad).is_err(), "{bad}");
        }
        for good in [
            json!({"content":[],"structuredContent":{"x":1}}),
            json!({"content":[{"type":"text","text":"ok"}]}),
            json!({"content":[{"type":"text","text":"ok"}],"isError":false}),
            json!({"content":[{"type":"image","mimeType":"image/png","data":"YQ=="},{"type":"audio","mimeType":"audio/wav","data":"Yg=="},{"type":"resource","resource":{"uri":"file:///fixture","text":"data"}},{"type":"resource","resource":{"uri":"file:///fixture","blob":"YQ=="}},{"type":"resource_link","uri":"https://example.com","name":"fixture"}]}),
        ] {
            assert!(validate_tool_result(&good).is_ok(), "{good}");
        }
    }
}
