//! Durable, conservative live reply dispatch fence. A process crash after a
//! claim leaves an ambiguous outcome. Only a synchronous start failure known
//! to precede worker creation can authorize another explicit attempt.
//! Store hashes only, never request bodies, credentials, or raw provider URLs.
use rusqlite::{Connection, OptionalExtension, Transaction, params};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub owner: i64,
    pub chat: i64,
    pub transcript: String,
    pub scope: String,
}
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
pub(crate) fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS provider_reply_claims(
        id INTEGER PRIMARY KEY AUTOINCREMENT, owner INTEGER NOT NULL, chat INTEGER NOT NULL,
        transcript TEXT NOT NULL CHECK(length(transcript)=64),
        scope TEXT NOT NULL CHECK(length(scope)=64), request TEXT NOT NULL CHECK(length(request)=64),
        generation TEXT NOT NULL UNIQUE CHECK(length(generation)>0 AND length(generation)<=128));
        CREATE INDEX IF NOT EXISTS provider_reply_turn ON provider_reply_claims(owner,chat,transcript,id);
        CREATE TABLE IF NOT EXISTS provider_reply_outcomes(
        generation TEXT PRIMARY KEY REFERENCES provider_reply_claims(generation),
        status TEXT NOT NULL CHECK(status IN ('not_dispatched','closed')));
        CREATE TRIGGER IF NOT EXISTS provider_reply_claim_no_update BEFORE UPDATE ON provider_reply_claims BEGIN SELECT RAISE(ABORT,'immutable reply claim'); END;
        CREATE TRIGGER IF NOT EXISTS provider_reply_claim_no_delete BEFORE DELETE ON provider_reply_claims BEGIN SELECT RAISE(ABORT,'immutable reply claim'); END;
        CREATE TRIGGER IF NOT EXISTS provider_reply_outcome_no_update BEFORE UPDATE ON provider_reply_outcomes BEGIN SELECT RAISE(ABORT,'immutable reply outcome'); END;
        CREATE TRIGGER IF NOT EXISTS provider_reply_outcome_no_delete BEFORE DELETE ON provider_reply_outcomes BEGIN SELECT RAISE(ABORT,'immutable reply outcome'); END;
        CREATE TRIGGER IF NOT EXISTS provider_reply_claim_no_replace BEFORE INSERT ON provider_reply_claims WHEN EXISTS(SELECT 1 FROM provider_reply_claims WHERE generation=NEW.generation OR id=NEW.id) BEGIN SELECT RAISE(ABORT,'immutable reply claim'); END;
        CREATE TRIGGER IF NOT EXISTS provider_reply_outcome_no_replace BEFORE INSERT ON provider_reply_outcomes WHEN EXISTS(SELECT 1 FROM provider_reply_outcomes WHERE generation=NEW.generation) BEGIN SELECT RAISE(ABORT,'immutable reply outcome'); END;")
}
pub(crate) fn ready(c: &Connection) -> rusqlite::Result<bool> {
    c.query_row("SELECT count(*)=9 FROM sqlite_master WHERE name IN ('provider_reply_claims','provider_reply_turn','provider_reply_outcomes','provider_reply_claim_no_update','provider_reply_claim_no_delete','provider_reply_outcome_no_update','provider_reply_outcome_no_delete','provider_reply_claim_no_replace','provider_reply_outcome_no_replace')",[],|r|r.get(0))
}
type Prior = (String, String, Option<String>);
fn prior(c: &Connection, b: &Binding) -> rusqlite::Result<Option<Prior>> {
    c.query_row("SELECT p.scope,p.request,o.status FROM provider_reply_claims p LEFT JOIN provider_reply_outcomes o ON o.generation=p.generation WHERE p.owner=? AND p.chat=? AND p.transcript=? ORDER BY p.id DESC LIMIT 1",params![b.owner,b.chat,b.transcript],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()
}
pub(crate) fn can_retry(c: &Connection, b: &Binding) -> bool {
    matches!(prior(c,b),Ok(Some((scope,_,Some(status)))) if scope==b.scope && status=="not_dispatched")
}
pub(crate) fn claim(
    tx: &Transaction<'_>,
    b: &Binding,
    request: &str,
    generation: &str,
    explicit: bool,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, b.owner, b.chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [b.chat],
            |r| r.get::<_, bool>(0),
        )?
        || crate::dispatch_pause::get(tx)?.paused
        || tx.query_row(
            "SELECT count(*)>=10000 FROM provider_reply_claims WHERE owner=? AND chat=?",
            params![b.owner, b.chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    match (explicit, prior(tx, b)?) {
        (false, None) => {}
        (true, Some((scope, old, Some(status))))
            if scope == b.scope && old == request && status == "not_dispatched" => {}
        _ => return Err(invalid()),
    }
    tx.execute("INSERT INTO provider_reply_claims(owner,chat,transcript,scope,request,generation) VALUES(?,?,?,?,?,?)",params![b.owner,b.chat,b.transcript,b.scope,request,generation])?;
    Ok(())
}
pub(crate) fn record(tx: &Transaction<'_>, generation: &str, status: &str) -> rusqlite::Result<()> {
    if !matches!(status, "not_dispatched" | "closed") {
        return Err(invalid());
    }
    tx.execute("INSERT INTO provider_reply_outcomes(generation,status) SELECT generation,? FROM provider_reply_claims WHERE generation=?",params![status,generation])?;
    Ok(())
}
