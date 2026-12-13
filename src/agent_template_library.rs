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
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_agent_templates(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0)); CREATE TABLE IF NOT EXISTS local_agent_template_versions(template_id INTEGER NOT NULL REFERENCES local_agent_templates(id),revision INTEGER NOT NULL CHECK(revision>0),body TEXT NOT NULL CHECK(length(body)<=32768),PRIMARY KEY(template_id,revision));")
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
