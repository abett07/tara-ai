//! Pure contracts for official ChatGPT-plan OAuth. No credentials or I/O.
use reqwest::Url;
use serde_json::{Value, json};

use super::{Message, Role};

pub const RESPONSES_URL: &str = "https://api.openai.com/v1/responses";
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
}

pub fn plan_authorized(granted: &str) -> bool {
    let mut scopes = granted.split_whitespace();
    let direct = scopes.any(|s| s == "chatgpt.tokens.use.direct");
    direct && granted.split_whitespace().any(|s| s == "resource.invoke")
}

// The caller must generate fresh cryptographically random state, nonce and
// verifier, compute the S256 challenge, and bind a loopback listener first.
pub fn authorization_url(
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
            q.append_pair("agent_name_hint", "Stillroom");
        }
    }
    Ok(url)
}

fn valid_redirect(uri: &Url) -> bool {
    uri.scheme() == "http"
        && uri.host_str() == Some("127.0.0.1")
        && uri.port().is_some()
        && uri.path() == "/auth/callback"
        && uri.username().is_empty()
        && uri.password().is_none()
        && uri.query().is_none()
        && uri.fragment().is_none()
}

// Returns the code and client only to a future token-exchange adapter.
// Never log the returned values or the callback URL.
pub fn validate_callback(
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
    if client.is_empty() || client == DYNAMIC_CLIENT {
        return Err(CallbackError::InvalidClient);
    }
    let code = params
        .get("code")
        .cloned()
        .filter(|s| !s.is_empty())
        .ok_or(CallbackError::MissingCode)?;
    Ok((code, client.to_owned()))
}

pub fn responses_body(model: &str, history: &[Message]) -> Option<Value> {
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
    Some(json!({"model":model.trim(),"input":input,"store":false,"stream":true}))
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
        assert_eq!(q["agent_name_hint"], "Stillroom");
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
        let body = responses_body("available-model", &[Message::new(Role::User, "Hello")]).unwrap();
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(body["input"][0]["role"], "user");
        assert!(body.get("messages").is_none());
        assert!(responses_body("", &[Message::new(Role::User, "Hello")]).is_none());
    }
}
