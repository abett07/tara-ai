//! Composio REST client for exactly one reviewed read tool.
//!
//! Production base is fixed to `https://backend.composio.dev`; the project
//! key is read only from a local mode-0600 config file, sent only in the
//! `x-api-key` header to that host, and never logged or returned. Execution
//! is admitted only through the existing shared run queue payload (see
//! `composio_adapter::rest_payload_allowed`); this module adds no second
//! approval, claim, or scheduler authority. Receipts are redacted digests,
//! never raw provider data.
use crate::runs::Operation;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;
use zeroize::Zeroizing;

pub const REST_ENDPOINT: &str = "https://backend.composio.dev/api/v3.1";
pub const READ_TOOL: &str = "SLACK_LIST_CHANNELS";
pub const CALENDAR_READ_TOOL: &str = "GOOGLECALENDAR_EVENTS_LIST";
const MAX_BODY: usize = 256 * 1024;
const MAX_CONFIG: u64 = 8192;

#[derive(Clone)]
pub struct Config {
    api_key: Zeroizing<String>,
    connected_account_id: String,
    user_id: String,
    auth_config_id: Option<String>,
}
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("api_key", &"[redacted]")
            .field("connected_account_id", &self.connected_account_id)
            .field("user_id", &self.user_id)
            .field("auth_config_id", &self.auth_config_id)
            .finish()
    }
}
fn valid_id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 128
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn valid_user(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 128
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-@.".contains(&b))
}
impl Config {
    pub fn load(path: &Path) -> Result<Self, String> {
        let meta = std::fs::metadata(path)
            .map_err(|_| "Composio config file is unavailable.".to_string())?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_CONFIG {
            return Err("Composio config file is invalid.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err("Composio config file must be mode 0600; refusing to read key.".into());
            }
        }
        let text = Zeroizing::new(
            std::fs::read_to_string(path)
                .map_err(|_| "Composio config file is unavailable.".to_string())?,
        );
        let (mut key, mut account, mut user, mut auth) = (None, None, None, None);
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, value) = line
                .split_once('=')
                .ok_or("Composio config file is invalid.")?;
            let slot = match name.trim() {
                "COMPOSIO_API_KEY" => &mut key,
                "COMPOSIO_CONNECTED_ACCOUNT_ID" => &mut account,
                "COMPOSIO_USER_ID" => &mut user,
                "COMPOSIO_AUTH_CONFIG_ID" => &mut auth,
                _ => return Err("Composio config file has an unknown entry.".into()),
            };
            if slot.is_some() {
                return Err("Composio config file has a duplicate entry.".into());
            }
            *slot = Some(value.trim().to_owned());
        }
        let api_key = key.ok_or("Composio config is missing its API key entry.")?;
        if api_key.len() < 8
            || api_key.len() > 512
            || api_key.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("Composio config API key entry is invalid.".into());
        }
        let connected_account_id =
            account.ok_or("Composio config is missing the connected account id.")?;
        let user_id = user.ok_or("Composio config is missing the user id.")?;
        if !valid_id(&connected_account_id)
            || !valid_user(&user_id)
            || auth.as_deref().is_some_and(|v| !valid_id(v))
        {
            return Err("Composio config identifiers are invalid.".into());
        }
        Ok(Self {
            api_key: Zeroizing::new(api_key),
            connected_account_id,
            user_id,
            auth_config_id: auth,
        })
    }
    pub fn connected_account_id(&self) -> &str {
        &self.connected_account_id
    }
    pub fn auth_config_id(&self) -> Option<&str> {
        self.auth_config_id.as_deref()
    }
    fn default_path() -> PathBuf {
        if let Some(p) = std::env::var_os("TARA_COMPOSIO_ENV_FILE") {
            return PathBuf::from(p);
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join(".config/tara/composio.env")
    }
}

pub struct Client {
    base: reqwest::Url,
    config: Config,
    http: reqwest::Client,
}
impl Client {
    pub fn production(config: Config) -> Result<Self, String> {
        Self::with_base(config, REST_ENDPOINT)
    }
    fn with_base(config: Config, base: &str) -> Result<Self, String> {
        let base = reqwest::Url::parse(base).map_err(|_| "Invalid Composio base URL.")?;
        let production = base.as_str().trim_end_matches('/') == REST_ENDPOINT;
        #[cfg(not(test))]
        if !production {
            return Err("Composio base URL is not the reviewed production host.".into());
        }
        #[cfg(test)]
        if !production && !(base.scheme() == "http" && base.host_str() == Some("127.0.0.1")) {
            return Err("Composio test base must be loopback.".into());
        }
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "Could not initialize Composio client.")?;
        Ok(Self { base, config, http })
    }
    fn url(&self, path: &str) -> Result<reqwest::Url, String> {
        let mut u = self.base.clone();
        let base_path = u.path().trim_end_matches('/').to_owned();
        u.set_path(&format!("{base_path}{path}"));
        Ok(u)
    }
    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<(u16, Value), String> {
        let mut key = reqwest::header::HeaderValue::from_str(&self.config.api_key)
            .map_err(|_| "Composio config API key entry is invalid.")?;
        key.set_sensitive(true);
        let mut req = self
            .http
            .request(method, self.url(path)?)
            .header("x-api-key", key)
            .header(reqwest::header::ACCEPT, "application/json")
            .header(reqwest::header::CONNECTION, "close");
        if let Some(body) = body {
            req = req.json(&body);
        }
        let mut resp = req
            .send()
            .await
            .map_err(|_| "Composio request failed; outcome unknown, no automatic retry.")?;
        let status = resp.status().as_u16();
        let mut bytes = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|_| "Composio response was interrupted.")?
        {
            if chunk.len() > MAX_BODY.saturating_sub(bytes.len()) {
                return Err("Composio response exceeds the size limit.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return Ok((status, Value::Null));
        }
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|_| "Composio returned a malformed response.")?;
        Ok((status, value))
    }
    /// Fail closed unless the exact configured account reports ACTIVE.
    pub async fn require_active(&self) -> Result<Value, String> {
        self.require_active_toolkit("slack").await
    }
    pub async fn require_active_toolkit(&self, expected: &str) -> Result<Value, String> {
        let (status, value) = self
            .send(
                reqwest::Method::GET,
                &format!("/connected_accounts/{}", self.config.connected_account_id),
                None,
            )
            .await?;
        if status != 200
            || value["id"].as_str() != Some(self.config.connected_account_id.as_str())
            || value["status"].as_str() != Some("ACTIVE")
        {
            return Err("Composio connected account is not ACTIVE; read refused.".into());
        }
        let toolkit = value["toolkit"]["slug"]
            .as_str()
            .or_else(|| value["toolkit_slug"].as_str());
        if !toolkit.is_some_and(|t| t.eq_ignore_ascii_case(expected)) {
            return Err("Composio connected account toolkit does not match the read.".into());
        }
        if let Some(want) = self.config.auth_config_id.as_deref() {
            let auth = value["auth_config"]["id"]
                .as_str()
                .or_else(|| value["auth_config_id"].as_str());
            if auth.is_some() && auth != Some(want) {
                return Err("Composio auth config does not match the read.".into());
            }
        }
        Ok(value)
    }
    /// One exact read. ACTIVE is re-checked immediately before execution, so
    /// a revoked/deleted account fails here without an execute request.
    pub async fn execute_read(&self) -> Result<String, String> {
        self.execute_tool(READ_TOOL).await
    }
    pub async fn execute_tool(&self, tool: &str) -> Result<String, String> {
        let (toolkit, arguments) = match tool {
            READ_TOOL => ("slack", json!({})),
            CALENDAR_READ_TOOL => (
                "googlecalendar",
                json!({"calendar_id": "primary", "max_results": 1}),
            ),
            _ => return Err("Not the exact reviewed Composio REST read.".into()),
        };
        let account = self.require_active_toolkit(toolkit).await?;
        let auth_verified = self.config.auth_config_id.as_deref().is_some_and(|want| {
            account["auth_config"]["id"].as_str() == Some(want)
                || account["auth_config_id"].as_str() == Some(want)
        });
        let started = crate::runs::unix_now();
        let (status, value) = self
            .send(
                reqwest::Method::POST,
                &format!("/tools/execute/{tool}"),
                Some(json!({
                    "connected_account_id": self.config.connected_account_id,
                    "user_id": self.config.user_id,
                    "arguments": arguments.clone()
                })),
            )
            .await?;
        if status != 200
            || value["successful"].as_bool() != Some(true)
            || !value.get("error").is_none_or(Value::is_null)
            || value.get("data").is_none_or(Value::is_null)
        {
            return Err("Composio read did not complete successfully; no automatic retry.".into());
        }
        let data = &value["data"];
        let count = data["channels"]
            .as_array()
            .map(|a| a.len())
            .or_else(|| data["items"].as_array().map(|a| a.len()))
            .or_else(|| data["events"].as_array().map(|a| a.len()))
            .or_else(|| data.as_array().map(|a| a.len()));
        let log_id = value["log_id"].as_str().filter(|v| valid_id(v));
        Ok(json!({
            "provider": "composio_rest",
            "tool": tool,
            "http_status": status,
            "executed_at_unix": started,
            "connected_account_id": self.config.connected_account_id,
            "auth_config_id": self.config.auth_config_id,
            "auth_config_verified": auth_verified,
            "toolkit": toolkit,
            "successful": true,
            "arguments": arguments,
            "account_status_checked": "ACTIVE",
            "output_digest": crate::library::digest(&serde_json::to_vec(data).unwrap_or_default()),
            "item_count": count,
            "log_id": log_id,
            "summary": "Composio exact read completed; raw provider data withheld from receipt."
        })
        .to_string())
    }
    /// Revoke upstream credentials and delete the connected account.
    pub async fn delete_connected_account(&self) -> Result<String, String> {
        let (status, _value) = self
            .send(
                reqwest::Method::DELETE,
                &format!(
                    "/connected_accounts/{}?revoke_on_delete=true",
                    self.config.connected_account_id
                ),
                None,
            )
            .await?;
        if status != 200 && status != 204 {
            return Err("Composio connected account delete did not complete.".into());
        }
        Ok(json!({
            "provider": "composio_rest",
            "connected_account_id": self.config.connected_account_id,
            "deleted": true,
            "revoke_on_delete": true,
            "http_status": status
        })
        .to_string())
    }
}

pub fn payload_allowed(op: Operation, raw: &str) -> bool {
    crate::composio_adapter::rest_payload_allowed(op, raw)
}

/// Production entry from the shared-queue dispatcher (`tools::invoke`).
/// The exact payload was already approved and claimed by the shared queue;
/// config/key material is loaded here and never enters the payload/receipt.
pub async fn execute_payload(payload: &str, dispatch: &AtomicU8) -> Result<String, String> {
    if !payload_allowed(Operation::McpCall, payload) {
        return Err("Not the exact reviewed Composio REST read.".into());
    }
    let name = serde_json::from_str::<Value>(payload)
        .ok()
        .and_then(|v| v["name"].as_str().map(str::to_owned))
        .ok_or("Not the exact reviewed Composio REST read.")?;
    let config = Config::load(&Config::default_path())?;
    let client = Client::production(config)?;
    dispatch.store(1, Ordering::Release);
    client.execute_tool(&name).await
}

#[cfg(test)]
pub async fn execute_payload_with_client(payload: &str, client: &Client) -> Result<String, String> {
    if !payload_allowed(Operation::McpCall, payload) {
        return Err("Not the exact reviewed Composio REST read.".into());
    }
    let name = serde_json::from_str::<Value>(payload)
        .ok()
        .and_then(|v| v["name"].as_str().map(str::to_owned))
        .ok_or("Not the exact reviewed Composio REST read.")?;
    client.execute_tool(&name).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const KEY: &str = "test-key-never-logged-0825";
    #[derive(Clone, Debug, PartialEq)]
    enum Mode {
        Active,
        ActiveCalendar,
        Inactive,
        Deleted,
        ExecuteFails,
    }
    struct Mock {
        base: String,
        requests: Arc<Mutex<Vec<String>>>,
        mode: Arc<Mutex<Mode>>,
    }
    fn mock(mode: Mode) -> Mock {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let mode = Arc::new(Mutex::new(mode));
        let (reqs, state) = (requests.clone(), mode.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    let done = line == "\r\n";
                    head.push_str(&line);
                    if done {
                        break;
                    }
                }
                let len: usize = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|v| v.trim().parse().ok())
                    })
                    .unwrap_or(0);
                let mut body = vec![0u8; len];
                let _ = reader.read_exact(&mut body);
                let first = head.lines().next().unwrap_or("").to_owned();
                let has_key = head
                    .to_ascii_lowercase()
                    .contains(&format!("x-api-key: {KEY}"));
                reqs.lock().unwrap().push(format!(
                    "{first} key={has_key} body={}",
                    String::from_utf8_lossy(&body)
                ));
                let current = state.lock().unwrap().clone();
                let (status, payload) = if first.starts_with("GET /connected_accounts/") {
                    match current {
                        Mode::Deleted => (404, json!({"error": "not found"})),
                        Mode::Inactive => (
                            200,
                            json!({"id":"ca_test0825","status":"INACTIVE","toolkit":{"slug":"slack"}}),
                        ),
                        Mode::ActiveCalendar => (
                            200,
                            json!({"id":"ca_test0825","status":"ACTIVE","toolkit":{"slug":"googlecalendar"},"auth_config":{"id":"ac_test0825"}}),
                        ),
                        _ => (
                            200,
                            json!({"id":"ca_test0825","status":"ACTIVE","toolkit":{"slug":"slack"}}),
                        ),
                    }
                } else if first.starts_with("POST /tools/execute/GOOGLECALENDAR_EVENTS_LIST") {
                    (
                        200,
                        json!({"successful":true,"error":null,"log_id":"log_cal1","data":{"items":[]}}),
                    )
                } else if first.starts_with("POST /tools/execute/SLACK_LIST_CHANNELS") {
                    if current == Mode::ExecuteFails {
                        (
                            200,
                            json!({"successful":false,"error":"denied","data":null}),
                        )
                    } else {
                        (
                            200,
                            json!({"successful":true,"error":null,"log_id":"log_0825",
                                   "data":{"channels":[{"name":"general-secret-channel"}]}}),
                        )
                    }
                } else if first.starts_with("DELETE /connected_accounts/") {
                    *state.lock().unwrap() = Mode::Deleted;
                    (200, json!({"deleted":true}))
                } else {
                    (404, json!({"error":"unexpected route"}))
                };
                let text = payload.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        Mock {
            base,
            requests,
            mode,
        }
    }
    fn config() -> Config {
        Config {
            api_key: Zeroizing::new(KEY.into()),
            connected_account_id: "ca_test0825".into(),
            user_id: "tara-owner".into(),
            auth_config_id: Some("ac_test0825".into()),
        }
    }
    fn client(m: &Mock) -> Client {
        Client::with_base(config(), &m.base).unwrap()
    }
    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }
    #[test]
    fn config_requires_mode600_and_debug_redacts_key() {
        let path = std::env::temp_dir().join(format!(
            "tara-composio-{}.env",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::write(
            &path,
            format!(
                "COMPOSIO_API_KEY={KEY}\nCOMPOSIO_CONNECTED_ACCOUNT_ID=ca_test0825\nCOMPOSIO_USER_ID=tara-owner\nCOMPOSIO_AUTH_CONFIG_ID=ac_test0825\n"
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(Config::load(&path).is_err(), "0644 must refuse key read");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.connected_account_id(), "ca_test0825");
        assert_eq!(loaded.auth_config_id(), Some("ac_test0825"));
        assert!(!format!("{loaded:?}").contains(KEY));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn active_read_then_revoke_delete_then_same_read_fails_closed() {
        let m = mock(Mode::Active);
        let c = client(&m);
        let receipt = block_on(c.execute_read()).unwrap();
        assert!(receipt.contains("\"account_status_checked\":\"ACTIVE\""));
        assert!(receipt.contains("\"item_count\":1"));
        assert!(!receipt.contains(KEY) && !receipt.contains("general-secret-channel"));
        let deleted = block_on(c.delete_connected_account()).unwrap();
        assert!(deleted.contains("\"revoke_on_delete\":true"));
        let err = block_on(c.execute_read()).unwrap_err();
        assert!(err.contains("not ACTIVE"), "{err}");
        let reqs = m.requests.lock().unwrap().clone();
        assert_eq!(
            reqs.iter()
                .filter(|r| r.contains("POST /tools/execute/"))
                .count(),
            1,
            "no execute after delete: {reqs:?}"
        );
        assert!(reqs.iter().all(|r| r.contains("key=true")), "{reqs:?}");
        assert!(reqs[1].contains("\"connected_account_id\":\"ca_test0825\""));
        assert!(reqs[2].contains("revoke_on_delete=true"));
        assert_eq!(*m.mode.lock().unwrap(), Mode::Deleted);
    }
    #[test]
    fn non_active_account_refuses_before_execute() {
        let m = mock(Mode::Inactive);
        let err = block_on(client(&m).execute_read()).unwrap_err();
        assert!(err.contains("not ACTIVE"));
        assert_eq!(m.requests.lock().unwrap().len(), 1);
    }
    #[test]
    fn unsuccessful_execute_fails_closed() {
        let m = mock(Mode::ExecuteFails);
        assert!(block_on(client(&m).execute_read()).is_err());
        assert_eq!(m.requests.lock().unwrap().len(), 2);
    }
    #[test]
    fn calendar_exact_read_executes_and_wrong_args_denied() {
        use crate::composio_adapter as adapter;
        assert!(!adapter::rest_definition_matches(
            CALENDAR_READ_TOOL,
            &json!({"calendar_id":"primary","max_results":2}),
            None
        ));
        assert!(!adapter::rest_definition_matches(
            "GOOGLECALENDAR_CREATE_EVENT",
            &json!({}),
            None
        ));
        let m = mock(Mode::ActiveCalendar);
        let receipt = block_on(client(&m).execute_tool(CALENDAR_READ_TOOL)).unwrap();
        assert!(receipt.contains(CALENDAR_READ_TOOL), "{receipt}");
        assert!(receipt.contains("\"http_status\":200"), "{receipt}");
        assert!(receipt.contains("\"item_count\":0"), "{receipt}");
        assert!(!receipt.contains(KEY));
        let reqs = m.requests.lock().unwrap().clone();
        assert!(
            reqs[1].contains("POST /tools/execute/GOOGLECALENDAR_EVENTS_LIST"),
            "{reqs:?}"
        );
        assert!(reqs[1].contains("\"calendar_id\":\"primary\""), "{reqs:?}");
        assert!(reqs[1].contains("\"max_results\":1"), "{reqs:?}");
        assert!(block_on(client(&m).execute_tool("GOOGLECALENDAR_CREATE_EVENT")).is_err());
    }
    #[test]
    fn shared_queue_exact_read_claim_routes_to_rest_client() {
        use crate::composio_adapter as adapter;
        use crate::runs::{self, Status};
        let path = std::env::temp_dir().join(format!(
            "tara-m3wire-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        drop(s);
        let mut c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        let catalog = adapter::fixture_catalog().unwrap();
        // Exact read only: write tool, non-empty args and hosted MCP are denied.
        assert!(
            adapter::propose(
                &mut c,
                0,
                chat,
                &catalog,
                "SLACK_SEND_MESSAGE",
                &json!({"channel":"c","text":"x"}),
                REST_ENDPOINT
            )
            .is_err()
        );
        assert!(
            adapter::propose(
                &mut c,
                0,
                chat,
                &catalog,
                READ_TOOL,
                &json!({"query":"x"}),
                REST_ENDPOINT
            )
            .is_err()
        );
        assert!(
            adapter::propose(
                &mut c,
                0,
                chat,
                &catalog,
                READ_TOOL,
                &json!({}),
                "https://connect.composio.dev/mcp"
            )
            .is_err()
        );
        let run = adapter::propose(
            &mut c,
            0,
            chat,
            &catalog,
            READ_TOOL,
            &json!({}),
            REST_ENDPOINT,
        )
        .unwrap();
        assert_eq!(run.status, Status::AwaitingApproval);
        assert!(payload_allowed(Operation::McpCall, &run.payload));
        adapter::approve(&mut c, 0, &run, &catalog, adapter::Access::Read).unwrap();
        let now = runs::unix_now();
        let runs::Execution::Tool {
            run: claimed,
            claim,
        } = runs::execute_with_capacity(&mut c, now, true, 1).unwrap()
        else {
            panic!("expected shared queue Tool claim")
        };
        let m = mock(Mode::Active);
        let receipt = block_on(execute_payload_with_client(&claimed.payload, &client(&m))).unwrap();
        assert!(!receipt.contains(KEY));
        assert!(runs::finish_reason(&mut c, claimed.id, &claim, &Ok(receipt), now, false).unwrap());
        let done = runs::find(&c, claimed.id).unwrap().unwrap();
        assert_eq!(done.status, Status::Completed);
        assert!(done.result.as_deref().unwrap().contains(READ_TOOL));
        drop(c);
        let _ = std::fs::remove_file(path);
    }
}
