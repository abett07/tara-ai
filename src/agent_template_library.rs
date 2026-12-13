//! Agent-owned immutable reviewed template revisions. Data, never authority.
use crate::agent_builder::Draft;
use rusqlite::{Connection, Transaction, params};

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub id: i64,
    pub owner: i64,
    pub revision: i64,
    pub draft: Draft,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_agent_templates(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0)); CREATE TABLE IF NOT EXISTS local_agent_template_versions(template_id INTEGER NOT NULL REFERENCES local_agent_templates(id),revision INTEGER NOT NULL CHECK(revision>0),body TEXT NOT NULL CHECK(length(body)<=32768),PRIMARY KEY(template_id,revision)); CREATE TABLE IF NOT EXISTS local_agent_template_shares(copy_id INTEGER PRIMARY KEY REFERENCES local_agent_templates(id),source_id INTEGER NOT NULL,source_revision INTEGER NOT NULL,source_owner INTEGER NOT NULL,source_chat INTEGER NOT NULL,recipient_owner INTEGER NOT NULL,recipient_chat INTEGER NOT NULL,digest TEXT NOT NULL CHECK(length(digest)=64),UNIQUE(source_id,source_revision,recipient_owner));")
}
pub fn versions(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Revision>> {
    let mut q=c.prepare("SELECT t.id,t.bot_id,v.revision,v.body FROM local_agent_templates t JOIN local_agent_template_versions v ON v.template_id=t.id WHERE t.bot_id=? ORDER BY t.id DESC,v.revision DESC LIMIT 257")?;
    let rows = q
        .query_map([owner], |r| {
            let body: String = r.get(3)?;
            let draft = Draft::decode(body.as_bytes()).map_err(|_| invalid())?;
            Ok(Revision {
                id: r.get(0)?,
                owner: r.get(1)?,
                revision: r.get(2)?,
                draft,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 256 {
        return Err(invalid());
    }
    Ok(rows)
}
pub fn save(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: Option<&Revision>,
    draft: &Draft,
) -> rusqlite::Result<Revision> {
    if !crate::runs::owner_exists(tx, owner, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let raw = draft.encode().map_err(|_| invalid())?;
    let rows = versions(tx, owner)?;
    if rows.len() >= 256 {
        return Err(invalid());
    }
    let (id, revision) = if let Some(old) = expected {
        if old.owner != owner
            || !rows.contains(old)
            || rows
                .iter()
                .any(|r| r.id == old.id && r.revision > old.revision)
        {
            return Err(invalid());
        }
        if old.draft == *draft {
            return Err(invalid());
        }
        let next = old.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute(
            "UPDATE local_agent_templates SET revision=? WHERE id=? AND bot_id=? AND revision=?",
            params![next, old.id, owner, old.revision],
        )? != 1
        {
            return Err(invalid());
        }
        (old.id, next)
    } else {
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM local_agent_templates WHERE bot_id=?",
            [owner],
            |r| r.get(0),
        )?;
        if count >= 32 {
            return Err(invalid());
        }
        tx.execute(
            "INSERT INTO local_agent_templates(bot_id,revision) VALUES(?,1)",
            [owner],
        )?;
        (tx.last_insert_rowid(), 1)
    };
    tx.execute(
        "INSERT INTO local_agent_template_versions VALUES(?,?,?)",
        params![id, revision, raw],
    )?;
    Ok(Revision {
        id,
        owner,
        revision,
        draft: draft.clone(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub source: Revision,
    pub source_chat: i64,
    pub recipient: i64,
    pub recipient_chat: i64,
    pub digest: String,
}
fn eligible_chat(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats JOIN bots ON bots.id=chats.bot_id WHERE chats.id=? AND bots.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get(0))
}
pub fn preview_share(
    c: &Connection,
    owner: i64,
    chat: i64,
    source: &Revision,
    recipient: i64,
    recipient_chat: i64,
) -> rusqlite::Result<Share> {
    if owner != source.owner
        || owner == recipient
        || !eligible_chat(c, owner, chat)?
        || !eligible_chat(c, recipient, recipient_chat)?
        || !versions(c, owner)?.contains(source)
    {
        return Err(invalid());
    }
    if c.query_row("SELECT EXISTS(SELECT 1 FROM local_agent_template_shares WHERE source_id=? AND source_revision=? AND recipient_owner=?)",params![source.id,source.revision,recipient],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    Ok(Share {
        source: source.clone(),
        source_chat: chat,
        recipient,
        recipient_chat,
        digest: crate::library::digest(source.draft.encode().map_err(|_| invalid())?.as_bytes()),
    })
}
pub fn share(
    tx: &Transaction<'_>,
    owner: i64,
    chat: i64,
    expected: &Share,
) -> rusqlite::Result<Revision> {
    if preview_share(
        tx,
        owner,
        chat,
        &expected.source,
        expected.recipient,
        expected.recipient_chat,
    )? != *expected
    {
        return Err(invalid());
    }
    let copy = save(
        tx,
        expected.recipient,
        expected.recipient_chat,
        None,
        &expected.source.draft,
    )?;
    tx.execute(
        "INSERT INTO local_agent_template_shares VALUES(?,?,?,?,?,?,?,?)",
        params![
            copy.id,
            expected.source.id,
            expected.source.revision,
            owner,
            chat,
            expected.recipient,
            expected.recipient_chat,
            expected.digest
        ],
    )?;
    Ok(copy)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provenance {
    pub copy: i64,
    pub source: i64,
    pub revision: i64,
    pub owner: i64,
    pub original: bool,
}
pub fn provenance(
    c: &Connection,
    owner: i64,
    rows: &[Revision],
) -> rusqlite::Result<Vec<Provenance>> {
    let mut q=c.prepare("SELECT copy_id,source_id,source_revision,source_owner,digest FROM local_agent_template_shares WHERE recipient_owner=? ORDER BY copy_id LIMIT 33")?;
    let data = q
        .query_map([owner], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if data.len() > 32 {
        return Err(invalid());
    }
    Ok(data
        .into_iter()
        .map(|(copy, source, revision, origin, digest)| Provenance {
            copy,
            source,
            revision,
            owner: origin,
            original: rows.iter().any(|v| {
                v.id == copy
                    && v.owner == owner
                    && v.revision == 1
                    && v.draft
                        .encode()
                        .is_ok_and(|s| crate::library::digest(s.as_bytes()) == digest)
            }),
        })
        .collect())
}
