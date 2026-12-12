//! OIDC verification and owner-only atomic credential storage for Linux.
use super::{UnverifiedTokens, plan_authorized, random_value, token_client};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{digest, signature};
#[cfg(unix)]
use rustix::fs::{self as rfs, AtFlags, Mode, OFlags};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const ISSUER: &str = "https://auth.openai.com";
const JWKS_URL: &str = "https://auth.openai.com/.well-known/jwks.json";
const LIMIT: usize = 128 * 1024;
const REVOKE_URL: &str = "https://auth.openai.com/api/accounts/oauth/revoke";

#[derive(Debug, PartialEq, Eq)]
pub enum IdentityError {
    Invalid,
    WrongAccount,
    Expired,
    Storage,
    Transport,
    Missing,
    ReconciliationRequired,
}
pub(super) fn now() -> Result<u64, IdentityError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| IdentityError::Invalid)
}
fn decode(s: &str) -> Result<Vec<u8>, IdentityError> {
    URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|_| IdentityError::Invalid)
}
fn nonempty<'a>(v: &'a Value, k: &str) -> Result<&'a str, IdentityError> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(IdentityError::Invalid)
}

#[derive(Clone, Copy)]
enum Nonce<'a> {
    Required(&'a str),
    IfPresent(&'a str),
}
impl Nonce<'_> {
    fn matches(self, claims: &Value) -> bool {
        match self {
            Self::Required(s) => !s.is_empty() && claims["nonce"].as_str() == Some(s),
            Self::IfPresent(s) => {
                !s.is_empty() && claims.get("nonce").is_none_or(|v| v.as_str() == Some(s))
            }
        }
    }
}
struct Identity {
    subject: String,
    email: Option<String>,
}
fn verify(
    token: &str,
    jwks: &Value,
    client: &str,
    nonce: Nonce<'_>,
    expected: Option<&str>,
    at: u64,
) -> Result<Identity, IdentityError> {
    if token.len() > LIMIT || client.is_empty() {
        return Err(IdentityError::Invalid);
    }
    let parts: Vec<_> = token.split('.').collect();
    if parts.len() != 3 {
        return Err(IdentityError::Invalid);
    }
    let header: Value =
        serde_json::from_slice(&decode(parts[0])?).map_err(|_| IdentityError::Invalid)?;
    if header["alg"] != "RS256" || header.get("crit").is_some() {
        return Err(IdentityError::Invalid);
    }
    let kid = nonempty(&header, "kid")?;
    let mut keys = jwks["keys"]
        .as_array()
        .ok_or(IdentityError::Invalid)?
        .iter()
        .filter(|k| k["kid"].as_str() == Some(kid));
    let key = keys.next().ok_or(IdentityError::Invalid)?;
    if keys.next().is_some()
        || key["kty"] != "RSA"
        || key.get("alg").is_some_and(|v| v != "RS256")
        || key.get("use").is_some_and(|v| v != "sig")
    {
        return Err(IdentityError::Invalid);
    }
    let n = decode(nonempty(key, "n")?)?;
    let e = decode(nonempty(key, "e")?)?;
    signature::RsaPublicKeyComponents { n: &n, e: &e }
        .verify(
            &signature::RSA_PKCS1_2048_8192_SHA256,
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &decode(parts[2])?,
        )
        .map_err(|_| IdentityError::Invalid)?;
    let claims: Value =
        serde_json::from_slice(&decode(parts[1])?).map_err(|_| IdentityError::Invalid)?;
    validate_claims(&claims, client, nonce, expected, at)
}
fn validate_claims(
    claims: &Value,
    client: &str,
    nonce: Nonce<'_>,
    expected: Option<&str>,
    at: u64,
) -> Result<Identity, IdentityError> {
    if claims["iss"] != ISSUER || !nonce.matches(claims) {
        return Err(IdentityError::Invalid);
    }
    let valid_aud = match &claims["aud"] {
        Value::String(s) => s == client,
        Value::Array(a) => {
            !a.is_empty()
                && a.iter().all(Value::is_string)
                && a.iter().any(|v| v.as_str() == Some(client))
                && (a.len() == 1 || claims["azp"].as_str() == Some(client))
        }
        _ => false,
    };
    if !valid_aud
        || claims
            .get("azp")
            .is_some_and(|v| v.as_str() != Some(client))
    {
        return Err(IdentityError::Invalid);
    }
    if claims["exp"].as_u64().ok_or(IdentityError::Invalid)? <= at {
        return Err(IdentityError::Expired);
    }
    if claims
        .get("nbf")
        .is_some_and(|v| v.as_u64().is_none_or(|n| n > at))
        || claims["iat"]
            .as_u64()
            .is_none_or(|n| n > at.saturating_add(60))
    {
        return Err(IdentityError::Invalid);
    }
    let subject = nonempty(claims, "sub")?.to_owned();
    if expected.is_some_and(|s| s != subject) {
        return Err(IdentityError::WrongAccount);
    }
    Ok(Identity {
        subject,
        email: claims["email"].as_str().map(str::to_owned),
    })
}

fn token_claims(token: &str) -> Result<Value, IdentityError> {
    let payload = token.split('.').nth(1).ok_or(IdentityError::Invalid)?;
    serde_json::from_slice(&decode(payload)?).map_err(|_| IdentityError::Invalid)
}
fn verify_access_hash(token: &str, access: &str) -> Result<(), IdentityError> {
    let claims = token_claims(token)?;
    if let Some(hash) = claims.get("at_hash") {
        let full = digest::digest(&digest::SHA256, access.as_bytes());
        if hash.as_str() != Some(URL_SAFE_NO_PAD.encode(&full.as_ref()[..16]).as_str()) {
            return Err(IdentityError::Invalid);
        }
    }
    Ok(())
}
async fn fetch_jwks() -> Result<Value, IdentityError> {
    let client = token_client().map_err(|_| IdentityError::Transport)?;
    bounded_json(
        client
            .get(JWKS_URL)
            .send()
            .await
            .map_err(|_| IdentityError::Transport)?,
    )
    .await
}
fn validate_refresh_id(
    original: &str,
    returned: &str,
    access: &str,
    jwks: &Value,
    client: &str,
    subject: &str,
    at: u64,
) -> Result<(), IdentityError> {
    let claims = token_claims(original)?;
    let nonce = nonempty(&claims, "nonce")?;
    verify(
        returned,
        jwks,
        client,
        Nonce::IfPresent(nonce),
        Some(subject),
        at,
    )?;
    verify_access_hash(returned, access)
}
// No Debug, Clone, public token fields, or unverified constructor.
pub struct VerifiedSession {
    client_id: String,
    subject: String,
    email: Option<String>,
    id_token: Zeroizing<String>,
    access_token: Zeroizing<String>,
    refresh_token: Option<Zeroizing<String>>,
    scope: String,
    expires_at: u64,
}
impl VerifiedSession {
    pub fn subject(&self) -> &str {
        &self.subject
    }
    pub fn client_id(&self) -> &str {
        &self.client_id
    }
    pub fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }
    pub(super) fn access_token(&self) -> &str {
        &self.access_token
    }
    pub(super) fn refresh_needed(&self) -> bool {
        now().is_ok_and(|at| at.saturating_add(60) >= self.expires_at)
    }
    pub(super) async fn refresh(&mut self) -> Result<(), IdentityError> {
        let refresh = self.refresh_token.as_ref().ok_or(IdentityError::Expired)?;
        let client = token_client().map_err(|_| IdentityError::Transport)?;
        let response = client
            .post(super::TOKEN_URL)
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", self.client_id.as_str()),
                ("refresh_token", refresh.as_str()),
                ("resource", super::RESOURCE),
            ])
            .send()
            .await
            .map_err(|_| IdentityError::Transport)?;
        let mut packet = bounded_json(response).await?;
        let access = take_secret(&mut packet, "access_token")?;
        let replacement = if packet.get("refresh_token").is_some() {
            Some(take_secret(&mut packet, "refresh_token")?)
        } else {
            None
        };
        let scope = if packet.get("scope").is_some() {
            nonempty(&packet, "scope")?.to_owned()
        } else {
            self.scope.clone()
        };
        let expiry = now()?
            .checked_add(
                packet["expires_in"]
                    .as_u64()
                    .filter(|n| *n > 0)
                    .ok_or(IdentityError::Invalid)?,
            )
            .ok_or(IdentityError::Invalid)?;
        if !packet["token_type"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("Bearer"))
        {
            return Err(IdentityError::Invalid);
        }
        if packet.get("id_token").is_some() {
            let returned = take_secret(&mut packet, "id_token")?;
            validate_refresh_id(
                &self.id_token,
                &returned,
                &access,
                &fetch_jwks().await?,
                &self.client_id,
                &self.subject,
                now()?,
            )?;
        }
        // Keep the original verified identity token for reauthorization hints;
        // a refresh response cannot change the registered identity.
        self.access_token = access;
        if let Some(replacement) = replacement {
            self.refresh_token = Some(replacement);
        }
        self.scope = scope;
        self.expires_at = expiry;
        Ok(())
    }
    pub(super) async fn revoke(&self) -> bool {
        let Some(refresh) = &self.refresh_token else {
            return false;
        };
        let Ok(client) = token_client() else {
            return false;
        };
        for attempt in 0..3 {
            match client
                .post(REVOKE_URL)
                .form(&[
                    ("token", refresh.as_str()),
                    ("token_type_hint", "refresh_token"),
                    ("client_id", self.client_id.as_str()),
                ])
                .send()
                .await
            {
                Ok(r) if r.status() == reqwest::StatusCode::OK => return true,
                Ok(r) if !r.status().is_server_error() => return false,
                _ => {}
            }
            if attempt < 2 {
                tokio::time::sleep(std::time::Duration::from_millis(250u64 << attempt)).await;
            }
        }
        false
    }
    pub fn can_infer(&self) -> bool {
        now().is_ok_and(|at| at < self.expires_at) && plan_authorized(&self.scope)
    }
    fn verify_tokens(
        tokens: UnverifiedTokens,
        jwks: &Value,
        expected: Option<&str>,
        at: u64,
    ) -> Result<Self, IdentityError> {
        let identity = verify(
            &tokens.id_token,
            jwks,
            &tokens.client_id,
            Nonce::Required(&tokens.nonce),
            expected,
            at,
        )?;
        verify_access_hash(&tokens.id_token, &tokens.access_token)?;
        let expires_at = at
            .checked_add(tokens.expires_in)
            .ok_or(IdentityError::Invalid)?;
        Ok(Self {
            client_id: tokens.client_id,
            subject: identity.subject,
            email: identity.email,
            id_token: tokens.id_token,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            scope: tokens.scope,
            expires_at,
        })
    }
}
pub(super) async fn verify_exchange(
    tokens: UnverifiedTokens,
    expected: Option<&str>,
) -> Result<VerifiedSession, IdentityError> {
    let jwks = fetch_jwks().await?;
    VerifiedSession::verify_tokens(tokens, &jwks, expected, now()?)
}

fn take_secret(v: &mut Value, key: &str) -> Result<Zeroizing<String>, IdentityError> {
    match v.as_object_mut().and_then(|o| o.remove(key)) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Zeroizing::new(s)),
        _ => Err(IdentityError::Invalid),
    }
}
pub(super) async fn bounded_json(mut response: reqwest::Response) -> Result<Value, IdentityError> {
    if !response.status().is_success() {
        return Err(IdentityError::Transport);
    }
    if response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err(IdentityError::Invalid);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| IdentityError::Transport)?
    {
        if bytes.len() + chunk.len() > LIMIT {
            return Err(IdentityError::Invalid);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| IdentityError::Invalid)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub client_id: String,
    pub subject: String,
    pub email: Option<String>,
    pub signed_in: bool,
    pub plan: bool,
    pub reconciliation_required: bool,
}
impl AccountInfo {
    pub fn label(&self) -> String {
        let suffix = self
            .client_id
            .chars()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>();
        format!(
            "{} · {}{}",
            self.email.as_deref().unwrap_or("ChatGPT account"),
            suffix,
            if self.reconciliation_required {
                " · Reauthorization required"
            } else {
                ""
            }
        )
    }
}

#[cfg(unix)]
pub struct Vault {
    root: File,
    _lock: File,
}
#[cfg(unix)]
impl Vault {
    pub fn open_default() -> Result<Self, IdentityError> {
        let root = if let Some(path) = std::env::var_os("STILLROOM_CREDENTIAL_DIR") {
            PathBuf::from(path)
        } else {
            directories::ProjectDirs::from("org", "TARA", "TARA")
                .ok_or(IdentityError::Storage)?
                .config_dir()
                .join("chatgpt-credentials")
        };
        if let Some(parent) = root.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|_| IdentityError::Storage)?;
        }
        Self::open(&root)
    }
    pub fn open(root: &Path) -> Result<Self, IdentityError> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        match fs::DirBuilder::new().mode(0o700).create(root) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(IdentityError::Storage),
        }
        let fd = rfs::open(
            root,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| IdentityError::Storage)?;
        let root = File::from(fd);
        let meta = root.metadata().map_err(|_| IdentityError::Storage)?;
        if !meta.is_dir()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
        {
            return Err(IdentityError::Storage);
        }
        let lock = File::from(
            rfs::openat(
                &root,
                ".lock",
                OFlags::RDWR
                    | OFlags::CREATE
                    | OFlags::NOFOLLOW
                    | OFlags::CLOEXEC
                    | OFlags::NONBLOCK,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|_| IdentityError::Storage)?,
        );
        Self::check_file(&lock)?;
        lock.try_lock().map_err(|_| IdentityError::Storage)?;
        Ok(Self { root, _lock: lock })
    }
    fn check_file(file: &File) -> Result<std::fs::Metadata, IdentityError> {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata().map_err(|_| IdentityError::Storage)?;
        if !meta.is_file()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
            || meta.nlink() != 1
        {
            return Err(IdentityError::Storage);
        }
        Ok(meta)
    }
    fn atomic(&self, name: &str, bytes: &[u8]) -> Result<(), IdentityError> {
        if bytes.len() > LIMIT {
            return Err(IdentityError::Storage);
        }
        let random = random_value().map_err(|_| IdentityError::Storage)?;
        let temp = format!(".tmp-{}", random.as_str());
        let mut file = File::from(
            rfs::openat(
                &self.root,
                temp.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|_| IdentityError::Storage)?,
        );
        let result = (|| {
            Self::check_file(&file)?;
            file.write_all(bytes)
                .and_then(|_| file.sync_all())
                .map_err(|_| IdentityError::Storage)?;
            rfs::renameat(&self.root, temp.as_str(), &self.root, name)
                .map_err(|_| IdentityError::Storage)?;
            self.root.sync_all().map_err(|_| IdentityError::Storage)
        })();
        if result.is_err() {
            let _ = rfs::unlinkat(&self.root, temp.as_str(), AtFlags::empty());
        }
        result
    }
    fn read(&self, name: &str) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
        let fd = rfs::openat(
            &self.root,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|e| {
            if e == rustix::io::Errno::NOENT {
                IdentityError::Missing
            } else {
                IdentityError::Storage
            }
        })?;
        let file = File::from(fd);
        if Self::check_file(&file)?.len() > LIMIT as u64 {
            return Err(IdentityError::Storage);
        }
        let mut bytes = Zeroizing::new(Vec::new());
        file.take((LIMIT + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| IdentityError::Storage)?;
        if bytes.len() > LIMIT {
            return Err(IdentityError::Storage);
        }
        Ok(bytes)
    }
    fn path(&self, client: &str) -> String {
        format!(
            "account-{}.json",
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, client.as_bytes()).as_ref())
        )
    }
    fn pending_path(&self, client: &str) -> String {
        format!("pending-{}", self.path(client))
    }
    pub(super) fn pending(&self, client: &str) -> Result<bool, IdentityError> {
        match self.read(&self.pending_path(client)) {
            Ok(_) => Ok(true),
            Err(IdentityError::Missing) => Ok(false),
            Err(e) => Err(e),
        }
    }
    // Durable nonsecret marker written before any operation that may rotate or
    // revoke credentials remotely. An interrupted operation fails closed.
    pub(super) fn begin_change(&self, client: &str) -> Result<(), IdentityError> {
        let marker = json!({"client_id":client,"host_id":self.host_id()?});
        self.atomic(&self.pending_path(client), marker.to_string().as_bytes())
    }
    fn finish_change(&self, client: &str) -> Result<(), IdentityError> {
        match rfs::unlinkat(
            &self.root,
            self.pending_path(client).as_str(),
            AtFlags::empty(),
        ) {
            Ok(()) => self.root.sync_all().map_err(|_| IdentityError::Storage),
            Err(rustix::io::Errno::NOENT) => Ok(()),
            Err(_) => Err(IdentityError::Storage),
        }
    }
    pub fn host_id(&self) -> Result<String, IdentityError> {
        let path = "host-id";
        match self.read(path) {
            Ok(bytes) => {
                let s = std::str::from_utf8(&bytes).map_err(|_| IdentityError::Storage)?;
                if s.is_empty() {
                    return Err(IdentityError::Storage);
                }
                Ok(s.to_owned())
            }
            Err(IdentityError::Missing) => {
                use ring::rand::{SecureRandom, SystemRandom};
                let mut b = [0u8; 16];
                SystemRandom::new()
                    .fill(&mut b)
                    .map_err(|_| IdentityError::Storage)?;
                b[6] = (b[6] & 0x0f) | 0x40;
                b[8] = (b[8] & 0x3f) | 0x80;
                let h = b.iter().map(|v| format!("{v:02x}")).collect::<String>();
                let id = format!(
                    "urn:uuid:{}-{}-{}-{}-{}",
                    &h[..8],
                    &h[8..12],
                    &h[12..16],
                    &h[16..20],
                    &h[20..]
                );
                self.atomic(path, id.as_bytes())?;
                Ok(id)
            }
            Err(e) => Err(e),
        }
    }
    fn read_registration(&self, path: &str) -> Result<AccountInfo, IdentityError> {
        let bytes = self.read(path)?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| IdentityError::Storage)?;
        let client = nonempty(&value, "client_id")?.to_owned();
        if value["issuer"] != ISSUER
            || value["host_id"] != self.host_id()?
            || self.path(&client) != path
        {
            return Err(IdentityError::Storage);
        }
        let reconciliation_required = self.pending(&client)?;
        Ok(AccountInfo {
            client_id: client,
            reconciliation_required,
            subject: nonempty(&value, "subject")?.to_owned(),
            email: value["email"].as_str().map(str::to_owned),
            signed_in: !reconciliation_required
                && value["access_token"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()),
            plan: value["scope"].as_str().is_some_and(plan_authorized),
        })
    }
    pub fn accounts(&self) -> Result<Vec<AccountInfo>, IdentityError> {
        let mut records = Vec::new();
        let mut directory = rfs::Dir::read_from(&self.root).map_err(|_| IdentityError::Storage)?;
        while let Some(entry) = directory.read() {
            let entry = entry.map_err(|_| IdentityError::Storage)?;
            let name = entry
                .file_name()
                .to_str()
                .map_err(|_| IdentityError::Storage)?;
            if name.starts_with("account-") && name.ends_with(".json") {
                if records.len() >= 100 {
                    return Err(IdentityError::Storage);
                }
                records.push(self.read_registration(name)?);
            }
        }
        let mut directory = rfs::Dir::read_from(&self.root).map_err(|_| IdentityError::Storage)?;
        while let Some(entry) = directory.read() {
            let entry = entry.map_err(|_| IdentityError::Storage)?;
            let name = entry
                .file_name()
                .to_str()
                .map_err(|_| IdentityError::Storage)?;
            if name.starts_with("pending-account-") && name.ends_with(".json") {
                let bytes = self.read(name)?;
                // Older pending markers for verified registrations have no JSON.
                if let Ok(marker) = serde_json::from_slice::<Value>(&bytes) {
                    let client = nonempty(&marker, "client_id")?;
                    if self.pending_path(client) != name || marker["host_id"] != self.host_id()? {
                        return Err(IdentityError::Storage);
                    }
                    if !records.iter().any(|a| a.client_id == client) {
                        if records.len() >= 100 {
                            return Err(IdentityError::Storage);
                        }
                        records.push(AccountInfo {
                            client_id: client.into(),
                            subject: String::new(),
                            email: None,
                            signed_in: false,
                            plan: false,
                            reconciliation_required: true,
                        });
                    }
                }
            }
        }
        records.sort_by(|a, b| a.client_id.cmp(&b.client_id));
        Ok(records)
    }
    pub fn registration(&self, client: &str) -> Result<AccountInfo, IdentityError> {
        match self.read_registration(&self.path(client)) {
            Err(IdentityError::Missing) => self
                .accounts()?
                .into_iter()
                .find(|a| a.client_id == client)
                .ok_or(IdentityError::Missing),
            other => other,
        }
    }
    pub async fn session_for_inference(
        &self,
        client: &str,
    ) -> Result<VerifiedSession, IdentityError> {
        let account = self.registration(client)?;
        let mut session = self.load(client, &account.subject)?;
        if !plan_authorized(&session.scope) {
            return Err(IdentityError::Expired);
        }
        if session.refresh_needed() {
            self.begin_change(client)?;
            session
                .refresh()
                .await
                .map_err(|_| IdentityError::ReconciliationRequired)?;
            self.save(&session)
                .map_err(|_| IdentityError::ReconciliationRequired)?;
        }
        if !session.can_infer() {
            return Err(IdentityError::Expired);
        }
        Ok(session)
    }
    pub fn save(&self, session: &VerifiedSession) -> Result<(), IdentityError> {
        let path = self.path(&session.client_id);
        match self.read(&path) {
            Ok(bytes) => {
                let prior: Value =
                    serde_json::from_slice(&bytes).map_err(|_| IdentityError::Storage)?;
                if prior["client_id"] != session.client_id
                    || prior["subject"] != session.subject
                    || prior["issuer"] != ISSUER
                    || prior["host_id"] != self.host_id()?
                {
                    return Err(IdentityError::WrongAccount);
                }
            }
            Err(IdentityError::Missing) => {}
            Err(e) => return Err(e),
        }
        let value = json!({"issuer":ISSUER,"client_id":session.client_id,"subject":session.subject,"email":session.email,"id_token":session.id_token.as_str(),"access_token":session.access_token.as_str(),"refresh_token":session.refresh_token.as_ref().map(|s|s.as_str()),"scope":session.scope,"expires_at":session.expires_at,"host_id":self.host_id()?});
        let bytes = Zeroizing::new(serde_json::to_vec(&value).map_err(|_| IdentityError::Storage)?);
        self.atomic(&path, &bytes)?;
        self.finish_change(&session.client_id)
    }
    // Stored credentials are trusted local records, never model-supplied data.
    // Expired records are retained for reauthorization but cannot infer.
    pub fn load(&self, client: &str, subject: &str) -> Result<VerifiedSession, IdentityError> {
        if self.pending(client)? {
            return Err(IdentityError::ReconciliationRequired);
        }
        self.load_for_revocation(client, subject)
    }
    pub(super) fn load_for_revocation(
        &self,
        client: &str,
        subject: &str,
    ) -> Result<VerifiedSession, IdentityError> {
        let bytes = self.read(&self.path(client))?;
        let mut v: Value = serde_json::from_slice(&bytes).map_err(|_| IdentityError::Storage)?;
        if v["issuer"] != ISSUER
            || v["client_id"] != client
            || v["subject"] != subject
            || v["host_id"] != self.host_id()?
        {
            return Err(IdentityError::WrongAccount);
        }
        fn take(v: &mut Value, k: &str) -> Result<Zeroizing<String>, IdentityError> {
            match v.as_object_mut().and_then(|o| o.remove(k)) {
                Some(Value::String(s)) if !s.trim().is_empty() => Ok(Zeroizing::new(s)),
                _ => Err(IdentityError::Storage),
            }
        }
        let refresh_token = if v["refresh_token"].is_null() {
            None
        } else {
            Some(take(&mut v, "refresh_token")?)
        };
        Ok(VerifiedSession {
            client_id: client.into(),
            subject: subject.into(),
            email: v["email"].as_str().map(str::to_owned),
            scope: nonempty(&v, "scope")?.into(),
            expires_at: v["expires_at"].as_u64().ok_or(IdentityError::Storage)?,
            id_token: take(&mut v, "id_token")?,
            access_token: take(&mut v, "access_token")?,
            refresh_token,
        })
    }
    pub fn clear(&self, client: &str, subject: &str) -> Result<(), IdentityError> {
        let account = self.registration(client)?;
        if account.subject.is_empty() && subject.is_empty() {
            return self.finish_change(client);
        }
        if account.subject != subject {
            return Err(IdentityError::WrongAccount);
        }
        let value = json!({"issuer":ISSUER,"client_id":account.client_id,"subject":account.subject,"email":account.email,"host_id":self.host_id()?});
        let bytes = Zeroizing::new(serde_json::to_vec(&value).map_err(|_| IdentityError::Storage)?);
        self.atomic(&self.path(client), &bytes)?;
        self.finish_change(client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_id_tokens_validate_signature_and_binding() {
        let fixtures: Value = serde_json::from_str(include_str!("identity-fixtures.json")).unwrap();
        let jwks = &fixtures["jwks"];
        let token = fixtures["valid"].as_str().unwrap();
        assert_eq!(
            verify(
                token,
                jwks,
                "oaiapp_fixture",
                Nonce::Required("fixture-nonce"),
                Some("fixture-sub"),
                1000
            )
            .unwrap()
            .subject,
            "fixture-sub"
        );
        for name in [
            "wrong_issuer",
            "wrong_audience",
            "wrong_nonce",
            "expired",
            "wrong_azp",
            "tampered",
            "wrong_key",
        ] {
            assert!(
                verify(
                    fixtures[name].as_str().unwrap(),
                    jwks,
                    "oaiapp_fixture",
                    Nonce::Required("fixture-nonce"),
                    Some("fixture-sub"),
                    1000
                )
                .is_err(),
                "{name}"
            );
        }
        assert_eq!(
            verify(
                token,
                jwks,
                "oaiapp_fixture",
                Nonce::Required("fixture-nonce"),
                Some("different"),
                1000
            )
            .err(),
            Some(IdentityError::WrongAccount)
        );
        assert!(
            verify(
                token,
                &json!({"keys":[]}),
                "oaiapp_fixture",
                Nonce::Required("fixture-nonce"),
                None,
                1000
            )
            .is_err()
        );
    }
    #[cfg(unix)]
    #[test]
    fn first_grant_marker_survives_restart_without_any_credential() {
        let dir = std::env::temp_dir().join(format!(
            "tara-first-grant-{}",
            random_value().unwrap().as_str()
        ));
        let client = "oaiapp_new_fixture";
        let vault = Vault::open(&dir).unwrap();
        let host = vault.host_id().unwrap();
        assert!(host.starts_with("urn:uuid:"));
        assert_eq!(host.len(), 45);
        vault.begin_change(client).unwrap();
        drop(vault);
        let vault = Vault::open(&dir).unwrap();
        assert_eq!(vault.host_id().unwrap(), host);
        let a = vault.registration(client).unwrap();
        assert!(a.reconciliation_required && !a.signed_in && !a.plan && a.subject.is_empty());
        assert!(matches!(
            vault.load(client, ""),
            Err(IdentityError::ReconciliationRequired)
        ));
        assert_eq!(vault.accounts().unwrap().len(), 1);
        assert!(!dir.join(vault.path(client)).exists());
        vault.clear(client, "").unwrap();
        assert!(vault.accounts().unwrap().is_empty());
        drop(vault);
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn verified_records_are_atomic_isolated_and_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("tara-vault-{}", random_value().unwrap().as_str()));
        let fixture: Value = serde_json::from_str(include_str!("identity-fixtures.json")).unwrap();
        let tokens = UnverifiedTokens {
            client_id: "oaiapp_fixture".into(),
            nonce: Zeroizing::new("fixture-nonce".into()),
            id_token: Zeroizing::new(fixture["valid"].as_str().unwrap().into()),
            access_token: Zeroizing::new("synthetic-access".into()),
            refresh_token: Some(Zeroizing::new("synthetic-refresh".into())),
            scope: "openid profile resource.invoke chatgpt.tokens.use.direct".into(),
            expires_in: 3600,
        };
        let session = VerifiedSession::verify_tokens(tokens, &fixture["jwks"], None, 1000).unwrap();
        let vault = Vault::open(&dir).unwrap();
        let host = vault.host_id().unwrap();
        assert!(Vault::open(&dir).is_err());
        vault.save(&session).unwrap();
        vault.begin_change("oaiapp_fixture").unwrap();
        assert!(
            vault
                .registration("oaiapp_fixture")
                .unwrap()
                .reconciliation_required
        );
        assert!(matches!(
            vault.load("oaiapp_fixture", "fixture-sub"),
            Err(IdentityError::ReconciliationRequired)
        ));
        // Inject a write failure using a directory at the record target. No network.
        let record = dir.join(vault.path("oaiapp_fixture"));
        let backup = dir.join("saved-record");
        fs::rename(&record, &backup).unwrap();
        fs::create_dir(&record).unwrap();
        assert!(vault.save(&session).is_err());
        fs::remove_dir(&record).unwrap();
        fs::rename(&backup, &record).unwrap();
        drop(vault);
        let vault = Vault::open(&dir).unwrap();
        assert!(matches!(
            vault.load("oaiapp_fixture", "fixture-sub"),
            Err(IdentityError::ReconciliationRequired)
        ));
        assert!(
            vault
                .load_for_revocation("oaiapp_fixture", "fixture-sub")
                .is_ok()
        );
        vault.save(&session).unwrap();
        assert!(
            !vault
                .registration("oaiapp_fixture")
                .unwrap()
                .reconciliation_required
        );
        assert_eq!(
            fs::metadata(dir.join(vault.path("oaiapp_fixture")))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        drop(vault);
        let vault = Vault::open(&dir).unwrap();
        assert_eq!(vault.host_id().unwrap(), host);
        assert!(vault.load("oaiapp_fixture", "wrong").is_err());
        assert!(
            !vault
                .load("oaiapp_fixture", "fixture-sub")
                .unwrap()
                .can_infer()
        );
        vault.clear("oaiapp_fixture", "fixture-sub").unwrap();
        assert!(!vault.registration("oaiapp_fixture").unwrap().signed_in);
        assert!(vault.load("oaiapp_fixture", "fixture-sub").is_err());
        drop(vault);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn refresh_identity_cannot_change_subject_or_nonce() {
        let f: Value = serde_json::from_str(include_str!("identity-fixtures.json")).unwrap();
        let valid = f["valid"].as_str().unwrap();
        assert!(
            validate_refresh_id(
                valid,
                valid,
                "synthetic-access",
                &f["jwks"],
                "oaiapp_fixture",
                "fixture-sub",
                1000
            )
            .is_ok()
        );
        assert!(
            validate_refresh_id(
                valid,
                valid,
                "synthetic-access",
                &f["jwks"],
                "oaiapp_fixture",
                "another-sub",
                1000
            )
            .is_err()
        );
        assert!(
            validate_refresh_id(
                valid,
                f["wrong_nonce"].as_str().unwrap(),
                "synthetic-access",
                &f["jwks"],
                "oaiapp_fixture",
                "fixture-sub",
                1000
            )
            .is_err()
        );
    }
    #[cfg(unix)]
    #[test]
    fn descriptor_relative_vault_resists_path_substitution_and_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let parent = std::env::temp_dir().join(format!(
            "tara-vault-swap-{}",
            random_value().unwrap().as_str()
        ));
        fs::create_dir(&parent).unwrap();
        let original = parent.join("vault");
        let moved = parent.join("moved");
        let vault = Vault::open(&original).unwrap();
        let id = vault.host_id().unwrap();
        fs::rename(&original, &moved).unwrap();
        fs::create_dir(&original).unwrap();
        fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();
        vault.atomic("fixture", b"synthetic").unwrap();
        assert_eq!(fs::read(moved.join("fixture")).unwrap(), b"synthetic");
        assert!(!original.join("fixture").exists());
        assert_eq!(vault.host_id().unwrap(), id);
        symlink(moved.join("fixture"), moved.join("linked")).unwrap();
        assert!(vault.read("linked").is_err());
        fs::hard_link(moved.join("fixture"), moved.join("hard")).unwrap();
        assert!(vault.read("fixture").is_err());
        drop(vault);
        fs::remove_dir_all(parent).unwrap();
    }
}
