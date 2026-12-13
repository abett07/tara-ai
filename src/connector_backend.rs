//! Shared owned connector grants and exact read reviews. No credential storage.
use crate::connector_oauth::{self, Session};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub id: i64,
    pub owner: i64,
    pub revision: i64,
    pub binding: String,
    pub active: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub grant: Grant,
    pub capability: String,
    pub method: String,
    pub destination: String,
    pub disclosure: String,
}
pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS connector_sessions(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL,binding TEXT NOT NULL UNIQUE,status TEXT NOT NULL CHECK(status IN ('active','revoked')));
 CREATE TABLE IF NOT EXISTS connector_read_reviews(id INTEGER PRIMARY KEY,grant_id INTEGER NOT NULL REFERENCES connector_sessions(id),bot_id INTEGER NOT NULL,preview TEXT NOT NULL,status TEXT NOT NULL CHECK(status IN ('proposed','approved','running','completed','unknown','cancelled')),claim TEXT, result TEXT,deadline INTEGER);")?;
    let legacy = {
        let mut q = c.prepare("PRAGMA foreign_key_list(connector_sessions)")?;
        let refs = q
            .query_map([], |r| r.get::<_, String>(2))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        refs.iter().any(|v| v == "bots")
    };
    if legacy {
        // Caller already owns the Store migration transaction. Preserve rows and
        // parent/child history; never disable foreign_keys for a rebuild.
        c.execute_batch("CREATE TABLE rebuilt_connector_sessions(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL,binding TEXT NOT NULL UNIQUE,status TEXT NOT NULL CHECK(status IN ('active','revoked')));
        CREATE TABLE rebuilt_connector_read_reviews(id INTEGER PRIMARY KEY,grant_id INTEGER NOT NULL REFERENCES rebuilt_connector_sessions(id),bot_id INTEGER NOT NULL,preview TEXT NOT NULL,status TEXT NOT NULL CHECK(status IN ('proposed','approved','running','completed','unknown','cancelled')),claim TEXT,result TEXT,deadline INTEGER);
        INSERT INTO rebuilt_connector_sessions SELECT * FROM connector_sessions;
        INSERT INTO rebuilt_connector_read_reviews SELECT * FROM connector_read_reviews;
        DROP TABLE connector_read_reviews;DROP TABLE connector_sessions;
        ALTER TABLE rebuilt_connector_sessions RENAME TO connector_sessions;
        ALTER TABLE rebuilt_connector_read_reviews RENAME TO connector_read_reviews;")?;
    }
    c.execute_batch("CREATE TABLE IF NOT EXISTS connector_auth_schema_v1(id INTEGER PRIMARY KEY CHECK(id=1));INSERT OR IGNORE INTO connector_auth_schema_v1 VALUES(1);")?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS connector_authorizations(grant_id INTEGER PRIMARY KEY REFERENCES connector_sessions(id),provider TEXT NOT NULL CHECK(provider IN ('github','gmail','calendar')),scope TEXT NOT NULL);")?;
    let calendar_ready:bool=c.query_row("SELECT instr(sql,'calendar')>0 FROM sqlite_master WHERE type='table' AND name='connector_authorizations'",[],|r|r.get(0))?;
    if !calendar_ready {
        c.execute_batch("CREATE TABLE connector_authorizations_new(grant_id INTEGER PRIMARY KEY REFERENCES connector_sessions(id),provider TEXT NOT NULL CHECK(provider IN ('github','gmail','calendar')),scope TEXT NOT NULL);
        INSERT INTO connector_authorizations_new SELECT grant_id,provider,scope FROM connector_authorizations;
        DROP TABLE connector_authorizations;ALTER TABLE connector_authorizations_new RENAME TO connector_authorizations;")?;
    }
    let fenced:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('connector_read_reviews') WHERE name='pause_revision')",[],|r|r.get(0))?;
    if !fenced {
        c.execute_batch("ALTER TABLE connector_read_reviews ADD COLUMN pause_revision INTEGER;
        UPDATE connector_read_reviews SET status='cancelled' WHERE status IN ('proposed','approved');
        UPDATE connector_read_reviews SET status='unknown',claim=NULL WHERE status='running';")?;
    }
    // Logical references survive the legacy connector-table rebuild. No
    // token, credential hash, response body or secret is retained.
    c.execute_batch("CREATE TABLE IF NOT EXISTS connector_refresh_attempts(read_id INTEGER PRIMARY KEY,grant_id INTEGER NOT NULL,owner INTEGER NOT NULL,grant_revision INTEGER NOT NULL,started INTEGER NOT NULL,deadline INTEGER NOT NULL,status TEXT NOT NULL CHECK(status IN('pending','completed','unknown')),finished INTEGER); CREATE INDEX IF NOT EXISTS connector_refresh_grant ON connector_refresh_attempts(grant_id,status);")?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS connector_read_restrictions(grant_id INTEGER PRIMARY KEY,blocked INTEGER NOT NULL CHECK(blocked IN(0,1)));")?;
    Ok(())
}
fn get(c: &Connection, owner: i64, id: i64) -> rusqlite::Result<Grant> {
    c.query_row(
        "SELECT id,bot_id,revision,binding,status FROM connector_sessions WHERE id=? AND bot_id=? AND EXISTS(SELECT 1 FROM bots WHERE bots.id=connector_sessions.bot_id)",
        params![id, owner],
        |r| {
            Ok(Grant {
                id: r.get(0)?,
                owner: r.get(1)?,
                revision: r.get(2)?,
                binding: r.get(3)?,
                active: r.get::<_, String>(4)? == "active",
            })
        },
    )
}
pub fn register(tx: &Transaction<'_>, owner: i64, session: &Session) -> rusqlite::Result<Grant> {
    if !session.active() {
        return Err(invalid());
    }
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)",
        [owner],
        |r| r.get(0),
    )?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM connector_sessions WHERE bot_id=?",
        [owner],
        |r| r.get(0),
    )?;
    if !exists || count >= 100 {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO connector_sessions(bot_id,revision,binding,status) VALUES(?,1,?,'active')",
        params![owner, session.binding()],
    )?;
    get(tx, owner, tx.last_insert_rowid())
}
pub fn register_gmail(
    tx: &Transaction<'_>,
    owner: i64,
    session: &crate::gmail_oauth::Session,
) -> rusqlite::Result<Grant> {
    if session.scope() != crate::gmail_oauth::GoogleScope::GmailMetadata {
        return Err(invalid());
    }
    register_google(tx, owner, session, "gmail", crate::gmail_oauth::SCOPE)
}
pub fn register_calendar(
    tx: &Transaction<'_>,
    owner: i64,
    session: &crate::gmail_oauth::Session,
) -> rusqlite::Result<Grant> {
    if session.scope() != crate::gmail_oauth::GoogleScope::CalendarRead {
        return Err(invalid());
    }
    register_google(
        tx,
        owner,
        session,
        "calendar",
        crate::calendar_read_plan::SCOPE,
    )
}
fn register_google(
    tx: &Transaction<'_>,
    owner: i64,
    session: &crate::gmail_oauth::Session,
    provider: &str,
    scope: &str,
) -> rusqlite::Result<Grant> {
    if !session.authorized() {
        return Err(invalid());
    }
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)",
        [owner],
        |r| r.get(0),
    )?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM connector_sessions WHERE bot_id=?",
        [owner],
        |r| r.get(0),
    )?;
    if !exists || count >= 100 {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO connector_sessions(bot_id,revision,binding,status) VALUES(?,1,?,'active')",
        params![owner, session.binding()],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO connector_authorizations VALUES(?,?,?)",
        params![id, provider, scope],
    )?;
    get(tx, owner, id)
}
pub fn revoke(tx: &Transaction<'_>, owner: i64, grant: &Grant) -> rusqlite::Result<()> {
    if !grant.active || get(tx, owner, grant.id)? != *grant {
        return Err(invalid());
    }
    tx.execute(
        "UPDATE connector_sessions SET revision=revision+1,status='revoked' WHERE id=?",
        [grant.id],
    )?;
    tx.execute("UPDATE connector_read_reviews SET status='cancelled' WHERE grant_id=? AND status IN ('proposed','approved')",[grant.id])?;
    tx.execute("UPDATE connector_refresh_attempts SET status='unknown',finished=? WHERE grant_id=? AND owner=? AND status='pending'",params![crate::runs::unix_now(),grant.id,owner])?;
    Ok(())
}
/// Local-only exact grant revocation review, including the provider/scope
/// and current chat. No grant creation or provider request here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeReview {
    pub grant: Grant,
    pub chat: i64,
    pub provider: String,
    pub scope: String,
    pub until: u64,
}
pub fn preview_revoke(
    c: &Connection,
    owner: i64,
    chat: i64,
    g: &Grant,
    now: u64,
) -> rusqlite::Result<RevokeReview> {
    if !g.active||get(c,owner,g.id)?!=*g||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let (provider, scope): (String, String) = c.query_row(
        "SELECT provider,scope FROM connector_authorizations WHERE grant_id=?",
        [g.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if !matches!(
        (provider.as_str(), scope.as_str()),
        ("gmail", crate::gmail_oauth::SCOPE) | ("calendar", crate::calendar_read_plan::SCOPE)
    ) {
        return Err(invalid());
    }
    Ok(RevokeReview {
        grant: g.clone(),
        chat,
        provider,
        scope,
        until: now.checked_add(300).ok_or_else(invalid)?,
    })
}
pub fn revoke_reviewed(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    r: &RevokeReview,
    now: u64,
) -> rusqlite::Result<()> {
    if r.chat != chat
        || r.grant.owner != owner
        || now >= r.until
        || r.until > now.saturating_add(300)
        || preview_revoke(
            tx,
            owner,
            chat,
            &r.grant,
            r.until.checked_sub(300).ok_or_else(invalid)?,
        )? != *r
    {
        return Err(invalid());
    }
    revoke(tx, owner, &r.grant)
}
pub fn preview(c: &Connection, owner: i64, grant: &Grant) -> rusqlite::Result<Review> {
    if !grant.active || get(c, owner, grant.id)? != *grant {
        return Err(invalid());
    }
    canonical_profile(c, grant)
}
fn canonical_profile(c: &Connection, grant: &Grant) -> rusqlite::Result<Review> {
    let provider: Option<(String, String)> = c
        .query_row(
            "SELECT provider,scope FROM connector_authorizations WHERE grant_id=?",
            [grant.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((provider, scope)) = provider {
        if provider == "gmail" {
            if scope != crate::gmail_oauth::SCOPE {
                return Err(invalid());
            }
            return Ok(Review{grant:grant.clone(),capability:"gmail.metadata-profile.read".into(),method:"GET".into(),destination:"https://gmail.googleapis.com/gmail/v1/users/me/profile?fields=emailAddress".into(),disclosure:"Verify only your Gmail profile; discard address. Read-only gmail.metadata scope; no message access. Renew the same grant if expired. Tokens remain private outside the workspace.".into()});
        }
        if provider != "github" || !scope.is_empty() {
            return Err(invalid());
        }
    }
    crate::connector_capability_meta::validate_capability(&crate::connector_capability_meta::ConnectorCapability{stable_id:"github.public-profile.read",display_name:"Read public GitHub identity",access:crate::connector_capability_meta::CapabilityAccess::Read,scopes:&[],description:"GET public identity projection from the official API, without OAuth scopes."}).map_err(|_|invalid())?;
    Ok(Review {
        grant: grant.clone(),
        capability: "github.public-profile.read".into(),
        method: "GET".into(),
        destination: "https://api.github.com/user".into(),
        disclosure:
            "Public GitHub user ID and login; no private fields, files or repository access".into(),
    })
}
pub fn preview_gmail_inbox(c: &Connection, owner: i64, grant: &Grant) -> rusqlite::Result<Review> {
    if !grant.active || get(c, owner, grant.id)? != *grant {
        return Err(invalid());
    }
    canonical_inbox(c, grant)
}
fn canonical_inbox(c: &Connection, grant: &Grant) -> rusqlite::Result<Review> {
    let profile = canonical_profile(c, grant)?;
    if profile.capability != "gmail.metadata-profile.read" {
        return Err(invalid());
    }
    Ok(Review{grant:grant.clone(),capability:"gmail.inbox-metadata.read".into(),method:"GET".into(),destination:format!("{}?labelIds=INBOX&maxResults=5&includeSpamTrash=false; GET /messages/{{id}}?format=metadata (From, Subject, labels, received time)",crate::gmail_oauth::INBOX_LIST),disclosure:"Read the first five messages listed by Gmail in Inbox, headers/labels/received time only. Same metadata scope; renew the same grant if expired. No bodies, attachments, snippets, send or modification. Headers display locally until cleared; only count and digest retained in receipt.".into()})
}
pub fn preview_calendar(
    c: &Connection,
    owner: i64,
    grant: &Grant,
    from: &str,
    until: &str,
) -> rusqlite::Result<Review> {
    if !grant.active || get(c, owner, grant.id)? != *grant {
        return Err(invalid());
    }
    canonical_calendar(c, owner, grant, from, until)
}
fn canonical_calendar(
    c: &Connection,
    owner: i64,
    grant: &Grant,
    from: &str,
    until: &str,
) -> rusqlite::Result<Review> {
    let authorized:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM connector_authorizations WHERE grant_id=? AND provider='calendar' AND scope=?)",params![grant.id,crate::calendar_read_plan::SCOPE],|r|r.get(0))?;
    if !authorized {
        return Err(invalid());
    }
    let pause = crate::dispatch_pause::get(c)?;
    let plan = crate::calendar_read_plan::prepare(
        owner,
        from,
        until,
        pause.revision,
        crate::runs::unix_now(),
    )
    .map_err(|_| invalid())?;
    let mut url =
        reqwest::Url::parse(crate::calendar_read_plan::ENDPOINT).map_err(|_| invalid())?;
    url.query_pairs_mut().extend_pairs(plan.parameters());
    Ok(Review{grant:grant.clone(),capability:"calendar.events.read".into(),method:"GET".into(),destination:url.to_string(),disclosure:"Read one bounded primary Calendar page: at most 20 event titles/status/times, no attendees, locations or descriptions; temporary view and count/digest receipt only.".into()})
}
pub fn calendar_dates(r: &Review) -> rusqlite::Result<(String, String)> {
    let u = reqwest::Url::parse(&r.destination).map_err(|_| invalid())?;
    let pairs = u.query_pairs().collect::<Vec<_>>();
    let read = |key: &str| -> rusqlite::Result<String> {
        let mut v = pairs.iter().filter(|(k, _)| k == key);
        let raw = v
            .next()
            .ok_or_else(invalid)?
            .1
            .strip_suffix("T00:00:00Z")
            .ok_or_else(invalid)?;
        if v.next().is_some() {
            return Err(invalid());
        }
        Ok(raw.into())
    };
    Ok((read("timeMin")?, read("timeMax")?))
}
pub fn claim_calendar(
    tx: &Transaction<'_>,
    owner: i64,
    id: i64,
    r: &Review,
    session: &crate::gmail_oauth::Session,
) -> rusqlite::Result<String> {
    if r.capability != "calendar.events.read"
        || session.scope() != crate::gmail_oauth::GoogleScope::CalendarRead
    {
        return Err(invalid());
    }
    claim_binding(tx, owner, id, r, session.binding(), session.authorized())
}
fn current_review(c: &Connection, owner: i64, r: &Review) -> rusqlite::Result<Review> {
    if r.capability == "calendar.events.read" {
        let (from, until) = calendar_dates(r)?;
        preview_calendar(c, owner, &r.grant, &from, &until)
    } else if r.capability == "gmail.inbox-metadata.read" {
        preview_gmail_inbox(c, owner, &r.grant)
    } else {
        preview(c, owner, &r.grant)
    }
}
// Validate a historical row without treating a revoked or restricted grant
// as present connectivity or allowing it to create another proposal.
fn historical_review(
    c: &Connection,
    owner: i64,
    grant_id: i64,
    raw: &str,
) -> rusqlite::Result<Review> {
    if raw.len() > 8192 {
        return Err(invalid());
    }
    let r: Review = serde_json::from_str(raw).map_err(|_| invalid())?;
    let current = get(c, owner, grant_id)?;
    if r.grant.id != grant_id
        || r.grant.owner != owner
        || !r.grant.active
        || r.grant.revision <= 0
        || r.grant.revision > current.revision
        || r.grant.binding != current.binding
        || serde_json::to_string(&r).map_err(|_| invalid())? != raw
    {
        return Err(invalid());
    }
    let expected = match r.capability.as_str() {
        "calendar.events.read" => {
            let (a, b) = calendar_dates(&r)?;
            canonical_calendar(c, owner, &r.grant, &a, &b)?
        }
        "gmail.inbox-metadata.read" => canonical_inbox(c, &r.grant)?,
        "gmail.metadata-profile.read" | "github.public-profile.read" => {
            canonical_profile(c, &r.grant)?
        }
        _ => return Err(invalid()),
    };
    if expected != r {
        return Err(invalid());
    }
    Ok(r)
}
fn exact(tx: &Transaction<'_>, owner: i64, r: &Review) -> rusqlite::Result<String> {
    if current_review(tx, owner, r)? != *r {
        return Err(invalid());
    }
    serde_json::to_string(r).map_err(|_| invalid())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshState {
    None,
    Completed,
    Pending,
    Unknown,
}
/// Pending and unknown both deny all new reads using this grant. Expiry
/// changes presentation, not eligibility. Only a new grant can recover.
pub fn refresh_state(c: &Connection, g: &Grant) -> rusqlite::Result<RefreshState> {
    if get(c, g.owner, g.id)? != *g {
        return Err(invalid());
    }
    let blocked:Option<(String,i64)>=c.query_row("SELECT status,deadline FROM connector_refresh_attempts WHERE grant_id=? AND owner=? AND status!='completed' ORDER BY read_id DESC LIMIT 1",params![g.id,g.owner],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    if let Some((status, deadline)) = blocked {
        return Ok(
            if status == "pending" && deadline > crate::runs::unix_now() as i64 {
                RefreshState::Pending
            } else {
                RefreshState::Unknown
            },
        );
    }
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM connector_refresh_attempts WHERE grant_id=? AND owner=?)",
        params![g.id, g.owner],
        |r| r.get::<_, bool>(0),
    )? {
        Ok(RefreshState::Completed)
    } else {
        Ok(RefreshState::None)
    }
}
impl RefreshState {
    pub fn blocked(self) -> bool {
        matches!(self, Self::Pending | Self::Unknown)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No recorded renewal attempt.",
            Self::Completed => "Last reviewed renewal and read completed.",
            Self::Pending => "Renewal attempt unresolved; further reads blocked.",
            Self::Unknown => {
                "Renewal outcome unknown; grant quarantined. Revoke locally and obtain fresh consent separately; no retry."
            }
        }
    }
}
/// Local eligibility restriction only. The existing grant revision is the
/// fence across both directions; no OAuth scope or approval is added.
pub fn read_blocked(c: &Connection, g: &Grant) -> rusqlite::Result<bool> {
    if get(c, g.owner, g.id)? != *g {
        return Err(invalid());
    }
    let v: Option<i64> = c
        .query_row(
            "SELECT blocked FROM connector_read_restrictions WHERE grant_id=?",
            [g.id],
            |r| r.get(0),
        )
        .optional()?;
    match v {
        None | Some(0) => Ok(false),
        Some(1) => Ok(true),
        _ => Err(invalid()),
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    pub grant: Grant,
    pub provider: String,
    pub scope: String,
    pub blocked: bool,
    pub refresh: RefreshState,
    pub queued: i64,
    pub running: i64,
    pub completed: i64,
    pub unknown: i64,
    queue_digest: String,
}
pub fn inventory(c: &Connection, owner: i64, g: &Grant) -> rusqlite::Result<Inventory> {
    if g.owner != owner || get(c, owner, g.id)? != *g {
        return Err(invalid());
    }
    let (provider, scope): (String, String) = c
        .query_row(
            "SELECT provider,scope FROM connector_authorizations WHERE grant_id=?",
            [g.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_else(|| ("github".into(), String::new()));
    if !matches!(
        (provider.as_str(), scope.as_str()),
        ("github", "")
            | ("gmail", crate::gmail_oauth::SCOPE)
            | ("calendar", crate::calendar_read_plan::SCOPE)
    ) {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT id,bot_id,status,deadline,pause_revision FROM connector_read_reviews WHERE grant_id=? ORDER BY id LIMIT 1001")?;
    let rows = q
        .query_map([g.id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 1000
        || rows.iter().any(|(id, bot, status, _, _)| {
            *id <= 0
                || *bot != owner
                || !matches!(
                    status.as_str(),
                    "proposed" | "approved" | "running" | "completed" | "unknown" | "cancelled"
                )
        })
    {
        return Err(invalid());
    }
    let count = |states: &[&str]| {
        rows.iter()
            .filter(|r| states.contains(&r.2.as_str()))
            .count() as i64
    };
    let (queued, running, completed, unknown) = (
        count(&["proposed", "approved"]),
        count(&["running"]),
        count(&["completed"]),
        count(&["unknown"]),
    );
    let queue_digest = crate::library::digest(&serde_json::to_vec(&rows).map_err(|_| invalid())?);
    Ok(Inventory {
        grant: g.clone(),
        provider,
        scope,
        blocked: read_blocked(c, g)?,
        refresh: refresh_state(c, g)?,
        queued,
        running,
        completed,
        unknown,
        queue_digest,
    })
}
pub fn toggle_read_restriction(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: &Inventory,
) -> rusqlite::Result<(usize, usize)> {
    let g = &expected.grant;
    if !g.active||inventory(tx,owner,g)?!=*expected||!tx.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let next = g.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO connector_read_restrictions VALUES(?,?) ON CONFLICT(grant_id) DO UPDATE SET blocked=excluded.blocked",params![g.id,!expected.blocked])?;
    if tx.execute("UPDATE connector_sessions SET revision=? WHERE id=? AND bot_id=? AND revision=? AND status='active'",params![next,g.id,owner,g.revision])?!=1{return Err(invalid());}
    let queued=tx.execute("UPDATE connector_read_reviews SET status='cancelled' WHERE grant_id=? AND bot_id=? AND status IN('proposed','approved')",params![g.id,owner])?;
    let running=tx.execute("UPDATE connector_read_reviews SET status='unknown',claim=NULL,result=NULL WHERE grant_id=? AND bot_id=? AND status='running'",params![g.id,owner])?;
    tx.execute("UPDATE connector_refresh_attempts SET status='unknown',finished=? WHERE grant_id=? AND owner=? AND status='pending'",params![crate::runs::unix_now(),g.id,owner])?;
    Ok((queued, running))
}
fn require_clear(c: &Connection, g: &Grant) -> rusqlite::Result<()> {
    if read_blocked(c, g)? || refresh_state(c, g)?.blocked() {
        Err(invalid())
    } else {
        Ok(())
    }
}
/// Called in the same transaction as the exact consumed read claim, while
/// the caller holds the credential lock and has reloaded the reviewed bytes.
pub(crate) fn begin_refresh(
    tx: &Transaction<'_>,
    owner: i64,
    id: i64,
    r: &Review,
    claim: &str,
) -> rusqlite::Result<()> {
    require_clear(tx, &r.grant)?;
    if owner != r.grant.owner
        || !matches!(
            r.capability.as_str(),
            "gmail.metadata-profile.read" | "gmail.inbox-metadata.read" | "calendar.events.read"
        )
    {
        return Err(invalid());
    }
    let raw = exact(tx, owner, r)?;
    let now = crate::runs::unix_now();
    let deadline:u64=tx.query_row("SELECT deadline FROM connector_read_reviews WHERE id=? AND grant_id=? AND bot_id=? AND preview=? AND status='running' AND claim=? AND deadline>?",params![id,r.grant.id,owner,raw,claim,now],|row|row.get(0))?;
    tx.execute(
        "INSERT INTO connector_refresh_attempts VALUES(?,?,?,?,?,?,'pending',NULL)",
        params![id, r.grant.id, owner, r.grant.revision, now, deadline],
    )?;
    Ok(())
}
pub fn propose(tx: &Transaction<'_>, owner: i64, r: &Review) -> rusqlite::Result<i64> {
    require_clear(tx, &r.grant)?;
    let raw = exact(tx, owner, r)?;
    let pause = crate::dispatch_pause::get(tx)?;
    if pause.paused {
        return Err(invalid());
    }
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM connector_read_reviews WHERE bot_id=?",
        [owner],
        |r| r.get(0),
    )?;
    if count >= 1000 {
        return Err(invalid());
    }
    tx.execute("INSERT INTO connector_read_reviews(grant_id,bot_id,preview,status,deadline,pause_revision) VALUES(?,?,?,'proposed',?,?)",params![r.grant.id,owner,raw,crate::runs::unix_now()+300,pause.revision])?;
    Ok(tx.last_insert_rowid())
}
pub fn approve(tx: &Transaction<'_>, owner: i64, id: i64, r: &Review) -> rusqlite::Result<()> {
    require_clear(tx, &r.grant)?;
    let raw = exact(tx, owner, r)?;
    let pause = crate::dispatch_pause::get(tx)?;
    if pause.paused {
        return Err(invalid());
    }
    let changed=tx.execute("UPDATE connector_read_reviews SET status='approved' WHERE id=? AND bot_id=? AND grant_id=? AND preview=? AND status='proposed' AND claim IS NULL AND result IS NULL AND deadline>? AND pause_revision=?",params![id,owner,r.grant.id,raw,crate::runs::unix_now(),pause.revision])?;
    if changed != 1 {
        return Err(invalid());
    }
    Ok(())
}
fn claim_binding(
    tx: &Transaction<'_>,
    owner: i64,
    id: i64,
    r: &Review,
    binding: &str,
    available: bool,
) -> rusqlite::Result<String> {
    tx.execute("UPDATE connector_read_reviews SET status='unknown',claim=NULL WHERE bot_id=? AND status='running' AND deadline<=?",params![owner,crate::runs::unix_now()])?;
    require_clear(tx, &r.grant)?;
    let raw = exact(tx, owner, r)?;
    let pause = crate::dispatch_pause::get(tx)?;
    if !available || binding != r.grant.binding || pause.paused {
        return Err(invalid());
    }
    let claim = crate::native_session_auth::nonce().map_err(|_| invalid())?;
    let changed=tx.execute("UPDATE connector_read_reviews SET status='running',claim=?,deadline=? WHERE id=? AND bot_id=? AND grant_id=? AND preview=? AND status='approved' AND claim IS NULL AND result IS NULL AND deadline>? AND pause_revision=?",params![claim,crate::runs::unix_now()+30,id,owner,r.grant.id,raw,crate::runs::unix_now(),pause.revision])?;
    if changed != 1 {
        return Err(invalid());
    }
    Ok(claim)
}
fn claim(
    tx: &Transaction<'_>,
    owner: i64,
    id: i64,
    r: &Review,
    session: &Session,
) -> rusqlite::Result<String> {
    if r.capability != "github.public-profile.read" {
        return Err(invalid());
    }
    claim_binding(tx, owner, id, r, session.binding(), session.active())
}
pub fn claim_gmail(
    tx: &Transaction<'_>,
    owner: i64,
    id: i64,
    r: &Review,
    session: &crate::gmail_oauth::Session,
) -> rusqlite::Result<String> {
    if session.scope() != crate::gmail_oauth::GoogleScope::GmailMetadata
        || !matches!(
            r.capability.as_str(),
            "gmail.metadata-profile.read" | "gmail.inbox-metadata.read"
        )
    {
        return Err(invalid());
    }
    claim_binding(tx, owner, id, r, session.binding(), session.authorized())
}
fn valid_projection_receipt(raw: &str, max: u64) -> bool {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Receipt {
        count: u64,
        more: bool,
        sha256: String,
    }
    raw.len() <= 512
        && serde_json::from_str::<Receipt>(raw).is_ok_and(|r| {
            let _ = r.more;
            r.count <= max
                && r.sha256.len() == 64
                && r.sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}
fn valid_projection(capability: &str, raw: &str) -> bool {
    if raw.len() > 512 {
        return false;
    }
    match capability {
        "gmail.inbox-metadata.read" => valid_projection_receipt(raw, 5),
        "calendar.events.read" => valid_projection_receipt(raw, 20),
        "gmail.metadata-profile.read" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Profile {
                profile_verified: bool,
                messages_accessed: bool,
            }
            serde_json::from_str::<Profile>(raw)
                .is_ok_and(|p| p.profile_verified && !p.messages_accessed)
        }
        "github.public-profile.read" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Profile {
                id: u64,
                login: String,
                #[serde(default)]
                source: Option<String>,
            }
            serde_json::from_str::<Profile>(raw).is_ok_and(|p| {
                p.id > 0
                    && !p.login.is_empty()
                    && p.login.len() <= 64
                    && p.login
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && p.source
                        .as_deref()
                        .is_none_or(|s| s == "https://api.github.com/user")
            })
        }
        _ => false,
    }
}
pub(crate) fn finish(
    tx: &Transaction<'_>,
    owner: i64,
    id: i64,
    r: &Review,
    claim: &str,
    result: &Result<String, ()>,
) -> rusqlite::Result<()> {
    finish_with_refresh(tx, owner, id, r, claim, result, false)
}
pub(crate) fn finish_with_refresh(
    tx: &Transaction<'_>,
    owner: i64,
    id: i64,
    r: &Review,
    claim: &str,
    result: &Result<String, ()>,
    renewed: bool,
) -> rusqlite::Result<()> {
    let raw = serde_json::to_string(r).map_err(|_| invalid())?;
    let (deadline,revision):(u64,Option<i64>)=tx.query_row("SELECT deadline,pause_revision FROM connector_read_reviews WHERE id=? AND bot_id=? AND grant_id=? AND preview=? AND status='running' AND claim=?",params![id,owner,r.grant.id,raw,claim],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let pause = crate::dispatch_pause::get(tx)?;
    let still_active = deadline > crate::runs::unix_now()
        && revision == Some(pause.revision)
        && !pause.paused
        && current_review(tx, owner, r).is_ok_and(|current| current == *r)
        && read_blocked(tx, &r.grant).is_ok_and(|v| !v);
    let attempt:Option<(i64,i64,i64,String)>=tx.query_row("SELECT grant_id,owner,grant_revision,status FROM connector_refresh_attempts WHERE read_id=?",[id],|v|Ok((v.get(0)?,v.get(1)?,v.get(2)?,v.get(3)?))).optional()?;
    if attempt.as_ref().is_some_and(|(g, o, rev, status)| {
        (*g, *o, *rev) != (r.grant.id, owner, r.grant.revision)
            || !matches!(status.as_str(), "pending" | "unknown")
    }) || renewed && attempt.is_none()
    {
        return Err(invalid());
    }
    let still_active = still_active
        && (attempt.is_none() || renewed && attempt.as_ref().is_some_and(|a| a.3 == "pending"));
    let (status, result) = match result {
        Ok(value) if still_active && valid_projection(&r.capability, value) => {
            ("completed", Some(value.as_str()))
        }
        _ => ("unknown", None),
    };
    let n=tx.execute("UPDATE connector_read_reviews SET status=?,result=?,claim=NULL WHERE id=? AND bot_id=? AND status='running' AND claim=?",params![status,result,id,owner,claim])?;
    if n != 1 {
        return Err(invalid());
    }
    if attempt.as_ref().is_some_and(|a| a.3 == "pending") {
        if tx.execute("UPDATE connector_refresh_attempts SET status=?,finished=? WHERE read_id=? AND status='pending'",params![status,crate::runs::unix_now(),id])?!=1{return Err(invalid());}
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadResult {
    pub status: String,
    pub public_projection: Option<String>,
}
/// Historical local metadata only; no binding, account identifier, claim or
/// response content leaves this projection. Only the displayed page is checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    pub id: i64,
    pub revision: i64,
    pub capability: String,
    pub status: String,
    pub deadline: Option<u64>,
    pub outcome: &'static str,
    pub page: Option<(u64, bool)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub total: usize,
    pub rows: Vec<HistoryRow>,
}
impl crate::storage::Store {
    pub fn recover_connector_reads(&mut self, owner: i64) -> rusqlite::Result<usize> {
        let now = crate::runs::unix_now();
        let due:bool=self.connection().query_row("SELECT EXISTS(SELECT 1 FROM connector_read_reviews WHERE bot_id=?1 AND status='running' AND deadline<=?2) OR EXISTS(SELECT 1 FROM connector_refresh_attempts WHERE owner=?1 AND status='pending' AND deadline<=?2)",params![owner,now],|r|r.get(0))?;
        if !due {
            return Ok(0);
        }

        self.intelligence_write(|tx|{
            let now=crate::runs::unix_now();
            let changed=tx.execute("UPDATE connector_read_reviews SET status='unknown',claim=NULL WHERE bot_id=? AND status='running' AND deadline<=?",params![owner,now])?;
            tx.execute("UPDATE connector_refresh_attempts SET status='unknown',finished=? WHERE owner=? AND status='pending' AND deadline<=?",params![now,owner,now])?;
            Ok(changed)
        })
    }
    pub fn connector_grants(&self, owner: i64) -> rusqlite::Result<Vec<Grant>> {
        let mut q = self.connection().prepare(
            "SELECT id FROM connector_sessions WHERE bot_id=? ORDER BY id DESC LIMIT 100",
        )?;
        let ids = q
            .query_map([owner], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter()
            .map(|id| get(self.connection(), owner, id))
            .collect()
    }
    pub fn connector_read_result(&self, owner: i64, id: i64) -> rusqlite::Result<ReadResult> {
        let (grant,raw,status,claim,result):(i64,String,String,Option<String>,Option<String>)=self.connection().query_row("SELECT grant_id,preview,status,claim,result FROM connector_read_reviews WHERE id=? AND bot_id=?",params![id,owner],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
        let r = historical_review(self.connection(), owner, grant, &raw)?;
        let valid = match status.as_str() {
            "completed" => {
                claim.is_none()
                    && result
                        .as_ref()
                        .is_some_and(|v| valid_projection(&r.capability, v))
            }
            "running" => {
                claim.as_ref().is_some_and(|v| {
                    v.len() == 32
                        && v.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                }) && result.is_none()
            }
            "proposed" | "approved" | "cancelled" | "unknown" => {
                claim.is_none() && result.is_none()
            }
            _ => false,
        };
        if !valid {
            return Err(invalid());
        }
        Ok(ReadResult {
            status,
            public_projection: result,
        })
    }

    pub fn connector_read_history(
        &self,
        owner: i64,
        chat: i64,
        g: &Grant,
        now: u64,
    ) -> rusqlite::Result<History> {
        let c = self.connection();
        if now==0||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,owner],|r|r.get::<_,bool>(0))?{return Err(invalid());}
        let _ = inventory(c, owner, g)?;
        let total: usize = c.query_row(
            "SELECT count(*) FROM connector_read_reviews WHERE grant_id=?",
            [g.id],
            |r| r.get(0),
        )?;
        let mut q=c.prepare("SELECT id,preview,deadline FROM connector_read_reviews WHERE grant_id=? AND bot_id=? ORDER BY id DESC LIMIT 32")?;
        let selected = q
            .query_map(params![g.id, owner], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<u64>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if total > 1000 || selected.len() != total.min(32) {
            return Err(invalid());
        }
        let mut rows = Vec::new();
        for (id, raw, deadline) in selected {
            let review = historical_review(c, owner, g.id, &raw)?;
            let result = self.connector_read_result(owner, id)?;
            let mut page = None;
            let outcome = match result.status.as_str() {
                "completed" => {
                    if matches!(
                        review.capability.as_str(),
                        "calendar.events.read" | "gmail.inbox-metadata.read"
                    ) {
                        let v: serde_json::Value = serde_json::from_str(
                            result.public_projection.as_deref().ok_or_else(invalid)?,
                        )
                        .map_err(|_| invalid())?;
                        page = Some((
                            v["count"].as_u64().ok_or_else(invalid)?,
                            v["more"].as_bool().ok_or_else(invalid)?,
                        ));
                    }
                    "Stored completion projection validated; historical only"
                }
                "running" if deadline.is_some_and(|d| d > now) => {
                    "Recorded running; outcome unconfirmed"
                }
                "running" => "Expired or missing deadline; outcome unknown",
                "unknown" => "Outcome unknown; no replay inferred",
                "cancelled" => "Locally cancelled",
                "proposed" | "approved" => "Recorded decision; not current dispatch authority",
                _ => return Err(invalid()),
            };
            rows.push(HistoryRow {
                id,
                revision: review.grant.revision,
                capability: review.capability,
                status: result.status,
                deadline,
                outcome,
                page,
            });
        }
        Ok(History { total, rows })
    }

    pub fn register_connector(&mut self, owner: i64, session: &Session) -> rusqlite::Result<Grant> {
        self.intelligence_write(|tx| register(tx, owner, session))
    }
    pub fn revoke_connector(&mut self, owner: i64, grant: &Grant) -> rusqlite::Result<()> {
        self.intelligence_write(|tx| revoke(tx, owner, grant))
    }
    pub fn connector_preview(&self, owner: i64, grant: &Grant) -> rusqlite::Result<Review> {
        preview(self.connection(), owner, grant)
    }
    pub fn propose_connector_read(&mut self, owner: i64, r: &Review) -> rusqlite::Result<i64> {
        self.intelligence_write(|tx| propose(tx, owner, r))
    }
    pub fn approve_connector_read(
        &mut self,
        owner: i64,
        id: i64,
        r: &Review,
    ) -> rusqlite::Result<()> {
        self.intelligence_write(|tx| approve(tx, owner, id, r))
    }
    /// Foreground only. Caller retains its own independently consented OAuth Session.
    /// Persist the consumed claim before I/O. Unknown results are never reset/replayed.
    pub async fn execute_connector_read(
        &mut self,
        owner: i64,
        id: i64,
        r: &Review,
        session: &Session,
    ) -> rusqlite::Result<()> {
        let claim = self.intelligence_write(|tx| claim(tx, owner, id, r, session))?;
        let result = connector_oauth::read_public_profile(session).await;
        self.intelligence_write(|tx| finish(tx, owner, id, r, &claim, &result))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::State, storage::Store};
    #[test]
    fn exact_connector_inventory_and_historical_receipt_integrity() {
        let path = std::env::temp_dir().join(format!(
            "tara-connector-integrity-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let session = Session::synthetic();
        let g = store.register_connector(0, &session).unwrap();
        let other = store.register_connector(0, &Session::synthetic()).unwrap();
        let r = preview(store.connection(), 0, &g).unwrap();
        let id = store.propose_connector_read(0, &r).unwrap();
        let before = inventory(store.connection(), 0, &g).unwrap();
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET status='cancelled' WHERE id=?",
                [id],
            )
            .unwrap();
        let id = store.propose_connector_read(0, &r).unwrap();
        let after = inventory(store.connection(), 0, &g).unwrap();
        assert_eq!(after.queued, before.queued);
        assert_ne!(after, before);
        assert!(
            store
                .intelligence_write(|tx| toggle_read_restriction(tx, 0, chat, &before))
                .is_err()
        );
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET grant_id=? WHERE id=?",
                params![other.id, id],
            )
            .unwrap();
        assert!(store.approve_connector_read(0, id, &r).is_err());
        assert!(store.connector_read_result(0, id).is_err());
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET grant_id=? WHERE id=?",
                params![g.id, id],
            )
            .unwrap();
        store.approve_connector_read(0, id, &r).unwrap();
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET grant_id=? WHERE id=?",
                params![other.id, id],
            )
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, 0, id, &r, &session))
                .is_err()
        );
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET grant_id=? WHERE id=?",
                params![g.id, id],
            )
            .unwrap();
        let claim_token = store
            .intelligence_write(|tx| claim(tx, 0, id, &r, &session))
            .unwrap();
        store
            .intelligence_write(|tx| {
                finish(
                    tx,
                    0,
                    id,
                    &r,
                    &claim_token,
                    &Ok(r#"{"id":1,"login":"synthetic","email":"private"}"#.into()),
                )
            })
            .unwrap();
        assert_eq!(
            store.connector_read_result(0, id).unwrap().status,
            "unknown"
        );
        let id = store.propose_connector_read(0, &r).unwrap();
        store.approve_connector_read(0, id, &r).unwrap();
        let claim_token = store
            .intelligence_write(|tx| claim(tx, 0, id, &r, &session))
            .unwrap();
        let receipt = r#"{"id":1,"login":"synthetic","source":"https://api.github.com/user"}"#;
        store
            .intelligence_write(|tx| finish(tx, 0, id, &r, &claim_token, &Ok(receipt.into())))
            .unwrap();
        store.revoke_connector(0, &g).unwrap();
        assert_eq!(
            store
                .connector_read_result(0, id)
                .unwrap()
                .public_projection
                .as_deref(),
            Some(receipt)
        );
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET result=? WHERE id=?",
                params![r#"{"id":1,"id":2,"login":"synthetic"}"#, id],
            )
            .unwrap();
        assert!(store.connector_read_result(0, id).is_err());
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET result=? WHERE id=?",
                params![receipt, id],
            )
            .unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store.connector_read_result(0, id).unwrap().status,
            "completed"
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn connector_read_history_metadata_scope_and_historical_validation() {
        let path = std::env::temp_dir().join(format!(
            "tara-connector-history-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let session = Session::synthetic();
        let g = store.register_connector(0, &session).unwrap();
        let r = store.connector_preview(0, &g).unwrap();
        let id = store.propose_connector_read(0, &r).unwrap();
        store.approve_connector_read(0, id, &r).unwrap();
        let token = store
            .intelligence_write(|tx| claim(tx, 0, id, &r, &session))
            .unwrap();
        assert_eq!(
            store
                .connector_read_history(0, chat, &g, crate::runs::unix_now())
                .unwrap()
                .rows[0]
                .outcome,
            "Recorded running; outcome unconfirmed"
        );
        store
            .intelligence_write(|tx| {
                finish(
                    tx,
                    0,
                    id,
                    &r,
                    &token,
                    &Ok(r#"{"id":1,"login":"PRIVATE-SYNTHETIC"}"#.into()),
                )
            })
            .unwrap();
        let h = store
            .connector_read_history(0, chat, &g, crate::runs::unix_now())
            .unwrap();
        assert_eq!(h.total, 1);
        assert_eq!(h.rows[0].status, "completed");
        assert!(!format!("{h:?}").contains("PRIVATE-SYNTHETIC"));
        assert!(!format!("{h:?}").contains(&g.binding));
        assert!(
            store
                .connector_read_history(0, chat + 1, &g, crate::runs::unix_now())
                .is_err()
        );
        store.revoke_connector(0, &g).unwrap();
        assert!(
            store
                .connector_read_history(0, chat, &g, crate::runs::unix_now())
                .is_err()
        );
        let revoked = store.connector_grants(0).unwrap().remove(0);
        assert_eq!(
            store
                .connector_read_history(0, chat, &revoked, crate::runs::unix_now())
                .unwrap(),
            h
        );
        store
            .connection()
            .execute(
                "UPDATE connector_read_reviews SET result='{}' WHERE id=?",
                [id],
            )
            .unwrap();
        assert!(
            store
                .connector_read_history(0, chat, &revoked, crate::runs::unix_now())
                .is_err()
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn scopes_ownership_revision_pause_revocation_and_one_use_are_fenced() {
        let path = std::env::temp_dir().join(format!(
            "tara-connector-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let session = Session::synthetic();
        let other = Session::synthetic();
        let grant = store.register_connector(0, &session).unwrap();
        assert!(store.register_connector(0, &session).is_err());
        assert!(store.connector_preview(1, &grant).is_err());
        let review = store.connector_preview(0, &grant).unwrap();
        let id = store.propose_connector_read(0, &review).unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, 0, id, &review, &session))
                .is_err()
        );
        let mut changed = review.clone();
        changed.method = "POST".into();
        assert!(store.approve_connector_read(0, id, &changed).is_err());
        store.approve_connector_read(0, id, &review).unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, 0, id, &review, &other))
                .is_err()
        );
        let initial = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(initial, true).unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, 0, id, &review, &session))
                .is_err()
        );
        let current = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(current, false).unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, 0, id, &review, &session))
                .is_err()
        );
        let id = store.propose_connector_read(0, &review).unwrap();
        store.approve_connector_read(0, id, &review).unwrap();
        let token = store
            .intelligence_write(|tx| claim(tx, 0, id, &review, &session))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim(tx, 0, id, &review, &session))
                .is_err()
        );
        store.revoke_connector(0, &grant).unwrap();
        // A result racing revocation is unknown, never completed or automatically retried.
        store
            .intelligence_write(|tx| {
                finish(
                    tx,
                    0,
                    id,
                    &review,
                    &token,
                    &Ok("synthetic public projection".into()),
                )
            })
            .unwrap();
        assert_eq!(
            store
                .connection()
                .query_row(
                    "SELECT status FROM connector_read_reviews WHERE id=?",
                    [id],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            "unknown"
        );
        assert!(store.connector_preview(0, &grant).is_err());
        assert!(store.register_connector(0, &session).is_err());
        let second = store.register_connector(0, &other).unwrap();
        let second_review = store.connector_preview(0, &second).unwrap();
        let second_id = store.propose_connector_read(0, &second_review).unwrap();
        store
            .approve_connector_read(0, second_id, &second_review)
            .unwrap();
        let second_claim = store
            .intelligence_write(|tx| claim(tx, 0, second_id, &second_review, &other))
            .unwrap();
        store
            .intelligence_write(|tx| {
                finish(
                    tx,
                    0,
                    second_id,
                    &second_review,
                    &second_claim,
                    &Ok("{\"id\":1,\"login\":\"synthetic\"}".into()),
                )
            })
            .unwrap();
        assert_eq!(
            store.connector_read_result(0, second_id).unwrap().status,
            "completed"
        );
        assert!(store.connector_read_result(1, second_id).is_err());
        let third_id = store.propose_connector_read(0, &second_review).unwrap();
        store
            .approve_connector_read(0, third_id, &second_review)
            .unwrap();
        store
            .intelligence_write(|tx| claim(tx, 0, third_id, &second_review, &other))
            .unwrap();
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE connector_read_reviews SET deadline=0 WHERE id=?",
                    [third_id],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(store.recover_connector_reads(1).unwrap(), 0);
        assert_eq!(store.recover_connector_reads(0).unwrap(), 1);
        assert_eq!(
            store.connector_read_result(0, third_id).unwrap().status,
            "unknown"
        );
        assert!(
            store
                .intelligence_write(|tx| claim(tx, 0, third_id, &second_review, &other))
                .is_err()
        );
        drop(store);
        let store = Store::open(&path).unwrap();
        assert!(store.connector_preview(0, &grant).is_err());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod migration_tests {
    use crate::{app::State, storage::Store};
    #[test]
    fn existing_integrated_v11_workspace_gets_additive_tables_without_losing_data() {
        let path = std::env::temp_dir().join(format!(
            "tara-upgrade-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let proposal = store
            .intelligence_write(|tx| {
                crate::runs::insert_proposal(
                    tx,
                    0,
                    chat,
                    crate::runs::Operation::Reason,
                    "preserved upgrade proposal",
                    None,
                )
            })
            .unwrap();
        store
            .decide_run(0, &proposal, crate::runs::Decision::Approve)
            .unwrap();
        let before = store.runs().unwrap();
        store.connection().execute_batch("DROP TABLE connector_read_reviews;DROP TABLE connector_sessions;DROP TABLE ats_reviewed_manifests;DROP TABLE controlled_benchmark_reviews;DROP TABLE controlled_benchmark_pairs;DROP TABLE controlled_benchmarks;DROP TABLE backend_worker_events;DROP TABLE backend_worker_reconciliations;DROP TABLE backend_worker_leases;").unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.runs().unwrap(), before);
        let count:i64=store.connection().query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('backend_worker_leases','backend_worker_events','controlled_benchmarks','controlled_benchmark_pairs','controlled_benchmark_reviews','ats_reviewed_manifests','connector_sessions','connector_read_reviews','backend_worker_reconciliations')",[],|r|r.get(0)).unwrap();
        assert_eq!(count, 9);
        assert_eq!(
            store
                .connection()
                .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                    .get::<_, i64>(
                    0
                ))
                .unwrap(),
            0
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod snapshot_compatibility_tests {
    use super::*;
    #[test]
    fn inherited_grant_rows_survive_snapshot_bot_replacement_with_foreign_keys_on() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON;CREATE TABLE bots(id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0);CREATE TABLE connector_sessions(id INTEGER PRIMARY KEY,bot_id INTEGER NOT NULL REFERENCES bots(id),revision INTEGER NOT NULL,binding TEXT NOT NULL UNIQUE,status TEXT NOT NULL);CREATE TABLE connector_read_reviews(id INTEGER PRIMARY KEY,grant_id INTEGER NOT NULL REFERENCES connector_sessions(id),bot_id INTEGER NOT NULL,preview TEXT NOT NULL,status TEXT NOT NULL,claim TEXT,result TEXT,deadline INTEGER);INSERT INTO connector_sessions VALUES(1,0,1,'synthetic-binding','active');INSERT INTO connector_read_reviews VALUES(1,1,0,'synthetic-review','unknown',NULL,NULL,1);").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.execute("DELETE FROM bots", []).unwrap();
        tx.execute("INSERT INTO bots VALUES(0)", []).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM connector_sessions", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            c.query_row(
                "SELECT status FROM connector_read_reviews WHERE id=1",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "unknown"
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
            0
        );
        assert_eq!(
            c.pragma_query_value(None, "foreign_keys", |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}

#[cfg(test)]
mod gmail_tests {
    use super::*;
    #[test]
    fn reviewed_connector_revocation_exact_scope_and_read_cancellation() {
        let path = std::env::temp_dir().join(format!(
            "tara-revoke-review-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let gmail = crate::gmail_oauth::Session::synthetic();
        let cal = crate::gmail_oauth::Session::synthetic_calendar();
        let g = store
            .intelligence_write(|tx| register_gmail(tx, 0, &gmail))
            .unwrap();
        let c = store
            .intelligence_write(|tx| register_calendar(tx, 0, &cal))
            .unwrap();
        let review = store.connector_preview(0, &g).unwrap();
        let id = store.propose_connector_read(0, &review).unwrap();
        let calendar =
            preview_calendar(store.connection(), 0, &c, "2026-12-13", "2026-12-20").unwrap();
        let cid = store.propose_connector_read(0, &calendar).unwrap();
        let now = crate::runs::unix_now();
        let r = preview_revoke(store.connection(), 0, chat, &g, now).unwrap();
        assert!(
            store
                .intelligence_write(|tx| revoke_reviewed(tx, 0, chat, &r, r.until))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| revoke_reviewed(tx, 0, chat + 1, &r, now))
                .is_err()
        );
        let mut changed = r.clone();
        changed.scope = crate::calendar_read_plan::SCOPE.into();
        assert!(
            store
                .intelligence_write(|tx| revoke_reviewed(tx, 0, chat, &changed, now))
                .is_err()
        );
        store
            .intelligence_write(|tx| revoke_reviewed(tx, 0, chat, &r, now))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| revoke_reviewed(tx, 0, chat, &r, now))
                .is_err()
        );
        assert_eq!(
            store.connector_read_result(0, id).unwrap().status,
            "cancelled"
        );
        assert_eq!(
            store.connector_read_result(0, cid).unwrap().status,
            "proposed"
        );
        assert!(store.approve_connector_read(0, id, &review).is_err());
        drop(store);
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let store = state.store.unwrap();
        assert!(!get(store.connection(), 0, g.id).unwrap().active);
        assert!(get(store.connection(), 0, c.id).unwrap().active);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn grant_read_restriction_fences_queue_claim_refresh_and_reopen() {
        use crate::{app::State, gmail_oauth::Session, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-grant-policy-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let session = Session::synthetic();
        let calendar = Session::synthetic_calendar();
        let store = s.store.as_mut().unwrap();
        let g = store
            .intelligence_write(|tx| register_gmail(tx, bot, &session))
            .unwrap();
        let c = store
            .intelligence_write(|tx| register_calendar(tx, bot, &calendar))
            .unwrap();
        let old = inventory(store.connection(), bot, &g).unwrap();
        assert_eq!(old.provider, "gmail");
        assert!(!old.blocked);
        assert!(inventory(store.connection(), bot + 1, &g).is_err());
        let r = preview(store.connection(), bot, &g).unwrap();
        let id = store.propose_connector_read(bot, &r).unwrap();
        let queued = store.propose_connector_read(bot, &r).unwrap();
        store.approve_connector_read(bot, queued, &r).unwrap();
        let claim = store
            .intelligence_write(|tx| {
                approve(tx, bot, id, &r)?;
                claim_gmail(tx, bot, id, &r, &session)
            })
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| toggle_read_restriction(tx, bot, chat, &old))
                .is_err()
        );
        let snap = inventory(store.connection(), bot, &g).unwrap();
        assert_eq!((snap.queued, snap.running), (1, 1));
        assert!(
            store
                .intelligence_write(|tx| toggle_read_restriction(tx, bot, chat + 1, &snap))
                .is_err()
        );
        assert_eq!(
            store
                .intelligence_write(|tx| toggle_read_restriction(tx, bot, chat, &snap))
                .unwrap(),
            (1, 1)
        );
        let current = get(store.connection(), bot, g.id).unwrap();
        assert_eq!(current.revision, g.revision + 1);
        assert!(current.active);
        assert_eq!(current.binding, g.binding);
        assert_eq!(
            store.connector_read_result(bot, id).unwrap().status,
            "unknown"
        );
        assert_eq!(
            store.connector_read_result(bot, queued).unwrap().status,
            "cancelled"
        );
        assert!(
            store
                .intelligence_write(|tx| finish(
                    tx,
                    bot,
                    id,
                    &r,
                    &claim,
                    &Ok("synthetic late".into())
                ))
                .is_err()
        );
        let blocked = preview(store.connection(), bot, &current).unwrap();
        assert!(store.propose_connector_read(bot, &blocked).is_err());
        assert!(
            store
                .intelligence_write(|tx| approve(tx, bot, queued, &blocked))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| claim_gmail(tx, bot, queued, &blocked, &session))
                .is_err()
        );
        let cal_review =
            preview_calendar(store.connection(), bot, &c, "2027-01-01", "2027-01-03").unwrap();
        let cal_id = store.propose_connector_read(bot, &cal_review).unwrap();
        assert!(!read_blocked(store.connection(), &c).unwrap());
        assert_eq!(
            store.connector_read_result(bot, cal_id).unwrap().status,
            "proposed"
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let store = s.store.as_mut().unwrap();
        let current = get(store.connection(), bot, g.id).unwrap();
        let snap = inventory(store.connection(), bot, &current).unwrap();
        assert!(snap.blocked);
        assert_eq!(snap.unknown, 1);
        store
            .intelligence_write(|tx| toggle_read_restriction(tx, bot, chat, &snap))
            .unwrap();
        let current = get(store.connection(), bot, g.id).unwrap();
        let r = preview(store.connection(), bot, &current).unwrap();
        assert!(!read_blocked(store.connection(), &current).unwrap());
        assert!(store.approve_connector_read(bot, queued, &r).is_err());
        let id = store.propose_connector_read(bot, &r).unwrap();
        let claim = store
            .intelligence_write(|tx| {
                approve(tx, bot, id, &r)?;
                let claim = claim_gmail(tx, bot, id, &r, &session)?;
                begin_refresh(tx, bot, id, &r, &claim)?;
                Ok(claim)
            })
            .unwrap();
        let snap = inventory(store.connection(), bot, &current).unwrap();
        store
            .intelligence_write(|tx| toggle_read_restriction(tx, bot, chat, &snap))
            .unwrap();
        let current = get(store.connection(), bot, g.id).unwrap();
        let snap = inventory(store.connection(), bot, &current).unwrap();
        assert_eq!(snap.refresh, RefreshState::Unknown);
        store
            .intelligence_write(|tx| toggle_read_restriction(tx, bot, chat, &snap))
            .unwrap();
        let current = get(store.connection(), bot, g.id).unwrap();
        assert!(!read_blocked(store.connection(), &current).unwrap());
        assert_eq!(
            refresh_state(store.connection(), &current).unwrap(),
            RefreshState::Unknown
        );
        assert!(
            store
                .propose_connector_read(bot, &preview(store.connection(), bot, &current).unwrap())
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| finish_with_refresh(
                    tx,
                    bot,
                    id,
                    &r,
                    &claim,
                    &Ok("synthetic late".into()),
                    true
                ))
                .is_err()
        );
        let review = preview_revoke(
            store.connection(),
            bot,
            chat,
            &current,
            crate::runs::unix_now(),
        )
        .unwrap();
        store
            .intelligence_write(|tx| {
                revoke_reviewed(tx, bot, chat, &review, crate::runs::unix_now())
            })
            .unwrap();
        assert!(!get(store.connection(), bot, g.id).unwrap().active);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn refresh_quarantine_crash_reopen_and_exact_completion() {
        use crate::{app::State, gmail_oauth::Session, storage::Store};
        let path = std::env::temp_dir().join(format!(
            "tara-refresh-quarantine-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let gmail = Session::synthetic();
        let calendar = Session::synthetic_calendar();
        let g = store
            .intelligence_write(|tx| register_gmail(tx, 0, &gmail))
            .unwrap();
        let c = store
            .intelligence_write(|tx| register_calendar(tx, 0, &calendar))
            .unwrap();
        let r = preview(store.connection(), 0, &g).unwrap();
        let id = store.propose_connector_read(0, &r).unwrap();
        let second = store.propose_connector_read(0, &r).unwrap();
        store.approve_connector_read(0, second, &r).unwrap();
        assert!(
            store
                .intelligence_write(|tx| begin_refresh(tx, 0, id, &r, "not claimed"))
                .is_err()
        );
        let claim = store
            .intelligence_write(|tx| {
                approve(tx, 0, id, &r)?;
                let claim = claim_gmail(tx, 0, id, &r, &gmail)?;
                assert!(begin_refresh(tx, 0, id, &r, "wrong").is_err());
                begin_refresh(tx, 0, id, &r, &claim)?;
                Ok(claim)
            })
            .unwrap();
        assert_eq!(
            refresh_state(store.connection(), &g).unwrap(),
            RefreshState::Pending
        );
        assert_eq!(
            refresh_state(store.connection(), &c).unwrap(),
            RefreshState::None
        );
        assert!(store.propose_connector_read(0, &r).is_err());
        assert!(
            store
                .intelligence_write(|tx| claim_gmail(tx, 0, second, &r, &gmail))
                .is_err()
        );
        let profile = Ok("{\"profile_verified\":true,\"messages_accessed\":false}".into());
        assert!(
            store
                .intelligence_write(|tx| finish_with_refresh(
                    tx, 0, id, &r, "wrong", &profile, true
                ))
                .is_err()
        );
        store
            .intelligence_write(|tx| finish_with_refresh(tx, 0, id, &r, &claim, &profile, true))
            .unwrap();
        assert_eq!(
            refresh_state(store.connection(), &g).unwrap(),
            RefreshState::Completed
        );
        assert!(
            store
                .intelligence_write(|tx| finish_with_refresh(tx, 0, id, &r, &claim, &profile, true))
                .is_err()
        );
        let id = store.propose_connector_read(0, &r).unwrap();
        let lost = store
            .intelligence_write(|tx| {
                approve(tx, 0, id, &r)?;
                let claim = claim_gmail(tx, 0, id, &r, &gmail)?;
                begin_refresh(tx, 0, id, &r, &claim)?;
                Ok(claim)
            })
            .unwrap();
        // Simulate process loss after consuming authority, before outcome.
        drop(store);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        assert!(refresh_state(store.connection(), &g).unwrap().blocked());
        assert!(store.propose_connector_read(0, &r).is_err());
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE connector_read_reviews SET deadline=0 WHERE id=?",
                    [id],
                )?;
                tx.execute(
                    "UPDATE connector_refresh_attempts SET deadline=0 WHERE read_id=?",
                    [id],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(store.recover_connector_reads(0).unwrap(), 1);
        assert_eq!(
            refresh_state(store.connection(), &g).unwrap(),
            RefreshState::Unknown
        );
        assert!(
            store
                .intelligence_write(|tx| finish_with_refresh(tx, 0, id, &r, &lost, &profile, true))
                .is_err()
        );
        assert!(store.propose_connector_read(0, &r).is_err());
        assert_eq!(
            refresh_state(store.connection(), &c).unwrap(),
            RefreshState::None
        );
        let cr = preview_calendar(store.connection(), 0, &c, "2026-12-13", "2026-12-20").unwrap();
        let cid = store.propose_connector_read(0, &cr).unwrap();
        let claim = store
            .intelligence_write(|tx| {
                approve(tx, 0, cid, &cr)?;
                let claim = claim_calendar(tx, 0, cid, &cr, &calendar)?;
                begin_refresh(tx, 0, cid, &cr, &claim)?;
                Ok(claim)
            })
            .unwrap();
        // Read failure after a possible saved rotation remains quarantined.
        store
            .intelligence_write(|tx| finish_with_refresh(tx, 0, cid, &cr, &claim, &Err(()), false))
            .unwrap();
        assert_eq!(
            refresh_state(store.connection(), &c).unwrap(),
            RefreshState::Unknown
        );
        store.revoke_connector(0, &g).unwrap();
        let fresh = Session::synthetic();
        let new = store
            .intelligence_write(|tx| register_gmail(tx, 0, &fresh))
            .unwrap();
        assert_eq!(
            refresh_state(store.connection(), &new).unwrap(),
            RefreshState::None
        );
        let r = preview(store.connection(), 0, &new).unwrap();
        let id = store.propose_connector_read(0, &r).unwrap();
        let claim = store
            .intelligence_write(|tx| {
                approve(tx, 0, id, &r)?;
                let claim = claim_gmail(tx, 0, id, &r, &fresh)?;
                begin_refresh(tx, 0, id, &r, &claim)?;
                Ok(claim)
            })
            .unwrap();
        store.revoke_connector(0, &new).unwrap();
        store
            .intelligence_write(|tx| finish_with_refresh(tx, 0, id, &r, &claim, &profile, true))
            .unwrap();
        assert_eq!(
            store.connector_read_result(0, id).unwrap().status,
            "unknown"
        );
        assert_eq!(
            store
                .connection()
                .query_row(
                    "SELECT status FROM connector_refresh_attempts WHERE read_id=?",
                    [id],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            "unknown"
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn gmail_uses_owned_shared_grants_exact_read_review_and_revocation() {
        let path = std::env::temp_dir().join(format!(
            "tara-gmail-contract-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let s = crate::gmail_oauth::Session::synthetic();
        let grant = store
            .intelligence_write(|tx| register_gmail(tx, 0, &s))
            .unwrap();
        let review = store.connector_preview(0, &grant).unwrap();
        assert_eq!(review.capability, "gmail.metadata-profile.read");
        assert!(store.connector_preview(1, &grant).is_err());
        let id = store.propose_connector_read(0, &review).unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim_gmail(tx, 0, id, &review, &s))
                .is_err()
        );
        let mut changed = review.clone();
        changed.destination = "https://gmail.googleapis.com/gmail/v1/users/me/messages".into();
        assert!(store.approve_connector_read(0, id, &changed).is_err());
        store.approve_connector_read(0, id, &review).unwrap();
        let claim = store
            .intelligence_write(|tx| claim_gmail(tx, 0, id, &review, &s))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| claim_gmail(tx, 0, id, &review, &s))
                .is_err()
        );
        store.revoke_connector(0, &grant).unwrap();
        store
            .intelligence_write(|tx| {
                finish(
                    tx,
                    0,
                    id,
                    &review,
                    &claim,
                    &Ok("synthetic profile proof only".into()),
                )
            })
            .unwrap();
        assert_eq!(
            store.connector_read_result(0, id).unwrap().status,
            "unknown"
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod inbox_review_tests {
    use super::*;
    #[test]
    fn inbox_requires_separate_exact_review_and_records_only_projection_digest() {
        let path = std::env::temp_dir().join(format!(
            "tara-inbox-review-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let session = crate::gmail_oauth::Session::synthetic();
        let grant = store
            .intelligence_write(|tx| register_gmail(tx, 0, &session))
            .unwrap();
        let profile = store.connector_preview(0, &grant).unwrap();
        let inbox = preview_gmail_inbox(store.connection(), 0, &grant).unwrap();
        let id = store.propose_connector_read(0, &inbox).unwrap();
        assert!(
            store
                .intelligence_write(|tx| approve(tx, 0, id, &profile))
                .is_err()
        );
        assert!(preview_gmail_inbox(store.connection(), 1, &grant).is_err());
        let claim = store
            .intelligence_write(|tx| {
                approve(tx, 0, id, &inbox)?;
                claim_gmail(tx, 0, id, &inbox, &session)
            })
            .unwrap();
        let wrong = Ok("{\"subject\":\"private\"}".into());
        store
            .intelligence_write(|tx| finish(tx, 0, id, &inbox, &claim, &wrong))
            .unwrap();
        assert_eq!(
            store.connector_read_result(0, id).unwrap().status,
            "unknown"
        );
        assert!(
            store
                .intelligence_write(|tx| claim_gmail(tx, 0, id, &inbox, &session))
                .is_err()
        );
        let id = store.propose_connector_read(0, &inbox).unwrap();
        let claim = store
            .intelligence_write(|tx| {
                approve(tx, 0, id, &inbox)?;
                claim_gmail(tx, 0, id, &inbox, &session)
            })
            .unwrap();
        let receipt =
            serde_json::json!({"count":1,"more":false,"sha256":"a".repeat(64)}).to_string();
        store
            .intelligence_write(|tx| finish(tx, 0, id, &inbox, &claim, &Ok(receipt.clone())))
            .unwrap();
        assert_eq!(
            store
                .connector_read_result(0, id)
                .unwrap()
                .public_projection
                .as_deref(),
            Some(receipt.as_str())
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod read_fence_tests {
    use super::*;
    #[test]
    fn expired_review_pause_cycle_and_mismatched_receipt_are_rejected() {
        let path = std::env::temp_dir().join(format!(
            "tara-read-fence-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state =
            crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let mut store = state.store.unwrap();
        let session = crate::gmail_oauth::Session::synthetic();
        let grant = store
            .intelligence_write(|tx| register_gmail(tx, 0, &session))
            .unwrap();
        let review = preview_gmail_inbox(store.connection(), 0, &grant).unwrap();
        let id = store.propose_connector_read(0, &review).unwrap();
        store
            .intelligence_write(|tx| {
                tx.execute(
                    "UPDATE connector_read_reviews SET deadline=0 WHERE id=?",
                    [id],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(store.approve_connector_read(0, id, &review).is_err());
        let id = store.propose_connector_read(0, &review).unwrap();
        let token = store
            .intelligence_write(|tx| {
                approve(tx, 0, id, &review)?;
                claim_gmail(tx, 0, id, &review, &session)
            })
            .unwrap();
        let other = preview(store.connection(), 0, &grant).unwrap();
        assert!(
            store
                .intelligence_write(|tx| finish(
                    tx,
                    0,
                    id,
                    &other,
                    &token,
                    &Ok("wrong projection".into())
                ))
                .is_err()
        );
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, true).unwrap();
        let p = store.dispatch_pause().unwrap();
        store.set_dispatch_pause(p, false).unwrap();
        let valid = serde_json::json!({"count":0,"more":false,"sha256":"a".repeat(64)}).to_string();
        store
            .intelligence_write(|tx| finish(tx, 0, id, &review, &token, &Ok(valid)))
            .unwrap();
        assert_eq!(
            store.connector_read_result(0, id).unwrap().status,
            "unknown"
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
}
