//! Dormant official ChatGPT-plan OAuth protocol foundation. No remote calls.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};
use std::{
    net::TcpListener,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

use super::{Message, Role};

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
}

/// A fresh, one-use attempt. The listener is bound before a URL is produced.
/// The future HTTP callback adapter must accept bounded GETs on this listener,
/// check the exact Host/path, and pass only the validated callback URL here.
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
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(&*bytes)))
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
    pub fn listener(&mut self) -> Result<&TcpListener, CallbackError> {
        self.ensure_active()?;
        self.listener.as_ref().ok_or(CallbackError::Finished)
    }
    pub fn complete(&mut self, callback: &Url) -> Result<CodeExchange, CallbackError> {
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
impl CodeExchange {
    /// Caller posts this form only to TOKEN_URL, without redirects or retries.
    /// Do not log the form. ID token verification must use the retained nonce.
    pub fn form(&self) -> [(&str, &str); 6] {
        [
            ("grant_type", "authorization_code"),
            ("client_id", &self.client_id),
            ("code", &self.code),
            ("code_verifier", &self.verifier),
            ("redirect_uri", self.redirect.as_str()),
            ("resource", RESOURCE),
        ]
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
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
}
