//! Official GitHub device OAuth, foreground and explicitly requested only.
//! Separate transient credentials; no provider/browser credentials or disk secrets.
use serde_json::Value;
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};
fn client() -> Result<reqwest::Client, ()> {
    reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(4))
        .build()
        .map_err(|_| ())
}
async fn bounded(mut response: reqwest::Response) -> Result<Zeroizing<Vec<u8>>, ()> {
    if !response.status().is_success() || response.content_length().is_some_and(|v| v > 65536) {
        return Err(());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 65536 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
fn erase(value: &mut Value) {
    match value {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(erase),
        Value::Object(o) => o.values_mut().for_each(erase),
        _ => {}
    }
}
/// No Debug/Serialize/Clone: token bytes cannot enter UI state snapshots or logs.
pub struct Session {
    token: Zeroizing<String>,
    binding: String,
    expires: Option<Instant>,
}
impl Session {
    pub fn binding(&self) -> &str {
        &self.binding
    }
    pub fn active(&self) -> bool {
        self.expires.is_none_or(|v| Instant::now() < v)
    }
    fn from_response(mut value: Value) -> Result<Self, ()> {
        let result = (|| {
            // No scope grants public read-only data only. Reject prior broader grants.
            if value["token_type"] != "bearer" || value["scope"] != "" {
                return Err(());
            }
            let token = match value["access_token"].take() {
                Value::String(v) => Zeroizing::new(v),
                _ => return Err(()),
            };
            if !(20..=512).contains(&token.len())
                || !token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            {
                return Err(());
            }
            let expires = match value.get("expires_in") {
                Some(v) => Some(
                    Instant::now()
                        + Duration::from_secs(
                            v.as_u64().filter(|v| (1..=86400).contains(v)).ok_or(())?,
                        ),
                ),
                None => None,
            };
            Ok(Self {
                token,
                binding: crate::native_session_auth::nonce()?,
                expires,
            })
        })();
        erase(&mut value);
        result
    }
    #[cfg(test)]
    pub(crate) fn synthetic() -> Self {
        Self::from_response(serde_json::json!({"token_type":"bearer","scope":"","access_token":"synthetic_token_never_used_on_network"})).unwrap()
    }
}
pub struct Device {
    client_id: String,
    code: Zeroizing<String>,
    pub user_code: String,
    pub verification_uri: String,
    expires: Instant,
    next: Instant,
    interval: Duration,
    closed: bool,
}
pub enum Poll {
    Pending,
    Authorized(Session),
}
impl Device {
    /// Caller must obtain explicit consent for this connector/client ID first.
    pub async fn begin(client_id: &str, consent: bool) -> Result<Self, ()> {
        if !consent
            || client_id.len() > 128
            || client_id.is_empty()
            || !client_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(());
        }
        let bytes = bounded(
            client()?
                .post("https://github.com/login/device/code")
                .header("Accept", "application/json")
                .form(&[("client_id", client_id), ("scope", "")])
                .send()
                .await
                .map_err(|_| ())?,
        )
        .await?;
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
        let result = Self::from_device(client_id, &mut value);
        erase(&mut value);
        result
    }
    fn from_device(client_id: &str, value: &mut Value) -> Result<Self, ()> {
        if value["verification_uri"] != "https://github.com/login/device" {
            return Err(());
        }
        let code = match value["device_code"].take() {
            Value::String(v) => Zeroizing::new(v),
            _ => return Err(()),
        };
        if code.len() != 40 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(());
        }
        let user_code = value["user_code"].as_str().ok_or(())?.to_owned();
        if user_code.len() != 9
            || !user_code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(());
        }
        let life = value["expires_in"]
            .as_u64()
            .filter(|v| (1..=900).contains(v))
            .ok_or(())?;
        let interval = Duration::from_secs(
            value["interval"]
                .as_u64()
                .filter(|v| (5..=60).contains(v))
                .ok_or(())?,
        );
        let now = Instant::now();
        Ok(Self {
            client_id: client_id.into(),
            code,
            user_code,
            verification_uri: "https://github.com/login/device".into(),
            expires: now + Duration::from_secs(life),
            next: now + interval,
            interval,
            closed: false,
        })
    }
    pub fn cancel(&mut self) {
        self.closed = true;
        self.code.zeroize();
    }
    /// A single bounded poll. No daemon, implicit restart or retry after unknown transport outcome.
    pub async fn poll(&mut self) -> Result<Poll, ()> {
        if self.closed || Instant::now() >= self.expires {
            self.cancel();
            return Err(());
        }
        if Instant::now() < self.next {
            return Ok(Poll::Pending);
        }
        // Consume before network: an uncertain response closes this authorization attempt.
        self.closed = true;
        let bytes = bounded(
            client()?
                .post("https://github.com/login/oauth/access_token")
                .header("Accept", "application/json")
                .form(&[
                    ("client_id", self.client_id.as_str()),
                    ("device_code", self.code.as_str()),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ])
                .send()
                .await
                .map_err(|_| ())?,
        )
        .await?;
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
        let result = match value["error"].as_str() {
            Some("authorization_pending") => {
                self.closed = false;
                self.next = Instant::now() + self.interval;
                Ok(Poll::Pending)
            }
            Some("slow_down") => {
                self.interval += Duration::from_secs(5);
                self.closed = false;
                self.next = Instant::now() + self.interval;
                Ok(Poll::Pending)
            }
            Some(_) => Err(()),
            None => Session::from_response(value.take()).map(Poll::Authorized),
        };
        erase(&mut value);
        if self.closed {
            self.code.zeroize();
        }
        result
    }
}
/// Only the reviewed executor may call this fixed read-only official endpoint.
/// No supplied URL, path, header, body, or private repository access.
pub(crate) async fn read_public_profile(session: &Session) -> Result<String, ()> {
    if !session.active() {
        return Err(());
    }
    let response = client()?
        .get("https://api.github.com/user")
        .bearer_auth(session.token.as_str())
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2026-03-10")
        .header("User-Agent", "TARA-reviewed-readonly-connector")
        .send()
        .await
        .map_err(|_| ())?;
    // Recheck actual scope on every API response; edits to OAuth grants fail closed.
    if response
        .headers()
        .get("x-oauth-scopes")
        .and_then(|v| v.to_str().ok())
        != Some("")
    {
        return Err(());
    }
    let bytes = bounded(response).await?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
    let id = value["id"].as_u64().filter(|v| *v > 0).ok_or(())?;
    let login = value["login"]
        .as_str()
        .filter(|v| {
            v.len() <= 64
                && !v.is_empty()
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .ok_or(())?;
    // Return only this public projection; no email, biography or private counters.
    Ok(
        serde_json::json!({"id":id,"login":login,"source":"https://api.github.com/user"})
            .to_string(),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn tokens_reject_write_scopes_and_device_urls_are_fixed() {
        assert!(Session::from_response(json!({"token_type":"bearer","scope":"repo","access_token":"synthetic_token_never_used"})).is_err());
        assert!(Session::from_response(json!({"token_type":"bearer","scope":"read:user","access_token":"synthetic_token_never_used"})).is_err());
        let mut value = json!({"device_code":"a".repeat(40),"verification_uri":"https://github.com/login/device","user_code":"ABCD-EFGH","interval":5,"expires_in":900});
        let mut d = Device::from_device("synthetic", &mut value).unwrap();
        d.cancel();
        assert!(d.closed);
        assert!(d.code.is_empty());
        value["verification_uri"] = json!("https://example.invalid");
        assert!(Device::from_device("synthetic", &mut value).is_err());
    }
}
