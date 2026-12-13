//! Owner/chat-scoped inert payload revisions. No tool authority or external actions.
use rusqlite::{Connection, Transaction, params};
const MAX_BYTES: usize = 512 * 1024;
const MAX_SCOPE: usize = 128;
const MAX_VERSIONS: usize = 32;
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn key_ok(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}
fn kind_ok(kind: &str) -> bool {
    matches!(
        kind,
        "grocery"
            | "recipe"
            | "meal"
            | "itinerary"
            | "learning"
            | "living_report"
            | "inventory_dashboard"
            | "travel_research"
            | "travel_request"
    )
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub kind: String,
    pub bot: i64,
    pub chat: i64,
    pub key: String,
    pub revision: i64,
    pub body: String,
    pub digest: String,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let old:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='local_domain_revisions' AND type='table' AND instr(sql,'travel_request')=0)",[],|r|r.get(0))?;
    if old {
        tx.execute_batch("DROP TRIGGER IF EXISTS local_domain_revision_immutable; DROP TRIGGER IF EXISTS local_domain_revision_no_delete; ALTER TABLE local_domain_revisions RENAME TO local_domain_revisions_legacy;")?;
    }

    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_domain_revisions(kind TEXT NOT NULL CHECK(kind IN ('grocery','recipe','meal','itinerary','learning','living_report','inventory_dashboard','travel_research','travel_request')),bot_id INTEGER NOT NULL CHECK(bot_id>=0),chat_id INTEGER NOT NULL CHECK(chat_id>=0),record_key TEXT NOT NULL CHECK(length(record_key) BETWEEN 1 AND 64),revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 32),body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 524288),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(kind,bot_id,chat_id,record_key,revision)) WITHOUT ROWID;
    CREATE TRIGGER IF NOT EXISTS local_domain_revision_immutable BEFORE UPDATE ON local_domain_revisions BEGIN SELECT RAISE(ABORT,'immutable domain revision'); END;
    CREATE TRIGGER IF NOT EXISTS local_domain_revision_no_delete BEFORE DELETE ON local_domain_revisions WHEN EXISTS(SELECT 1 FROM chats JOIN bots ON chats.bot_id=bots.id WHERE chats.id=OLD.chat_id AND bots.id=OLD.bot_id) BEGIN SELECT RAISE(ABORT,'retained domain revision'); END;")?;
    if old {
        tx.execute_batch("INSERT INTO local_domain_revisions SELECT * FROM local_domain_revisions_legacy; DROP TABLE local_domain_revisions_legacy;")?;
    }
    Ok(())
}
pub fn owned(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    Ok(crate::runs::owner_exists(c, bot, chat)?
        && !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?)
}
pub fn purge_orphans(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM local_domain_revisions WHERE NOT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=local_domain_revisions.chat_id AND bots.id=local_domain_revisions.bot_id)",[])?;
    Ok(())
}
pub fn history(c: &Connection, kind: &str, bot: i64, chat: i64) -> rusqlite::Result<Vec<Record>> {
    if !kind_ok(kind) || !owned(c, bot, chat)? {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT record_key,revision,body,digest FROM local_domain_revisions WHERE kind=? AND bot_id=? AND chat_id=? ORDER BY record_key,revision LIMIT 129")?;
    let rows = q
        .query_map(params![kind, bot, chat], |r| {
            Ok(Record {
                kind: kind.into(),
                bot,
                chat,
                key: r.get(0)?,
                revision: r.get(1)?,
                body: r.get(2)?,
                digest: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > MAX_SCOPE {
        return Err(invalid());
    }
    let mut key = "";
    let mut rev = 0;
    for row in &rows {
        if row.key != key {
            key = &row.key;
            rev = 0;
        }
        rev += 1;
        if !key_ok(&row.key)
            || row.revision != rev
            || rev > MAX_VERSIONS as i64
            || row.body.is_empty()
            || row.body.len() > MAX_BYTES
            || crate::library::digest(row.body.as_bytes()) != row.digest
        {
            return Err(invalid());
        }
    }
    Ok(rows)
}
pub fn heads(c: &Connection, kind: &str, bot: i64, chat: i64) -> rusqlite::Result<Vec<Record>> {
    let mut rows = history(c, kind, bot, chat)?;
    let mut out = vec![];
    while let Some(row) = rows.pop() {
        if out.last().is_none_or(|old: &Record| old.key != row.key) {
            out.push(row);
        }
    }
    Ok(out)
}
pub fn append(
    tx: &Transaction<'_>,
    kind: &str,
    bot: i64,
    chat: i64,
    key: &str,
    expected: Option<&Record>,
    body: &str,
) -> rusqlite::Result<Record> {
    if !key_ok(key) || !kind_ok(kind) || body.is_empty() || body.len() > MAX_BYTES {
        return Err(invalid());
    }
    let rows = history(tx, kind, bot, chat)?;
    let previous = rows.iter().rev().find(|r| r.key == key);
    if previous != expected || rows.len() >= MAX_SCOPE {
        return Err(invalid());
    }
    let revision = previous.map_or(1, |r| r.revision + 1);
    if revision > MAX_VERSIONS as i64 {
        return Err(invalid());
    }
    let (count, bytes): (i64, i64) = tx.query_row(
        "SELECT count(*),COALESCE(sum(length(CAST(body AS BLOB))),0) FROM local_domain_revisions",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if count >= 4096
        || bytes
            .checked_add(body.len() as i64)
            .is_none_or(|b| b > 64 * 1024 * 1024)
    {
        return Err(invalid());
    }
    let digest = crate::library::digest(body.as_bytes());
    tx.execute(
        "INSERT INTO local_domain_revisions VALUES(?,?,?,?,?,?,?)",
        params![kind, bot, chat, key, revision, body, digest],
    )?;
    Ok(Record {
        kind: kind.into(),
        bot,
        chat,
        key: key.into(),
        revision,
        body: body.into(),
        digest,
    })
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    #[test]
    fn domain_revision_kind_upgrade_retains_existing_payload_and_guards() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0); INSERT INTO chats VALUES(1,0); CREATE TABLE local_domain_revisions(kind TEXT NOT NULL CHECK(kind IN ('grocery','recipe','meal')),bot_id INTEGER NOT NULL CHECK(bot_id>=0),chat_id INTEGER NOT NULL CHECK(chat_id>=0),record_key TEXT NOT NULL CHECK(length(record_key) BETWEEN 1 AND 64),revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 32),body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 524288),digest TEXT NOT NULL CHECK(length(digest)=64),PRIMARY KEY(kind,bot_id,chat_id,record_key,revision)) WITHOUT ROWID;").unwrap();
        let body = "old exact grocery payload";
        let digest = crate::library::digest(body.as_bytes());
        c.execute(
            "INSERT INTO local_domain_revisions VALUES('grocery',0,1,'legacy',1,?,?)",
            params![body, digest],
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        let r = history(&tx, "grocery", 0, 1).unwrap().remove(0);
        assert_eq!(r.body, body);
        assert_eq!(r.digest, digest);
        assert!(
            tx.execute("UPDATE local_domain_revisions SET body='changed'", [])
                .is_err()
        );
        assert!(
            tx.execute("DELETE FROM local_domain_revisions", [])
                .is_err()
        );
        append(&tx, "itinerary", 0, 1, "1", None, "new itinerary payload").unwrap();
        assert!(append(&tx, "itinerary", 0, 1, "1", None, "stale").is_err());
        tx.commit().unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        assert_eq!(history(&tx, "grocery", 0, 1).unwrap(), vec![r]);
        assert_eq!(history(&tx, "itinerary", 0, 1).unwrap().len(), 1);
        tx.commit().unwrap();
    }
}
