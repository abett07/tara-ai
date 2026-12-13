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
    )?;
    let ready:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('context_read_grants') WHERE name='expires_at')",[],|r|r.get(0))?;
    if !ready {
        tx.execute_batch("ALTER TABLE context_read_grants ADD COLUMN expires_at INTEGER CHECK(expires_at IS NULL OR (kind='memory' AND expires_at>0));")?;
    }
    Ok(())
}
/// Resource MUST come from an authoritative row in this transaction.
pub fn permits(conn: &Connection, r: &Resource, bot: i64) -> rusqlite::Result<bool> {
    Ok(grant_id(conn, r, bot)?.is_some())
}
/// Exact identity is checked with the same expiry predicate as access.
pub fn grant_id(conn: &Connection, r: &Resource, bot: i64) -> rusqlite::Result<Option<i64>> {
    grant_id_at(conn, r, bot, crate::runs::unix_now())
}
fn grant_id_at(
    conn: &Connection,
    r: &Resource,
    bot: i64,
    now: u64,
) -> rusqlite::Result<Option<i64>> {
    if !valid(r) || !exists(conn, bot)? {
        return Ok(None);
    }
    if let Owner::Agent(owner) = r.owner {
        if !exists(conn, owner)? {
            return Ok(None);
        }
        if owner == bot {
            return Ok(Some(0));
        }
    }
    let now = i64::try_from(now).map_err(|_| rusqlite::Error::InvalidQuery)?;
    conn.query_row("SELECT grant_id FROM context_read_grants WHERE kind=? AND resource_id=? AND revision=? AND bot_id=? AND (expires_at IS NULL OR (?>0 AND ?<expires_at))",params![r.kind.key(),r.id,r.revision,bot,now,now],|r|r.get(0)).optional()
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
pub fn limit_memory_grant(
    tx: &Transaction<'_>,
    r: &Resource,
    bot: i64,
    expected: i64,
    deadline: u64,
) -> rusqlite::Result<()> {
    let now = crate::runs::unix_now();
    if r.kind != Kind::Memory
        || now == 0
        || deadline <= now
        || deadline > now.saturating_add(86400)
        || grant_id(tx, r, bot)? != Some(expected)
        || expected <= 0
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if tx.execute("DELETE FROM context_read_grants WHERE grant_id=? AND kind='memory' AND resource_id=? AND revision=? AND bot_id=? AND expires_at IS NULL",params![expected,r.id,r.revision,bot])?!=1{return Err(rusqlite::Error::InvalidQuery);}
    tx.execute("INSERT INTO context_read_grants(kind,resource_id,revision,bot_id,expires_at) VALUES('memory',?,?,?,?)",params![r.id,r.revision,bot,deadline])?;
    Ok(())
}
pub fn invalidate(tx: &Transaction<'_>, kind: Kind, id: i64) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM context_read_grants WHERE kind=? AND resource_id=?",
        params![kind.key(), id],
    )?;
    Ok(())
}
/// Metadata-only explicit grant inspection. Not a provider context trace and
/// never an authorization source. No body, topic, category or grant tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantState {
    Active,
    Expired,
    Unavailable,
}
impl GrantState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active explicit eligibility",
            Self::Expired => "Expired — no future retrieval",
            Self::Unavailable => "Unavailable — no eligibility asserted",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantMetadata {
    pub id: i64,
    pub kind: Kind,
    pub resource: i64,
    pub revision: i64,
    pub current_revision: Option<i64>,
    pub owner: Option<Owner>,
    pub recipient: i64,
    pub expires: Option<u64>,
    pub state: GrantState,
}
pub fn inventory(
    c: &Connection,
    bot: i64,
    chat: i64,
    scope: Owner,
    now: u64,
) -> rusqlite::Result<Vec<GrantMetadata>> {
    let invalid = || rusqlite::Error::InvalidQuery;
    if now == 0
        || i64::try_from(now).is_err()
        || !crate::runs::owner_exists(c, bot, chat)?
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || matches!(scope,Owner::Agent(id) if id!=bot)
    {
        return Err(invalid());
    }
    // User view includes outgoing personal records; agent view includes its own
    // outgoing memory grants and incoming grants addressed to that exact agent.
    // Orphaned memory rows have no recoverable owner; show only to their named recipient.
    let personal = scope == Owner::User;
    let agent_key = format!("agent:{bot}");
    let mut q=c.prepare("SELECT g.grant_id,g.kind,g.resource_id,g.revision,g.bot_id,g.expires_at,m.owner,m.revision,m.status,p.kind,p.revision FROM context_read_grants g LEFT JOIN memories m ON g.kind='memory' AND m.id=g.resource_id LEFT JOIN personal_context p ON g.kind IN ('goal','preference') AND p.id=g.resource_id WHERE (?1 AND (g.kind IN ('goal','preference') OR m.owner='user')) OR (NOT ?1 AND (g.bot_id=?2 OR m.owner=?3)) ORDER BY g.grant_id LIMIT 1001")?;
    let records = q
        .query_map(params![personal, bot, agent_key], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<u64>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, Option<i64>>(10)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if records.len() > 1000 {
        return Err(invalid());
    }
    let mut out = Vec::new();
    for (
        id,
        key,
        resource,
        revision,
        recipient,
        expires,
        m_owner,
        m_revision,
        m_status,
        p_kind,
        p_revision,
    ) in records
    {
        let kind = match key.as_str() {
            "memory" => Kind::Memory,
            "goal" => Kind::Goal,
            "preference" => Kind::Preference,
            _ => return Err(invalid()),
        };
        if id <= 0
            || resource <= 0
            || revision <= 0
            || recipient < 0
            || expires.is_some_and(|v| v == 0 || kind != Kind::Memory)
        {
            return Err(invalid());
        }
        let (owner, current_revision, available) = if kind == Kind::Memory {
            let owner = m_owner.as_deref().and_then(|s| {
                if s == "user" {
                    Some(Owner::User)
                } else {
                    let id = s.strip_prefix("agent:")?.parse::<i64>().ok()?;
                    (id >= 0 && s == format!("agent:{id}")).then_some(Owner::Agent(id))
                }
            });
            (owner, m_revision, m_status.as_deref() == Some("accepted"))
        } else {
            (
                Some(Owner::User),
                p_revision,
                p_kind.as_deref() == Some(kind.key()),
            )
        };
        if current_revision.is_some_and(|v| v <= 0) {
            return Err(invalid());
        }
        let owner_available = match owner {
            Some(Owner::User) => true,
            Some(Owner::Agent(id)) => id != recipient && exists(c, id)?,
            None => false,
        };
        let state = if !owner_available
            || !available
            || current_revision != Some(revision)
            || !exists(c, recipient)?
        {
            GrantState::Unavailable
        } else if expires.is_some_and(|v| now >= v) {
            GrantState::Expired
        } else {
            let r = Resource {
                kind,
                id: resource,
                revision,
                owner: owner.ok_or_else(invalid)?,
            };
            if grant_id_at(c, &r, recipient, now)? == Some(id) {
                GrantState::Active
            } else {
                GrantState::Unavailable
            }
        };
        out.push(GrantMetadata {
            id,
            kind,
            resource,
            revision,
            current_revision,
            owner,
            recipient,
            expires,
            state,
        });
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_grant_inventory_scope_expiry_and_orphans() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);INSERT INTO bots VALUES(0),(1),(2);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO chats VALUES(10,0),(11,1),(12,2);CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);CREATE TABLE memories(id INTEGER PRIMARY KEY,owner TEXT,revision INTEGER,status TEXT,body TEXT);INSERT INTO memories VALUES(1,'agent:0',2,'accepted','PRIVATE SOURCE'),(2,'agent:1',1,'accepted','PRIVATE INCOMING'),(3,'user',1,'accepted','PRIVATE USER'),(4,'agent:2',1,'deleted','PRIVATE REMOVED');CREATE TABLE personal_context(id INTEGER PRIMARY KEY,kind TEXT,revision INTEGER,body TEXT);INSERT INTO personal_context VALUES(1,'goal',1,'PRIVATE GOAL'),(2,'preference',2,'PRIVATE PREFERENCE');").unwrap();
        let tx = c.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.execute_batch("INSERT INTO context_read_grants(grant_id,kind,resource_id,revision,bot_id,expires_at) VALUES(1,'memory',1,2,1,NULL),(2,'memory',2,1,0,100),(3,'memory',3,1,0,NULL),(4,'goal',1,1,2,NULL),(5,'preference',2,1,0,NULL),(6,'memory',99,1,0,NULL),(7,'memory',4,1,1,NULL),(8,'memory',1,1,2,NULL);").unwrap();
        let a = inventory(&tx, 0, 10, Owner::Agent(0), 100).unwrap();
        assert_eq!(
            a.iter().map(|g| (g.id, g.state)).collect::<Vec<_>>(),
            [
                (1, GrantState::Active),
                (2, GrantState::Expired),
                (3, GrantState::Active),
                (5, GrantState::Unavailable),
                (6, GrantState::Unavailable),
                (8, GrantState::Unavailable)
            ]
        );
        assert_eq!(a.iter().find(|g| g.id == 6).unwrap().owner, None);
        assert!(!format!("{a:?}").contains("PRIVATE"));
        assert_eq!(
            inventory(&tx, 0, 10, Owner::User, 100)
                .unwrap()
                .iter()
                .map(|g| g.id)
                .collect::<Vec<_>>(),
            [3, 4, 5]
        );
        assert_eq!(
            inventory(&tx, 1, 11, Owner::Agent(1), 99)
                .unwrap()
                .iter()
                .map(|g| (g.id, g.state))
                .collect::<Vec<_>>(),
            [
                (1, GrantState::Active),
                (2, GrantState::Active),
                (7, GrantState::Unavailable)
            ]
        );
        assert!(inventory(&tx, 0, 11, Owner::Agent(0), 100).is_err());
        assert!(inventory(&tx, 0, 10, Owner::Agent(1), 100).is_err());
        tx.execute("INSERT INTO archived_conversations VALUES(10)", [])
            .unwrap();
        assert!(inventory(&tx, 0, 10, Owner::User, 100).is_err());
        assert_eq!(
            tx.query_row("SELECT count(*) FROM context_read_grants", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            8
        );
        tx.commit().unwrap();
    }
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
