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
    CREATE TABLE IF NOT EXISTS synthetic_event_receipts(id INTEGER PRIMARY KEY AUTOINCREMENT,source INTEGER NOT NULL REFERENCES synthetic_event_sources(id),delivery TEXT NOT NULL,issued INTEGER NOT NULL,received INTEGER NOT NULL,digest TEXT NOT NULL CHECK(length(digest)=64),run_id INTEGER UNIQUE REFERENCES agent_runs(id),UNIQUE(source,delivery)); CREATE TABLE IF NOT EXISTS synthetic_event_routes(run_id INTEGER PRIMARY KEY REFERENCES agent_runs(id),receipt_id INTEGER NOT NULL UNIQUE REFERENCES synthetic_event_receipts(id),digest TEXT NOT NULL CHECK(length(digest)=64));")?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS synthetic_source_stops(source_id INTEGER PRIMARY KEY,bot INTEGER NOT NULL,chat INTEGER NOT NULL,nonce TEXT NOT NULL UNIQUE,issued INTEGER NOT NULL,stopped INTEGER NOT NULL,evidence TEXT NOT NULL CHECK(length(evidence)<=32768),digest TEXT NOT NULL CHECK(length(digest)=64));
    CREATE TRIGGER IF NOT EXISTS synthetic_stop_no_update BEFORE UPDATE ON synthetic_source_stops BEGIN SELECT RAISE(ABORT,'immutable source stop'); END;
    CREATE TRIGGER IF NOT EXISTS synthetic_stop_no_delete BEFORE DELETE ON synthetic_source_stops BEGIN SELECT RAISE(ABORT,'immutable source stop'); END;
    CREATE TRIGGER IF NOT EXISTS synthetic_stop_no_reactivate BEFORE UPDATE OF active ON synthetic_event_sources WHEN OLD.active=0 AND NEW.active=1 BEGIN SELECT RAISE(ABORT,'retired source'); END;")
}
pub fn stop_ready(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.prepare("SELECT source_id,bot,chat,nonce,issued,stopped,evidence,digest FROM synthetic_source_stops LIMIT 0").is_ok()&&c.query_row("SELECT count(*)=3 FROM sqlite_master WHERE type='trigger' AND name IN ('synthetic_stop_no_update','synthetic_stop_no_delete','synthetic_stop_no_reactivate')",[],|r|r.get::<_,bool>(0))?)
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StopRun {
    id: i64,
    status: String,
    after: Option<String>,
    digest: String,
    approval_digest: Option<String>,
    events_digest: String,
    plan: Option<(i64, String)>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StopEvidence {
    id: i64,
    bot: i64,
    chat: i64,
    kind: Kind,
    source_generation: i64,
    expires: u64,
    pause_revision: i64,
    paused: bool,
    source_digest: String,
    receipts: Vec<(i64, String, Option<i64>)>,
    runs: Vec<StopRun>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct StopReview {
    source: Source,
    evidence: StopEvidence,
    nonce: String,
    issued: u64,
    expires: u64,
}
fn hash_json<T: Serialize>(v: &T) -> rusqlite::Result<String> {
    Ok(crate::library::digest(
        &serde_json::to_vec(v).map_err(|_| invalid())?,
    ))
}
fn metadata(c: &Connection, sql: &str, id: i64) -> rusqlite::Result<String> {
    let raw: String = c.query_row(sql, [id], |r| r.get(0))?;
    if raw.len() > 1024 * 1024 {
        return Err(invalid());
    }
    Ok(crate::library::digest(raw.as_bytes()))
}
fn bounded_rows(c: &Connection, sql: &str, id: i64, max: usize) -> rusqlite::Result<String> {
    let mut q = c.prepare(sql)?;
    let rows = q
        .query_map([id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > max || rows.iter().any(|r| r.len() > 8192) {
        return Err(invalid());
    }
    hash_json(&rows)
}
fn stop_evidence(
    c: &Connection,
    bot: i64,
    chat: i64,
    s: &Source,
) -> rusqlite::Result<StopEvidence> {
    if !stop_ready(c)?
        || !live_chat(c, bot, chat)?
        || s.bot != bot
        || s.chat != chat
        || !s.active
        || source(c, s.id)? != *s
    {
        return Err(invalid());
    }
    let pause = crate::dispatch_pause::get(c)?;
    let mut e = StopEvidence {
        id: s.id,
        bot,
        chat,
        kind: s.kind,
        source_generation: s.pause,
        expires: s.expires,
        pause_revision: pause.revision,
        paused: pause.paused,
        source_digest: metadata(
            c,
            "SELECT json_array(id,bot,chat,kind,key_digest,pause_revision,created,expires,active,review_until) FROM synthetic_event_sources WHERE id=?",
            s.id,
        )?,
        receipts: vec![],
        runs: vec![],
    };
    for r in receipts(c, s)? {
        e.receipts.push((
            r.id,
            hash_json(&(r.id, &r.delivery, r.issued, r.received, &r.digest, r.run))?,
            r.run,
        ));
        let binding: Option<(i64, String)> = c
            .query_row(
                "SELECT run_id,digest FROM synthetic_event_routes WHERE receipt_id=?",
                [r.id],
                |v| Ok((v.get(0)?, v.get(1)?)),
            )
            .optional()?;
        let Some(id) = r.run else {
            if binding.is_some() {
                return Err(invalid());
            }
            continue;
        };
        if binding != Some((id, route_digest(&r, id)?)) {
            return Err(invalid());
        }
        let run = runs::find(c, id)?.ok_or_else(invalid)?;
        let target: String =
            c.query_row("SELECT target FROM agent_runs WHERE id=?", [id], |r| {
                r.get(0)
            })?;
        if run.bot != bot
            || run.chat != chat
            || run.operation != Operation::DraftChecklist
            || run.payload != s.kind.checklist()
            || target != Operation::DraftChecklist.target()
            || run.context.is_some()
        {
            return Err(invalid());
        }
        let approval:Option<String>=c.query_row("SELECT json_array(lower(hex(snapshot_digest)),approved_at) FROM agent_run_approvals WHERE run_id=?",[id],|r|r.get(0)).optional()?;
        if (approval.is_some() || run.status == Status::Approved)
            && !runs::approval_matches(c, &run)?
        {
            return Err(invalid());
        }
        // Fixture routes create standalone proposals. Refuse any foreign plan link instead of altering it.
        let plan: Option<i64> = c
            .query_row(
                "SELECT plan_id FROM task_plan_steps WHERE run_id=?",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if plan.is_some() {
            return Err(invalid());
        }
        e.runs.push(StopRun{id,status:run.status.key().into(),after:match run.status{Status::AwaitingApproval=>Some("cancelled".into()),Status::Approved=>Some("revoked".into()),_=>None},
            digest:metadata(c,"SELECT json_array(id,bot_id,chat_id,operation,target,payload,status,result,submission_revision,context,error,claim,lease_until) FROM agent_runs WHERE id=?",id)?,
            approval_digest:approval.map(|a|crate::library::digest(a.as_bytes())),
            events_digest:bounded_rows(c,"SELECT json_array(seq,event,recorded_at) FROM agent_run_events WHERE run_id=? ORDER BY seq LIMIT 257",id,256)?,plan:None});
    }
    Ok(e)
}
fn preview_stop(
    c: &Connection,
    bot: i64,
    chat: i64,
    s: &Source,
    now: u64,
) -> rusqlite::Result<StopReview> {
    Ok(StopReview {
        source: s.clone(),
        evidence: stop_evidence(c, bot, chat, s)?,
        nonce: crate::native_session_auth::nonce().map_err(|_| invalid())?,
        issued: now,
        expires: now.checked_add(300).ok_or_else(invalid)?,
    })
}
fn confirm_stop(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    r: &StopReview,
    nonce: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if nonce != r.nonce
        || now < r.issued
        || now >= r.expires
        || r.expires.checked_sub(r.issued) != Some(300)
        || stop_evidence(tx, bot, chat, &r.source)? != r.evidence
    {
        return Err(invalid());
    }
    let raw = serde_json::to_string(&r.evidence).map_err(|_| invalid())?;
    if raw.len() > 32768 {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT synthetic_reviewed_stop")?;
    let result = (|| {
        if tx.execute("UPDATE synthetic_event_sources SET active=0 WHERE id=? AND bot=? AND chat=? AND active=1",params![r.source.id,bot,chat])?!=1{return Err(invalid());}
        for run in &r.evidence.runs {
            if let Some(after) = &run.after {
                if tx.execute("UPDATE agent_runs SET status=?,error='Reviewed synthetic source stop; no recall.' WHERE id=? AND bot_id=? AND chat_id=? AND status=?",params![after,run.id,bot,chat,run.status])?!=1{return Err(invalid());}
                runs::event(tx, run.id, after)?;
            }
        }
        tx.execute(
            "INSERT INTO synthetic_source_stops VALUES(?,?,?,?,?,?,?,?)",
            params![
                r.source.id,
                bot,
                chat,
                nonce,
                r.issued,
                now,
                raw,
                crate::library::digest(raw.as_bytes())
            ],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => tx.execute_batch("RELEASE synthetic_reviewed_stop"),
        Err(e) => {
            tx.execute_batch(
                "ROLLBACK TO synthetic_reviewed_stop; RELEASE synthetic_reviewed_stop",
            )?;
            Err(e)
        }
    }
}
fn stop_receipt(
    c: &Connection,
    bot: i64,
    chat: i64,
    s: &Source,
) -> rusqlite::Result<Option<(u64, String, StopEvidence)>> {
    if !live_chat(c, bot, chat)?
        || s.bot != bot
        || s.chat != chat
        || s.active
        || source(c, s.id)? != *s
    {
        return Err(invalid());
    }
    let row:Option<(u64,u64,String,String,String)>=c.query_row("SELECT issued,stopped,evidence,digest,nonce FROM synthetic_source_stops WHERE source_id=? AND bot=? AND chat=?",params![s.id,bot,chat],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
    let Some((issued, stopped, raw, digest, nonce)) = row else {
        return Ok(None);
    };
    if stopped < issued
        || stopped - issued >= 300
        || !hex_id(&nonce)
        || raw.len() > 32768
        || crate::library::digest(raw.as_bytes()) != digest
    {
        return Err(invalid());
    }
    let e: StopEvidence = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if e.id != s.id
        || e.bot != bot
        || e.chat != chat
        || e.kind != s.kind
        || e.source_generation != s.pause
        || e.expires != s.expires
        || e.receipts.len() > 10
        || e.runs.len() > 10
    {
        return Err(invalid());
    }
    Ok(Some((stopped, digest, e)))
}
/// Immediate source-only safety fence: never infer or mutate linked runs from corrupt evidence.
/// Worker eligibility rejects all later dispatch from a disabled source.
fn safety_stop(tx: &Transaction<'_>, bot: i64, chat: i64, s: &Source) -> rusqlite::Result<()> {
    if s.bot != bot
        || s.chat != chat
        || !s.active
        || source(tx, s.id)? != *s
        || !live_chat(tx, bot, chat)?
    {
        return Err(invalid());
    }
    if tx.execute(
        "UPDATE synthetic_event_sources SET active=0 WHERE id=? AND bot=? AND chat=? AND active=1",
        params![s.id, bot, chat],
    )? != 1
    {
        return Err(invalid());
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
    stop_review: Option<(StopReview, std::time::Instant)>,
    stop_history: Option<(i64, Option<(u64, String, StopEvidence)>)>,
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
        if p.stop_review
            .as_ref()
            .is_some_and(|(r, _)| r.source.bot != bot || r.source.chat != chat)
        {
            p.stop_review = None;
        }
        p.stop_history = None;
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
    fn fixture_stop_scope(&self) -> bool {
        (self.section.is_none() || self.section == Some(crate::workspace::Section::Search))
            && (self.show_activity || self.mobile_pane == crate::app::MobilePane::Activity)
            && self.activity_tab == 1
            && !self.current().archived
    }
    pub fn clear_fixture_stop(&mut self) {
        self.fixture_events.stop_review = None;
        self.fixture_events.stop_history = None;
    }
    pub fn review_fixture_stop(&mut self, s: &Source) {
        self.clear_fixture_stop();
        if !self.fixture_stop_scope() || !self.event_fixture_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        self.fixture_events.stop_review = preview_stop(
            self.store.as_ref().unwrap().connection(),
            bot,
            chat,
            s,
            runs::unix_now(),
        )
        .ok()
        .map(|r| {
            (
                r,
                std::time::Instant::now() + std::time::Duration::from_secs(300),
            )
        });
        if self.fixture_events.stop_review.is_none() {
            self.fixture_events.notice="Exact stop evidence unavailable; immediate source-only safety stop remains available.".into();
        }
    }
    pub fn confirm_fixture_stop(&mut self, nonce: &str) {
        if !self
            .fixture_events
            .stop_review
            .as_ref()
            .is_some_and(|(r, _)| r.nonce == nonce)
        {
            return;
        }
        let (r, until) = self.fixture_events.stop_review.take().unwrap();
        if std::time::Instant::now() >= until
            || !self.fixture_stop_scope()
            || !self.event_fixture_ready()
        {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| confirm_stop(tx, bot, chat, &r, nonce, runs::unix_now()))
            .is_ok();
        if ok {
            self.fixture_events.session = None;
            self.fixture_events.route = None;
        }
        self.fixture_events.notice=if ok{"Reviewed source stopped; pending owned proposals cancelled/revoked. Prior effects retained."}else{"Exact source stop evidence changed or expired."}.into();
        self.refresh_runs();
        if ok {
            if let Some(s) = self
                .fixture_events
                .sources
                .iter()
                .find(|s| s.id == r.source.id)
                .cloned()
            {
                self.inspect_fixture_stop(&s);
            }
        }
    }
    pub fn inspect_fixture_stop(&mut self, s: &Source) {
        self.fixture_events.stop_history = None;
        if !self.fixture_stop_scope() || !self.event_fixture_ready() {
            return;
        }
        match stop_receipt(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            s,
        ) {
            Ok(r) => self.fixture_events.stop_history = Some((s.id, r)),
            Err(_) => self.fixture_events.notice = "Stop receipt unavailable or invalid.".into(),
        }
    }
    pub fn safety_fixture_stop(&mut self, s: &Source) {
        self.clear_fixture_stop();
        if !self.fixture_stop_scope() || !self.event_fixture_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| safety_stop(tx, bot, chat, s))
            .is_ok();
        if ok {
            self.fixture_events.session = None;
            self.fixture_events.route = None;
        }
        self.fixture_events.notice = if ok {
            "Source disabled; later dispatch blocked. Linked runs not reviewed or recalled."
        } else {
            "Source changed or unavailable."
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
                Button::new("Review permanent synthetic source stop")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_fixture_stop(&snap))
                    .build(k)
                    .key(format!("fixture-stop-{}", source.id)),
            );
            let snap = source.clone();
            out = out.child(
                Button::new("Immediate source-only safety stop")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.safety_fixture_stop(&snap))
                    .build(k)
                    .key(format!("fixture-safety-stop-{}", source.id)),
            );
            if let Some((r, until)) = p.stop_review.as_ref().filter(|(r, _)| r.source == *source) {
                let nonce = r.nonce.clone();
                out=out.child(text("Five-minute exact review; only linked awaiting/approved runs cancelled/revoked. No recall.").font(k.ty.small).wrap_anywhere()).child(text(serde_json::to_string_pretty(&r.evidence).unwrap_or_default()).font(k.ty.small).wrap_anywhere()).child(Button::new("Confirm permanent source stop").disabled(std::time::Instant::now()>=*until).on_press(move|s:&mut State|s.confirm_fixture_stop(&nonce)).build(k).key(format!("fixture-stop-confirm-{}",source.id))).child(Button::new("Discard stop review").on_press(State::clear_fixture_stop).build(k));
            }
        } else {
            let snap = source.clone();
            out = out.child(
                Button::new("Inspect source stop receipt")
                    .on_press(move |s: &mut State| s.inspect_fixture_stop(&snap))
                    .build(k)
                    .key(format!("fixture-stop-history-{}", source.id)),
            );
            if let Some((id, r)) = p.stop_history.as_ref().filter(|(id, _)| *id == source.id) {
                let _ = id;
                if let Some((at, digest, e)) = r {
                    out = out
                        .child(
                            text(format!("Reviewed stop UTC {at} · SHA-256 {digest}"))
                                .font(k.ty.small)
                                .wrap_anywhere(),
                        )
                        .child(
                            text(serde_json::to_string_pretty(e).unwrap_or_default())
                                .font(k.ty.small)
                                .wrap_anywhere(),
                        );
                } else {
                    out = out.child(
                        text("No reviewed receipt; source-only safety stop or legacy unknown.")
                            .font(k.ty.small)
                            .wrap_anywhere(),
                    );
                }
            }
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
    fn reviewed_stop_exact_scope_expiry_nonce_and_receipt_restart() {
        let (p, mut state, chat) = fixture();
        let store = state.store.as_mut().unwrap();
        let now = runs::unix_now();
        let r = preview_source(store.connection(), 0, chat, Kind::GithubPushFixture, now).unwrap();
        let session = store
            .intelligence_write(|tx| open_fixture(tx, &r, now))
            .unwrap();
        let (raw, tag) = signed(&session, now).unwrap();
        let receipt = store
            .intelligence_write(|tx| ingest(tx, &session, &raw, &tag, now))
            .unwrap();
        let r = preview_route(store.connection(), 0, chat, &receipt, now).unwrap();
        let run = store
            .intelligence_write(|tx| route(tx, 0, chat, &r, now))
            .unwrap();
        let r = preview_stop(store.connection(), 0, chat, &session.source, now).unwrap();
        for (bot, scope, nonce, t) in [
            (1, chat, r.nonce.as_str(), now),
            (0, chat + 1, r.nonce.as_str(), now),
            (0, chat, "wrong", now),
            (0, chat, r.nonce.as_str(), now + 300),
        ] {
            assert!(
                store
                    .intelligence_write(|tx| confirm_stop(tx, bot, scope, &r, nonce, t))
                    .is_err()
            );
        }
        assert!(
            source(store.connection(), session.source.id)
                .unwrap()
                .active
        );
        store
            .intelligence_write(|tx| confirm_stop(tx, 0, chat, &r, &r.nonce, now + 1))
            .unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        let stopped = source(store.connection(), session.source.id).unwrap();
        assert!(!stopped.active);
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &r, &r.nonce, now + 2))
                .is_err()
        );
        assert!(
            store
                .connection()
                .execute(
                    "UPDATE synthetic_event_sources SET active=1 WHERE id=?",
                    [stopped.id]
                )
                .is_err()
        );
        assert!(
            store
                .connection()
                .execute(
                    "DELETE FROM synthetic_source_stops WHERE source_id=?",
                    [stopped.id]
                )
                .is_err()
        );
        let saved = stop_receipt(store.connection(), 0, chat, &stopped)
            .unwrap()
            .unwrap();
        assert_eq!(saved.2.runs[0].id, run.id);
        drop(state);
        let state = State::from_store(Store::open(&p).unwrap()).unwrap();
        assert_eq!(
            stop_receipt(
                state.store.as_ref().unwrap().connection(),
                0,
                chat,
                &stopped
            )
            .unwrap()
            .unwrap(),
            saved
        );
        drop(state);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn reviewed_stop_stale_approval_and_atomic_receipt_failure() {
        let (p, mut state, chat) = fixture();
        let store = state.store.as_mut().unwrap();
        let now = runs::unix_now();
        let r =
            preview_source(store.connection(), 0, chat, Kind::SlackMessageFixture, now).unwrap();
        let session = store
            .intelligence_write(|tx| open_fixture(tx, &r, now))
            .unwrap();
        let (raw, tag) = signed(&session, now).unwrap();
        let receipt = store
            .intelligence_write(|tx| ingest(tx, &session, &raw, &tag, now))
            .unwrap();
        let r = preview_route(store.connection(), 0, chat, &receipt, now).unwrap();
        let run = store
            .intelligence_write(|tx| route(tx, 0, chat, &r, now))
            .unwrap();
        let review = preview_stop(store.connection(), 0, chat, &session.source, now).unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        assert!(
            store
                .intelligence_write(|tx| confirm_stop(tx, 0, chat, &review, &review.nonce, now))
                .is_err()
        );
        let review = preview_stop(store.connection(), 0, chat, &session.source, now).unwrap();
        store.connection().execute_batch("CREATE TRIGGER fixture_stop_failure BEFORE INSERT ON synthetic_source_stops BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        store
            .intelligence_write(|tx| {
                assert!(confirm_stop(tx, 0, chat, &review, &review.nonce, now).is_err());
                Ok(())
            })
            .unwrap();
        assert!(
            source(store.connection(), session.source.id)
                .unwrap()
                .active
        );
        assert_eq!(store.runs().unwrap()[0].status, Status::Approved);
        store
            .connection()
            .execute_batch("DROP TRIGGER fixture_stop_failure")
            .unwrap();
        store
            .intelligence_write(|tx| confirm_stop(tx, 0, chat, &review, &review.nonce, now))
            .unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Revoked);
        drop(state);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn reviewed_stop_corrupt_route_has_separate_source_only_safety_fence() {
        let (p, mut state, chat) = fixture();
        let store = state.store.as_mut().unwrap();
        let now = runs::unix_now();
        let r =
            preview_source(store.connection(), 0, chat, Kind::SlackMessageFixture, now).unwrap();
        let session = store
            .intelligence_write(|tx| open_fixture(tx, &r, now))
            .unwrap();
        let (raw, tag) = signed(&session, now).unwrap();
        let receipt = store
            .intelligence_write(|tx| ingest(tx, &session, &raw, &tag, now))
            .unwrap();
        let r = preview_route(store.connection(), 0, chat, &receipt, now).unwrap();
        let run = store
            .intelligence_write(|tx| route(tx, 0, chat, &r, now))
            .unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        store
            .connection()
            .execute(
                "UPDATE synthetic_event_routes SET digest=? WHERE run_id=?",
                params!["0".repeat(64), run.id],
            )
            .unwrap();
        assert!(preview_stop(store.connection(), 0, chat, &session.source, now).is_err());
        store
            .intelligence_write(|tx| safety_stop(tx, 0, chat, &session.source))
            .unwrap();
        let stopped = source(store.connection(), session.source.id).unwrap();
        assert_eq!(
            stop_receipt(store.connection(), 0, chat, &stopped).unwrap(),
            None
        );
        assert_eq!(store.runs().unwrap()[0].status, Status::Approved);
        assert!(matches!(
            store.execute_run().unwrap(),
            runs::Execution::Changed
        ));
        assert_ne!(store.runs().unwrap()[0].status, Status::Completed);
        drop(state);
        std::fs::remove_file(p).unwrap();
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
        state.show_activity = true;
        state.activity_tab = 1;
        state.review_fixture_stop(&source);
        let nonce = state
            .fixture_events
            .stop_review
            .as_ref()
            .unwrap()
            .0
            .nonce
            .clone();
        state.confirm_fixture_stop(&nonce);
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
            .intelligence_write(|tx| safety_stop(tx, 0, chat, &s.source))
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
