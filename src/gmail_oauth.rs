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
pub fn grant_lock(path: &Path) -> Result<File, ()> {
    use rustix::fs::{FlockOperation, Mode, OFlags, flock, open, openat};
    use std::os::unix::fs::MetadataExt;
    let dir = File::from(
        open(
            path.parent().ok_or(())?,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| ())?,
    );
    let m = dir.metadata().map_err(|_| ())?;
    if m.uid() != rustix::process::geteuid().as_raw() || m.mode() & 0o7777 != 0o700 {
        return Err(());
    }
    let basename = path.file_name().and_then(|n| n.to_str()).ok_or(())?;
    let name = if basename == "gmail-profile.json" {
        "gmail-profile.lock".into()
    } else {
        format!("{basename}.lock")
    };
    let f = File::from(
        openat(
            &dir,
            name.as_str(),
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| ())?,
    );
    let m = f.metadata().map_err(|_| ())?;
    if !m.is_file()
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.nlink() != 1
        || m.mode() & 0o7777 != 0o600
    {
        return Err(());
    }
    flock(&f, FlockOperation::NonBlockingLockExclusive).map_err(|_| ())?;
    Ok(f)
}
/// Foreground-only exact credential snapshot. No secret, digest or token
/// is displayed or persisted by the review. Caller holds the private lock.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CredentialReview {
    binding: String,
    scope: GoogleScope,
    revision: String,
    pub renew: bool,
}
impl CredentialReview {
    pub fn inspect(path: &Path, scope: GoogleScope, binding: &str) -> Result<Self, ()> {
        let session = Session::load_scope(path, scope)?;
        if !session.authorized() || session.binding() != binding {
            return Err(());
        }
        Ok(Self {
            binding: binding.into(),
            scope,
            revision: crate::library::digest(&private_read(path, 16384)?),
            renew: session.needs_refresh(),
        })
    }
    pub fn load_exact(&self, path: &Path) -> Result<Session, ()> {
        if Self::inspect(path, self.scope, &self.binding)? != *self {
            return Err(());
        }
        Session::load_scope(path, self.scope)
    }
    pub fn label(&self) -> &'static str {
        if self.renew {
            "Exact local credential requires renewal; approval includes one same-scope refresh before this read."
        } else {
            "Exact local credential is not near expiry; no refresh authorized by this review."
        }
    }
}
/// Private fingerprint is used only for a foreground review of the exact
/// standalone credential revision. Never displayed or persisted.
pub(crate) fn standalone_revision(path: &Path) -> Result<String, ()> {
    if path.file_name().and_then(|n| n.to_str()) != Some("gmail-profile.json") {
        return Err(());
    }
    Ok(crate::library::digest(&private_read(path, 16384)?))
}
/// Move a normalized credential into an owner-bound filename. Caller holds
/// the standalone lock and an immediate DB transaction. Never overwrite
/// a destination; a crash between rename and commit is fail-closed.
pub(crate) fn move_standalone(
    session: &Session,
    source: &Path,
    dest: &Path,
    revision: &str,
) -> Result<(), ()> {
    use rustix::fs::{Mode, OFlags, RenameFlags, open, renameat_with};
    if source.parent() != dest.parent()
        || standalone_revision(source)? != revision
        || source == dest
    {
        return Err(());
    }
    let dir = File::from(
        open(
            source.parent().ok_or(())?,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| ())?,
    );
    // Normalize legacy missing binding before moving. The source stays
    // usable if the rename fails; no second credential copy is created.
    session.save(source)?;
    renameat_with(
        &dir,
        source.file_name().ok_or(())?,
        &dir,
        dest.file_name().ok_or(())?,
        RenameFlags::NOREPLACE,
    )
    .map_err(|_| ())?;
    dir.sync_all().map_err(|_| ())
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
pub const INBOX_LIMIT: usize = 5;
pub const INBOX_LIST: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
#[derive(serde::Serialize, PartialEq, Eq)]
pub struct InboxItem {
    pub id: String,
    pub sender: Option<String>,
    pub subject: Option<String>,
    pub received_at: Option<i64>,
    pub unread: Option<bool>,
}
#[derive(serde::Serialize, PartialEq, Eq)]
pub struct InboxPreview {
    pub items: Vec<InboxItem>,
    pub more: bool,
}
fn safe_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn parse_inbox_ids(raw: &[u8]) -> Result<(Vec<String>, bool), ()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Id {
        id: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct List {
        #[serde(default)]
        messages: Vec<Id>,
        next_page_token: Option<String>,
    }
    let v: List = serde_json::from_slice(raw).map_err(|_| ())?;
    let mut unique = std::collections::BTreeSet::new();
    if v.messages.len() > INBOX_LIMIT
        || v.messages
            .iter()
            .any(|i| !safe_id(&i.id) || !unique.insert(i.id.clone()))
        || v.next_page_token
            .as_ref()
            .is_some_and(|t| t.is_empty() || t.len() > 2048 || t.chars().any(char::is_control))
    {
        return Err(());
    }
    Ok((
        v.messages.into_iter().map(|i| i.id).collect(),
        v.next_page_token.is_some(),
    ))
}
fn parse_inbox_item(raw: &[u8], expected: &str, at: i64) -> Result<InboxItem, ()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Header {
        name: String,
        value: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Payload {
        #[serde(default)]
        headers: Vec<Header>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Metadata {
        id: String,
        label_ids: Option<Vec<String>>,
        internal_date: Option<String>,
        payload: Option<Payload>,
    }
    let v: Metadata = serde_json::from_slice(raw).map_err(|_| ())?;
    if v.id != expected || !safe_id(expected) {
        return Err(());
    }
    let received_at = v
        .internal_date
        .map(|x| {
            let ms = x.parse::<i64>().map_err(|_| ())?;
            if ms < 0 || ms / 1000 > at {
                return Err(());
            }
            Ok(ms / 1000)
        })
        .transpose()?;
    let unread = match v.label_ids {
        None => None,
        Some(labels) => {
            if labels.len() > 100
                || labels.iter().any(|s| !safe_id(s))
                || !labels.iter().any(|s| s == "INBOX")
            {
                return Err(());
            }
            Some(labels.iter().any(|s| s == "UNREAD"))
        }
    };
    let mut sender = None;
    let mut subject = None;
    if let Some(p) = v.payload {
        if p.headers.len() > 2 {
            return Err(());
        }
        for h in p.headers {
            let target = if h.name.eq_ignore_ascii_case("From") {
                &mut sender
            } else if h.name.eq_ignore_ascii_case("Subject") {
                &mut subject
            } else {
                return Err(());
            };
            if target.is_some() {
                return Err(());
            }
            *target = Some(h.value);
        }
    }
    let row = crate::gmail_message_preview::MessagePreview {
        sender: sender.as_deref(),
        subject: subject.as_deref(),
        received_at,
        snippet: None,
        unread,
    };
    crate::gmail_message_preview::message_preview(row).map_err(|_| ())?;
    Ok(InboxItem {
        id: v.id,
        sender,
        subject,
        received_at,
        unread,
    })
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GoogleScope {
    GmailMetadata,
    CalendarRead,
}
impl GoogleScope {
    fn value(self) -> &'static str {
        match self {
            Self::GmailMetadata => SCOPE,
            Self::CalendarRead => crate::calendar_read_plan::SCOPE,
        }
    }
}
pub struct Session {
    scope: GoogleScope,
    access: Zeroizing<String>,
    refresh: Zeroizing<String>,
    expires: i64,
    binding: String,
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
    #[cfg(test)]
    pub(crate) fn synthetic() -> Self {
        Self::parse(&serde_json::to_vec(&serde_json::json!({"token_type":"Bearer","scope":SCOPE,"access_token":"synthetic_access_never_on_network","refresh_token":"synthetic_refresh_never_on_network","expires_in":3600})).unwrap(),None).unwrap()
    }
    pub fn delete_local(path: &Path, binding: &str) -> Result<(), ()> {
        if Self::load(path)?.binding() != binding {
            return Err(());
        }
        std::fs::remove_file(path).map_err(|_| ())
    }
    pub fn scope(&self) -> GoogleScope {
        self.scope
    }
    pub fn binding(&self) -> &str {
        &self.binding
    }
    pub fn authorized(&self) -> bool {
        !self.access.is_empty() && !self.refresh.is_empty() && self.expires > 0
    }
    pub fn needs_refresh(&self) -> bool {
        self.expires <= now() + 15
    }
    #[cfg(test)]
    fn parse(raw: &[u8], previous_refresh: Option<&str>) -> Result<Self, ()> {
        Self::parse_scope(raw, previous_refresh, GoogleScope::GmailMetadata)
    }
    fn parse_scope(
        raw: &[u8],
        previous_refresh: Option<&str>,
        scope: GoogleScope,
    ) -> Result<Self, ()> {
        let mut v: Value = serde_json::from_slice(raw).map_err(|_| ())?;
        let r = (|| {
            if v["token_type"] != "Bearer"
                || (v["scope"] != scope.value()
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
                scope,
                access: token_text(&v, "access_token")?,
                refresh,
                expires: now() + ttl,
                binding: crate::native_session_auth::nonce()?,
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
        self.apply_refresh_response(&raw)
    }
    fn apply_refresh_response(&mut self, raw: &[u8]) -> Result<(), ()> {
        let mut next = Self::parse_scope(raw, Some(&self.refresh), self.scope)?;
        next.binding = self.binding.clone();
        *self = next;
        Ok(())
    }
    /// Fetch only the profile projection. No message-list, message-read or send endpoint exists here.
    pub async fn verify_profile(&self, consent: bool) -> Result<(), ()> {
        self.verify_expected_profile(consent, None).await
    }
    pub async fn verify_expected_profile(
        &self,
        consent: bool,
        expected: Option<&str>,
    ) -> Result<(), ()> {
        if self.scope != GoogleScope::GmailMetadata || !consent || self.expires <= now() + 15 {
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
        let matches_expected = expected.is_none_or(|e| {
            v["emailAddress"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(e))
        });
        let valid = matches_expected
            && v.as_object().is_some_and(|o| o.len() == 1)
            && v["emailAddress"].as_str().is_some_and(|s| {
                s.len() <= 254 && s.contains('@') && !s.chars().any(char::is_control)
            });
        erase(&mut v);
        if valid { Ok(()) } else { Err(()) }
    }
    /// Foreground reviewed inbox headers only: one list page and at most five
    /// metadata GETs. No bodies, snippets, attachments, search or modifications.
    pub async fn read_inbox(&self, consent: bool) -> Result<InboxPreview, ()> {
        if self.scope != GoogleScope::GmailMetadata || !consent || self.needs_refresh() {
            return Err(());
        }
        use crate::gmail_metadata_request_contract as plan;
        let listing = plan::Request {
            method: "GET",
            message_id: None,
            parameters: plan::LIST,
        };
        plan::validate_inbox_plan(&[plan::GRANT], listing, &[], &[]).map_err(|_| ())?;
        let http = client()?;
        let raw = bounded(
            http.get(INBOX_LIST)
                .query(plan::LIST)
                .bearer_auth(self.access.as_str())
                .send()
                .await
                .map_err(|_| ())?,
        )
        .await?;
        let (ids, more) = parse_inbox_ids(&raw)?;
        let id_refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
        let requests = id_refs
            .iter()
            .map(|id| plan::Request {
                method: "GET",
                message_id: Some(*id),
                parameters: plan::ITEM,
            })
            .collect::<Vec<_>>();
        plan::validate_inbox_plan(&[plan::GRANT], listing, &id_refs, &requests).map_err(|_| ())?;
        let mut items = Vec::new();
        for id in &ids {
            let raw = bounded(
                http.get(format!("{INBOX_LIST}/{id}"))
                    .query(plan::ITEM)
                    .bearer_auth(self.access.as_str())
                    .send()
                    .await
                    .map_err(|_| ())?,
            )
            .await?;
            items.push(parse_inbox_item(&raw, id, now())?);
        }
        Ok(InboxPreview { items, more })
    }
    /// Provider revocation is explicit. Never report success after a failed/unknown request.
    /// Fixed Calendar-only endpoint. Scope checked before any request.
    pub async fn read_calendar(
        &self,
        plan: &crate::calendar_read_plan::Plan,
        consent: bool,
    ) -> Result<crate::calendar_read_plan::Page, ()> {
        if self.scope != GoogleScope::CalendarRead
            || !consent
            || self.needs_refresh()
            || !plan.valid_now(
                plan.owner,
                plan.pause_revision,
                false,
                crate::runs::unix_now(),
            )
        {
            return Err(());
        }
        let mut response = client()?
            .get(crate::calendar_read_plan::ENDPOINT)
            .query(&plan.parameters())
            .bearer_auth(self.access.as_str())
            .send()
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() || response.content_length().is_some_and(|v| v > 65536) {
            return Err(());
        }
        let mut bytes = Zeroizing::new(Vec::new());
        while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
            if chunk.len() > 65536usize.saturating_sub(bytes.len()) {
                return Err(());
            }
            bytes.extend_from_slice(&chunk);
        }
        crate::calendar_read_plan::project_response(plan, &bytes)
    }
    #[cfg(test)]
    pub(crate) fn synthetic_calendar() -> Self {
        Self::parse_scope(&serde_json::to_vec(&serde_json::json!({"token_type":"Bearer","scope":crate::calendar_read_plan::SCOPE,"access_token":"synthetic_access_never_on_network","refresh_token":"synthetic_refresh_never_on_network","expires_in":3600})).unwrap(),None,GoogleScope::CalendarRead).unwrap()
    }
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
        let mut value = serde_json::json!({"scope":self.scope.value(),"access":self.access.as_str(),"refresh":self.refresh.as_str(),"expires":self.expires,"binding":self.binding});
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
        Self::load_scope(path, GoogleScope::GmailMetadata)
    }
    pub fn load_scope(path: &Path, scope: GoogleScope) -> Result<Self, ()> {
        let raw = private_read(path, 16384)?;
        let mut v: Value = serde_json::from_slice(&raw).map_err(|_| ())?;
        let r = (|| {
            if v["scope"] != scope.value() {
                return Err(());
            }
            Ok(Self {
                scope,
                access: token_text(&v, "access")?,
                refresh: token_text(&v, "refresh")?,
                binding: match v.get("binding") {
                    None if scope == GoogleScope::GmailMetadata
                        && path.file_name().and_then(|s| s.to_str())
                            == Some("gmail-profile.json") =>
                    {
                        crate::native_session_auth::nonce()?
                    }
                    Some(Value::String(s))
                        if s.len() == 32
                            && s.bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
                    {
                        s.clone()
                    }
                    _ => return Err(()),
                },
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
fn callback(raw: &str, host: &str, state: &str) -> Result<Zeroizing<String>, &'static str> {
    if raw.len() > 8192 || !raw.ends_with("\r\n\r\n") {
        return Err("incomplete or oversized callback");
    }
    let mut lines = raw.split("\r\n");
    let first = lines.next().ok_or("missing request line")?;
    let mut words = first.split(' ');
    if words.next() != Some("GET") {
        return Err("callback method rejected");
    }
    let target = words
        .next()
        .filter(|s| s.starts_with("/oauth2/callback?") && s.len() <= 4096)
        .ok_or("callback path rejected")?;
    if words.next() != Some("HTTP/1.1") || words.next().is_some() {
        return Err("callback protocol rejected");
    }
    let mut seen_headers = std::collections::BTreeSet::new();
    let mut hosts = 0;
    for l in lines.filter(|l| !l.is_empty()) {
        let (key, value) = l.split_once(':').ok_or("malformed callback header")?;
        let key = key.to_ascii_lowercase();
        let value = value.trim();
        if matches!(
            key.as_str(),
            "host" | "origin" | "content-length" | "transfer-encoding"
        ) && !seen_headers.insert(key.clone())
        {
            return Err("duplicate boundary header");
        }
        match key.as_str() {
            "host" => {
                if value != host {
                    return Err("callback host rejected");
                }
                hosts += 1;
            }
            // Firefox may send an empty GET length; only Google's exact issuer origin is accepted.
            "content-length" if value != "0" => return Err("callback body rejected"),
            "origin" if value != "https://accounts.google.com" => {
                return Err("callback origin rejected");
            }
            "transfer-encoding" => return Err("callback transfer encoding rejected"),
            _ => {}
        }
    }
    if hosts != 1 {
        return Err("callback host missing");
    }
    let url = reqwest::Url::parse(&format!("http://{host}{target}"))
        .map_err(|_| "callback URL rejected")?;
    if url.path() != "/oauth2/callback" || url.fragment().is_some() {
        return Err("callback path rejected");
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut code = None;
    let mut matched = false;
    let mut provider_error = false;
    for (key, value) in url.query_pairs() {
        if !seen.insert(key.to_string()) {
            return Err("duplicate callback parameter");
        }
        match key.as_ref() {
            "state" => matched = value == state,
            "code" => {
                if value.len() > 4096 || value.is_empty() || value.chars().any(char::is_control) {
                    return Err("invalid authorization code encoding");
                }
                code = Some(Zeroizing::new(value.to_string()));
            }
            "iss" if value != "https://accounts.google.com" => {
                return Err("authorization issuer rejected");
            }
            "iss" | "scope" | "authuser" | "prompt" => {}
            "error" => provider_error = true,
            "error_description" | "error_uri" => {}
            _ => return Err("unexpected callback parameter"),
        }
    }
    if !matched {
        return Err("callback state mismatch");
    }
    if provider_error {
        return Err("Google declined authorization");
    }
    code.ok_or("authorization code missing")
}
pub async fn authorize_profile(config: &Config, consent: bool) -> Result<Session, ()> {
    authorize_for_account(config, consent, None).await
}
pub async fn authorize_for_account(
    config: &Config,
    consent: bool,
    expected: Option<&str>,
) -> Result<Session, ()> {
    authorize_scope(config, consent, expected, GoogleScope::GmailMetadata).await
}
pub async fn authorize_scope(
    config: &Config,
    consent: bool,
    expected: Option<&str>,
    scope: GoogleScope,
) -> Result<Session, ()> {
    if expected
        .is_some_and(|e| e.len() > 254 || !e.contains('@') || e.chars().any(char::is_control))
    {
        return Err(());
    }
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
        ("scope", scope.value()),
        ("state", state.as_str()),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("include_granted_scopes", "false"),
    ]);
    if let Some(account) = expected {
        url.query_pairs_mut().append_pair("login_hint", account);
    }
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
                    .map_err(|_| "invalid callback encoding")
                    .and_then(|s| callback(s, &host, &state));
                // Only static categories are emitted. Never log URL, headers, query values or codes.
                if let Err(reason) = &result {
                    eprintln!("Google callback rejected: {reason}");
                }
                let message = match &result {
                    Ok(_) => "Authorization received. You may close this tab.".to_owned(),
                    Err(reason) => format!(
                        "Authorization rejected: {reason}. Return to T.A.R.A.; no account connected."
                    ),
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
    Session::parse_scope(&raw, None, scope)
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
    fn callback_accepts_only_legitimate_google_get_variants_and_reports_denial() {
        let valid = "GET /oauth2/callback?state=expected&code=synthetic&iss=https%3A%2F%2Faccounts.google.com HTTP/1.1\r\nHost: 127.0.0.1:12345\r\nContent-Length: 0\r\nOrigin: https://accounts.google.com\r\n\r\n";
        assert!(callback(valid, "127.0.0.1:12345", "expected").is_ok());
        assert!(
            callback(
                &valid.replace("Content-Length: 0", "Content-Length: 1"),
                "127.0.0.1:12345",
                "expected"
            )
            .is_err()
        );
        assert!(
            callback(
                &valid.replace(
                    "iss=https%3A%2F%2Faccounts.google.com",
                    "iss=https%3A%2F%2Fevil.invalid"
                ),
                "127.0.0.1:12345",
                "expected"
            )
            .is_err()
        );
        assert_eq!(callback("GET /oauth2/callback?state=expected&error=access_denied HTTP/1.1\r\nHost: 127.0.0.1:12345\r\n\r\n","127.0.0.1:12345","expected").unwrap_err(),"Google declined authorization");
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
        let mut unchanged_refresh = good.clone();
        unchanged_refresh.as_object_mut().unwrap().remove("scope");
        unchanged_refresh
            .as_object_mut()
            .unwrap()
            .remove("refresh_token");
        assert!(
            Session::parse(
                &serde_json::to_vec(&unchanged_refresh).unwrap(),
                Some("synthetic_prior_exact_scope_refresh")
            )
            .is_ok()
        );
        let mut bad = good;
        bad["scope"] = Value::String(format!("{SCOPE} https://mail.google.com/"));
        assert!(Session::parse(&serde_json::to_vec(&bad).unwrap(), None).is_err());
    }
}

#[cfg(test)]
mod vault_tests {
    use super::*;
    #[test]
    fn credential_review_exact_refresh_transition_and_restart() {
        use std::os::unix::fs::DirBuilderExt;
        let dir = std::env::temp_dir().join(format!(
            "tara-credential-review-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let file = dir.join("synthetic.json");
        for scope in [GoogleScope::GmailMetadata, GoogleScope::CalendarRead] {
            let mut session = if scope == GoogleScope::GmailMetadata {
                Session::synthetic()
            } else {
                Session::synthetic_calendar()
            };
            let binding = session.binding().to_owned();
            session.expires = now() + 3600;
            session.save(&file).unwrap();
            let first = CredentialReview::inspect(&file, scope, &binding).unwrap();
            assert!(!first.renew);
            assert!(first.load_exact(&file).is_ok());
            let foreign = if scope == GoogleScope::GmailMetadata {
                GoogleScope::CalendarRead
            } else {
                GoogleScope::GmailMetadata
            };
            assert!(CredentialReview::inspect(&file, foreign, &binding).is_err());
            assert!(CredentialReview::inspect(&file, scope, "wrong").is_err());
            session.expires = now() - 1;
            session.save(&file).unwrap();
            assert!(first.load_exact(&file).is_err());
            let expired = CredentialReview::inspect(&file, scope, &binding).unwrap();
            assert!(expired.renew);
            let mut session = expired.load_exact(&file).unwrap();
            let bad=serde_json::to_vec(&serde_json::json!({"token_type":"Bearer","scope":"https://mail.google.com/","access_token":"synthetic_access","expires_in":3600})).unwrap();
            assert!(session.apply_refresh_response(&bad).is_err());
            assert!(session.needs_refresh());
            let good=serde_json::to_vec(&serde_json::json!({"token_type":"Bearer","access_token":"synthetic_rotated_access","expires_in":3600})).unwrap();
            session.apply_refresh_response(&good).unwrap();
            assert_eq!(session.binding(), binding);
            assert!(session.scope() == scope);
            assert!(!session.needs_refresh());
            session.save(&file).unwrap();
            drop(session);
            assert!(expired.load_exact(&file).is_err());
            assert!(
                !CredentialReview::inspect(&file, scope, &binding)
                    .unwrap()
                    .renew
            );
            std::fs::remove_file(&file).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn private_vault_round_trip_preserves_binding_and_rejects_links() {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!(
            "tara-gmail-vault-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let file = dir.join("synthetic-grant.json");
        let s = Session::synthetic();
        s.save(&file).unwrap();
        let loaded = Session::load(&file).unwrap();
        assert_eq!(loaded.binding(), s.binding());
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let link = dir.join("link");
        symlink(&file, &link).unwrap();
        assert!(Session::load(&link).is_err());
        std::fs::remove_file(link).unwrap();
        let hard = dir.join("hard");
        std::fs::hard_link(&file, &hard).unwrap();
        assert!(Session::load(&file).is_err());
        std::fs::remove_file(hard).unwrap();
        assert!(Session::delete_local(&file, "wrong-binding").is_err());
        Session::delete_local(&file, s.binding()).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

#[cfg(test)]
mod inbox_tests {
    use super::*;
    #[test]
    fn projection_accepts_only_bounded_header_metadata_and_exact_ids() {
        assert_eq!(
            parse_inbox_ids(br#"{"messages":[{"id":"a"}],"nextPageToken":"next"}"#).unwrap(),
            (vec!["a".into()], true)
        );
        assert!(parse_inbox_ids(br#"{"messages":[{"id":"../x"}]}"#).is_err());
        assert!(parse_inbox_ids(br#"{"messages":[{"id":"a"},{"id":"a"}]}"#).is_err());
        assert!(parse_inbox_ids(br#"{"messages":[{"id":"a"},{"id":"b"},{"id":"c"},{"id":"d"},{"id":"e"},{"id":"f"}]}"#).is_err());
        let item=parse_inbox_item(br#"{"id":"a","labelIds":["INBOX","UNREAD"],"internalDate":"1000","payload":{"headers":[{"name":"Subject","value":"<literal>"}]}}"#,"a",2).unwrap();
        assert_eq!(item.subject.as_deref(), Some("<literal>"));
        assert_eq!(item.unread, Some(true));
        assert_eq!(item.received_at, Some(1));
        assert!(parse_inbox_item(br#"{"id":"b"}"#, "a", 2).is_err());
        assert!(
            parse_inbox_item(
                br#"{"id":"a","payload":{"headers":[],"body":{"data":"sensitive"}}}"#,
                "a",
                2
            )
            .is_err()
        );
        assert!(parse_inbox_item(br#"{"id":"a","payload":{"headers":[{"name":"From","value":"x"},{"name":"from","value":"y"}]}}"#,"a",2).is_err());
        assert!(parse_inbox_item(br#"{"id":"a","labelIds":["TRASH"]}"#, "a", 2).is_err());
    }
}
