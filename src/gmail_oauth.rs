//! Official Google desktop OAuth/PKCE. Foreground, explicit metadata-profile consent only.
//! Configuration and tokens have no Debug/Serialize implementations or logging path.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};
pub const SCOPE: &str = "https://www.googleapis.com/auth/gmail.metadata";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
fn erase(v: &mut Value) {
    match v {
        Value::String(s) => s.zeroize(),
        Value::Object(o) => o.values_mut().for_each(erase),
        Value::Array(a) => a.iter_mut().for_each(erase),
        _ => {}
    }
}
fn random() -> Result<Zeroizing<String>, ()> {
    Ok(Zeroizing::new(format!(
        "{}{}",
        crate::native_session_auth::nonce()?,
        crate::native_session_auth::nonce()?
    )))
}
#[cfg(unix)]
fn private_read(path: &Path, max: u64) -> Result<Zeroizing<Vec<u8>>, ()> {
    use rustix::fs::{Mode, OFlags, open};
    use std::os::unix::fs::MetadataExt;
    let f = File::from(
        open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| ())?,
    );
    let a = f.metadata().map_err(|_| ())?;
    if !a.is_file()
        || a.uid() != rustix::process::geteuid().as_raw()
        || a.mode() & 0o7777 != 0o600
        || a.nlink() != 1
        || a.len() == 0
        || a.len() > max
    {
        return Err(());
    }
    let mut b = Zeroizing::new(Vec::new());
    (&f).take(max + 1).read_to_end(&mut b).map_err(|_| ())?;
    let z = f.metadata().map_err(|_| ())?;
    if b.len() as u64 != a.len()
        || a.len() != z.len()
        || a.mtime_nsec() != z.mtime_nsec()
        || a.ctime_nsec() != z.ctime_nsec()
        || a.mtime() != z.mtime()
        || a.ctime() != z.ctime()
    {
        return Err(());
    }
    Ok(b)
}
pub struct Config {
    id: Zeroizing<String>,
    secret: Zeroizing<String>,
}
impl Config {
    pub fn load(path: &Path) -> Result<Self, ()> {
        let raw = private_read(path, 16384)?;
        let mut v: Value = serde_json::from_slice(&raw).map_err(|_| ())?;
        let result = (|| {
            let c = &v["installed"];
            if !c.is_object()
                || c["auth_uri"] != "https://accounts.google.com/o/oauth2/auth"
                || c["token_uri"] != TOKEN
            {
                return Err(());
            }
            let id = c["client_id"]
                .as_str()
                .filter(|s| {
                    s.len() < 256
                        && s.ends_with(".apps.googleusercontent.com")
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                })
                .ok_or(())?;
            let secret = c["client_secret"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() < 256 && !s.chars().any(char::is_control))
                .ok_or(())?;
            Ok(Self {
                id: Zeroizing::new(id.into()),
                secret: Zeroizing::new(secret.into()),
            })
        })();
        erase(&mut v);
        result
    }
}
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
async fn bounded(mut r: reqwest::Response) -> Result<Zeroizing<Vec<u8>>, ()> {
    if !r.status().is_success() || r.content_length().is_some_and(|n| n > 16384) {
        return Err(());
    }
    let mut b = Zeroizing::new(Vec::new());
    while let Some(c) = r.chunk().await.map_err(|_| ())? {
        if b.len() + c.len() > 16384 {
            return Err(());
        }
        b.extend_from_slice(&c);
    }
    Ok(b)
}
pub struct Session {
    access: Zeroizing<String>,
    refresh: Zeroizing<String>,
    expires: i64,
}
fn token_text(v: &Value, key: &str) -> Result<Zeroizing<String>, ()> {
    let s = v[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && s.bytes().all(|b| (33..127).contains(&b)))
        .ok_or(())?;
    Ok(Zeroizing::new(s.into()))
}
fn now() -> i64 {
    crate::runs::unix_now() as i64
}
impl Session {
    fn parse(raw: &[u8], previous_refresh: Option<&str>) -> Result<Self, ()> {
        let mut v: Value = serde_json::from_slice(raw).map_err(|_| ())?;
        let r = (|| {
            if v["token_type"] != "Bearer"
                || (v["scope"] != SCOPE
                    && !(previous_refresh.is_some() && v.get("scope").is_none()))
            {
                return Err(());
            }
            let ttl = v["expires_in"]
                .as_i64()
                .filter(|n| (1..=86400).contains(n))
                .ok_or(())?;
            let refresh = if v.get("refresh_token").is_some() {
                token_text(&v, "refresh_token")?
            } else {
                Zeroizing::new(previous_refresh.ok_or(())?.to_owned())
            };
            Ok(Self {
                access: token_text(&v, "access_token")?,
                refresh,
                expires: now() + ttl,
            })
        })();
        erase(&mut v);
        r
    }
    pub async fn refresh(&mut self, config: &Config, consent: bool) -> Result<(), ()> {
        if !consent {
            return Err(());
        }
        // An unknown exchange is not retried. Expired/revoked testing grants require normal consent again.
        let raw = bounded(
            client()?
                .post(TOKEN)
                .form(&[
                    ("client_id", config.id.as_str()),
                    ("client_secret", config.secret.as_str()),
                    ("refresh_token", self.refresh.as_str()),
                    ("grant_type", "refresh_token"),
                ])
                .send()
                .await
                .map_err(|_| ())?,
        )
        .await?;
        let next = Self::parse(&raw, Some(&self.refresh))?;
        *self = next;
        Ok(())
    }
    /// Fetch only the profile projection. No message-list, message-read or send endpoint exists here.
    pub async fn verify_profile(&self, consent: bool) -> Result<(), ()> {
        if !consent || self.expires <= now() + 15 {
            return Err(());
        }
        let raw = bounded(
            client()?
                .get("https://gmail.googleapis.com/gmail/v1/users/me/profile?fields=emailAddress")
                .bearer_auth(self.access.as_str())
                .send()
                .await
                .map_err(|_| ())?,
        )
        .await?;
        let mut v: Value = serde_json::from_slice(&raw).map_err(|_| ())?;
        let valid = v.as_object().is_some_and(|o| o.len() == 1)
            && v["emailAddress"].as_str().is_some_and(|s| {
                s.len() <= 254 && s.contains('@') && !s.chars().any(char::is_control)
            });
        erase(&mut v);
        if valid { Ok(()) } else { Err(()) }
    }
    /// Provider revocation is explicit. Never report success after a failed/unknown request.
    pub async fn revoke(&mut self, consent: bool) -> Result<(), ()> {
        if !consent {
            return Err(());
        }
        let r = client()?
            .post("https://oauth2.googleapis.com/revoke")
            .form(&[("token", self.refresh.as_str())])
            .send()
            .await
            .map_err(|_| ())?;
        if r.status() != 200 {
            return Err(());
        }
        self.access.zeroize();
        self.refresh.zeroize();
        self.expires = 0;
        Ok(())
    }
    /// Save outside Git in a pre-existing owner-only directory, using atomic replacement.
    pub fn save(&self, path: &Path) -> Result<(), ()> {
        use rustix::fs::{Mode, OFlags, open, openat, renameat};
        use std::os::unix::fs::MetadataExt;
        let parent = path.parent().ok_or(())?;
        let dir = File::from(
            open(
                parent,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| ())?,
        );
        let stat = dir.metadata().map_err(|_| ())?;
        if stat.uid() != rustix::process::geteuid().as_raw() || stat.mode() & 0o7777 != 0o700 {
            return Err(());
        }
        let mut value = serde_json::json!({"scope":SCOPE,"access":self.access.as_str(),"refresh":self.refresh.as_str(),"expires":self.expires});
        let raw = Zeroizing::new(serde_json::to_vec(&value).map_err(|_| ())?);
        erase(&mut value);
        let temp = format!(".gmail-{}", crate::native_session_auth::nonce()?);
        let result = (|| {
            let mut f = File::from(
                openat(
                    &dir,
                    temp.as_str(),
                    OFlags::WRONLY
                        | OFlags::CREATE
                        | OFlags::EXCL
                        | OFlags::NOFOLLOW
                        | OFlags::CLOEXEC,
                    Mode::RUSR | Mode::WUSR,
                )
                .map_err(|_| ())?,
            );
            f.write_all(&raw).map_err(|_| ())?;
            f.sync_all().map_err(|_| ())?;
            renameat(&dir, temp.as_str(), &dir, path.file_name().ok_or(())?).map_err(|_| ())?;
            dir.sync_all().map_err(|_| ())
        })();
        if result.is_err() {
            let _ = rustix::fs::unlinkat(&dir, temp.as_str(), rustix::fs::AtFlags::empty());
        }
        result
    }
    pub fn load(path: &Path) -> Result<Self, ()> {
        let raw = private_read(path, 16384)?;
        let mut v: Value = serde_json::from_slice(&raw).map_err(|_| ())?;
        let r = (|| {
            if v["scope"] != SCOPE {
                return Err(());
            }
            Ok(Self {
                access: token_text(&v, "access")?,
                refresh: token_text(&v, "refresh")?,
                expires: v["expires"]
                    .as_i64()
                    .filter(|n| *n > 0 && *n <= now() + 86400)
                    .ok_or(())?,
            })
        })();
        erase(&mut v);
        r
    }
}
fn callback(raw: &str, host: &str, state: &str) -> Result<Zeroizing<String>, ()> {
    if raw.len() > 8192 || !raw.ends_with("\r\n\r\n") {
        return Err(());
    }
    let mut lines = raw.split("\r\n");
    let first = lines.next().ok_or(())?;
    let mut words = first.split(' ');
    if words.next() != Some("GET") {
        return Err(());
    }
    let target = words
        .next()
        .filter(|s| s.starts_with("/oauth2/callback?") && s.len() <= 4096)
        .ok_or(())?;
    if words.next() != Some("HTTP/1.1") || words.next().is_some() {
        return Err(());
    }
    let mut hosts = 0;
    for l in lines.filter(|l| !l.is_empty()) {
        let (k, v) = l.split_once(':').ok_or(())?;
        match k.to_ascii_lowercase().as_str() {
            "host" => {
                if v.trim() != host {
                    return Err(());
                }
                hosts += 1;
            }
            "origin" | "transfer-encoding" | "content-length" => return Err(()),
            _ => {}
        }
    }
    if hosts != 1 {
        return Err(());
    }
    let url = reqwest::Url::parse(&format!("http://{host}{target}")).map_err(|_| ())?;
    if url.path() != "/oauth2/callback" || url.fragment().is_some() {
        return Err(());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut code = None;
    let mut matched = false;
    for (k, v) in url.query_pairs() {
        if !seen.insert(k.to_string()) {
            return Err(());
        }
        match k.as_ref() {
            "state" => matched = v == state,
            "code" => {
                if v.len() > 4096 || v.is_empty() || v.chars().any(char::is_control) {
                    return Err(());
                }
                code = Some(Zeroizing::new(v.to_string()));
            }
            "scope" | "authuser" | "prompt" => {}
            _ => return Err(()),
        }
    }
    if !matched {
        return Err(());
    }
    code.ok_or(())
}
pub async fn authorize_profile(config: &Config, consent: bool) -> Result<Session, ()> {
    if !consent {
        return Err(());
    }
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|_| ())?;
    listener.set_nonblocking(true).map_err(|_| ())?;
    let host = listener.local_addr().map_err(|_| ())?.to_string();
    let redirect = format!("http://{host}/oauth2/callback");
    let state = random()?;
    let verifier = random()?;
    let challenge = URL_SAFE_NO_PAD
        .encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref());
    let mut url =
        reqwest::Url::parse("https://accounts.google.com/o/oauth2/v2/auth").map_err(|_| ())?;
    url.query_pairs_mut().extend_pairs(&[
        ("client_id", config.id.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", state.as_str()),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("include_granted_scopes", "false"),
    ]);
    let mut opener = std::process::Command::new("/usr/bin/xdg-open")
        .arg(url.as_str())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    // Reap the opener independently; Google's interactive browser remains the user's.
    std::thread::spawn(move || {
        let _ = opener.wait();
    });
    println!(
        "Google consent opened. Complete sign-in in your normal browser; waiting up to ten minutes."
    );
    let deadline = Instant::now() + Duration::from_secs(600);
    let mut attempts = 0;
    let code = loop {
        if Instant::now() >= deadline || attempts >= 64 {
            return Err(());
        }
        match listener.accept() {
            Ok((mut socket, peer)) => {
                attempts += 1;
                if !peer.ip().is_loopback() {
                    continue;
                }
                socket
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .map_err(|_| ())?;
                socket
                    .set_write_timeout(Some(Duration::from_secs(1)))
                    .map_err(|_| ())?;
                let mut bytes = Zeroizing::new(Vec::new());
                let mut b = [0; 1];
                let read_deadline = Instant::now() + Duration::from_secs(3);
                while bytes.len() < 8192
                    && Instant::now() < read_deadline
                    && socket.read(&mut b).ok() == Some(1)
                {
                    bytes.push(b[0]);
                    if bytes.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let result = std::str::from_utf8(&bytes)
                    .map_err(|_| ())
                    .and_then(|s| callback(s, &host, &state));
                let message = if result.is_ok() {
                    "Authorization received. You may close this tab."
                } else {
                    "Authorization rejected. Continue in the original Google consent window."
                };
                let status = if result.is_ok() { 200 } else { 400 };
                let _ = write!(
                    socket,
                    "HTTP/1.1 {status} Result\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{message}",
                    message.len()
                );
                if let Ok(code) = result {
                    break code;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(_) => return Err(()),
        }
    };
    drop(listener);
    let raw = bounded(
        client()?
            .post(TOKEN)
            .form(&[
                ("client_id", config.id.as_str()),
                ("client_secret", config.secret.as_str()),
                ("code", code.as_str()),
                ("code_verifier", verifier.as_str()),
                ("redirect_uri", redirect.as_str()),
                ("grant_type", "authorization_code"),
            ])
            .send()
            .await
            .map_err(|_| ())?,
    )
    .await?;
    Session::parse(&raw, None)
}
/// Serialize foreground profile lifecycle commands across local processes.
pub fn profile_command(action: &str) -> Result<(), ()> {
    use rustix::fs::{FlockOperation, Mode, OFlags, flock, open, openat};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let root = directories::BaseDirs::new()
        .ok_or(())?
        .config_dir()
        .join("tara");
    let config = Config::load(&root.join("google-oauth-client.json"))?;
    if action == "--gmail-profile-check-config" {
        println!("Private installed-app OAuth client validated. No network access.");
        return Ok(());
    }
    let vault = root.join("connector-secrets");
    match std::fs::DirBuilder::new().mode(0o700).create(&vault) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(()),
    }
    let dir = File::from(
        open(
            &vault,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| ())?,
    );
    let m = dir.metadata().map_err(|_| ())?;
    if m.uid() != rustix::process::geteuid().as_raw() || m.mode() & 0o7777 != 0o700 {
        return Err(());
    }
    let lock = File::from(
        openat(
            &dir,
            "gmail-profile.lock",
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| ())?,
    );
    let m = lock.metadata().map_err(|_| ())?;
    if !m.is_file()
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.nlink() != 1
        || m.mode() & 0o7777 != 0o600
    {
        return Err(());
    }
    flock(&lock, FlockOperation::NonBlockingLockExclusive).map_err(|_| ())?;
    let path = vault.join("gmail-profile.json");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| ())?;
    rt.block_on(async{
        match action{
            "--gmail-profile-consent"=>{
                let session=authorize_profile(&config,true).await?;
                session.verify_profile(true).await?;
                session.save(&path)?;
                println!("Gmail profile verified with gmail.metadata; no messages accessed. Private grant saved locally.");
            }
            "--gmail-profile-status"=>{
                let session=Session::load(&path)?;
                println!("{}",if session.expires>now()+15{"Local Gmail profile grant present; not freshly verified."}else{"Local Gmail profile grant expired; explicit refresh or consent required."});
            }
            "--gmail-profile-verify"=>{
                let session=Session::load(&path)?;session.verify_profile(true).await?;
                println!("Gmail profile verified; no messages accessed.");
            }
            "--gmail-profile-refresh"=>{
                let mut session=Session::load(&path)?;session.refresh(&config,true).await?;
                session.save(&path)?;session.verify_profile(true).await?;
                println!("Gmail profile grant refreshed and verified; no messages accessed.");
            }
            "--gmail-profile-revoke"=>{
                let mut session=Session::load(&path)?;session.revoke(true).await?;
                rustix::fs::unlinkat(&dir,"gmail-profile.json",rustix::fs::AtFlags::empty()).map_err(|_|())?;
                dir.sync_all().map_err(|_|())?;
                println!("Provider confirmed revocation; local grant removed.");
            }
            _=>return Err(())
        }
        Ok(())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_rejects_wrong_state_duplicate_code_and_foreign_host() {
        let valid = "GET /oauth2/callback?state=expected&code=synthetic HTTP/1.1\r\nHost: 127.0.0.1:12345\r\n\r\n";
        assert!(callback(valid, "127.0.0.1:12345", "expected").is_ok());
        for bad in [
            valid.replace("expected", "other"),
            valid.replace("code=synthetic", "code=synthetic&code=other"),
            valid.replace("Host: 127.0.0.1", "Host: evil.invalid"),
            valid.replace("GET ", "POST "),
            valid.replace("\r\n\r\n", "\r\nOrigin: http://evil.invalid\r\n\r\n"),
        ] {
            assert!(callback(&bad, "127.0.0.1:12345", "expected").is_err());
        }
    }
    #[test]
    fn exact_scope_and_expiry_are_mandatory() {
        let good = serde_json::json!({"token_type":"Bearer","scope":SCOPE,"access_token":"synthetic_access","refresh_token":"synthetic_refresh","expires_in":3600});
        assert!(Session::parse(&serde_json::to_vec(&good).unwrap(), None).is_ok());
        for key in ["scope", "token_type", "expires_in", "refresh_token"] {
            let mut bad = good.clone();
            bad.as_object_mut().unwrap().remove(key);
            assert!(Session::parse(&serde_json::to_vec(&bad).unwrap(), None).is_err());
        }
        let mut bad = good;
        bad["scope"] = Value::String(format!("{SCOPE} https://mail.google.com/"));
        assert!(Session::parse(&serde_json::to_vec(&bad).unwrap(), None).is_err());
    }
}
