//! Dormant official ChatGPT-plan OAuth foundation; no runtime integration.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

use super::{Message, Role};
pub mod identity;
#[cfg(unix)]
pub mod runtime;

pub const RESPONSES_URL: &str = "https://api.openai.com/v1/responses";
pub const TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";
pub const MODELS_URL: &str = "https://api.openai.com/v1/models";
pub const RESOURCE: &str = "https://api.openai.com/v1";
pub const AUTHORIZE_URL: &str = "https://auth.openai.com/api/accounts/authorize";
pub const DYNAMIC_CLIENT: &str = "dynamic_agent_client";
pub const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

#[derive(Debug, PartialEq, Eq)]
pub enum CallbackError {
    InvalidCallback,
    StateMismatch,
    Denied,
    InvalidClient,
    MissingCode,
    EntropyUnavailable,
    ListenerUnavailable,
    Expired,
    Finished,
    CallbackIo,
}

/// A fresh, one-use attempt. The listener is bound before a URL is produced.
/// Poll the bounded HTTP callback receiver on a worker, never the UI thread.
/// No browser is opened, no credentials are exchanged, and no request is logged.
pub struct PendingAuthorization {
    listener: Option<TcpListener>,
    host_id: String,
    deadline: Instant,
    redirect: Url,
    state: Zeroizing<String>,
    nonce: Zeroizing<String>,
    verifier: Zeroizing<String>,
    issued_client: Option<String>,
}

pub struct CodeExchange {
    client_id: String,
    code: Zeroizing<String>,
    verifier: Zeroizing<String>,
    nonce: Zeroizing<String>,
    redirect: Url,
}

fn random_value() -> Result<Zeroizing<String>, CallbackError> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    SystemRandom::new()
        .fill(&mut *bytes)
        .map_err(|_| CallbackError::EntropyUnavailable)?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(bytes.as_slice())))
}

fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()).as_ref())
}

impl PendingAuthorization {
    pub fn begin(host_id: String, issued_client: Option<String>) -> Result<Self, CallbackError> {
        if host_id.trim().is_empty() {
            return Err(CallbackError::InvalidCallback);
        }
        if issued_client
            .as_deref()
            .is_some_and(|id| id.trim().is_empty() || id == DYNAMIC_CLIENT)
        {
            return Err(CallbackError::InvalidClient);
        }
        let listener =
            TcpListener::bind(("127.0.0.1", 0)).map_err(|_| CallbackError::ListenerUnavailable)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| CallbackError::ListenerUnavailable)?;
        let port = listener
            .local_addr()
            .map_err(|_| CallbackError::ListenerUnavailable)?
            .port();
        let redirect = Url::parse(&format!("http://127.0.0.1:{port}/auth/callback"))
            .map_err(|_| CallbackError::ListenerUnavailable)?;
        Ok(Self {
            listener: Some(listener),
            host_id,
            deadline: Instant::now() + Duration::from_secs(300),
            redirect,
            state: random_value()?,
            nonce: random_value()?,
            verifier: random_value()?,
            issued_client,
        })
    }
    pub fn browser_url(&mut self) -> Result<Url, CallbackError> {
        self.ensure_active()?;
        authorization_url(
            &self.host_id,
            &self.redirect,
            &self.state,
            &self.nonce,
            &pkce_challenge(&self.verifier),
            self.issued_client.as_deref(),
        )
    }
    fn ensure_active(&mut self) -> Result<(), CallbackError> {
        if self.listener.is_none() {
            return Err(CallbackError::Finished);
        }
        if Instant::now() >= self.deadline {
            self.finish();
            return Err(CallbackError::Expired);
        }
        Ok(())
    }
    fn finish(&mut self) {
        self.listener.take();
        self.state.zeroize();
        self.nonce.zeroize();
        self.verifier.zeroize();
    }
    fn listener(&mut self) -> Result<&TcpListener, CallbackError> {
        self.ensure_active()?;
        self.listener.as_ref().ok_or(CallbackError::Finished)
    }
    /// Nonblocking accept; a single accepted connection has at most two seconds
    /// to send its headers. Call on an isolated worker, not the UI thread.
    pub fn poll_callback(&mut self) -> Result<Option<CodeExchange>, CallbackError> {
        let (mut stream, peer) = match self.listener()?.accept() {
            Ok(connection) => connection,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
            Err(_) => return Err(CallbackError::CallbackIo),
        };
        if !peer.ip().is_loopback() {
            return Err(CallbackError::InvalidCallback);
        }
        let deadline = self.deadline.min(Instant::now() + Duration::from_secs(2));
        let result = read_callback(&mut stream, &self.redirect, deadline)
            .and_then(|url| self.complete(&url));
        // Never reflect the callback query, errors, or code into the browser.
        let (status, body) = match &result {
            Ok(_) => (
                "200 OK",
                "Authorization response received. Return to T.A.R.A to finish verification.",
            ),
            Err(CallbackError::Denied) => ("200 OK", "Authorization cancelled. Return to T.A.R.A."),
            Err(_) => (
                "400 Bad Request",
                "Invalid authorization response. Return to T.A.R.A.",
            ),
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        result.map(Some)
    }
    fn complete(&mut self, callback: &Url) -> Result<CodeExchange, CallbackError> {
        self.ensure_active()?;
        match validate_callback(
            callback,
            &self.redirect,
            &self.state,
            self.issued_client.as_deref(),
        ) {
            Ok((code, client_id)) => {
                let exchange = CodeExchange {
                    client_id,
                    code: Zeroizing::new(code),
                    verifier: std::mem::take(&mut self.verifier),
                    nonce: std::mem::take(&mut self.nonce),
                    redirect: self.redirect.clone(),
                };
                self.finish();
                Ok(exchange)
            }
            Err(CallbackError::Denied) => {
                self.finish();
                Err(CallbackError::Denied)
            }
            Err(error) => Err(error),
        }
    }
}
const MAX_CALLBACK_HEADERS: usize = 16 * 1024;

fn read_callback(
    stream: &mut TcpStream,
    redirect: &Url,
    deadline: Instant,
) -> Result<Url, CallbackError> {
    stream
        .set_nonblocking(false)
        .map_err(|_| CallbackError::CallbackIo)?;
    let mut bytes = Zeroizing::new(Vec::new());
    let mut chunk = Zeroizing::new([0u8; 1024]);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CallbackError::InvalidCallback);
        }
        stream
            .set_read_timeout(Some(remaining))
            .map_err(|_| CallbackError::CallbackIo)?;
        let n = stream
            .read(&mut *chunk)
            .map_err(|_| CallbackError::InvalidCallback)?;
        if n == 0 || bytes.len() + n > MAX_CALLBACK_HEADERS {
            return Err(CallbackError::InvalidCallback);
        }
        bytes.extend_from_slice(&chunk[..n]);
        chunk.zeroize();
        if bytes.ends_with(b"\r\n\r\n") {
            break;
        }
        if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
            return Err(CallbackError::InvalidCallback);
        }
    }
    parse_callback_headers(&bytes, redirect)
}

fn parse_callback_headers(bytes: &[u8], redirect: &Url) -> Result<Url, CallbackError> {
    let invalid = CallbackError::InvalidCallback;
    if bytes.len() > MAX_CALLBACK_HEADERS || !bytes.ends_with(b"\r\n\r\n") {
        return Err(invalid);
    }
    let raw = std::str::from_utf8(bytes).map_err(|_| CallbackError::InvalidCallback)?;
    let mut lines = raw[..raw.len() - 4].split("\r\n");
    let mut request = lines
        .next()
        .ok_or(CallbackError::InvalidCallback)?
        .split(' ');
    if request.next() != Some("GET") {
        return Err(CallbackError::InvalidCallback);
    }
    let target = request.next().ok_or(CallbackError::InvalidCallback)?;
    if request.next() != Some("HTTP/1.1")
        || request.next().is_some()
        || !target.starts_with("/auth/callback?")
        || target.contains('#')
        || target.bytes().any(|b| b <= 32 || b >= 127)
    {
        return Err(CallbackError::InvalidCallback);
    }
    let mut host = None;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(CallbackError::InvalidCallback)?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.bytes().any(|b| b < 32 && b != b'\t' || b == 127)
        {
            return Err(CallbackError::InvalidCallback);
        }
        if name.eq_ignore_ascii_case("host") {
            if host.replace(value.trim()).is_some() {
                return Err(CallbackError::InvalidCallback);
            }
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("content-length")
        {
            return Err(CallbackError::InvalidCallback);
        }
    }
    let authority = format!(
        "127.0.0.1:{}",
        redirect.port().ok_or(CallbackError::InvalidCallback)?
    );
    if host != Some(authority.as_str()) {
        return Err(CallbackError::InvalidCallback);
    }
    Url::parse(&format!("http://{authority}{target}")).map_err(|_| CallbackError::InvalidCallback)
}

impl CodeExchange {
    pub(super) fn registration_id(&self) -> &str {
        &self.client_id
    }
    /// Caller posts this form only to TOKEN_URL, without redirects or retries.
    /// Do not log the form. ID token verification must use the retained nonce.
    fn form(&self) -> [(&str, &str); 6] {
        [
            ("grant_type", "authorization_code"),
            ("client_id", &self.client_id),
            ("code", &self.code),
            ("code_verifier", &self.verifier),
            ("redirect_uri", self.redirect.as_str()),
            ("resource", RESOURCE),
        ]
    }
    fn nonce(&self) -> &str {
        &self.nonce
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ExchangeError {
    Transport,
    Http(u16),
    InvalidResponse,
}

// Deliberately private: not a session, not an inference credential.
// The next milestone must validate the ID token and account binding before activation.
struct UnverifiedTokens {
    client_id: String,
    nonce: Zeroizing<String>,
    id_token: Zeroizing<String>,
    access_token: Zeroizing<String>,
    refresh_token: Option<Zeroizing<String>>,
    scope: String,
    expires_in: u64,
}

fn token_client() -> Result<reqwest::Client, ExchangeError> {
    reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| ExchangeError::Transport)
}

impl CodeExchange {
    pub async fn verify(
        self,
        expected_subject: Option<&str>,
    ) -> Result<identity::VerifiedSession, identity::IdentityError> {
        let tokens = self
            .exchange()
            .await
            .map_err(|_| identity::IdentityError::Transport)?;
        identity::verify_exchange(tokens, expected_subject).await
    }
    fn request(&self, client: &reqwest::Client) -> Result<reqwest::Request, ExchangeError> {
        client
            .post(TOKEN_URL)
            .form(&self.form())
            .build()
            .map_err(|_| ExchangeError::Transport)
    }
    async fn exchange(self) -> Result<UnverifiedTokens, ExchangeError> {
        let client = token_client()?;
        let mut response = client
            .execute(self.request(&client)?)
            .await
            .map_err(|_| ExchangeError::Transport)?;
        if !response.status().is_success() {
            return Err(ExchangeError::Http(response.status().as_u16()));
        }
        const LIMIT: usize = 128 * 1024;
        if response.content_length().is_some_and(|n| n > LIMIT as u64) {
            return Err(ExchangeError::InvalidResponse);
        }
        let mut bytes = Zeroizing::new(Vec::new());
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| ExchangeError::Transport)?
        {
            if bytes.len() + chunk.len() > LIMIT {
                return Err(ExchangeError::InvalidResponse);
            }
            bytes.extend_from_slice(&chunk);
        }
        self.parse_tokens(&bytes)
    }
    fn parse_tokens(self, bytes: &[u8]) -> Result<UnverifiedTokens, ExchangeError> {
        // Parse into owned strings; never print the JSON or a parser error.
        let mut value: Value =
            serde_json::from_slice(bytes).map_err(|_| ExchangeError::InvalidResponse)?;
        fn take_string(v: &mut Value, key: &str) -> Option<Zeroizing<String>> {
            match v.as_object_mut()?.remove(key)? {
                Value::String(s) if !s.trim().is_empty() => Some(Zeroizing::new(s)),
                _ => None,
            }
        }
        let id_token = take_string(&mut value, "id_token").ok_or(ExchangeError::InvalidResponse)?;
        let access_token =
            take_string(&mut value, "access_token").ok_or(ExchangeError::InvalidResponse)?;
        let refresh_token = if value.get("refresh_token").is_some() {
            Some(take_string(&mut value, "refresh_token").ok_or(ExchangeError::InvalidResponse)?)
        } else {
            None
        };
        let scope = take_string(&mut value, "scope")
            .ok_or(ExchangeError::InvalidResponse)?
            .to_string();
        let expires_in = value["expires_in"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or(ExchangeError::InvalidResponse)?;
        if !value["token_type"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("Bearer"))
        {
            return Err(ExchangeError::InvalidResponse);
        }
        Ok(UnverifiedTokens {
            client_id: self.client_id,
            nonce: self.nonce,
            id_token,
            access_token,
            refresh_token,
            scope,
            expires_in,
        })
    }
}

pub fn plan_authorized(granted: &str) -> bool {
    let mut scopes = granted.split_whitespace();
    let direct = scopes.any(|s| s == "chatgpt.tokens.use.direct");
    direct && granted.split_whitespace().any(|s| s == "resource.invoke")
}

// The caller must generate fresh cryptographically random state, nonce and
// verifier, compute the S256 challenge, and bind a loopback listener first.
fn authorization_url(
    host_id: &str,
    redirect: &Url,
    state: &str,
    nonce: &str,
    challenge: &str,
    issued_client: Option<&str>,
) -> Result<Url, CallbackError> {
    if !valid_redirect(redirect)
        || [host_id, state, nonce, challenge]
            .iter()
            .any(|s| s.is_empty())
    {
        return Err(CallbackError::InvalidCallback);
    }
    if issued_client.is_some_and(|id| id.is_empty() || id == DYNAMIC_CLIENT) {
        return Err(CallbackError::InvalidClient);
    }
    let mut url = Url::parse(AUTHORIZE_URL).expect("fixed URL");
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", issued_client.unwrap_or(DYNAMIC_CLIENT))
            .append_pair("ext_agent_host_id", host_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", redirect.as_str())
            .append_pair("scope", SCOPES)
            .append_pair("resource", RESOURCE)
            .append_pair("state", state)
            .append_pair("nonce", nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", challenge);
        if issued_client.is_none() {
            q.append_pair("agent_name_hint", "T.A.R.A");
        }
    }
    Ok(url)
}

fn valid_redirect(uri: &Url) -> bool {
    uri.scheme() == "http"
        && uri.host_str() == Some("127.0.0.1")
        && uri.port().is_some_and(|port| port != 0)
        && uri.path() == "/auth/callback"
        && uri.username().is_empty()
        && uri.password().is_none()
        && uri.query().is_none()
        && uri.fragment().is_none()
}

// Returns the code and client only to a future token-exchange adapter.
// Never log the returned values or the callback URL.
fn validate_callback(
    callback: &Url,
    redirect: &Url,
    expected_state: &str,
    issued_client: Option<&str>,
) -> Result<(String, String), CallbackError> {
    if !valid_redirect(redirect) || callback.fragment().is_some() {
        return Err(CallbackError::InvalidCallback);
    }
    let mut base = callback.clone();
    base.set_query(None);
    if &base != redirect {
        return Err(CallbackError::InvalidCallback);
    }
    let mut params = std::collections::HashMap::new();
    for (key, value) in callback.query_pairs() {
        if params
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return Err(CallbackError::InvalidCallback);
        }
    }
    if expected_state.is_empty() || params.get("state").map(String::as_str) != Some(expected_state)
    {
        return Err(CallbackError::StateMismatch);
    }
    if params.contains_key("error") {
        return Err(CallbackError::Denied);
    }
    let received = params.get("client_id").map(String::as_str);
    let client = match (issued_client, received) {
        (Some(saved), Some(actual)) if saved != actual => return Err(CallbackError::InvalidClient),
        (Some(saved), _) => saved,
        (None, Some(new)) => new,
        _ => return Err(CallbackError::InvalidClient),
    };
    if client.trim().is_empty() || client == DYNAMIC_CLIENT {
        return Err(CallbackError::InvalidClient);
    }
    let code = params
        .get("code")
        .cloned()
        .filter(|s| !s.trim().is_empty())
        .ok_or(CallbackError::MissingCode)?;
    Ok((code, client.to_owned()))
}

pub fn responses_body(model: &str, history: &[Message], instructions: &str) -> Option<Value> {
    if model.trim().is_empty() || history.is_empty() {
        return None;
    }
    let input: Vec<_> = history
        .iter()
        .map(|m| {
            json!({
                "role":match m.role{Role::User=>"user",Role::Assistant=>"assistant"},
                "content":m.body
            })
        })
        .collect();
    let mut body = json!({"model":model.trim(),"input":input,"store":false,"stream":true});
    if !instructions.trim().is_empty() {
        body["instructions"] = json!(instructions.trim());
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn redirect() -> Url {
        Url::parse("http://127.0.0.1:1455/auth/callback").unwrap()
    }
    fn callback(query: &str) -> Url {
        Url::parse(&format!("{}?{}", redirect(), query)).unwrap()
    }
    #[test]
    fn authorization_uses_official_public_client_contract() {
        let url = authorization_url(
            "urn:uuid:fixture",
            &redirect(),
            "state",
            "nonce",
            "challenge",
            None,
        )
        .unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(q["client_id"], DYNAMIC_CLIENT);
        assert_eq!(q["agent_name_hint"], "T.A.R.A");
        assert_eq!(q["redirect_uri"], redirect().as_str());
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["resource"], RESOURCE);
        let url =
            authorization_url("host", &redirect(), "s", "n", "c", Some("oaiapp_fixture")).unwrap();
        assert!(!url.query_pairs().any(|(k, _)| k == "agent_name_hint"));
        let bad = Url::parse("http://localhost:1455/auth/callback").unwrap();
        assert!(authorization_url("host", &bad, "s", "n", "c", None).is_err());
    }
    #[test]
    fn callbacks_fail_closed() {
        let cases = [
            (
                "state=wrong&code=x&client_id=oaiapp_fixture",
                CallbackError::StateMismatch,
            ),
            (
                "state=s&state=s&code=x&client_id=oaiapp_fixture",
                CallbackError::InvalidCallback,
            ),
            ("state=s&error=access_denied&code=x", CallbackError::Denied),
            (
                "state=s&code=x&client_id=dynamic_agent_client",
                CallbackError::InvalidClient,
            ),
            ("state=s&code=x", CallbackError::InvalidClient),
            (
                "state=s&client_id=oaiapp_fixture",
                CallbackError::MissingCode,
            ),
        ];
        for (q, expected) in cases {
            assert_eq!(
                validate_callback(&callback(q), &redirect(), "s", None),
                Err(expected)
            );
        }
        assert_eq!(
            validate_callback(
                &callback("state=s&code=x&client_id=other"),
                &redirect(),
                "s",
                Some("saved")
            ),
            Err(CallbackError::InvalidClient)
        );
        assert_eq!(
            validate_callback(&callback("state=s&code=x"), &redirect(), "s", Some("saved")),
            Ok(("x".into(), "saved".into()))
        );
        assert_eq!(
            validate_callback(
                &callback("state=s&code=x&client_id=oaiapp_fixture"),
                &redirect(),
                "s",
                None
            ),
            Ok(("x".into(), "oaiapp_fixture".into()))
        );
    }
    #[test]
    fn identity_alone_does_not_enable_plan_and_payload_uses_responses() {
        assert!(!plan_authorized("openid profile email"));
        assert!(!plan_authorized(
            "resource.invoke chatgpt.tokens.use.direct.extra"
        ));
        assert!(plan_authorized(SCOPES));
        let body = responses_body(
            "available-model",
            &[Message::new(Role::User, "Hello")],
            "Be concise",
        )
        .unwrap();
        assert_eq!(body["instructions"], "Be concise");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(body["input"][0]["role"], "user");
        assert!(body.get("messages").is_none());
        assert!(responses_body("", &[Message::new(Role::User, "Hello")], "").is_none());
    }
    #[test]
    fn pkce_matches_rfc7636_vector() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
    #[test]
    fn fresh_attempts_bind_distinct_random_values_and_exact_loopback() {
        let mut first = PendingAuthorization::begin("fixture-host".into(), None).unwrap();
        let mut second = PendingAuthorization::begin("fixture-host".into(), None).unwrap();
        let url = first.browser_url().unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(
            first
                .listener()
                .unwrap()
                .local_addr()
                .unwrap()
                .ip()
                .to_string(),
            "127.0.0.1"
        );
        assert_eq!(q["redirect_uri"], first.redirect.as_str());
        assert_eq!(q["code_challenge"], pkce_challenge(&first.verifier));
        assert_ne!(first.state.as_str(), second.state.as_str());
        assert_ne!(first.nonce.as_str(), second.nonce.as_str());
        assert_ne!(first.verifier.as_str(), second.verifier.as_str());
        assert_eq!(first.verifier.len(), 43);
        let mut callback = first.redirect.clone();
        callback
            .query_pairs_mut()
            .append_pair("state", &first.state)
            .append_pair("code", "fixture-code")
            .append_pair("client_id", "oaiapp_fixture");
        let expected_redirect = first.redirect.to_string();
        let expected_nonce = first.nonce.to_string();
        let exchange = first.complete(&callback).unwrap();
        let form: std::collections::HashMap<_, _> = exchange.form().into_iter().collect();
        assert_eq!(form["redirect_uri"], expected_redirect);
        assert_eq!(form["client_id"], "oaiapp_fixture");
        assert_eq!(form["grant_type"], "authorization_code");
        assert_eq!(form["resource"], RESOURCE);
        assert_eq!(pkce_challenge(form["code_verifier"]), q["code_challenge"]);
        assert_eq!(exchange.nonce(), expected_nonce);
        assert!(!form.contains_key("client_secret"));
        assert_eq!(
            second.complete(&callback).err(),
            Some(CallbackError::InvalidCallback)
        );
    }
    #[test]
    fn invalid_callback_preserves_attempt_and_terminal_callbacks_cannot_replay() {
        let mut attempt = PendingAuthorization::begin("fixture-host".into(), None).unwrap();
        let mut bad = attempt.redirect.clone();
        bad.query_pairs_mut()
            .append_pair("state", "wrong")
            .append_pair("code", "fixture")
            .append_pair("client_id", "oaiapp_fixture");
        assert_eq!(
            attempt.complete(&bad).err(),
            Some(CallbackError::StateMismatch)
        );
        assert!(attempt.browser_url().is_ok());
        let mut valid = attempt.redirect.clone();
        valid
            .query_pairs_mut()
            .append_pair("state", &attempt.state)
            .append_pair("code", "fixture")
            .append_pair("client_id", "oaiapp_fixture");
        assert!(attempt.complete(&valid).is_ok());
        assert_eq!(
            attempt.complete(&valid).err(),
            Some(CallbackError::Finished)
        );
        assert!(attempt.listener.is_none());
        assert!(attempt.state.is_empty());
    }
    #[test]
    fn denied_and_expired_attempts_close_listener() {
        let mut attempt = PendingAuthorization::begin("fixture-host".into(), None).unwrap();
        let mut denied = attempt.redirect.clone();
        denied
            .query_pairs_mut()
            .append_pair("state", &attempt.state)
            .append_pair("error", "access_denied");
        assert_eq!(attempt.complete(&denied).err(), Some(CallbackError::Denied));
        assert_eq!(attempt.browser_url().err(), Some(CallbackError::Finished));
        let mut expired = PendingAuthorization::begin("fixture-host".into(), None).unwrap();
        expired.deadline = Instant::now();
        assert_eq!(expired.browser_url().err(), Some(CallbackError::Expired));
        assert!(expired.listener.is_none());
    }
    #[test]
    fn callback_http_rejects_wrong_host_path_method_and_duplicate_host() {
        let redirect = redirect();
        for raw in [
            "POST /auth/callback?state=x HTTP/1.1\r\nHost: 127.0.0.1:1455\r\n\r\n",
            "GET /other/../auth/callback?state=x HTTP/1.1\r\nHost: 127.0.0.1:1455\r\n\r\n",
            "GET /auth/callback?state=x HTTP/1.1\r\nHost: localhost:1455\r\n\r\n",
            "GET /auth/callback?state=x HTTP/1.1\r\nHost: 127.0.0.1:1455\r\nHost: other\r\n\r\n",
            "GET /auth/callback?state=x HTTP/1.1\r\nHost: 127.0.0.1:1455\r\nTransfer-Encoding: chunked\r\n\r\n",
        ] {
            assert!(parse_callback_headers(raw.as_bytes(), &redirect).is_err());
        }
        assert!(parse_callback_headers(&vec![b'x'; MAX_CALLBACK_HEADERS + 1], &redirect).is_err());
    }
    #[test]
    fn real_loopback_callback_accepts_only_matching_attempt_and_never_reflects_code() {
        let mut attempt = PendingAuthorization::begin("fixture-host".into(), None).unwrap();
        assert!(attempt.poll_callback().unwrap().is_none());
        let addr = attempt.listener().unwrap().local_addr().unwrap();
        let mut socket = TcpStream::connect(addr).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        write!(socket,"GET /auth/callback?state=wrong&code=fixture-only&client_id=oaiapp_fixture HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
        assert_eq!(
            attempt.poll_callback().err(),
            Some(CallbackError::StateMismatch)
        );
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 400"));
        assert!(!response.contains("fixture-only"));
        let mut socket = TcpStream::connect(addr).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        write!(socket,"GET /auth/callback?state={}&code=fixture-only&client_id=oaiapp_fixture HTTP/1.1\r\nHost: {addr}\r\n\r\n",attempt.state.as_str()).unwrap();
        let exchange = attempt.poll_callback().unwrap().unwrap();
        response.clear();
        socket.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(response.contains("Cache-Control: no-store"));
        assert!(!response.contains("fixture-only"));
        assert_eq!(exchange.code.as_str(), "fixture-only");
        assert_eq!(attempt.poll_callback().err(), Some(CallbackError::Finished));
    }
    fn exchange_fixture() -> CodeExchange {
        let mut attempt = PendingAuthorization::begin("fixture-host".into(), None).unwrap();
        let mut callback = attempt.redirect.clone();
        callback
            .query_pairs_mut()
            .append_pair("state", &attempt.state)
            .append_pair("code", "fixture-code")
            .append_pair("client_id", "oaiapp_fixture");
        attempt.complete(&callback).unwrap()
    }
    #[test]
    fn token_request_is_pinned_and_token_response_is_not_a_verified_session() {
        let exchange = exchange_fixture();
        let request = exchange.request(&token_client().unwrap()).unwrap();
        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(request.url().as_str(), TOKEN_URL);
        assert_eq!(
            request.headers()["content-type"],
            "application/x-www-form-urlencoded"
        );
        let form = std::str::from_utf8(request.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(form.contains("grant_type=authorization_code"));
        assert!(form.contains("client_id=oaiapp_fixture"));
        assert!(form.contains("code_verifier="));
        assert!(!form.contains("client_secret"));
        let nonce = exchange.nonce().to_owned();
        let result=exchange.parse_tokens(br#"{"id_token":"fixture-id","access_token":"fixture-access","refresh_token":"fixture-refresh","scope":"openid profile","expires_in":3600,"token_type":"Bearer"}"#).unwrap();
        assert_eq!(result.client_id, "oaiapp_fixture");
        assert_eq!(result.nonce.as_str(), nonce);
        assert!(!plan_authorized(&result.scope));
        assert_eq!(result.expires_in, 3600);
        assert!(
            exchange_fixture()
                .parse_tokens(br#"{"access_token":"fixture","token_type":"Bearer","expires_in":1}"#)
                .is_err()
        );
    }
    #[test]
    fn optional_refresh_token_must_be_absent_or_nonempty_string() {
        let body=br#"{"id_token":"fixture-id","access_token":"fixture-access","scope":"openid profile","expires_in":3600,"token_type":"Bearer"}"#;
        assert!(
            exchange_fixture()
                .parse_tokens(body)
                .unwrap()
                .refresh_token
                .is_none()
        );
        for value in [json!(""), json!("   "), json!(null), json!(123)] {
            let mut packet: Value = serde_json::from_slice(body).unwrap();
            packet["refresh_token"] = value;
            assert_eq!(
                exchange_fixture()
                    .parse_tokens(&serde_json::to_vec(&packet).unwrap())
                    .err(),
                Some(ExchangeError::InvalidResponse)
            );
        }
    }
}
