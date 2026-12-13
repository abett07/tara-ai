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
// A complete bounded chain is required, including the declared head and
// every earlier revision. Stored bodies must be canonical portable drafts.
fn chain(c: &Connection, owner: i64, id: i64) -> rusqlite::Result<Vec<Revision>> {
    let head: i64 = c.query_row(
        "SELECT revision FROM local_agent_templates WHERE id=? AND bot_id=?",
        params![id, owner],
        |r| r.get(0),
    )?;
    if id <= 0 || owner < 0 || !(1..=256).contains(&head) {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT revision,body FROM local_agent_template_versions WHERE template_id=? ORDER BY revision DESC LIMIT 257")?;
    let rows = q
        .query_map([id], |r| {
            let revision = r.get(0)?;
            let body: String = r.get(1)?;
            let draft = Draft::decode(body.as_bytes()).map_err(|_| invalid())?;
            if draft.encode().map_err(|_| invalid())? != body {
                return Err(invalid());
            }
            Ok(Revision {
                id,
                owner,
                revision,
                draft,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() != head as usize
        || rows
            .iter()
            .enumerate()
            .any(|(i, r)| r.revision != head - i as i64)
        || rows.windows(2).any(|w| w[0].draft == w[1].draft)
    {
        return Err(invalid());
    }
    Ok(rows)
}
fn raw_versions(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Revision>> {
    if owner < 0 {
        return Err(invalid());
    }
    let mut q =
        c.prepare("SELECT id FROM local_agent_templates WHERE bot_id=? ORDER BY id DESC LIMIT 33")?;
    let ids = q
        .query_map([owner], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > 32 {
        return Err(invalid());
    }
    let mut rows = Vec::new();
    for id in ids {
        rows.extend(chain(c, owner, id)?);
        if rows.len() > 256 {
            return Err(invalid());
        }
    }
    Ok(rows)
}
#[derive(Clone)]
struct Origin {
    copy: i64,
    source: i64,
    revision: i64,
    owner: i64,
    source_chat: i64,
    recipient: i64,
    recipient_chat: i64,
    digest: String,
}
fn origin(c: &Connection, id: i64) -> rusqlite::Result<Option<Origin>> {
    use rusqlite::OptionalExtension;
    c.query_row("SELECT copy_id,source_id,source_revision,source_owner,source_chat,recipient_owner,recipient_chat,digest FROM local_agent_template_shares WHERE copy_id=?",[id],|r|Ok(Origin{copy:r.get(0)?,source:r.get(1)?,revision:r.get(2)?,owner:r.get(3)?,source_chat:r.get(4)?,recipient:r.get(5)?,recipient_chat:r.get(6)?,digest:r.get(7)?})).optional()
}
fn historical_chat(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    // Archive is not deletion; preserve valid historical ownership.
    crate::runs::owner_exists(c, bot, chat)
}
fn validate_origin(
    c: &Connection,
    mut owner: i64,
    mut id: i64,
    mut first: Draft,
) -> rusqlite::Result<Option<Origin>> {
    let mut direct = None;
    for _ in 0..=32 {
        let Some(o) = origin(c, id)? else {
            return Ok(direct);
        };
        if o.copy != id
            || o.recipient != owner
            || o.owner == owner
            || o.source <= 0
            || o.source >= id
            || o.revision <= 0
            || !historical_chat(c, o.owner, o.source_chat)?
            || !historical_chat(c, o.recipient, o.recipient_chat)?
        {
            return Err(invalid());
        }
        let source = chain(c, o.owner, o.source)?;
        let exact = source
            .iter()
            .find(|v| v.revision == o.revision)
            .ok_or_else(invalid)?;
        if exact.draft != first
            || crate::library::digest(exact.draft.encode().map_err(|_| invalid())?.as_bytes())
                != o.digest
        {
            return Err(invalid());
        }
        if direct.is_none() {
            direct = Some(o.clone());
        }
        owner = o.owner;
        id = o.source;
        first = source.last().ok_or_else(invalid)?.draft.clone();
    }
    Err(invalid())
}
fn checked_inventory(
    c: &Connection,
    owner: i64,
) -> rusqlite::Result<(Vec<Revision>, Vec<Provenance>)> {
    let rows = raw_versions(c, owner)?;
    let mut q = c.prepare(
        "SELECT copy_id FROM local_agent_template_shares WHERE recipient_owner=? LIMIT 33",
    )?;
    let ids = q
        .query_map([owner], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.len() > 32
        || ids
            .iter()
            .any(|id| !rows.iter().any(|v| v.id == *id && v.revision == 1))
    {
        return Err(invalid());
    }
    let mut provenance = Vec::new();
    for v in rows.iter().filter(|r| r.revision == 1) {
        if let Some(o) = validate_origin(c, owner, v.id, v.draft.clone())? {
            provenance.push(Provenance {
                copy: v.id,
                source: o.source,
                revision: o.revision,
                owner: o.owner,
                original: true,
            });
        }
    }
    Ok((rows, provenance))
}
pub fn versions(c: &Connection, owner: i64) -> rusqlite::Result<Vec<Revision>> {
    Ok(checked_inventory(c, owner)?.0)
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
    // Validate resulting ancestry after insertion within this transaction.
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
    if !versions(tx, copy.owner)?.contains(&copy) {
        return Err(invalid());
    }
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
    let (current, provenance) = checked_inventory(c, owner)?;
    if current != rows {
        return Err(invalid());
    }
    Ok(provenance)
}
