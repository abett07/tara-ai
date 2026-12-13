//! Owner-reviewed, offline-only synthetic browser state and quarantine download.
//! Does not store real cookies, profiles, credentials, URLs or user files.
use crate::{
    app::{Dialog, State},
    desktop_live, library, native_session_auth,
};
use base64::Engine;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
const PDF: &[u8] = include_bytes!("../assets/tools/resume-fixture.pdf");
const NAME: &str = "tara-fixture.pdf";
const LEASE_SECONDS: u64 = 60;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn hex(v: &str, n: usize) -> bool {
    v.len() == n
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS fixture_browser_profiles(owner INTEGER PRIMARY KEY,generation TEXT NOT NULL UNIQUE,revision INTEGER NOT NULL CHECK(revision>0),status TEXT NOT NULL CHECK(status IN ('pending','active','unknown','revoked')));
    CREATE TABLE IF NOT EXISTS fixture_browser_actions(id INTEGER PRIMARY KEY AUTOINCREMENT,owner INTEGER NOT NULL,generation TEXT NOT NULL,revision INTEGER NOT NULL,rid TEXT NOT NULL UNIQUE,action TEXT NOT NULL CHECK(action IN ('create','restore','download')),status TEXT NOT NULL CHECK(status IN ('running','completed','unknown')),receipt TEXT,bytes BLOB,sha256 TEXT);
    CREATE TABLE IF NOT EXISTS fixture_browser_action_evidence(action_id INTEGER PRIMARY KEY REFERENCES fixture_browser_actions(id),digest TEXT NOT NULL CHECK(length(digest)=64));")?;
    for column in ["lease_started", "lease_until"] {
        let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('fixture_browser_actions') WHERE name=?)",[column],|r|r.get(0))?;
        if !present {
            tx.execute_batch(&format!("ALTER TABLE fixture_browser_actions ADD COLUMN {column} INTEGER CHECK({column} IS NULL OR {column}>0);"))?;
        }
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub owner: i64,
    pub generation: String,
    pub revision: i64,
    pub status: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Create,
    Restore,
    Download,
}
impl Action {
    fn key(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Restore => "restore",
            Self::Download => "download",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Create => "Create synthetic persistent profile",
            Self::Restore => "Restore saved synthetic profile in a new browser context",
            Self::Download => "Download known synthetic PDF into local quarantine",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    owner: i64,
    pause_revision: i64,
    expected: Option<Profile>,
    action: Action,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Claim {
    profile: Profile,
    pause_revision: i64,
    id: i64,
    rid: String,
    action: Action,
    started: u64,
    until: u64,
    monotonic_until: Instant,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub id: i64,
    pub size: u64,
    pub sha: String,
}
fn current(c: &Connection, owner: i64) -> rusqlite::Result<Option<Profile>> {
    c.query_row(
        "SELECT owner,generation,revision,status FROM fixture_browser_profiles WHERE owner=?",
        [owner],
        |r| {
            let p = Profile {
                owner: r.get(0)?,
                generation: r.get(1)?,
                revision: r.get(2)?,
                status: r.get(3)?,
            };
            if p.owner < 0
                || !hex(&p.generation, 32)
                || p.revision <= 0
                || !matches!(
                    p.status.as_str(),
                    "pending" | "active" | "unknown" | "revoked"
                )
            {
                return Err(invalid());
            }
            Ok(p)
        },
    )
    .optional()
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lease {
    action_id: i64,
    rid: String,
    action: String,
    started: Option<u64>,
    until: Option<u64>,
}
impl Lease {
    fn live_at(&self, now: u64) -> bool {
        matches!((self.started,self.until),(Some(a),Some(b)) if a>0&&a.checked_add(LEASE_SECONDS)==Some(b)&&a<=now&&now<b)
    }
    fn label(&self) -> String {
        if self.live_at(crate::runs::unix_now()) {
            format!(
                "Action #{} · bounded local lease until UTC epoch {} (not live-session proof)",
                self.action_id,
                self.until.unwrap()
            )
        } else {
            format!(
                "Action #{} · expired or unknown lease; outcome not established",
                self.action_id
            )
        }
    }
}
fn pending_lease(c: &Connection, p: &Profile) -> rusqlite::Result<Option<Lease>> {
    if p.status != "pending" {
        return Ok(None);
    }
    let mut q=c.prepare("SELECT id,rid,action,lease_started,lease_until FROM fixture_browser_actions WHERE owner=? AND generation=? AND revision=? AND status='running' LIMIT 2")?;
    let rows = q
        .query_map(params![p.owner, p.generation, p.revision], |r| {
            Ok(Lease {
                action_id: r.get(0)?,
                rid: r.get(1)?,
                action: r.get(2)?,
                started: r.get(3)?,
                until: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() != 1 {
        return Err(invalid());
    }
    Ok(rows.into_iter().next())
}
impl Claim {
    fn live(&self) -> bool {
        let now = crate::runs::unix_now();
        self.started > 0
            && self.started.checked_add(LEASE_SECONDS) == Some(self.until)
            && self.started <= now
            && now < self.until
            && Instant::now() < self.monotonic_until
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct StopReview {
    profile: Profile,
    chat: i64,
    lease: Option<Lease>,
}
fn chat_valid(c: &Connection, owner: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get(0))
}
fn preview_stop(
    c: &Connection,
    owner: i64,
    chat: i64,
    p: &Profile,
) -> rusqlite::Result<StopReview> {
    if p.owner != owner
        || p.status == "revoked"
        || !chat_valid(c, owner, chat)?
        || current(c, owner)?.as_ref() != Some(p)
    {
        return Err(invalid());
    }
    Ok(StopReview {
        profile: p.clone(),
        chat,
        lease: pending_lease(c, p)?,
    })
}
fn stop_reviewed(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &StopReview,
) -> rusqlite::Result<()> {
    if preview_stop(tx, owner, chat, &r.profile)? != *r {
        return Err(invalid());
    }
    revoke(tx, owner, &r.profile)
}
fn downloads(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Download>> {
    let mut q=c.prepare("SELECT id,length(bytes),sha256 FROM fixture_browser_actions WHERE owner=? AND action='download' AND status='completed' ORDER BY id DESC LIMIT 32")?;
    q.query_map([owner], |r| {
        let d = Download {
            id: r.get(0)?,
            size: r.get(1)?,
            sha: r.get(2)?,
        };
        if d.id <= 0 || d.size != PDF.len() as u64 || d.sha != library::digest(PDF) {
            return Err(invalid());
        }
        Ok(d)
    })?
    .collect()
}
fn export_download(
    c: &Connection,
    owner: i64,
    expected: &Download,
    path: &std::path::Path,
) -> Result<(), String> {
    let fail = || "Quarantine record changed or is unavailable.".to_owned();
    if !downloads(c, owner).map_err(|_| fail())?.contains(expected)
        || path
            .extension()
            .and_then(|s| s.to_str())
            .is_none_or(|s| !s.eq_ignore_ascii_case("pdf"))
    {
        return Err(fail());
    }
    let bytes:Vec<u8>=c.query_row("SELECT bytes FROM fixture_browser_actions WHERE id=? AND owner=? AND action='download' AND status='completed'",params![expected.id,owner],|r|r.get(0)).map_err(|_|fail())?;
    if bytes != PDF || library::digest(&bytes) != expected.sha {
        return Err(fail());
    }
    crate::tools::export_bytes_new(path, &bytes)
}
// Local consistency evidence, not authenticated remote attestation.
#[derive(serde::Serialize)]
struct CompletionIdentity<'a> {
    id: i64,
    owner: i64,
    generation: &'a str,
    revision: i64,
    request: &'a str,
    action: &'a str,
    started: Option<u64>,
    until: Option<u64>,
    receipt: &'a str,
    sha256: Option<&'a str>,
}
impl CompletionIdentity<'_> {
    fn digest(&self) -> rusqlite::Result<String> {
        Ok(library::digest(
            &serde_json::to_vec(self).map_err(|_| invalid())?,
        ))
    }
}

#[derive(Debug, PartialEq, Eq)]
struct HistoryRow {
    id: i64,
    generation: String,
    revision: i64,
    action: String,
    status: String,
    started: Option<u64>,
    until: Option<u64>,
    evidence: &'static str,
}
fn history(c: &Connection, owner: i64, chat: i64, now: u64) -> rusqlite::Result<Vec<HistoryRow>> {
    if owner < 0 || !chat_valid(c, owner, chat)? {
        return Err(invalid());
    }
    let mut q = c.prepare("SELECT a.id,a.generation,a.revision,a.rid,a.action,a.status,a.lease_started,a.lease_until,a.receipt,length(a.bytes),CASE WHEN length(a.bytes)=? THEN a.bytes END,a.sha256,e.digest FROM fixture_browser_actions a LEFT JOIN fixture_browser_action_evidence e ON e.action_id=a.id WHERE a.owner=? ORDER BY a.id LIMIT 257")?;
    let mut rows = q.query(params![PDF.len(), owner])?;
    let mut out: Vec<HistoryRow> = Vec::new();
    let mut generations = std::collections::HashSet::new();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let generation: String = r.get(1)?;
        let revision: i64 = r.get(2)?;
        let rid: String = r.get(3)?;
        let action: String = r.get(4)?;
        let status: String = r.get(5)?;
        let started: Option<u64> = r.get(6)?;
        let until: Option<u64> = r.get(7)?;
        let receipt: Option<String> = r.get(8)?;
        let bytes_len: Option<i64> = r.get(9)?;
        let bytes: Option<Vec<u8>> = r.get(10)?;
        let sha: Option<String> = r.get(11)?;
        let proof: Option<String> = r.get(12)?;
        if out.len() >= 256
            || id <= 0
            || revision <= 0
            || !hex(&generation, 32)
            || !hex(&rid, 32)
            || !matches!(action.as_str(), "create" | "restore" | "download")
            || !matches!(status.as_str(), "running" | "completed" | "unknown")
            || !matches!((started, until), (None, None) | (Some(_), Some(_)))
            || matches!((started,until),(Some(a),Some(b)) if a==0 || a.checked_add(LEASE_SECONDS)!=Some(b))
        {
            return Err(invalid());
        }
        let new_generation = out.last().is_none_or(|p| p.generation != generation);
        if new_generation {
            if action != "create" || !generations.insert(generation.clone())
                || c.query_row("SELECT EXISTS(SELECT 1 FROM fixture_browser_actions WHERE generation=? AND owner<>?)",params![generation,owner],|r|r.get::<_,bool>(0))?
            { return Err(invalid()); }
        } else if action == "create" {
            return Err(invalid());
        }
        if let Some(p) = out.last() {
            let increment = if new_generation { 2 } else { 1 };
            if p.revision.checked_add(increment) != Some(revision)
                || p.status == "running"
                || (!new_generation && p.status != "completed")
            {
                return Err(invalid());
            }
        } else if revision != 1 {
            return Err(invalid());
        }
        let evidence = if status == "completed" {
            let receipt = receipt
                .as_deref()
                .filter(|v| hex(v, 32))
                .ok_or_else(invalid)?;
            if action == "download" {
                if bytes.as_deref() != Some(PDF)
                    || sha.as_deref() != Some(library::digest(PDF).as_str())
                {
                    return Err(invalid());
                }
            } else if bytes_len.is_some() || sha.is_some() {
                return Err(invalid());
            }
            match proof {
                Some(ref proof) => {
                    let identity = CompletionIdentity {
                        id,
                        owner,
                        generation: &generation,
                        revision,
                        request: &rid,
                        action: &action,
                        started,
                        until,
                        receipt,
                        sha256: sha.as_deref(),
                    };
                    if started.is_none() || identity.digest()? != *proof {
                        return Err(invalid());
                    }
                    "Local completion evidence consistent"
                }
                None => "Legacy completion record; no bound evidence digest",
            }
        } else {
            if receipt.is_some() || bytes_len.is_some() || sha.is_some() || proof.is_some() {
                return Err(invalid());
            }
            if status == "running" && matches!((started,until),(Some(a),Some(b)) if a<=now && now<b)
            {
                "Pending local lease; outcome not established"
            } else {
                "Outcome unknown; no completion evidence"
            }
        };
        out.push(HistoryRow {
            id,
            generation,
            revision,
            action,
            status,
            started,
            until,
            evidence,
        });
    }
    match (current(c, owner)?, out.last()) {
        (None, None) => {}
        (Some(p), Some(a))
            if p.generation == a.generation
                && ((p.revision == a.revision
                    && matches!(
                        (p.status.as_str(), a.status.as_str()),
                        ("active", "completed") | ("pending", "running") | ("unknown", "unknown")
                    ))
                    || (p.status == "revoked"
                        && a.status != "running"
                        && a.revision.checked_add(1) == Some(p.revision))) => {}
        _ => return Err(invalid()),
    }
    Ok(out)
}

fn preview(c: &Connection, owner: i64, action: Action) -> rusqlite::Result<Review> {
    if owner < 0
        || crate::dispatch_pause::get(c)?.paused
        || !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)",
            [owner],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let expected = current(c, owner)?;
    match action {
        Action::Create if expected.as_ref().is_none_or(|p| p.status == "revoked") => {}
        Action::Restore | Action::Download
            if expected.as_ref().is_some_and(|p| p.status == "active") => {}
        _ => return Err(invalid()),
    }
    if action == Action::Download && downloads(c, owner)?.len() >= 32 {
        return Err(invalid());
    }
    Ok(Review {
        owner,
        pause_revision: crate::dispatch_pause::get(c)?.revision,
        expected,
        action,
    })
}
fn claim(tx: &Transaction<'_>, owner: i64, review: &Review) -> rusqlite::Result<Claim> {
    if review.owner != owner || preview(tx, owner, review.action)? != *review {
        return Err(invalid());
    }
    let n: i64 = tx.query_row(
        "SELECT count(*) FROM fixture_browser_actions WHERE owner=?",
        [owner],
        |r| r.get(0),
    )?;
    if n >= 256 {
        return Err(invalid());
    }
    let revision = review
        .expected
        .as_ref()
        .map_or(Some(1), |p| p.revision.checked_add(1))
        .ok_or_else(invalid)?;
    let generation = if review.action == Action::Create {
        native_session_auth::nonce().map_err(|_| invalid())?
    } else {
        review
            .expected
            .as_ref()
            .ok_or_else(invalid)?
            .generation
            .clone()
    };
    let rid = native_session_auth::nonce().map_err(|_| invalid())?;
    let started = crate::runs::unix_now();
    if started == 0 {
        return Err(invalid());
    }
    let until = started.checked_add(LEASE_SECONDS).ok_or_else(invalid)?;
    let monotonic_until = Instant::now() + Duration::from_secs(LEASE_SECONDS);

    tx.execute("INSERT INTO fixture_browser_profiles VALUES(?,?,?,'pending') ON CONFLICT(owner) DO UPDATE SET generation=excluded.generation,revision=excluded.revision,status='pending'",params![owner,generation,revision])?;
    tx.execute("INSERT INTO fixture_browser_actions(owner,generation,revision,rid,action,status,lease_started,lease_until) VALUES(?,?,?,?,?,'running',?,?)",params![owner,generation,revision,rid,review.action.key(),started,until])?;
    Ok(Claim {
        profile: Profile {
            owner,
            generation,
            revision,
            status: "pending".into(),
        },
        id: tx.last_insert_rowid(),
        pause_revision: review.pause_revision,
        rid,
        action: review.action,
        started,
        until,
        monotonic_until,
    })
}
fn revoke(tx: &Transaction<'_>, owner: i64, p: &Profile) -> rusqlite::Result<()> {
    if p.owner != owner || p.status == "revoked" || current(tx, owner)?.as_ref() != Some(p) {
        return Err(invalid());
    }
    let rev = p.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute(
        "UPDATE fixture_browser_profiles SET status='revoked',revision=? WHERE owner=?",
        params![rev, owner],
    )?;
    tx.execute(
        "UPDATE fixture_browser_actions SET status='unknown' WHERE owner=? AND status='running'",
        [owner],
    )?;
    Ok(())
}
fn verified(c: &Claim, v: &Value) -> Result<(String, Option<Vec<u8>>), ()> {
    desktop_live::verify_receipt(v, &c.rid, c.action.key(), c.profile.owner)?;
    if v["generation"] != c.profile.generation
        || v["marker_verified"] != true
        || v["offline"] != true
        || v["closed"] != true
    {
        return Err(());
    }
    let receipt = v["receipt"]["id"].as_str().ok_or(())?.to_owned();
    if c.action != Action::Download {
        if v.get("download").is_some() {
            return Err(());
        }
        return Ok((receipt, None));
    }
    let d = &v["download"];
    let raw = d["bytes"].as_str().filter(|b| b.len() <= 11000).ok_or(())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw)
        .map_err(|_| ())?;
    if d["name"] != NAME
        || d["size"] != PDF.len()
        || d["sha256"] != library::digest(PDF)
        || bytes != PDF
    {
        return Err(());
    }
    use crate::{
        browser_transfer_meta::{TransferDirection, TransferMetadata},
        download_quarantine_receipt as q,
    };
    let digest = library::digest(PDF);
    let approved = q::Approved {
        owner_agent: c.profile.owner,
        review_id: c.id,
        policy: q::Policy::QuarantineOnly,
        original: TransferMetadata {
            source_id: c.id,
            direction: TransferDirection::Download,
            basename: NAME,
            byte_size: PDF.len() as u64,
            sha256: &digest,
        },
    };
    let observation = q::Observation::Quarantined(q::Artifact {
        artifact_id: c.id,
        evidence_id: c.id,
        bytes: bytes.len() as u64,
        observed_sha256: &digest,
    });
    if q::classify_download(approved, approved, observation)
        != Ok(q::Outcome::Quarantined {
            artifact_id: c.id,
            matches_approval: true,
        })
    {
        return Err(());
    }
    Ok((receipt, Some(bytes)))
}
fn finish(tx: &Transaction<'_>, c: &Claim, result: Result<Value, ()>) -> rusqlite::Result<bool> {
    if current(tx, c.profile.owner)?.as_ref() != Some(&c.profile) {
        return Ok(false);
    }
    let matches:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM fixture_browser_actions WHERE id=? AND owner=? AND generation=? AND revision=? AND rid=? AND action=? AND status='running')",params![c.id,c.profile.owner,c.profile.generation,c.profile.revision,c.rid,c.action.key()],|r|r.get(0))?;
    if !matches {
        return Err(invalid());
    }
    let pause = crate::dispatch_pause::get(tx)?;
    let lease_matches = pending_lease(tx, &c.profile)?.is_some_and(|l| {
        l.action_id == c.id
            && l.rid == c.rid
            && l.action == c.action.key()
            && l.started == Some(c.started)
            && l.until == Some(c.until)
    });
    let v = if pause.paused || pause.revision != c.pause_revision || !lease_matches || !c.live() {
        Err(())
    } else {
        result.and_then(|v| verified(c, &v))
    };
    match v {
        Ok((receipt, bytes)) => {
            let sha = bytes.as_ref().map(|b| library::digest(b));
            let digest = CompletionIdentity {
                id: c.id,
                owner: c.profile.owner,
                generation: &c.profile.generation,
                revision: c.profile.revision,
                request: &c.rid,
                action: c.action.key(),
                started: Some(c.started),
                until: Some(c.until),
                receipt: &receipt,
                sha256: sha.as_deref(),
            }
            .digest()?;
            tx.execute("UPDATE fixture_browser_actions SET status='completed',receipt=?,bytes=?,sha256=? WHERE id=?",params![receipt,bytes,sha,c.id])?;
            tx.execute(
                "INSERT INTO fixture_browser_action_evidence(action_id,digest) VALUES(?,?)",
                params![c.id, digest],
            )?;
            tx.execute(
                "UPDATE fixture_browser_profiles SET status='active' WHERE owner=?",
                [c.profile.owner],
            )?;
            Ok(true)
        }
        Err(()) => {
            tx.execute(
                "UPDATE fixture_browser_actions SET status='unknown' WHERE id=?",
                [c.id],
            )?;
            tx.execute(
                "UPDATE fixture_browser_profiles SET status='unknown' WHERE owner=?",
                [c.profile.owner],
            )?;
            Ok(false)
        }
    }
}
async fn request(c: &Claim, key: &str) -> Result<Value, ()> {
    if !c.live() {
        return Err(());
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(2))
        .build()
        .map_err(|_| ())?;
    let mut r=client.post("http://127.0.0.1:8767/profile-fixture").bearer_auth(key).header("x-tara-request-id",&c.rid).header(reqwest::header::CONNECTION,"close").json(&json!({"action":c.action.key(),"agent":c.profile.owner,"generation":c.profile.generation})).send().await.map_err(|_|())?;
    if !r.status().is_success() || r.content_length().is_some_and(|n| n > 16384) {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 16384 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}
struct Pending {
    claim: Claim,
    chat: i64,
    rx: Receiver<Result<Value, ()>>,
    held: bool,
}
#[derive(Default)]
pub struct Panel {
    owner: Option<i64>,
    pub profile: Option<Profile>,
    pub downloads: Vec<Download>,
    review: Option<Review>,
    review_scope: Option<(i64, Instant)>,
    stop_review: Option<(StopReview, Instant)>,
    lease: Option<Lease>,
    pending: Option<Pending>,
    pub notice: String,
    pub history_scope: Option<(i64, i64)>,
}
fn enabled() -> bool {
    std::env::var("TARA_LOCAL_PROFILE_ENABLED").as_deref() == Ok("1")
}
impl State {
    fn inspect_fixture_history(&mut self) {
        if self.dialog == Dialog::BotComputer && !self.current().archived && self.store.is_some() {
            self.profile_fixture.history_scope = Some((self.active_bot_id(), self.current().id));
        }
    }
    pub fn refresh_profile_fixture(&mut self) {
        let owner = self.active_bot_id();
        self.profile_fixture.owner = Some(owner);
        if self
            .profile_fixture
            .review
            .as_ref()
            .is_some_and(|r| r.owner != owner)
        {
            self.profile_fixture.review = None;
            self.profile_fixture.review_scope = None;
            self.profile_fixture.stop_review = None;
        }
        self.profile_fixture.profile = self
            .store
            .as_ref()
            .and_then(|s| current(s.connection(), owner).ok())
            .flatten();
        self.profile_fixture.lease = self.profile_fixture.profile.as_ref().and_then(|p| {
            self.store
                .as_ref()
                .and_then(|s| pending_lease(s.connection(), p).ok().flatten())
        });
        if self
            .profile_fixture
            .stop_review
            .as_ref()
            .is_some_and(|(r, _)| {
                self.profile_fixture.profile.as_ref() != Some(&r.profile)
                    || self.profile_fixture.lease != r.lease
            })
        {
            self.profile_fixture.stop_review = None;
        }
        self.profile_fixture.downloads = self
            .store
            .as_ref()
            .and_then(|s| downloads(s.connection(), owner).ok())
            .unwrap_or_default();
    }
    fn fixture_ready(&mut self) -> bool {
        if !enabled()
            || self.dialog != Dialog::BotComputer
            || !self.live_allowed()
            || self.current().archived
            || self.dispatch_is_paused()
            || self.profile_fixture.pending.is_some()
        {
            return false;
        }
        self.checkpoint();
        self.backend_snapshot_ready()
    }
    pub fn review_profile_fixture(&mut self, action: Action) {
        if !self.fixture_ready() {
            return;
        }
        self.refresh_profile_fixture();
        self.profile_fixture.stop_review = None;
        self.profile_fixture.review_scope = None;
        self.profile_fixture.review = self
            .store
            .as_ref()
            .and_then(|s| preview(s.connection(), self.active_bot_id(), action).ok());
        if self.profile_fixture.review.is_some() {
            self.profile_fixture.review_scope =
                Some((self.current().id, Instant::now() + Duration::from_secs(300)));
        }
        self.profile_fixture.notice = if self.profile_fixture.review.is_some() {
            "Review exact fixture action below."
        } else {
            "Fixture unavailable or profile needs revocation."
        }
        .into();
    }
    pub fn approve_profile_fixture(&mut self) {
        if !self.fixture_ready() {
            return;
        }
        let Some(r) = self.profile_fixture.review.take() else {
            return;
        };
        let Some((chat, expiry)) = self.profile_fixture.review_scope.take() else {
            return;
        };
        if chat != self.current().id || Instant::now() >= expiry {
            return;
        }
        let owner = self.active_bot_id();
        let result = (|| {
            let key = native_session_auth::load(std::path::Path::new(
                &std::env::var_os("TARA_NATIVE_AUTH_FILE").ok_or(())?,
            ))?;
            let c = self
                .store
                .as_mut()
                .ok_or(())?
                .intelligence_write(|tx| {
                    if !chat_valid(tx, owner, chat)? {
                        return Err(invalid());
                    }
                    claim(tx, owner, &r)
                })
                .map_err(|_| ())?;
            let (tx, rx) = mpsc::sync_channel(1);
            let job = c.clone();
            let wake = self.wake.clone();
            if std::thread::Builder::new()
                .name("tara-offline-profile".into())
                .spawn(move || {
                    let result = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| ())
                        .and_then(|rt| rt.block_on(request(&job, &key)));
                    let _ = tx.send(result);
                    if let Some(w) = wake {
                        w();
                    }
                })
                .is_err()
            {
                let _ = self
                    .store
                    .as_mut()
                    .unwrap()
                    .intelligence_write(|tx| finish(tx, &c, Err(())));
                return Err(());
            }
            self.profile_fixture.pending = Some(Pending {
                claim: c,
                chat,
                rx,
                held: false,
            });
            Ok(())
        })();
        self.profile_fixture.notice = if result.is_ok() {
            "Approved fixture action running; waiting for verified closure."
        } else {
            "Fixture action unavailable; no automatic retry."
        }
        .into();
        self.refresh_profile_fixture();
    }
    pub fn export_fixture_quarantine(
        &mut self,
        owner: i64,
        expected: &Download,
        path: &std::path::Path,
    ) {
        if self.dialog != Dialog::BotComputer
            || !self.live_allowed()
            || owner != self.active_bot_id()
        {
            return;
        }
        let result = self
            .store
            .as_ref()
            .ok_or_else(|| "Workspace unavailable.".to_owned())
            .and_then(|s| export_download(s.connection(), owner, expected, path));
        self.profile_fixture.notice = match result {
            Ok(()) => {
                "Exported an exact known synthetic PDF as a new file; local quarantine retained."
                    .into()
            }
            Err(e) => e,
        };
    }
    pub fn review_profile_stop(&mut self, p: &Profile) {
        self.profile_fixture.stop_review = None;
        if self.dialog != Dialog::BotComputer
            || !self.live_allowed()
            || self.current().archived
            || p.owner != self.active_bot_id()
        {
            return;
        }
        self.profile_fixture.review = None;
        self.profile_fixture.review_scope = None;
        match self
            .store
            .as_ref()
            .map(|s| preview_stop(s.connection(), self.active_bot_id(), self.current().id, p))
        {
            Some(Ok(r)) => {
                self.profile_fixture.stop_review =
                    Some((r, Instant::now() + Duration::from_secs(300)))
            }
            _ => {
                self.profile_fixture.notice =
                    "Profile or action changed; refresh and review again.".into()
            }
        }
    }
    pub fn confirm_profile_stop(&mut self) {
        let Some((r, until)) = self.profile_fixture.stop_review.take() else {
            return;
        };
        if self.dialog != Dialog::BotComputer
            || !self.live_allowed()
            || self.current().archived
            || self.active_bot_id() != r.profile.owner
            || self.current().id != r.chat
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self.store.as_mut().is_some_and(|s| {
            s.intelligence_write(|tx| stop_reviewed(tx, r.profile.owner, r.chat, &r))
                .is_ok()
        });
        if ok {
            self.hold_profile_fixture();
        }
        self.profile_fixture.notice=if ok{"Local generation revoked; pending outcome held unknown. No remote stop or cleanup proved."}else{"Profile or action changed; review again."}.into();
        self.refresh_profile_fixture();
    }
    pub(crate) fn hold_profile_fixture(&mut self) {
        self.profile_fixture.review = None;
        self.profile_fixture.review_scope = None;
        if self
            .profile_fixture
            .stop_review
            .as_ref()
            .is_some_and(|(r, _)| {
                self.dialog != Dialog::BotComputer
                    || r.profile.owner != self.active_bot_id()
                    || r.chat != self.current().id
                    || self.current().archived
            })
        {
            self.profile_fixture.stop_review = None;
        }
        if let Some(p) = &mut self.profile_fixture.pending {
            p.held = true;
        }
    }
    pub(crate) fn poll_profile_fixture(&mut self) -> bool {
        if self.dialog == Dialog::BotComputer
            && self.profile_fixture.owner != Some(self.active_bot_id())
        {
            self.hold_profile_fixture();
            self.refresh_profile_fixture();
        }
        if (self.profile_fixture.pending.is_some() || self.profile_fixture.review.is_some())
            && (self.dialog != Dialog::BotComputer
                || self.dispatch_is_paused()
                || self.current().archived
                || self.profile_fixture.pending.as_ref().is_some_and(|p| {
                    p.claim.profile.owner != self.active_bot_id() || p.chat != self.current().id
                }))
        {
            self.hold_profile_fixture();
        }
        if self
            .profile_fixture
            .stop_review
            .as_ref()
            .is_some_and(|(r, t)| {
                self.dialog != Dialog::BotComputer
                    || r.chat != self.current().id
                    || r.profile.owner != self.active_bot_id()
                    || Instant::now() >= *t
            })
        {
            self.profile_fixture.stop_review = None;
        }
        let Some(p) = &mut self.profile_fixture.pending else {
            return false;
        };
        let result = if !p.claim.live() {
            Err(())
        } else {
            match p.rx.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Empty) => return false,
                Err(_) => Err(()),
            }
        };
        let p = self.profile_fixture.pending.take().unwrap();
        let ok = self.store.as_mut().is_some_and(|s| {
            s.intelligence_write(|tx| finish(tx, &p.claim, if p.held { Err(()) } else { result }))
                .unwrap_or(false)
        });
        self.profile_fixture.notice=if ok{"Verified offline fixture marker and context closure. Download, if requested, is quarantined."}else{"Result unknown or authority changed; revoke the local generation before another attempt."}.into();
        self.refresh_profile_fixture();
        true
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let mut out=col().gap(6.).child(text("Persistent offline fixture profile").font(k.ty.ui_medium)).child(text("Synthetic marker only, no real website login. Fixed PDF download is stored in owner-local quarantine, never opened automatically.").font(k.ty.small).wrap_anywhere());
    if !enabled() {
        out = out.child(
            text("Fixture profile bridge disabled; local stop review remains available.")
                .font(k.ty.small),
        );
    }
    out = out.child(
        text(&s.profile_fixture.notice)
            .font(k.ty.small)
            .wrap_anywhere(),
    );
    if let Some(p) = s
        .profile_fixture
        .profile
        .as_ref()
        .filter(|p| p.owner == s.active_bot_id())
    {
        out = out.child(
            text(format!(
                "Generation {} · revision {} · local profile {}",
                p.generation, p.revision, p.status
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );
        if p.status == "pending" {
            out = out.child(
                text(
                    s.profile_fixture
                        .lease
                        .as_ref()
                        .map(Lease::label)
                        .unwrap_or_else(|| "Pending lease unavailable; outcome unknown.".into()),
                )
                .font(k.ty.small)
                .wrap_anywhere(),
            );
        }

        if p.status != "revoked" {
            let snap = p.clone();
            out = out.child(
                Button::new("Review local generation stop")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_profile_stop(&snap))
                    .build(k)
                    .key("profile-fixture-revoke"),
            );
        }
    }
    if let Some((r, _)) = &s.profile_fixture.stop_review {
        out=out.child(text(format!("Stop local authority for generation {} r{}; {}. Pending outcomes become unknown, quarantine retained, remote closure not proved.",r.profile.generation,r.profile.revision,r.lease.as_ref().map(Lease::label).unwrap_or_else(||"No current pending lease".into()))).font(k.ty.small).wrap_anywhere())
            .child(Button::new("Confirm reviewed local stop").variant(ButtonVariant::Submit).on_press(State::confirm_profile_stop).build(k).key("profile-fixture-stop-confirm"))
            .child(Button::new("Discard stop review").on_press(|s:&mut State|s.profile_fixture.stop_review=None).build(k));
    }
    out = out.child(
        Button::new("Inspect synthetic session history")
            .variant(ButtonVariant::Outline)
            .disabled(s.store.is_none() || s.current().archived)
            .on_press(State::inspect_fixture_history)
            .build(k)
            .key("fixture-session-history"),
    );
    if s.dialog == Dialog::BotComputer
        && !s.current().archived
        && s.profile_fixture.history_scope == Some((s.active_bot_id(), s.current().id))
    {
        out = out.child(text("Local action records only. No live-session, remote closure, or real browsing proof. Historical stops are not reconstructed.").font(k.ty.small).wrap_anywhere());
        match s.store.as_ref().ok_or_else(invalid).and_then(|db| {
            history(
                db.connection(),
                s.active_bot_id(),
                s.current().id,
                crate::runs::unix_now(),
            )
        }) {
            Ok(rows) => {
                out = out.child(
                    text(format!(
                        "{} recorded actions · showing latest {}",
                        rows.len(),
                        rows.len().min(32)
                    ))
                    .font(k.ty.small),
                );
                for a in rows.iter().rev().take(32) {
                    out=out.child(text(format!("Action #{} · generation {} r{} · {} / {} · {} · lease UTC epoch {:?}–{:?}",a.id,a.generation,a.revision,a.action,a.status,a.evidence,a.started,a.until)).font(k.ty.small).wrap_anywhere());
                }
            }
            Err(_) => {
                out = out.child(
                    text("History unavailable: scope or stored evidence inconsistent.")
                        .font(k.ty.small)
                        .wrap_anywhere(),
                );
            }
        }
        out = out.child(
            Button::new("Close session history")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| s.profile_fixture.history_scope = None)
                .build(k)
                .key("fixture-session-history-close"),
        );
    }
    for a in [Action::Create, Action::Restore, Action::Download] {
        out = out.child(
            Button::new(a.label())
                .variant(ButtonVariant::Outline)
                .disabled(!enabled() || s.profile_fixture.pending.is_some())
                .on_press(move |s: &mut State| s.review_profile_fixture(a))
                .build(k)
                .key(format!("profile-fixture-{}", a.key())),
        );
    }
    if let Some(r) = s
        .profile_fixture
        .review
        .as_ref()
        .filter(|r| r.owner == s.active_bot_id())
    {
        out = out
            .child(
                text(format!(
                    "Review: {} · owner #{}{}",
                    r.action.label(),
                    r.owner,
                    if r.action == Action::Download {
                        format!(
                            " · {} bytes · SHA-256 {} · quarantine only",
                            PDF.len(),
                            library::digest(PDF)
                        )
                    } else {
                        String::new()
                    }
                ))
                .font(k.ty.small)
                .wrap_anywhere(),
            )
            .child(
                Button::new("Approve exact offline fixture action")
                    .on_press(State::approve_profile_fixture)
                    .build(k)
                    .key("profile-fixture-approve"),
            );
    }
    for d in s
        .profile_fixture
        .downloads
        .iter()
        .filter(|_| s.profile_fixture.owner == Some(s.active_bot_id()))
        .take(3)
    {
        use crate::{
            browser_transfer_meta::{TransferDirection, TransferMetadata},
            download_review_card as q,
        };
        if q::download_card(q::DownloadCard {
            approved: TransferMetadata {
                source_id: d.id,
                direction: TransferDirection::Download,
                basename: NAME,
                byte_size: d.size,
                sha256: &d.sha,
            },
            destination: q::Destination::QuarantineOnly,
            status: q::Status::Quarantined,
        })
        .is_err()
        {
            continue;
        }

        out = out.child(
            text(format!(
                "Quarantined PDF #{} · {} bytes · SHA-256 {}",
                d.id, d.size, d.sha
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );
        let expected = d.clone();
        let owner = s.active_bot_id();
        out = out.child(
            Button::new("Export verified synthetic PDF as a new file")
                .variant(ButtonVariant::Outline)
                .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                    let snap = expected.clone();
                    tx.save_file(
                        rune::file_dialog::FileDialogOptions {
                            title: "Export exact synthetic PDF (no overwrite)".into(),
                            file_name: Some(NAME.into()),
                            ..Default::default()
                        },
                        move |s: &mut State, result, _| match result {
                            Ok(Some(path)) => s.export_fixture_quarantine(owner, &snap, &path),
                            Ok(None) => {}
                            Err(_) => s.profile_fixture.notice = "Save dialog unavailable.".into(),
                        },
                    );
                })
                .build(k)
                .key(format!("profile-fixture-export-{}", d.id)),
        );
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_session_history_scope_receipts_and_restart() {
        let path = std::env::temp_dir().join(format!(
            "tara-fixture-history-{}.sqlite",
            native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let owner = state.active_bot_id();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let mut ids = Vec::new();
        for action in [Action::Create, Action::Restore, Action::Download] {
            let r = preview(store.connection(), owner, action).unwrap();
            let c = store.intelligence_write(|tx| claim(tx, owner, &r)).unwrap();
            let pending = history(store.connection(), owner, chat, c.started).unwrap();
            assert_eq!(
                pending.last().unwrap().evidence,
                "Pending local lease; outcome not established"
            );
            assert_eq!(
                history(store.connection(), owner, chat, c.until)
                    .unwrap()
                    .last()
                    .unwrap()
                    .evidence,
                "Outcome unknown; no completion evidence"
            );
            let mut v = json!({"generation":c.profile.generation,"marker_verified":true,"offline":true,"closed":true,"receipt":{"id":"b".repeat(32),"request":c.rid,"agent":owner,"action":action.key(),"status":"completed","fixture_only":true}});
            if action == Action::Download {
                v["download"] = json!({"name":NAME,"size":PDF.len(),"sha256":library::digest(PDF),"bytes":base64::engine::general_purpose::STANDARD.encode(PDF)});
            }
            assert!(
                store
                    .intelligence_write(|tx| finish(tx, &c, Ok(v)))
                    .unwrap()
            );
            ids.push(c.id);
            let rows = history(store.connection(), owner, chat, c.started).unwrap();
            assert_eq!(
                rows.last().unwrap().evidence,
                "Local completion evidence consistent"
            );
            let display = format!("{rows:?}");
            assert!(!display.contains(&c.rid) && !display.contains(&"b".repeat(32)));
        }
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE fixture_browser_actions SET receipt=? WHERE id=?",
                    params!["c".repeat(32), ids[0]],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(history(store.connection(), owner, chat, 0).is_err());
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE fixture_browser_actions SET receipt=? WHERE id=?",
                    params!["b".repeat(32), ids[0]],
                )?;
                tx.execute(
                    "DELETE FROM fixture_browser_action_evidence WHERE action_id=?",
                    [ids[1]],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            history(store.connection(), owner, chat, 0).unwrap()[1].evidence,
            "Legacy completion record; no bound evidence digest"
        );
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE fixture_browser_actions SET bytes=zeroblob(length(bytes)) WHERE id=?",
                    [ids[2]],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(history(store.connection(), owner, chat, 0).is_err());
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE fixture_browser_actions SET bytes=? WHERE id=?",
                    params![PDF, ids[2]],
                )?;
                Ok(())
            })
            .unwrap();
        let p = current(store.connection(), owner).unwrap().unwrap();
        store
            .intelligence_write(|tx| revoke(tx, owner, &p))
            .unwrap();
        let r = preview(store.connection(), owner, Action::Create).unwrap();
        let c = store.intelligence_write(|tx| claim(tx, owner, &r)).unwrap();
        assert!(
            !store
                .intelligence_write(|tx| finish(tx, &c, Err(())))
                .unwrap()
        );
        let rows = history(store.connection(), owner, chat, c.started).unwrap();
        assert_eq!(rows.len(), 4);
        assert_ne!(rows[0].generation, rows[3].generation);
        assert_eq!(rows[3].evidence, "Outcome unknown; no completion evidence");
        assert!(history(store.connection(), owner + 1, chat, 0).is_err());
        assert!(history(store.connection(), owner, chat + 1, 0).is_err());
        drop(store);
        let reopened = crate::storage::Store::open(&path).unwrap();
        assert_eq!(
            history(reopened.connection(), owner, chat, c.started).unwrap(),
            rows
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn fixture_lease_expiry_and_reviewed_stop_fence_generation_and_restart() {
        let path = std::env::temp_dir().join(format!(
            "tara-profile-lease-{}.sqlite",
            native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        let mut store = s.store.unwrap();
        let r = preview(store.connection(), owner, Action::Create).unwrap();
        let mut c = store.intelligence_write(|tx| claim(tx, owner, &r)).unwrap();
        let l = pending_lease(store.connection(), &c.profile)
            .unwrap()
            .unwrap();
        assert!(l.live_at(c.started));
        assert!(!l.live_at(c.started - 1));
        assert!(!l.live_at(c.until));
        let stop = preview_stop(store.connection(), owner, chat, &c.profile).unwrap();
        assert!(preview_stop(store.connection(), owner, chat + 1, &c.profile).is_err());
        c.monotonic_until = Instant::now();
        let v = json!({"generation":c.profile.generation,"offline":true,"marker_verified":true,"closed":true,"receipt":{"id":"a".repeat(32),"request":c.rid,"agent":owner,"action":"create","status":"completed","fixture_only":true}});
        assert!(
            !store
                .intelligence_write(|tx| finish(tx, &c, Ok(v)))
                .unwrap()
        );
        assert_eq!(
            current(store.connection(), owner).unwrap().unwrap().status,
            "unknown"
        );
        assert!(
            store
                .intelligence_write(|tx| stop_reviewed(tx, owner, chat, &stop))
                .is_err()
        );
        let p = current(store.connection(), owner).unwrap().unwrap();
        let stop = preview_stop(store.connection(), owner, chat, &p).unwrap();
        store
            .intelligence_write(|tx| stop_reviewed(tx, owner, chat, &stop))
            .unwrap();
        let r = preview(store.connection(), owner, Action::Create).unwrap();
        let c2 = store.intelligence_write(|tx| claim(tx, owner, &r)).unwrap();
        assert_ne!(c2.profile.generation, c.profile.generation);
        let stop2 = preview_stop(store.connection(), owner, chat, &c2.profile).unwrap();
        drop(store);
        let reopened = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = reopened.store.unwrap();
        assert_eq!(
            pending_lease(store.connection(), &c2.profile).unwrap(),
            stop2.lease
        );
        assert!(
            store
                .intelligence_write(|tx| stop_reviewed(tx, owner, chat, &stop))
                .is_err()
        );
        store
            .intelligence_write(|tx| {
                let pause = crate::dispatch_pause::get(tx)?;
                crate::dispatch_pause::set(tx, pause, true)?;
                stop_reviewed(tx, owner, chat, &stop2)
            })
            .unwrap();
        assert!(
            !store
                .intelligence_write(|tx| finish(tx, &c2, Err(())))
                .unwrap()
        );
        assert_eq!(
            current(store.connection(), owner).unwrap().unwrap().status,
            "revoked"
        );
        assert_eq!(
            store
                .connection()
                .query_row(
                    "SELECT status FROM fixture_browser_actions WHERE id=?",
                    [c2.id],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            "unknown"
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn pause_resume_invalidates_pending_fixture_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-profile-pause-{}.sqlite",
            native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        let r = preview(store.connection(), 0, Action::Create).unwrap();
        let c = store.intelligence_write(|tx| claim(tx, 0, &r)).unwrap();
        store
            .intelligence_write(|tx| {
                let p = crate::dispatch_pause::get(tx)?;
                crate::dispatch_pause::set(tx, p, true)?;
                let p = crate::dispatch_pause::get(tx)?;
                crate::dispatch_pause::set(tx, p, false)
            })
            .unwrap();
        let receipt = json!({"generation":c.profile.generation,"offline":true,"marker_verified":true,"closed":true,"receipt":{"id":"a".repeat(32),"request":c.rid,"agent":0,"action":"create","status":"completed","fixture_only":true}});
        assert!(
            !store
                .intelligence_write(|tx| finish(tx, &c, Ok(receipt)))
                .unwrap()
        );
        assert_eq!(
            current(store.connection(), 0).unwrap().unwrap().status,
            "unknown"
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn profile_claims_are_owner_bound_and_revocation_fences_late_results() {
        let path = std::env::temp_dir().join(format!(
            "tara-profile-{}.sqlite",
            native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = s.store.unwrap();
        let r = preview(store.connection(), 0, Action::Create).unwrap();
        assert!(store.intelligence_write(|tx| claim(tx, 1, &r)).is_err());
        let c = store.intelligence_write(|tx| claim(tx, 0, &r)).unwrap();
        assert!(store.intelligence_write(|tx| claim(tx, 0, &r)).is_err());
        assert!(preview(store.connection(), 0, Action::Restore).is_err());
        store
            .intelligence_write(|tx| revoke(tx, 0, &c.profile))
            .unwrap();
        assert!(
            !store
                .intelligence_write(|tx| finish(tx, &c, Err(())))
                .unwrap()
        );
        assert_eq!(
            current(store.connection(), 0).unwrap().unwrap().status,
            "revoked"
        );
        assert!(current(store.connection(), 1).unwrap().is_none());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "Requires explicitly enabled offline profile fixture bridge"]
    fn actual_profile_restart_restore_and_quarantine_download() {
        assert_eq!(
            std::env::var("TARA_ACCEPT_PROFILE_FIXTURE").as_deref(),
            Ok("1")
        );
        let key = native_session_auth::load(std::path::Path::new(
            &std::env::var_os("TARA_NATIVE_AUTH_FILE").unwrap(),
        ))
        .unwrap();
        let path = std::env::temp_dir().join(format!(
            "tara-profile-actual-{}.sqlite",
            native_session_auth::nonce().unwrap()
        ));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for action in [Action::Create, Action::Restore, Action::Download] {
            let state = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
            let mut store = state.store.unwrap();
            let r = preview(store.connection(), 0, action).unwrap();
            let c = store.intelligence_write(|tx| claim(tx, 0, &r)).unwrap();
            let v = rt
                .block_on(request(&c, &key))
                .expect("authenticated browser fixture receipt");
            assert!(
                store
                    .intelligence_write(|tx| finish(tx, &c, Ok(v)))
                    .unwrap()
            );
            assert_eq!(
                current(store.connection(), 0).unwrap().unwrap().status,
                "active"
            );
            if action == Action::Download {
                let ds = downloads(store.connection(), 0).unwrap();
                assert_eq!(ds.len(), 1);
                let bytes: Vec<u8> = store
                    .connection()
                    .query_row(
                        "SELECT bytes FROM fixture_browser_actions WHERE id=?",
                        [ds[0].id],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(bytes, PDF);
                let dest = path.with_extension("pdf");
                assert!(export_download(store.connection(), 1, &ds[0], &dest).is_err());
                export_download(store.connection(), 0, &ds[0], &dest).unwrap();
                assert!(export_download(store.connection(), 0, &ds[0], &dest).is_err());
                assert_eq!(std::fs::read(&dest).unwrap(), PDF);
                std::fs::remove_file(dest).unwrap();

                println!(
                    "OFFLINE_PROFILE_EVIDENCE new context marker restored after DB reopen; actual {} byte download quarantined, SHA-256 verified",
                    bytes.len()
                );
            }
        }
        std::fs::remove_file(path).unwrap();
    }
}
