//! Native, explicitly user-initiated ChatGPT account operations and inference.
use super::{
    CallbackError, MODELS_URL, PendingAuthorization, RESPONSES_URL,
    identity::{AccountInfo, IdentityError, Vault, VerifiedSession},
    token_client,
};
use rune::Waker;
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub slug: String,
    pub label: String,
}
pub struct AuthResult {
    pub accounts: Vec<AccountInfo>,
    pub models: Vec<Model>,
    pub selected: Option<String>,
    pub notice: String,
    pub signed_out: Option<String>,
}
pub enum Action {
    SignIn(Option<String>),
    Select(String),
    SignOut(String),
}
pub struct AuthJob {
    receiver: mpsc::Receiver<Result<AuthResult, String>>,
    phase: Arc<AtomicU8>,
}
// 0 = browser wait, 1 = cancelled, 2 = exchange/commit (not cancellable).
fn request_cancel(phase: &AtomicU8) -> bool {
    phase
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}
fn begin_exchange(phase: &AtomicU8) -> bool {
    phase
        .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}
impl Drop for AuthJob {
    fn drop(&mut self) {
        request_cancel(&self.phase);
    }
}
impl AuthJob {
    pub fn request_cancel(&self) -> bool {
        request_cancel(&self.phase)
    }
    pub fn exchanging(&self) -> bool {
        self.phase.load(Ordering::Acquire) == 2
    }
    pub fn cancellable(&self) -> bool {
        self.phase.load(Ordering::Acquire) == 0
    }
    pub fn poll(&self) -> Option<Result<AuthResult, String>> {
        match self.receiver.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Account worker stopped.".into())),
        }
    }
}
fn error(e: IdentityError) -> String {
    match e {
        IdentityError::WrongAccount => {
            "The verified identity does not match the selected registration."
        }
        IdentityError::Expired => {
            "ChatGPT plan permission or access has expired. Continue with ChatGPT again."
        }
        IdentityError::Storage => "Protected credential storage is unavailable or busy.",
        IdentityError::Missing => "This registration has no stored credentials.",
        IdentityError::ReconciliationRequired => "Account credential state is uncertain; continue with ChatGPT to reauthorize or sign out locally. No request was sent using the uncertain credentials.",
        IdentityError::Transport => {
            "ChatGPT account service is unavailable. No API-key fallback was used."
        }
        IdentityError::Invalid => "ChatGPT identity or credential response could not be verified.",
    }
    .into()
}
pub fn accounts() -> Result<Vec<AccountInfo>, String> {
    Vault::open_default()
        .and_then(|v| v.accounts())
        .map_err(error)
}
fn parse_models(packet: &Value) -> Result<Vec<Model>, String> {
    let list = packet["models"]
        .as_array()
        .ok_or("Invalid ChatGPT model catalog.")?;
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for value in list.iter().filter(|m| m["visibility"] == "list") {
        let slug = value["slug"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Invalid ChatGPT model slug.")?;
        let label = value["display_name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Invalid ChatGPT model name.")?;
        if !seen.insert(slug) {
            return Err("Duplicate model in ChatGPT catalog.".into());
        }
        if result.len() >= 100 {
            return Err("Model catalog exceeds local limit.".into());
        }
        result.push(Model {
            slug: slug.into(),
            label: label.into(),
        });
    }
    Ok(result)
}
// Model catalog entries can include large instruction and capability metadata.
// Keep the credential/JWKS limit unchanged, and bound this separate response.
const MODEL_CATALOG_LIMIT: usize = 16 * 1024 * 1024;
fn catalog_http_error(status: u16) -> String {
    let detail = match status {
        401 => "The selected account or plan permission was not accepted.",
        403 => "Check account eligibility or service policy.",
        429 => "Check ChatGPT plan usage.",
        503 => "Model discovery is temporarily unavailable.",
        _ => "Model discovery failed.",
    };
    format!("ChatGPT model catalog HTTP {status}. {detail} No API-key fallback.")
}
async fn read_catalog(mut response: reqwest::Response) -> Result<Vec<Model>, String> {
    if !response.status().is_success() {
        return Err(catalog_http_error(response.status().as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|n| n > MODEL_CATALOG_LIMIT as u64)
    {
        return Err("ChatGPT model catalog exceeds 16 MiB local limit.".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "ChatGPT model catalog connection failed.")?
    {
        if chunk.len() > MODEL_CATALOG_LIMIT.saturating_sub(bytes.len()) {
            return Err("ChatGPT model catalog exceeds 16 MiB local limit.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let packet: Value = serde_json::from_slice(&bytes)
        .map_err(|_| "ChatGPT model catalog returned invalid JSON.")?;
    let models = parse_models(&packet)?;
    if models.is_empty() {
        return Err("No selectable models are available for this ChatGPT account.".into());
    }
    Ok(models)
}
async fn models(session: &VerifiedSession) -> Result<Vec<Model>, String> {
    if !session.can_infer() {
        return Err(error(IdentityError::Expired));
    }
    let client = token_client().map_err(|_| "Could not initialize ChatGPT HTTP client.")?;
    let response = client
        .get(MODELS_URL)
        .bearer_auth(session.access_token())
        .send()
        .await
        .map_err(|_| "Could not fetch ChatGPT models.")?;
    read_catalog(response).await
}
pub(crate) fn desktop_environment(
    values: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    const ALLOWED: &[&str] = &[
        "HOME",
        "USER",
        "LOGNAME",
        "PATH",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "XDG_SESSION_TYPE",
        "XDG_CURRENT_DESKTOP",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_DATA_DIRS",
        "DBUS_SESSION_BUS_ADDRESS",
    ];
    values
        .into_iter()
        .filter(|(key, _)| key.to_str().is_some_and(|key| ALLOWED.contains(&key)))
        .collect()
}
fn browser_command(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("xdg-open");
    command
        .env_clear()
        .envs(desktop_environment(std::env::vars_os()))
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}
pub fn open_usage() -> Result<(), String> {
    browser_command("https://chatgpt.com/settings/usage")
        .spawn()
        .map(|_| ())
        .map_err(|_| "Could not open ChatGPT usage settings.".into())
}
pub fn start(action: Action, wake: Option<Waker>) -> Result<AuthJob, String> {
    let cancellable = matches!(&action, Action::SignIn(_));
    let (tx, receiver) = mpsc::channel();
    let phase = Arc::new(AtomicU8::new(if cancellable { 0 } else { 2 }));
    let worker_phase = phase.clone();
    let phase_wake = wake.clone();
    std::thread::Builder::new()
        .name("tara-chatgpt-account".into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "Could not start account worker.".to_owned())
                .and_then(|r| r.block_on(operate(action, &worker_phase, phase_wake)));
            let _ = tx.send(result);
            if let Some(wake) = wake {
                wake();
            }
        })
        .map_err(|_| "Could not start account worker.".to_owned())?;
    Ok(AuthJob { receiver, phase })
}
async fn operate(
    action: Action,
    phase: &AtomicU8,
    wake: Option<Waker>,
) -> Result<AuthResult, String> {
    let vault = Vault::open_default().map_err(error)?;
    match action {
        Action::SignIn(client) => {
            let prior = client
                .as_deref()
                .map(|id| vault.registration(id))
                .transpose()
                .map_err(error)?;
            let mut attempt = PendingAuthorization::begin(vault.host_id().map_err(error)?, client)
                .map_err(|_| "Could not begin secure ChatGPT sign-in.")?;
            let url = attempt
                .browser_url()
                .map_err(|_| "Could not construct ChatGPT sign-in.")?;
            if phase.load(Ordering::Acquire) == 1 {
                return Err("Sign-in cancelled.".into());
            }
            // Explicit settings action only; no shell expansion, credentials or URLs printed.
            let mut opener = browser_command(url.as_str())
                .spawn()
                .map_err(|_| "Could not open system browser.")?;
            let exchange = loop {
                if phase.load(Ordering::Acquire) == 1 {
                    return Err("Sign-in cancelled.".into());
                }
                if opener
                    .try_wait()
                    .ok()
                    .flatten()
                    .is_some_and(|status| !status.success())
                {
                    return Err("System browser did not open.".into());
                }
                match attempt.poll_callback() {
                    Ok(Some(exchange)) => break exchange,
                    Ok(None)
                    | Err(
                        CallbackError::InvalidCallback
                        | CallbackError::StateMismatch
                        | CallbackError::InvalidClient
                        | CallbackError::MissingCode,
                    ) => tokio::time::sleep(Duration::from_millis(60)).await,
                    Err(CallbackError::Denied) => {
                        return Err("ChatGPT sign-in was declined.".into());
                    }
                    Err(CallbackError::Expired) => return Err("ChatGPT sign-in expired.".into()),
                    Err(_) => return Err("ChatGPT callback failed.".into()),
                }
            };
            if !begin_exchange(phase) {
                return Err("Sign-in cancelled before token exchange.".into());
            }
            if let Some(wake) = &wake {
                wake();
            }
            // Reauthorization may rotate an existing registration. Invalidate
            // its old local session before attempting exchange.
            vault
                .begin_change(exchange.registration_id())
                .map_err(error)?;
            let session = exchange
                .verify(
                    prior
                        .as_ref()
                        .filter(|a| !a.subject.is_empty())
                        .map(|a| a.subject.as_str()),
                )
                .await
                .map_err(error)?;
            // The local record is never replaced before signature, subject and client binding pass.
            if vault.save(&session).is_err() {
                return Err("ChatGPT authorization succeeded, but local credential persistence could not be confirmed. Reopen Settings to reconcile; disconnect the registration in ChatGPT if needed.".into());
            }
            let selected = Some(session.client_id().to_owned());
            let (models, notice) = match models(&session).await {
                Ok(models) => (
                    models,
                    "Verified ChatGPT account. Select an available model, then save settings."
                        .into(),
                ),
                Err(e) => (Vec::new(), format!("Identity verified and stored. {e}")),
            };
            Ok(AuthResult {
                accounts: vault.accounts().map_err(error)?,
                models,
                selected,
                notice,
                signed_out: None,
            })
        }
        Action::Select(client) => {
            let session = vault.session_for_inference(&client).await.map_err(error)?;
            let (models, notice) = match models(&session).await {
                Ok(models) => (models, "Account selected. Choose a model and save.".into()),
                Err(e) => (Vec::new(), format!("Identity verified and stored. {e}")),
            };
            Ok(AuthResult {
                accounts: vault.accounts().map_err(error)?,
                models,
                selected: Some(client),
                notice,
                signed_out: None,
            })
        }
        Action::SignOut(client) => {
            let account = vault.registration(&client).map_err(error)?;
            let session = vault.load_for_revocation(&client, &account.subject).ok();
            vault.begin_change(&client).map_err(error)?;
            let confirmed = match session {
                Some(session) => session.revoke().await,
                None => false,
            };
            if vault.clear(&client, &account.subject).is_err() {
                return Err(if confirmed{"Remote revocation confirmed, but local credential removal failed. Retry local sign-out before using this registration."}else{"Local credential removal failed; remote revocation was not confirmed. Disconnect in ChatGPT and retry local sign-out."}.into());
            }
            Ok(AuthResult {
                accounts: vault.accounts().map_err(error)?,
                models: Vec::new(),
                selected: None,
                signed_out: Some(client),
                notice: if confirmed {
                    "Signed out and remote revocation confirmed.".into()
                } else {
                    "Signed out locally. Remote revocation was not confirmed; disconnect in ChatGPT Settings if needed.".into()
                },
            })
        }
    }
}

/// Bounded provider-reported terminal metadata, not inferred token counts.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct TerminalUsage {
    pub model: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}
impl TerminalUsage {
    fn read(v: &Value) -> Self {
        let model = v["model"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 128
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._:/".contains(&b))
            })
            .map(str::to_owned);
        let token = |key: &str| v["usage"][key].as_u64().filter(|n| *n <= 100_000_000);
        let mut out = Self {
            model,
            input_tokens: token("input_tokens"),
            output_tokens: token("output_tokens"),
            total_tokens: token("total_tokens"),
        };
        if let (Some(a), Some(b), Some(t)) = (out.input_tokens, out.output_tokens, out.total_tokens)
        {
            if a.checked_add(b) != Some(t) {
                out.input_tokens = None;
                out.output_tokens = None;
                out.total_tokens = None;
            }
        }
        out
    }
}
// A narrow parser: only completed Responses events constitute a successful turn.
#[derive(Default)]
struct ResponsesParser {
    buffer: Vec<u8>,
    data: Vec<u8>,
    total: usize,
    completed: bool,
    known_failure: bool,
    usage: TerminalUsage,
}
impl ResponsesParser {
    fn push(&mut self, chunk: &[u8], emit: &mut impl FnMut(String)) -> Result<(), String> {
        self.total = self
            .total
            .checked_add(chunk.len())
            .ok_or("Response size overflow.")?;
        if self.total > 2 * 1024 * 1024 {
            return Err("ChatGPT response exceeded the local limit.".into());
        }
        self.buffer.extend_from_slice(chunk);
        let mut consumed = 0;
        while let Some(offset) = self.buffer[consumed..].iter().position(|b| *b == b'\n') {
            let end = consumed + offset;
            let line = self.buffer[consumed..end]
                .strip_suffix(b"\r")
                .unwrap_or(&self.buffer[consumed..end]);
            consumed = end + 1;
            if line.is_empty() && !self.data.is_empty() {
                let data = self.data.strip_suffix(b"\n").unwrap_or(&self.data);
                if data != b"[DONE]" {
                    let packet: Value = serde_json::from_slice(data)
                        .map_err(|_| "Invalid ChatGPT stream event.")?;
                    match packet["type"].as_str() {
                        Some("response.output_text.delta") if !self.completed => {
                            let text = packet["delta"]
                                .as_str()
                                .ok_or("Invalid ChatGPT text delta.")?;
                            emit(text.to_owned());
                        }
                        Some("response.completed")
                            if packet["response"]["status"] == "completed" && !self.completed =>
                        {
                            self.usage = TerminalUsage::read(&packet["response"]);
                            self.completed = true
                        }
                        Some("response.failed" | "response.incomplete" | "error") => {
                            self.known_failure = true;
                            return Err("ChatGPT response did not complete successfully. Retry or rephrase.".into());
                        }
                        Some("response.completed" | "response.output_text.delta") => {
                            return Err("Invalid ChatGPT completion sequence.".into());
                        }
                        _ => {}
                    }
                }
                self.data.clear();
            } else if let Some(value) = line.strip_prefix(b"data:") {
                self.data
                    .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
                self.data.push(b'\n');
            }
        }
        self.buffer.drain(..consumed);
        Ok(())
    }
    fn finish(self) -> Result<(), String> {
        if self.completed && self.buffer.is_empty() && self.data.is_empty() {
            Ok(())
        } else {
            Err("ChatGPT stream ended without a completed response.".into())
        }
    }
}
// Only known response-format and error categories may appear in diagnostics;
// arbitrary service bodies/headers can contain identifiers or echoed input.
fn media_type(response: &reqwest::Response) -> &'static str {
    let Some(value) = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    else {
        return "missing";
    };
    let base = value.split(';').next().unwrap_or("").trim();
    for known in [
        "text/event-stream",
        "application/json",
        "application/octet-stream",
        "text/plain",
        "text/html",
        "application/x-ndjson",
    ] {
        if base.eq_ignore_ascii_case(known) {
            return known;
        }
    }
    "other"
}
fn safe_error_code(packet: &Value) -> &'static str {
    let code = packet["error"]["code"]
        .as_str()
        .or_else(|| packet["response"]["error"]["code"].as_str());
    for known in [
        "subscription_sharing_user_not_eligible",
        "subscription_sharing_usage_limit_exceeded",
        "subscription_sharing_usage_unavailable",
        "subscription_sharing_unsupported_capability",
        "subscription_sharing_route_not_supported",
        "subscription_sharing_invalid_user",
        "subscription_sharing_user_unavailable",
        "chatpass_v2_scope_not_authorized",
        "chatpass_v2_invalid_authorization_context",
    ] {
        if code == Some(known) {
            return known;
        }
    }
    if packet.get("detail").is_some() {
        "admission detail"
    } else if packet.get("error").is_some() {
        "error object"
    } else {
        "unrecognized"
    }
}
async fn unexpected_response(mut response: reqwest::Response) -> String {
    let status = response.status().as_u16();
    let media = media_type(&response);
    let mut body = Vec::new();
    // Bounded diagnostic; discard contents without logging or reflecting text.
    while let Ok(Some(chunk)) = response.chunk().await {
        let remaining = (128usize * 1024).saturating_sub(body.len());
        if chunk.len() > remaining {
            break;
        }
        body.extend_from_slice(&chunk);
    }
    let shape = if let Ok(packet) = serde_json::from_slice::<Value>(&body) {
        if packet["object"] == "response" {
            "response object"
        } else {
            safe_error_code(&packet)
        }
    } else if body.starts_with(b"data:") || body.starts_with(b"event:") {
        "SSE framing"
    } else {
        "non-JSON body"
    };
    format!(
        "ChatGPT response HTTP {status}; media {media}; {shape}. Expected event stream. No API-key fallback."
    )
}
#[derive(Default)]
struct SsePrefix {
    bytes: Vec<u8>,
}
impl SsePrefix {
    fn push(&mut self, chunk: &[u8]) -> Result<Option<Vec<u8>>, String> {
        // The parser will enforce its overall limit as soon as framing is recognized.
        if self.bytes.len().saturating_add(chunk.len()) > 2 * 1024 * 1024 {
            return Err("ChatGPT response exceeded the local limit.".into());
        }
        self.bytes.extend_from_slice(chunk);
        let prefixes: [&[u8]; 3] = [b"data:", b"event:", b":"];
        if prefixes.iter().any(|prefix| self.bytes.starts_with(prefix)) {
            return Ok(Some(std::mem::take(&mut self.bytes)));
        }
        if prefixes
            .iter()
            .any(|prefix| prefix.starts_with(&self.bytes))
        {
            return Ok(None);
        }
        Err("ChatGPT omitted Content-Type and the body is not an SSE stream.".into())
    }
}
async fn read_inference_stream(
    mut response: reqwest::Response,
    dispatch: &AtomicU8,
    mut emit: impl FnMut(String),
) -> Result<TerminalUsage, String> {
    if !response.status().is_success() {
        dispatch.store(2, Ordering::Release);
        return Err(unexpected_response(response).await);
    }
    let media = media_type(&response);
    if media != "text/event-stream" && media != "missing" {
        return Err(unexpected_response(response).await);
    }
    let mut probe = (media == "missing").then(SsePrefix::default);
    let mut parser = ResponsesParser::default();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "ChatGPT stream disconnected.")?
    {
        let result = if let Some(prefix) = probe.as_mut() {
            match prefix.push(&chunk)? {
                Some(framed) => {
                    probe = None;
                    parser.push(&framed, &mut emit)
                }
                None => continue,
            }
        } else {
            parser.push(&chunk, &mut emit)
        };
        if let Err(error) = result {
            if parser.known_failure {
                dispatch.store(2, Ordering::Release);
            }
            return Err(error);
        }
    }
    if probe.is_some() {
        return Err("ChatGPT stream ended before SSE framing was verified.".into());
    }
    let usage = parser.usage.clone();
    parser.finish()?;
    Ok(usage)
}
pub async fn inference(
    client_id: &str,
    body: &Value,
    cancel: tokio::sync::oneshot::Receiver<()>,
    dispatch: &AtomicU8,
    emit: impl FnMut(String),
) -> Result<(), String> {
    inference_observed(client_id, body, cancel, dispatch, emit)
        .await
        .map(|_| ())
}
pub async fn inference_observed(
    client_id: &str,
    body: &Value,
    mut cancel: tokio::sync::oneshot::Receiver<()>,
    dispatch: &AtomicU8,
    mut emit: impl FnMut(String),
) -> Result<TerminalUsage, String> {
    use tokio::sync::oneshot::error::TryRecvError;
    if !matches!(cancel.try_recv(), Err(TryRecvError::Empty)) {
        return Err("Response stopped.".into());
    }
    // Do not interrupt a rotating refresh before its credential record is committed.
    let vault = Vault::open_default().map_err(error)?;
    let session = vault
        .session_for_inference(client_id)
        .await
        .map_err(error)?;
    if !matches!(cancel.try_recv(), Err(TryRecvError::Empty)) {
        return Err("Response stopped.".into());
    }
    let available = models(&session).await?;
    if !available
        .iter()
        .any(|m| body["model"].as_str() == Some(&m.slug))
    {
        return Err("Selected model is not available for this ChatGPT account.".into());
    }
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| "Could not initialize ChatGPT inference.")?;
    tokio::select! {
        biased;
        _ = &mut cancel => Err("Response stopped.".into()),
        result = async {
    dispatch.store(1,Ordering::Release);
    let response = client
        .post(RESPONSES_URL)
        .bearer_auth(session.access_token())
        .header(reqwest::header::ACCEPT,"text/event-stream")
        .json(body)
        .send()
        .await
        .map_err(|_| "ChatGPT request failed.")?;
    read_inference_stream(response,dispatch,&mut emit).await
        } => result,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn terminal_usage_preserves_only_bounded_reported_metadata() {
        let v = json!({"model":"gpt-fixture","usage":{"input_tokens":10,"output_tokens":20,"total_tokens":30},"id":"ignore"});
        let r = TerminalUsage::read(&v);
        assert_eq!(r.model.as_deref(), Some("gpt-fixture"));
        assert_eq!(r.input_tokens, Some(10));
        assert_eq!(r.output_tokens, Some(20));
        assert_eq!(r.total_tokens, Some(30));
        let bad = TerminalUsage::read(
            &json!({"model":"bad model","usage":{"input_tokens":10,"output_tokens":20,"total_tokens":31}}),
        );
        assert_eq!(bad, TerminalUsage::default());
        assert_eq!(TerminalUsage::read(&json!({})), TerminalUsage::default());
        let mut p = ResponsesParser::default();
        p.push(b"data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"model\":\"gpt-fixture\",\"usage\":{\"input_tokens\":10,\"output_tokens\":20,\"total_tokens\":30}}}\n\n",&mut |_|{}).unwrap();
        assert_eq!(p.usage, r);
        assert!(p.finish().is_ok());
    }
    #[test]
    fn missing_content_type_requires_sse_prefix_and_terminal() {
        let mut prefix = SsePrefix::default();
        assert!(prefix.push(b"ev").unwrap().is_none());
        assert_eq!(
            prefix.push(b"ent: response.created\n").unwrap().unwrap(),
            b"event: response.created\n"
        );
        assert!(
            SsePrefix::default()
                .push(b"{\"object\":\"response\"}")
                .is_err()
        );
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let complete = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"fixture\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n";
        for (header, body, success) in [
            ("", complete, true),
            (
                "Content-Type: text/event-stream; charset=utf-8\r\n",
                complete,
                true,
            ),
            ("Content-Type: application/json\r\n", complete, false),
            (
                "",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n",
                false,
            ),
            (
                "",
                "{\"object\":\"response\",\"status\":\"completed\"}",
                false,
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let worker = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).unwrap();
                write!(socket,"HTTP/1.1 200 OK\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            });
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let mut output = String::new();
            let result = rt.block_on(async {
                let response = reqwest::Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(3))
                    .build()
                    .unwrap()
                    .get(format!("http://{addr}"))
                    .send()
                    .await
                    .unwrap();
                read_inference_stream(response, &AtomicU8::new(1), |d| output.push_str(&d)).await
            });
            worker.join().unwrap();
            assert_eq!(result.is_ok(), success);
            if success {
                assert_eq!(output, "fixture");
            }
        }
    }
    #[test]
    fn large_catalog_is_not_limited_like_identity_tokens() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let payload=json!({"models":[{"visibility":"list","slug":"fixture-model","display_name":"Fixture","metadata":"x".repeat(256*1024)}]}).to_string();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).unwrap();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",payload.len(),payload).unwrap();
        });
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt
            .block_on(async {
                let response = reqwest::Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(3))
                    .build()
                    .unwrap()
                    .get(format!("http://{addr}"))
                    .send()
                    .await
                    .unwrap();
                read_catalog(response).await
            })
            .unwrap();
        worker.join().unwrap();
        assert_eq!(result[0].slug, "fixture-model");
        assert!(catalog_http_error(403).contains("eligibility"));
    }
    // Explicitly owner-attended acceptance only. No token values, IDs or emails printed.
    #[test]
    #[ignore = "requires an owner-authorized, isolated live acceptance vault"]
    fn owner_attended_live_catalog() {
        assert_eq!(
            std::env::var("TARA_OWNER_LIVE_ACCEPTANCE").as_deref(),
            Ok("1")
        );
        assert!(std::env::var_os("STILLROOM_CREDENTIAL_DIR").is_some());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let vault = Vault::open_default().map_err(error).unwrap();
            let accounts = vault.accounts().map_err(error).unwrap();
            let eligible: Vec<_> = accounts.iter().filter(|a| a.signed_in && a.plan).collect();
            assert_eq!(
                eligible.len(),
                1,
                "select exactly one authorized account in isolated vault"
            );
            let account = eligible[0];
            let session = vault
                .load(&account.client_id, &account.subject)
                .map_err(error)
                .unwrap();
            assert!(
                session.can_infer(),
                "stored authorization expired; use Continue with ChatGPT"
            );
            let choices = models(&session).await.unwrap();
            println!("LIVE catalog: {} selectable models", choices.len());
            for model in choices {
                println!("Available model: {}", model.slug);
            }
        });
    }
    #[test]
    #[ignore = "requires owner-authorized live acceptance vault and consumes plan usage"]
    fn owner_attended_live_inference() {
        assert_eq!(
            std::env::var("TARA_OWNER_LIVE_ACCEPTANCE").as_deref(),
            Ok("1")
        );
        assert!(std::env::var_os("STILLROOM_CREDENTIAL_DIR").is_some());
        let client = {
            let vault = Vault::open_default().map_err(error).unwrap();
            let accounts = vault.accounts().map_err(error).unwrap();
            let eligible: Vec<_> = accounts.iter().filter(|a| a.signed_in && a.plan).collect();
            assert_eq!(eligible.len(), 1);
            eligible[0].client_id.clone()
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async{
            let (_cancel,receiver)=tokio::sync::oneshot::channel();
            let dispatch=AtomicU8::new(0);
            let mut text=String::new();
            let body=json!({"model":"gpt-6.2-sol","input":[{"role":"user","content":"Reply exactly: TARA live test"}],"store":false,"stream":true,"instructions":"Respond concisely."});
            inference(&client,&body,receiver,&dispatch,|delta|text.push_str(&delta)).await.unwrap();
            assert!(text.trim()=="TARA live test","unexpected synthetic response");
            println!("PASS live subscription inference with explicit terminal completion");
        });
    }
    #[test]
    fn model_visibility_and_unique_slugs() {
        let models=parse_models(&json!({"models":[{"visibility":"list","slug":"one","display_name":"One"},{"visibility":"hidden","slug":"two","display_name":"Two"}]})).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].slug, "one");
        assert!(parse_models(&json!({"models":[{"visibility":"list","slug":"one","display_name":"One"},{"visibility":"list","slug":"one","display_name":"Duplicate"}]})).is_err());
    }
    #[test]
    fn responses_require_completed_and_never_accept_truncated_or_failed() {
        let delta = b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello\"}\n\n";
        let complete =
            b"data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n";
        let mut p = ResponsesParser::default();
        let mut output = String::new();
        p.push(&delta[..13], &mut |s| output.push_str(&s)).unwrap();
        p.push(&delta[13..], &mut |s| output.push_str(&s)).unwrap();
        p.push(complete, &mut |_| {}).unwrap();
        assert!(p.finish().is_ok());
        assert_eq!(output, "Hello");
        for ending in [
            b"data: [DONE]\n\n".as_slice(),
            b"data: {\"type\":\"response.completed\",\"response\":{\"status\":\"incomplete\"}}\n\n",
            b"data: {\"type\":\"response.incomplete\"}\n\n",
        ] {
            let mut p = ResponsesParser::default();
            p.push(delta, &mut |_| {}).unwrap();
            if p.push(ending, &mut |_| {}).is_ok() {
                assert!(p.finish().is_err());
            }
        }
    }
    #[test]
    fn launcher_environment_is_allowlist_only() {
        let vars = [
            ("PATH", "/usr/bin"),
            ("HOME", "/synthetic"),
            ("DISPLAY", ":0"),
            ("STILLROOM_API_KEY", "synthetic"),
            ("OPENAI_API_KEY", "synthetic"),
            ("HTTP_PROXY", "synthetic"),
            ("BROWSER", "synthetic"),
            ("LD_PRELOAD", "synthetic"),
            ("TARA_STUB_RECEIPT", "synthetic"),
        ];
        let allowed = desktop_environment(vars.into_iter().map(|(k, v)| (k.into(), v.into())));
        assert_eq!(allowed.len(), 3);
        assert!(
            allowed
                .iter()
                .all(|(k, _)| ["PATH", "HOME", "DISPLAY"].iter().any(|v| k == *v))
        );
        let command = browser_command("https://auth.openai.com/");
        assert!(
            command
                .get_envs()
                .all(|(k, _)| k != "STILLROOM_API_KEY" && k != "OPENAI_API_KEY")
        );
    }
    #[test]
    fn cancellation_and_exchange_have_exclusive_phase_boundary() {
        let phase = AtomicU8::new(0);
        assert!(request_cancel(&phase));
        assert!(!begin_exchange(&phase));
        let phase = AtomicU8::new(0);
        assert!(begin_exchange(&phase));
        assert!(!request_cancel(&phase));
        assert_eq!(phase.load(Ordering::Acquire), 2);
    }
}
