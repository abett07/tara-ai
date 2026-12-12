//! Native, explicitly user-initiated ChatGPT account operations and inference.
use super::{
    CallbackError, MODELS_URL, PendingAuthorization, RESPONSES_URL,
    identity::{AccountInfo, IdentityError, Vault, VerifiedSession, bounded_json},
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
    parse_models(&bounded_json(response).await.map_err(error)?)
}
fn desktop_environment(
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
            let models = models(&session).await?;
            Ok(AuthResult {
                accounts: vault.accounts().map_err(error)?,
                models,
                selected: Some(client),
                notice: "Account selected. Choose a model and save.".into(),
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

// A narrow parser: only completed Responses events constitute a successful turn.
#[derive(Default)]
struct ResponsesParser {
    buffer: Vec<u8>,
    data: Vec<u8>,
    total: usize,
    completed: bool,
    known_failure: bool,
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
pub async fn inference(
    client_id: &str,
    body: &Value,
    mut cancel: tokio::sync::oneshot::Receiver<()>,
    dispatch: &AtomicU8,
    mut emit: impl FnMut(String),
) -> Result<(), String> {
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
    let mut response = client
        .post(RESPONSES_URL)
        .bearer_auth(session.access_token())
        .json(body)
        .send()
        .await
        .map_err(|_| "ChatGPT request failed.")?;
    if !response.status().is_success() {
        dispatch.store(2,Ordering::Release);
        return Err(format!(
            "ChatGPT returned HTTP {}.",
            response.status().as_u16()
        ));
    }
    if !response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"))
    {
        return Err("ChatGPT did not return a stream.".into());
    }
    let mut parser = ResponsesParser::default();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "ChatGPT stream disconnected.")?
    {
        if let Err(error)=parser.push(&chunk,&mut emit){
            if parser.known_failure{dispatch.store(2,Ordering::Release);}
            return Err(error);
        }
    }
    parser.finish()
        } => result,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
