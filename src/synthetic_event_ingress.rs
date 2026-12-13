//! In-process fixture-only ingress. No listener, connector grant, or real webhook key.
use crate::{
    app::State,
    runs::{self, Operation, Run, Status},
};
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    GithubPushFixture,
    SlackMessageFixture,
}
impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::GithubPushFixture => "github_push_fixture",
            Self::SlackMessageFixture => "slack_message_fixture",
        }
    }
    fn parse(s: &str) -> rusqlite::Result<Self> {
        match s {
            "github_push_fixture" => Ok(Self::GithubPushFixture),
            "slack_message_fixture" => Ok(Self::SlackMessageFixture),
            _ => Err(invalid()),
        }
    }
    fn checklist(self) -> &'static str {
        match self {
            Self::GithubPushFixture => {
                "Review synthetic repository update; Record any follow-up needed"
            }
            Self::SlackMessageFixture => {
                "Review synthetic message event; Identify any follow-up needed"
            }
        }
    }
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS synthetic_event_sources(id INTEGER PRIMARY KEY AUTOINCREMENT,bot INTEGER NOT NULL,chat INTEGER NOT NULL,kind TEXT NOT NULL,key_digest TEXT NOT NULL CHECK(length(key_digest)=64),pause_revision INTEGER NOT NULL,created INTEGER NOT NULL,expires INTEGER NOT NULL,active INTEGER NOT NULL CHECK(active IN(0,1)),review_until INTEGER NOT NULL,UNIQUE(bot,chat,kind,review_until));
    CREATE TABLE IF NOT EXISTS synthetic_event_receipts(id INTEGER PRIMARY KEY AUTOINCREMENT,source INTEGER NOT NULL REFERENCES synthetic_event_sources(id),delivery TEXT NOT NULL,issued INTEGER NOT NULL,received INTEGER NOT NULL,digest TEXT NOT NULL CHECK(length(digest)=64),run_id INTEGER UNIQUE REFERENCES agent_runs(id),UNIQUE(source,delivery)); CREATE TABLE IF NOT EXISTS synthetic_event_routes(run_id INTEGER PRIMARY KEY REFERENCES agent_runs(id),receipt_id INTEGER NOT NULL UNIQUE REFERENCES synthetic_event_receipts(id),digest TEXT NOT NULL CHECK(length(digest)=64));")
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub id: i64,
    pub bot: i64,
    pub chat: i64,
    pub kind: Kind,
    key_digest: String,
    pause: i64,
    created: u64,
    pub expires: u64,
    pub active: bool,
}
fn source_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Source> {
    Ok(Source {
        id: r.get(0)?,
        bot: r.get(1)?,
        chat: r.get(2)?,
        kind: Kind::parse(&r.get::<_, String>(3)?)?,
        key_digest: r.get(4)?,
        pause: r.get(5)?,
        created: r.get(6)?,
        expires: r.get(7)?,
        active: r.get(8)?,
    })
}
const SOURCE_COLS: &str = "id,bot,chat,kind,key_digest,pause_revision,created,expires,active";
fn source(c: &Connection, id: i64) -> rusqlite::Result<Source> {
    c.query_row(
        &format!("SELECT {SOURCE_COLS} FROM synthetic_event_sources WHERE id=?"),
        [id],
        source_row,
    )
}
fn live_chat(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
fn eligible(c: &Connection, s: &Source, now: u64) -> rusqlite::Result<bool> {
    let p = crate::dispatch_pause::get(c)?;
    Ok(s.active
        && !p.paused
        && p.revision == s.pause
        && s.created <= now
        && now < s.expires
        && s.created.checked_add(600) == Some(s.expires)
        && live_chat(c, s.bot, s.chat)?)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReview {
    bot: i64,
    chat: i64,
    kind: Kind,
    pause: i64,
    until: u64,
}
fn preview_source(
    c: &Connection,
    bot: i64,
    chat: i64,
    kind: Kind,
    now: u64,
) -> rusqlite::Result<SourceReview> {
    let p = crate::dispatch_pause::get(c)?;
    if p.paused || !live_chat(c, bot, chat)? {
        return Err(invalid());
    }
    let n: i64 = c.query_row(
        "SELECT count(*) FROM synthetic_event_sources WHERE bot=?",
        [bot],
        |r| r.get(0),
    )?;
    if n >= 16 {
        return Err(invalid());
    }
    Ok(SourceReview {
        bot,
        chat,
        kind,
        pause: p.revision,
        until: now.checked_add(300).ok_or_else(invalid)?,
    })
}
struct FixtureSession {
    source: Source,
    key: [u8; 32],
}
fn open_fixture(
    tx: &Transaction<'_>,
    r: &SourceReview,
    now: u64,
) -> rusqlite::Result<FixtureSession> {
    let started = r.until.checked_sub(300).ok_or_else(invalid)?;
    if now < started || now >= r.until || preview_source(tx, r.bot, r.chat, r.kind, started)? != *r
    {
        return Err(invalid());
    }
    let mut key = [0; 32];
    SystemRandom::new().fill(&mut key).map_err(|_| invalid())?;
    tx.execute("INSERT INTO synthetic_event_sources(bot,chat,kind,key_digest,pause_revision,created,expires,active,review_until) VALUES(?,?,?,?,?,?,?,1,?)",params![r.bot,r.chat,r.kind.key(),crate::library::digest(&key),r.pause,now,now.checked_add(600).ok_or_else(invalid)?,r.until])?;
    Ok(FixtureSession {
        source: source(tx, tx.last_insert_rowid())?,
        key,
    })
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    source: i64,
    kind: Kind,
    delivery: String,
    issued: u64,
}
fn hex_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn signed(session: &FixtureSession, now: u64) -> rusqlite::Result<(Vec<u8>, Vec<u8>)> {
    let raw = serde_json::to_vec(&Envelope {
        version: 1,
        source: session.source.id,
        kind: session.source.kind,
        delivery: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: now,
    })
    .map_err(|_| invalid())?;
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &session.key), &raw);
    Ok((raw, tag.as_ref().to_vec()))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: i64,
    pub source: Source,
    pub delivery: String,
    pub issued: u64,
    pub received: u64,
    digest: String,
    pub run: Option<i64>,
}
fn raw_receipts(c: &Connection, s: &Source) -> rusqlite::Result<Vec<Receipt>> {
    let mut q=c.prepare("SELECT id,delivery,issued,received,digest,run_id FROM synthetic_event_receipts WHERE source=? ORDER BY id DESC LIMIT 11")?;
    let rows = q
        .query_map([s.id], |r| {
            Ok(Receipt {
                id: r.get(0)?,
                source: s.clone(),
                delivery: r.get(1)?,
                issued: r.get(2)?,
                received: r.get(3)?,
                digest: r.get(4)?,
                run: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 10 {
        return Err(invalid());
    }
    Ok(rows)
}
fn envelope_bytes(s: &Source, delivery: &str, issued: u64) -> rusqlite::Result<Vec<u8>> {
    serde_json::to_vec(&Envelope {
        version: 1,
        source: s.id,
        kind: s.kind,
        delivery: delivery.into(),
        issued,
    })
    .map_err(|_| invalid())
}
fn route_digest(r: &Receipt, run: i64) -> rusqlite::Result<String> {
    let s = &r.source;
    Ok(crate::library::digest(
        &serde_json::to_vec(&(
            s.id,
            s.bot,
            s.chat,
            s.kind,
            s.pause,
            s.created,
            s.expires,
            &s.key_digest,
            r.id,
            &r.delivery,
            r.issued,
            r.received,
            &r.digest,
            run,
            s.kind.checklist(),
        ))
        .map_err(|_| invalid())?,
    ))
}
fn receipts(c: &Connection, s: &Source) -> rusqlite::Result<Vec<Receipt>> {
    if s.id <= 0
        || s.bot < 0
        || s.chat < 0
        || s.pause <= 0
        || s.created == 0
        || s.created.checked_add(600) != Some(s.expires)
        || s.key_digest.len() != 64
        || !s
            .key_digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid());
    }
    let rows = raw_receipts(c, s)?;
    for (i, r) in rows.iter().enumerate() {
        if r.id <= 0
            || !hex_id(&r.delivery)
            || r.issued < s.created
            || r.received >= s.expires
            || r.received.checked_sub(r.issued).is_none_or(|n| n > 60)
            || crate::library::digest(&envelope_bytes(s, &r.delivery, r.issued)?) != r.digest
            || rows
                .get(i + 1)
                .is_some_and(|p| p.received.checked_add(2).is_none_or(|n| n > r.received))
        {
            return Err(invalid());
        }
        let binding: Option<(i64, String)> = c
            .query_row(
                "SELECT run_id,digest FROM synthetic_event_routes WHERE receipt_id=?",
                [r.id],
                |v| Ok((v.get(0)?, v.get(1)?)),
            )
            .optional()?;
        if let Some((run, digest)) = binding {
            if r.run != Some(run) || route_digest(r, run)? != digest {
                return Err(invalid());
            }
        }
    }
    Ok(rows)
}
fn list_sources(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<Vec<Source>> {
    let mut q=c.prepare(&format!("SELECT {SOURCE_COLS} FROM synthetic_event_sources WHERE bot=? AND chat=? ORDER BY id DESC LIMIT 17"))?;
    let sources = q
        .query_map(params![bot, chat], source_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if sources.len() > 16 {
        return Err(invalid());
    }
    Ok(sources)
}
fn inventory(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<(Vec<Source>, Vec<Receipt>)> {
    let sources = list_sources(c, bot, chat)?;
    let mut rows = Vec::new();
    for s in &sources {
        rows.extend(receipts(c, s)?);
    }
    Ok((sources, rows))
}
/// Exact bytes authenticated before parsing. Synthetic key only, never persisted.
fn ingest(
    tx: &Transaction<'_>,
    session: &FixtureSession,
    raw: &[u8],
    tag: &[u8],
    now: u64,
) -> rusqlite::Result<Receipt> {
    if raw.is_empty() || raw.len() > 512 || tag.len() != 32 {
        return Err(invalid());
    }
    let s = source(tx, session.source.id)?;
    if s != session.source
        || s.key_digest != crate::library::digest(&session.key)
        || !eligible(tx, &s, now)?
    {
        return Err(invalid());
    }
    hmac::verify(&hmac::Key::new(hmac::HMAC_SHA256, &session.key), raw, tag)
        .map_err(|_| invalid())?;
    let e: Envelope = serde_json::from_slice(raw).map_err(|_| invalid())?;
    if raw != envelope_bytes(&s, &e.delivery, e.issued)?.as_slice()
        || e.version != 1
        || e.source != s.id
        || e.kind != s.kind
        || !hex_id(&e.delivery)
        || e.issued < s.created
        || e.issued > now
        || now - e.issued > 60
    {
        return Err(invalid());
    }
    let rows = receipts(tx, &s)?;
    if rows.len() >= 10
        || rows
            .iter()
            .any(|r| r.delivery == e.delivery || now < r.received.saturating_add(2))
    {
        return Err(invalid());
    }
    tx.execute("INSERT INTO synthetic_event_receipts(source,delivery,issued,received,digest) VALUES(?,?,?,?,?)",params![s.id,e.delivery,e.issued,now,crate::library::digest(raw)])?;
    receipts(tx, &s)?
        .into_iter()
        .find(|r| r.id == tx.last_insert_rowid())
        .ok_or_else(invalid)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteReview {
    pub receipt: Receipt,
    until: u64,
}
fn preview_route(
    c: &Connection,
    bot: i64,
    chat: i64,
    r: &Receipt,
    now: u64,
) -> rusqlite::Result<RouteReview> {
    let s = source(c, r.source.id)?;
    if s != r.source
        || s.bot != bot
        || s.chat != chat
        || r.run.is_some()
        || !eligible(c, &s, now)?
        || !receipts(c, &s)?.contains(r)
    {
        return Err(invalid());
    }
    Ok(RouteReview {
        receipt: r.clone(),
        until: now.checked_add(300).ok_or_else(invalid)?.min(s.expires),
    })
}
fn route(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &RouteReview,
    now: u64,
) -> rusqlite::Result<Run> {
    if now >= r.until || r.until > now.saturating_add(300) {
        return Err(invalid());
    }
    preview_route(tx, bot, chat, &r.receipt, now)?;
    let run = runs::insert_proposal(
        tx,
        bot,
        chat,
        Operation::DraftChecklist,
        r.receipt.source.kind.checklist(),
        None,
    )?;
    if tx.execute(
        "UPDATE synthetic_event_receipts SET run_id=? WHERE id=? AND source=? AND run_id IS NULL",
        params![run.id, r.receipt.id, r.receipt.source.id],
    )? != 1
    {
        return Err(invalid());
    }
    tx.execute(
        "INSERT INTO synthetic_event_routes VALUES(?,?,?)",
        params![run.id, r.receipt.id, route_digest(&r.receipt, run.id)?],
    )?;
    Ok(run)
}
pub fn can_dispatch(tx: &Transaction<'_>, run: &Run, now: u64) -> rusqlite::Result<bool> {
    let linked: Option<(i64, i64)> = tx
        .query_row(
            "SELECT id,source FROM synthetic_event_receipts WHERE run_id=?",
            [run.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let bound: Option<i64> = tx
        .query_row(
            "SELECT receipt_id FROM synthetic_event_routes WHERE run_id=?",
            [run.id],
            |r| r.get(0),
        )
        .optional()?;
    if linked.is_none() && bound.is_none() {
        return Ok(true);
    }
    let Some((receipt, id)) = linked else {
        return Ok(false);
    };
    if bound != Some(receipt) {
        return Ok(false);
    }
    let s = source(tx, id)?;
    let valid = match receipts(tx, &s) {
        Ok(rows) => rows
            .iter()
            .any(|r| r.id == receipt && r.run == Some(run.id)),
        Err(rusqlite::Error::InvalidQuery | rusqlite::Error::QueryReturnedNoRows) => false,
        Err(e) => return Err(e),
    };
    Ok(valid
        && s.bot == run.bot
        && s.chat == run.chat
        && run.operation == Operation::DraftChecklist
        && run.payload == s.kind.checklist()
        && eligible(tx, &s, now)?)
}

fn stop(tx: &Transaction<'_>, bot: i64, chat: i64, s: &Source) -> rusqlite::Result<()> {
    if s.bot != bot || s.chat != chat || !s.active || source(tx, s.id)? != *s {
        return Err(invalid());
    }
    tx.execute(
        "UPDATE synthetic_event_sources SET active=0 WHERE id=? AND active=1",
        [s.id],
    )?;
    let mut q=tx.prepare("SELECT run_id FROM synthetic_event_receipts WHERE source=? AND run_id IS NOT NULL UNION SELECT b.run_id FROM synthetic_event_routes b JOIN synthetic_event_receipts r ON r.id=b.receipt_id WHERE r.source=?")?;
    let ids = q
        .query_map(params![s.id, s.id], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        let run = runs::find(tx, id)?.ok_or_else(invalid)?;
        if run.bot != bot
            || run.chat != chat
            || run.operation != Operation::DraftChecklist
            || run.payload != s.kind.checklist()
        {
            return Err(invalid());
        }
        let next = match run.status {
            Status::AwaitingApproval => Some(Status::Cancelled),
            Status::Approved => Some(Status::Revoked),
            _ => None,
        };
        if let Some(next) = next {
            tx.execute("UPDATE agent_runs SET status=?,error='Synthetic source stopped.' WHERE id=? AND status=?",params![next.key(),id,run.status.key()])?;
            runs::event(tx, id, next.key())?;
        }
    }
    Ok(())
}
#[derive(Default)]
pub struct Panel {
    session: Option<FixtureSession>,
    sources: Vec<Source>,
    receipts: Vec<Receipt>,
    review: Option<SourceReview>,
    route: Option<RouteReview>,
    notice: String,
}
impl State {
    pub fn refresh_fixture_events(&mut self) {
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let p = &mut self.fixture_events;
        if p.session
            .as_ref()
            .is_some_and(|s| s.source.bot != bot || s.source.chat != chat)
        {
            p.session = None;
        }
        if p.review
            .as_ref()
            .is_some_and(|s| s.bot != bot || s.chat != chat)
        {
            p.review = None;
        }
        if p.route
            .as_ref()
            .is_some_and(|r| r.receipt.source.bot != bot || r.receipt.source.chat != chat)
        {
            p.route = None;
        }
        match self
            .store
            .as_ref()
            .map(|s| inventory(s.connection(), bot, chat))
        {
            Some(Ok((sources, receipts))) => {
                p.sources = sources;
                p.receipts = receipts;
            }
            Some(Err(_)) => {
                p.receipts.clear();
                p.route = None;
                p.sources = self
                    .store
                    .as_ref()
                    .and_then(|s| list_sources(s.connection(), bot, chat).ok())
                    .unwrap_or_default();
                p.notice="Synthetic event receipt evidence unavailable; no routing. Local stop remains separate.".into();
            }
            None => {
                p.sources.clear();
                p.receipts.clear();
            }
        }
    }
    fn event_fixture_ready(&mut self) -> bool {
        if !self.live_allowed() || self.current().archived {
            return false;
        }
        self.checkpoint();
        self.backend_snapshot_ready()
    }
    pub fn review_fixture_source(&mut self, kind: Kind) {
        if !self.event_fixture_ready() {
            return;
        }
        self.fixture_events.review = preview_source(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            kind,
            runs::unix_now(),
        )
        .ok();
    }
    pub fn open_fixture_source(&mut self) {
        let Some(r) = self.fixture_events.review.take() else {
            return;
        };
        if !self.event_fixture_ready()
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
        {
            return;
        }
        match self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| open_fixture(tx, &r, runs::unix_now()))
        {
            Ok(session) => {
                self.fixture_events.session = Some(session);
                self.fixture_events.notice =
                    "Local synthetic source opened. No connector or listener.".into();
            }
            Err(_) => self.fixture_events.notice = "Source review expired or unavailable.".into(),
        }
        self.refresh_fixture_events();
    }
    pub fn generate_fixture_event(&mut self) {
        if !self.event_fixture_ready() {
            return;
        }
        let Some(session) = self.fixture_events.session.as_ref() else {
            return;
        };
        if session.source.bot != self.active_bot_id() || session.source.chat != self.current().id {
            return;
        }
        let now = runs::unix_now();
        let result = signed(session, now).and_then(|(raw, tag)| {
            self.store
                .as_mut()
                .unwrap()
                .intelligence_write(|tx| ingest(tx, session, &raw, &tag, now))
        });
        self.fixture_events.notice = if result.is_ok() {
            "Authenticated synthetic event recorded; no proposal yet."
        } else {
            "Synthetic event rejected: source, rate or expiry fence."
        }
        .into();
        self.refresh_fixture_events();
    }
    pub fn review_fixture_route(&mut self, r: &Receipt) {
        if !self.event_fixture_ready() {
            return;
        }
        self.fixture_events.route = preview_route(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            r,
            runs::unix_now(),
        )
        .ok();
    }
    pub fn confirm_fixture_route(&mut self) {
        let Some(r) = self.fixture_events.route.take() else {
            return;
        };
        if !self.event_fixture_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| route(tx, bot, chat, &r, runs::unix_now()))
            .is_ok();
        self.fixture_events.notice = if ok {
            "One checklist proposed; separate approval required."
        } else {
            "Event review expired or changed."
        }
        .into();
        self.refresh_runs();
    }
    pub fn stop_fixture_source(&mut self, s: &Source) {
        if !self.event_fixture_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| stop(tx, bot, chat, s))
            .is_ok();
        if ok
            && self
                .fixture_events
                .session
                .as_ref()
                .is_some_and(|v| v.source.id == s.id)
        {
            self.fixture_events.session = None;
        }
        self.fixture_events.notice = if ok {
            "Source stopped; queued replies cancelled/revoked."
        } else {
            "Source changed; review again."
        }
        .into();
        self.refresh_runs();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant};
    let p = &s.fixture_events;
    let mut out=col().gap(6.).child(text("Synthetic event test").font(k.ty.ui_medium)).child(text("In-process fixture only. No network listener, live webhook, credential or connector grant.").font(k.ty.small).wrap_anywhere());
    for kind in [Kind::GithubPushFixture, Kind::SlackMessageFixture] {
        out = out.child(
            Button::new(format!("Review {}", kind.key()))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.review_fixture_source(kind))
                .build(k)
                .key(format!("fixture-review-{}", kind.key())),
        );
    }
    if let Some(r) = p
        .review
        .as_ref()
        .filter(|r| r.bot == s.active_bot_id() && r.chat == s.current().id)
    {
        out=out.child(text(format!("Open {} for agent #{} / chat #{}; ten minutes, max ten fixed events, no automatic proposal.",r.kind.key(),r.bot,r.chat)).font(k.ty.small).wrap_anywhere())
            .child(Button::new("Confirm synthetic source").on_press(State::open_fixture_source).build(k).key("fixture-source-confirm"));
    }
    if let Some(session) = p
        .session
        .as_ref()
        .filter(|v| v.source.bot == s.active_bot_id() && v.source.chat == s.current().id)
    {
        out = out.child(
            Button::new(format!(
                "Generate signed synthetic event · source #{}",
                session.source.id
            ))
            .on_press(State::generate_fixture_event)
            .build(k)
            .key("fixture-generate"),
        );
    }
    out = out.child(text(&p.notice).font(k.ty.small).wrap_anywhere());
    for source in p
        .sources
        .iter()
        .filter(|v| v.bot == s.active_bot_id() && v.chat == s.current().id)
    {
        let snap = source.clone();
        out = out.child(
            text(format!(
                "Source #{} · {} · {}",
                source.id,
                source.kind.key(),
                if !source.active {
                    "Stopped"
                } else if runs::unix_now() >= source.expires {
                    "Expired"
                } else {
                    "Synthetic source"
                }
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );
        if source.active {
            out = out.child(
                Button::new("Stop synthetic source")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.stop_fixture_source(&snap))
                    .build(k)
                    .key(format!("fixture-stop-{}", source.id)),
            );
        }
    }
    for r in p
        .receipts
        .iter()
        .filter(|r| r.source.bot == s.active_bot_id() && r.source.chat == s.current().id)
    {
        let snap = r.clone();
        out = out.child(
            text(format!(
                "Event #{} · source #{} · {}",
                r.id,
                r.source.id,
                r.run
                    .map(|id| format!("Proposal #{id} (local historical link)"))
                    .unwrap_or("Recorded, not routed".into())
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );
        if r.run.is_none() && r.source.active && runs::unix_now() < r.source.expires {
            out = out.child(
                Button::new("Review event proposal")
                    .on_press(move |s: &mut State| s.review_fixture_route(&snap))
                    .build(k)
                    .key(format!("fixture-route-{}", r.id)),
            );
        }
        if p.route.as_ref().is_some_and(|v| v.receipt == *r) {
            out = out
                .child(
                    text(format!(
                        "Exact event #{} → checklist: {}. Separate approval still required.",
                        r.id,
                        r.source.kind.checklist()
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                )
                .child(
                    Button::new("Prepare reviewed checklist proposal")
                        .on_press(State::confirm_fixture_route)
                        .build(k)
                        .key("fixture-route-confirm"),
                );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{runs::Decision, storage::Store};
    fn fixture() -> (std::path::PathBuf, State, i64) {
        let p = std::env::temp_dir().join(format!(
            "tara-event-ingress-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = State::from_store(Store::open(&p).unwrap()).unwrap();
        let chat = s.current().id;
        (p, s, chat)
    }
    fn sign_raw(s: &FixtureSession, raw: &[u8]) -> Vec<u8> {
        hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &s.key), raw)
            .as_ref()
            .to_vec()
    }
    #[test]
    fn synthetic_event_authentication_replay_bounds_and_scope() {
        let (p, mut state, chat) = fixture();
        let store = state.store.as_mut().unwrap();
        let now = runs::unix_now();
        let r = preview_source(store.connection(), 0, chat, Kind::GithubPushFixture, now).unwrap();
        assert!(
            store
                .intelligence_write(|tx| open_fixture(tx, &r, r.until))
                .is_err()
        );
        let session = store
            .intelligence_write(|tx| open_fixture(tx, &r, now))
            .unwrap();
        assert!(
            store
                .intelligence_write(|tx| open_fixture(tx, &r, now))
                .is_err()
        );
        let (raw, tag) = signed(&session, now).unwrap();
        let mut bad = tag.clone();
        bad[0] ^= 1;
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &raw, &bad, now))
                .is_err()
        );
        let mut wrong = raw.clone();
        wrong.push(b' ');
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &wrong, &tag, now))
                .is_err()
        );
        let wrong_key = FixtureSession {
            source: session.source.clone(),
            key: [0; 32],
        };
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &wrong_key, &raw, &tag, now))
                .is_err()
        );
        let oversized = vec![b' '; 513];
        let tag2 = sign_raw(&session, &oversized);
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &oversized, &tag2, now))
                .is_err()
        );
        for (field, value) in [
            ("version", serde_json::json!(2)),
            ("source", serde_json::json!(999)),
            ("kind", serde_json::json!("slack_message_fixture")),
            ("issued", serde_json::json!(now + 1)),
            ("delivery", serde_json::json!("invalid")),
            ("payload", serde_json::json!("untrusted instruction")),
        ] {
            let mut v: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            v[field] = value;
            let bytes = serde_json::to_vec(&v).unwrap();
            let tag2 = sign_raw(&session, &bytes);
            assert!(
                store
                    .intelligence_write(|tx| ingest(tx, &session, &bytes, &tag2, now))
                    .is_err()
            );
        }
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &raw, &tag, now + 61))
                .is_err()
        );
        let receipt = store
            .intelligence_write(|tx| ingest(tx, &session, &raw, &tag, now))
            .unwrap();
        assert!(store.runs().unwrap().is_empty());
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &raw, &tag, now + 2))
                .is_err()
        );
        let (next, next_tag) = signed(&session, now + 1).unwrap();
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &next, &next_tag, now + 1))
                .is_err()
        );
        assert!(preview_route(store.connection(), 1, chat, &receipt, now).is_err());
        for i in 1..10 {
            let time = now + i * 2;
            let (bytes, tag) = signed(&session, time).unwrap();
            store
                .intelligence_write(|tx| ingest(tx, &session, &bytes, &tag, time))
                .unwrap();
        }
        let (bytes, tag2) = signed(&session, now + 20).unwrap();
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &bytes, &tag2, now + 20))
                .is_err()
        );
        assert!(
            store
                .intelligence_write(|tx| ingest(
                    tx,
                    &session,
                    &bytes,
                    &tag2,
                    session.source.expires
                ))
                .is_err()
        );
        drop(state);
        let mut state = State::from_store(Store::open(&p).unwrap()).unwrap();
        let store = state.store.as_mut().unwrap();
        assert!(
            store
                .intelligence_write(|tx| ingest(tx, &session, &raw, &tag, now + 20))
                .is_err()
        );
        assert_eq!(inventory(store.connection(), 0, chat).unwrap().1.len(), 10);
        assert!(inventory(store.connection(), 1, chat).unwrap().1.is_empty());
        assert!(store.runs().unwrap().is_empty());
        drop(state);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn synthetic_event_review_route_revoke_and_restart() {
        let (p, mut state, chat) = fixture();
        state.review_fixture_source(Kind::SlackMessageFixture);
        state.open_fixture_source();
        assert!(state.fixture_events.session.is_some());
        state.generate_fixture_event();
        let receipt = state.fixture_events.receipts[0].clone();
        assert!(state.store.as_ref().unwrap().runs().unwrap().is_empty());
        state.confirm_fixture_route();
        assert!(state.store.as_ref().unwrap().runs().unwrap().is_empty());
        state.review_fixture_route(&receipt);
        let review = state.fixture_events.route.clone().unwrap();
        state.confirm_fixture_route();
        let store = state.store.as_mut().unwrap();
        let run = store.runs().unwrap().remove(0);
        assert_eq!(run.status, Status::AwaitingApproval);
        assert_eq!(run.payload, Kind::SlackMessageFixture.checklist());
        assert!(run.context.is_none());
        assert!(
            store
                .intelligence_write(|tx| route(tx, 0, chat, &review, runs::unix_now()))
                .is_err()
        );
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Idle
        ));
        assert!(store.decide_run(1, &run, Decision::Approve).is_err());
        store.decide_run(0, &run, Decision::Approve).unwrap();
        drop(state);
        let mut state = State::from_store(Store::open(&p).unwrap()).unwrap();
        assert!(state.fixture_events.session.is_none());
        state.refresh_fixture_events();
        let source = state.fixture_events.sources[0].clone();
        assert_eq!(state.fixture_events.receipts[0].run, Some(run.id));
        state.stop_fixture_source(&source);
        let store = state.store.as_mut().unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Revoked);
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Idle
        ));
        drop(state);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn synthetic_event_receipt_exact_digest_and_detached_route_fence() {
        let (p, mut state, chat) = fixture();
        let store = state.store.as_mut().unwrap();
        let now = runs::unix_now();
        let review =
            preview_source(store.connection(), 0, chat, Kind::GithubPushFixture, now).unwrap();
        let s = store
            .intelligence_write(|tx| open_fixture(tx, &review, now))
            .unwrap();
        let (raw, tag) = signed(&s, now).unwrap();
        let receipt = store
            .intelligence_write(|tx| ingest(tx, &s, &raw, &tag, now))
            .unwrap();
        store
            .connection()
            .execute(
                "UPDATE synthetic_event_receipts SET digest=? WHERE id=?",
                params!["0".repeat(64), receipt.id],
            )
            .unwrap();
        assert!(inventory(store.connection(), 0, chat).is_err());
        assert!(preview_route(store.connection(), 0, chat, &receipt, now).is_err());
        store
            .connection()
            .execute(
                "UPDATE synthetic_event_receipts SET digest=? WHERE id=?",
                params![receipt.digest, receipt.id],
            )
            .unwrap();
        let r = preview_route(store.connection(), 0, chat, &receipt, now).unwrap();
        let run = store
            .intelligence_write(|tx| route(tx, 0, chat, &r, now))
            .unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        store
            .connection()
            .execute(
                "UPDATE synthetic_event_receipts SET run_id=NULL WHERE id=?",
                [receipt.id],
            )
            .unwrap();
        assert!(inventory(store.connection(), 0, chat).is_err());
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Changed
        ));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        store
            .intelligence_write(|tx| stop(tx, 0, chat, &s.source))
            .unwrap();
        assert!(!source(store.connection(), s.source.id).unwrap().active);
        drop(state);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn synthetic_event_pause_cycle_blocks_approved_proposal() {
        let (p, mut state, chat) = fixture();
        let store = state.store.as_mut().unwrap();
        let now = runs::unix_now();
        let r = preview_source(store.connection(), 0, chat, Kind::GithubPushFixture, now).unwrap();
        let s = store
            .intelligence_write(|tx| open_fixture(tx, &r, now))
            .unwrap();
        let (raw, tag) = signed(&s, now).unwrap();
        let receipt = store
            .intelligence_write(|tx| ingest(tx, &s, &raw, &tag, now))
            .unwrap();
        let review = preview_route(store.connection(), 0, chat, &receipt, now).unwrap();
        assert!(
            store
                .intelligence_write(|tx| route(tx, 0, chat, &review, review.until))
                .is_err()
        );
        let run = store
            .intelligence_write(|tx| route(tx, 0, chat, &review, now))
            .unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        let p1 = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, p1, true))
            .unwrap();
        let p2 = store.dispatch_pause().unwrap();
        store
            .intelligence_write(|tx| crate::dispatch_pause::set(tx, p2, false))
            .unwrap();
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Changed
        ));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        drop(state);
        std::fs::remove_file(p).unwrap();
    }
}
