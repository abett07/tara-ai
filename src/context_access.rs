//! Shared read authorization; only trusted native user actions may change grants.
use rusqlite::{Connection, OptionalExtension, Transaction, params};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Memory,
    Goal,
    Preference,
}
impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Memory => "memory",
            Self::Goal => "goal",
            Self::Preference => "preference",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    User,
    Agent(i64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resource {
    pub kind: Kind,
    pub id: i64,
    pub revision: i64,
    pub owner: Owner,
}
fn valid(r: &Resource) -> bool {
    r.id > 0
        && r.revision > 0
        && match r.owner {
            Owner::User => true,
            Owner::Agent(id) => id >= 0,
        }
}
fn exists(conn: &Connection, bot: i64) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)", [bot], |r| {
        r.get(0)
    })
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS context_read_grants (
      grant_id INTEGER PRIMARY KEY AUTOINCREMENT,
      kind TEXT NOT NULL CHECK(kind IN ('memory','goal','preference')),
      resource_id INTEGER NOT NULL CHECK(resource_id>0),
      revision INTEGER NOT NULL CHECK(revision>0),
      bot_id INTEGER NOT NULL CHECK(bot_id>=0),
      UNIQUE(kind,resource_id,revision,bot_id)
    );",
    )
}
/// Resource MUST come from an authoritative row in this transaction.
pub fn permits(conn: &Connection, r: &Resource, bot: i64) -> rusqlite::Result<bool> {
    if !valid(r) || !exists(conn, bot)? {
        return Ok(false);
    }
    if let Owner::Agent(owner) = r.owner {
        if !exists(conn, owner)? {
            return Ok(false);
        }
        if owner == bot {
            return Ok(true);
        }
    }
    conn.query_row("SELECT EXISTS(SELECT 1 FROM context_read_grants WHERE kind=? AND resource_id=? AND revision=? AND bot_id=?)",params![r.kind.key(),r.id,r.revision,bot],|r|r.get(0))
}
/// A fresh grant identifier changes after revoke/regrant. Use it in durable
/// context snapshots so earlier approvals cannot become valid again.
pub fn grant_id(conn: &Connection, r: &Resource, bot: i64) -> rusqlite::Result<Option<i64>> {
    if !permits(conn, r, bot)? {
        return Ok(None);
    }
    if matches!(r.owner,Owner::Agent(owner) if owner==bot) {
        return Ok(Some(0));
    }
    conn.query_row("SELECT grant_id FROM context_read_grants WHERE kind=? AND resource_id=? AND revision=? AND bot_id=?",params![r.kind.key(),r.id,r.revision,bot],|r|r.get(0)).optional()
}
/// User-only entrypoint; caller verifies the exact current authoritative revision.
pub fn set_grant(
    tx: &Transaction<'_>,
    r: &Resource,
    bot: i64,
    allowed: bool,
) -> rusqlite::Result<()> {
    if !valid(r) || !exists(tx, bot)? || matches!(r.owner,Owner::Agent(owner) if owner==bot) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if let Owner::Agent(owner) = r.owner
        && !exists(tx, owner)?
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if allowed {
        tx.execute(
            "INSERT OR IGNORE INTO context_read_grants(kind,resource_id,revision,bot_id) VALUES (?,?,?,?)",
            params![r.kind.key(), r.id, r.revision, bot],
        )?;
    } else {
        tx.execute("DELETE FROM context_read_grants WHERE kind=? AND resource_id=? AND revision=? AND bot_id=?",params![r.kind.key(),r.id,r.revision,bot])?;
    }
    Ok(())
}
pub fn invalidate(tx: &Transaction<'_>, kind: Kind, id: i64) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM context_read_grants WHERE kind=? AND resource_id=?",
        params![kind.key(), id],
    )?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_permissions_default_deny_scope_revision_kind_and_revoke() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE bots(id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0),(1),(2);",
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        migrate(&tx).unwrap();
        let mut memory = Resource {
            kind: Kind::Memory,
            id: 1,
            revision: 1,
            owner: Owner::Agent(1),
        };
        assert!(permits(&tx, &memory, 1).unwrap());
        assert!(!permits(&tx, &memory, 0).unwrap());
        assert!(!permits(&tx, &memory, 9).unwrap());
        set_grant(&tx, &memory, 0, true).unwrap();
        assert!(permits(&tx, &memory, 0).unwrap());
        assert!(!permits(&tx, &memory, 2).unwrap());
        assert!(
            !permits(
                &tx,
                &Resource {
                    kind: Kind::Goal,
                    ..memory
                },
                0
            )
            .unwrap()
        );
        memory.revision = 2;
        assert!(!permits(&tx, &memory, 0).unwrap());
        memory.revision = 1;
        set_grant(&tx, &memory, 0, false).unwrap();
        assert!(!permits(&tx, &memory, 0).unwrap());
        memory.owner = Owner::User;
        assert!(!permits(&tx, &memory, 1).unwrap());
        set_grant(&tx, &memory, 2, true).unwrap();
        invalidate(&tx, Kind::Memory, 1).unwrap();
        assert!(!permits(&tx, &memory, 2).unwrap());
        tx.commit().unwrap();
    }
}
