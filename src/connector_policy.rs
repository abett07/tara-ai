//! Local agent-level MCP access fence. Eligibility is never execution approval.
use crate::{
    connector_capability_meta::{self, CapabilityAccess, ConnectorCapability},
    connector_scope_review::{self, Scope},
    runs::{self, Operation, Status},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
const SCOPES: [Scope<'static>; 2] = [
    Scope {
        id: "local-mcp:discover",
        access: CapabilityAccess::Read,
    },
    Scope {
        id: "local-mcp:invoke",
        access: CapabilityAccess::Write,
    },
];
pub fn catalog() -> [ConnectorCapability<'static>; 2] {
    [
        ConnectorCapability {
            stable_id: "local-mcp.discovery",
            display_name: "Discover local MCP tools",
            access: CapabilityAccess::Read,
            scopes: &["local-mcp:discover"],
            description: "List tool definitions from an explicitly reviewed trusted loopback endpoint.",
        },
        ConnectorCapability {
            stable_id: "local-mcp.invocation",
            display_name: "Invoke local MCP tools",
            access: CapabilityAccess::Write,
            scopes: &["local-mcp:invoke"],
            description: "Review exact tool definition and arguments. Invocation is conservatively treated as potentially side-effecting.",
        },
    ]
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_mcp_policy(bot_id INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1))); CREATE TABLE IF NOT EXISTS local_operation_policy(bot_id INTEGER NOT NULL,operation TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,operation)); CREATE TABLE IF NOT EXISTS local_mcp_endpoint_policy(bot_id INTEGER NOT NULL,endpoint TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,endpoint)); CREATE TABLE IF NOT EXISTS local_mcp_tool_policy(bot_id INTEGER NOT NULL,endpoint TEXT NOT NULL,name TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,endpoint,name)); CREATE TABLE IF NOT EXISTS local_delegate_recipient_policy(bot_id INTEGER NOT NULL,recipient INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,recipient)); CREATE TABLE IF NOT EXISTS local_website_host_policy(bot_id INTEGER NOT NULL,host TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,host)); CREATE TABLE IF NOT EXISTS local_library_read_policy(bot_id INTEGER NOT NULL,library_id INTEGER NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,library_id)); CREATE TABLE IF NOT EXISTS local_launcher_policy(bot_id INTEGER NOT NULL,launcher TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,launcher));")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub bot: i64,
    pub revision: i64,
    pub blocked: bool,
}
pub fn get(c: &Connection, bot: i64) -> rusqlite::Result<Policy> {
    if bot < 0 {
        return Err(invalid());
    }
    c.query_row(
        "SELECT revision,blocked FROM local_mcp_policy WHERE bot_id=?",
        [bot],
        |r| {
            let revision: i64 = r.get(0)?;
            let blocked: i64 = r.get(1)?;
            if revision <= 0 || !(0..=1).contains(&blocked) {
                return Err(invalid());
            }
            Ok(Policy {
                bot,
                revision,
                blocked: blocked == 1,
            })
        },
    )
    .optional()
    .map(|v| {
        v.unwrap_or(Policy {
            bot,
            revision: 0,
            blocked: false,
        })
    })
}
/// Restriction layer for registered tool proposals only. It cannot grant a
/// capability or relax the existing global, connector, or exact-run gates.
pub const RESTRICTABLE: [Operation; 7] = [
    Operation::ReadLibrary,
    Operation::OpenWebsite,
    Operation::FetchWebsite,
    Operation::OpenApp,
    Operation::McpList,
    Operation::McpCall,
    Operation::Delegate,
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperationPolicy {
    pub bot: i64,
    pub operation: Operation,
    pub revision: i64,
    pub blocked: bool,
}
pub fn operation_policy(
    c: &Connection,
    bot: i64,
    op: Operation,
) -> rusqlite::Result<OperationPolicy> {
    if bot < 0 || !RESTRICTABLE.contains(&op) {
        return Err(invalid());
    }
    c.query_row(
        "SELECT revision,blocked FROM local_operation_policy WHERE bot_id=? AND operation=?",
        params![bot, op.key()],
        |r| {
            let revision: i64 = r.get(0)?;
            let blocked: i64 = r.get(1)?;
            if revision <= 0 || !(0..=1).contains(&blocked) {
                return Err(invalid());
            }
            Ok(OperationPolicy {
                bot,
                operation: op,
                revision,
                blocked: blocked == 1,
            })
        },
    )
    .optional()
    .map(|v| {
        v.unwrap_or(OperationPolicy {
            bot,
            operation: op,
            revision: 0,
            blocked: false,
        })
    })
}
pub fn operation_policies(c: &Connection, bot: i64) -> rusqlite::Result<Vec<OperationPolicy>> {
    RESTRICTABLE
        .into_iter()
        .map(|op| operation_policy(c, bot, op))
        .collect()
}
pub fn permits(c: &Connection, bot: i64, op: Operation) -> rusqlite::Result<bool> {
    if RESTRICTABLE.contains(&op) && operation_policy(c, bot, op)?.blocked {
        return Ok(false);
    }
    if matches!(op, Operation::McpList | Operation::McpCall) {
        return Ok(!get(c, bot)?.blocked);
    }
    Ok(true)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointPolicy {
    pub bot: i64,
    pub endpoint: String,
    pub revision: i64,
    pub blocked: bool,
}
fn canonical_endpoint(raw: &str) -> rusqlite::Result<String> {
    crate::tools::mcp_endpoint(Operation::McpList, raw).ok_or_else(invalid)
}
pub fn endpoint_policy(c: &Connection, bot: i64, raw: &str) -> rusqlite::Result<EndpointPolicy> {
    if bot < 0 {
        return Err(invalid());
    }
    let endpoint = canonical_endpoint(raw)?;
    let stored: Option<(i64, i64)> = c
        .query_row(
            "SELECT revision,blocked FROM local_mcp_endpoint_policy WHERE bot_id=? AND endpoint=?",
            params![bot, endpoint],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (revision, blocked) = match stored {
        None => (0, false),
        Some((rev, b)) if rev > 0 && (0..=1).contains(&b) => (rev, b == 1),
        _ => return Err(invalid()),
    };
    Ok(EndpointPolicy {
        bot,
        endpoint,
        revision,
        blocked,
    })
}
pub fn endpoint_policies(c: &Connection, bot: i64) -> rusqlite::Result<Vec<EndpointPolicy>> {
    let mut q = c.prepare(
        "SELECT endpoint FROM local_mcp_endpoint_policy WHERE bot_id=? ORDER BY endpoint LIMIT 65",
    )?;
    let endpoints = q
        .query_map([bot], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if endpoints.len() > 64 {
        return Err(invalid());
    }
    endpoints
        .into_iter()
        .map(|raw| {
            let p = endpoint_policy(c, bot, &raw)?;
            if p.endpoint != raw || p.revision == 0 {
                return Err(invalid());
            }
            Ok(p)
        })
        .collect()
}
/// Narrow, additive restriction. Does not replace the operation or MCP policy.
pub fn permits_payload(
    c: &Connection,
    bot: i64,
    op: Operation,
    raw: &str,
) -> rusqlite::Result<bool> {
    if !permits(c, bot, op)? {
        return Ok(false);
    }
    if op == Operation::ReadLibrary {
        let Some(id) = library_identity(raw) else {
            return Ok(false);
        };
        return match library_policy(c, bot, id) {
            Ok(p) => Ok(!p.blocked),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
            Err(e) => Err(e),
        };
    }
    if op == Operation::OpenApp {
        if crate::tools::app_id(raw).is_none() {
            return Ok(false);
        }
        return Ok(!launcher_policies(c, bot)?
            .iter()
            .any(|p| p.launcher == raw && p.blocked));
    }
    if matches!(op, Operation::OpenWebsite | Operation::FetchWebsite) {
        let Some(host) = crate::tools::website_host(op, raw) else {
            return Ok(false);
        };
        return Ok(!website_policies(c, bot)?
            .iter()
            .any(|p| p.host == host && p.blocked));
    }
    if op == Operation::Delegate {
        let Some((recipient, chat)) = crate::tools::delegate_identity(raw) else {
            return Ok(false);
        };
        return permits_recipient(c, bot, recipient, chat);
    }
    if !matches!(op, Operation::McpList | Operation::McpCall) {
        return Ok(true);
    }
    let Some(ep) = crate::tools::mcp_endpoint(op, raw) else {
        return Ok(false);
    };
    // Validate inventory so malformed stored identities cannot silently bypass
    // a restriction. Bounded to 64 historical destinations per agent.
    if endpoint_policies(c, bot)?
        .iter()
        .any(|p| p.endpoint == ep && p.blocked)
    {
        return Ok(false);
    }
    if op == Operation::McpCall {
        let Some((url, name)) = crate::tools::mcp_identity(raw) else {
            return Ok(false);
        };
        return Ok(!tool_policies(c, bot)?
            .iter()
            .any(|p| p.endpoint == url && p.name == name && p.blocked));
    }
    Ok(true)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherPolicy {
    pub bot: i64,
    pub launcher: String,
    pub revision: i64,
    pub blocked: bool,
}
const LAUNCHERS: [&str; 3] = ["calculator", "text-editor", "files"];
pub fn launcher_policies(c: &Connection, bot: i64) -> rusqlite::Result<Vec<LauncherPolicy>> {
    if bot < 0 {
        return Err(invalid());
    }
    let mut q=c.prepare("SELECT launcher,revision,blocked FROM local_launcher_policy WHERE bot_id=? ORDER BY launcher LIMIT 4")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > LAUNCHERS.len()
        || rows.iter().any(|(key, rev, blocked)| {
            !LAUNCHERS.contains(&key.as_str())
                || crate::tools::app_id(key).is_none()
                || *rev <= 0
                || !(0..=1).contains(blocked)
        })
    {
        return Err(invalid());
    }
    Ok(LAUNCHERS
        .into_iter()
        .map(|key| {
            let (revision, blocked) = rows
                .iter()
                .find(|(k, _, _)| k == key)
                .map(|(_, r, b)| (*r, *b == 1))
                .unwrap_or((0, false));
            LauncherPolicy {
                bot,
                launcher: key.into(),
                revision,
                blocked,
            }
        })
        .collect())
}
pub fn toggle_launcher(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    p: &LauncherPolicy,
) -> rusqlite::Result<usize> {
    if p.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || !launcher_policies(tx, bot)?.contains(p)
    {
        return Err(invalid());
    }
    let revision = p.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_launcher_policy VALUES(?,?,?,?) ON CONFLICT(bot_id,launcher) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,p.launcher,revision,!p.blocked])?;
    let mut q=tx.prepare("SELECT id,status FROM agent_runs WHERE bot_id=? AND operation='open_app' AND payload=? AND status IN ('awaiting','approved')")?;
    let rows = q
        .query_map(params![bot, p.launcher], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, status) in &rows {
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Local launcher restriction changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, *id, next.key())?;
        crate::plans::terminal(tx, *id, next)?;
    }
    Ok(rows.len())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebsitePolicy {
    pub bot: i64,
    pub host: String,
    pub revision: i64,
    pub blocked: bool,
}
fn canonical_host(raw: &str) -> rusqlite::Result<String> {
    let url = crate::tools::website(raw).ok_or_else(invalid)?;
    if url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port().is_some()
    {
        return Err(invalid());
    }
    crate::tools::website_host(Operation::OpenWebsite, raw).ok_or_else(invalid)
}
pub fn website_policy(c: &Connection, bot: i64, raw: &str) -> rusqlite::Result<WebsitePolicy> {
    if bot < 0 {
        return Err(invalid());
    }
    let host = canonical_host(raw)?;
    let stored: Option<(i64, i64)> = c
        .query_row(
            "SELECT revision,blocked FROM local_website_host_policy WHERE bot_id=? AND host=?",
            params![bot, host],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (revision, blocked) = match stored {
        None => (0, false),
        Some((r, b)) if r > 0 && (0..=1).contains(&b) => (r, b == 1),
        _ => return Err(invalid()),
    };
    Ok(WebsitePolicy {
        bot,
        host,
        revision,
        blocked,
    })
}
pub fn website_policies(c: &Connection, bot: i64) -> rusqlite::Result<Vec<WebsitePolicy>> {
    let mut q = c.prepare(
        "SELECT host FROM local_website_host_policy WHERE bot_id=? ORDER BY host LIMIT 65",
    )?;
    let rows = q
        .query_map([bot], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Err(invalid());
    }
    rows.into_iter()
        .map(|host| {
            let p = website_policy(c, bot, &format!("https://{host}/"))?;
            if p.host != host || p.revision == 0 {
                return Err(invalid());
            }
            Ok(p)
        })
        .collect()
}
pub fn toggle_website(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    p: &WebsitePolicy,
) -> rusqlite::Result<usize> {
    if p.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || website_policy(tx, bot, &format!("https://{}/", p.host))? != *p
    {
        return Err(invalid());
    }
    let rows = website_policies(tx, bot)?;
    if p.revision == 0 && rows.len() >= 64 {
        return Err(invalid());
    }
    let revision = p.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_website_host_policy VALUES(?,?,?,?) ON CONFLICT(bot_id,host) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,p.host,revision,!p.blocked])?;
    let mut q=tx.prepare("SELECT id,operation,payload,status FROM agent_runs WHERE bot_id=? AND operation IN ('open_website','fetch_website') AND status IN ('awaiting','approved')")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut changed = 0;
    for (id, op, raw, status) in rows {
        if crate::tools::website_host(Operation::parse(&op)?, &raw).as_ref() != Some(&p.host) {
            continue;
        }
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Local website host restriction changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, id, next.key())?;
        crate::plans::terminal(tx, id, next)?;
        changed += 1;
    }
    Ok(changed)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipientPolicy {
    pub bot: i64,
    pub recipient: i64,
    pub revision: i64,
    pub blocked: bool,
}
pub fn recipient_policy(
    c: &Connection,
    bot: i64,
    recipient: i64,
) -> rusqlite::Result<RecipientPolicy> {
    if bot < 0 || recipient < 0 || bot == recipient {
        return Err(invalid());
    }
    let stored:Option<(i64,i64)>=c.query_row("SELECT revision,blocked FROM local_delegate_recipient_policy WHERE bot_id=? AND recipient=?",params![bot,recipient],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let (revision, blocked) = match stored {
        None => (0, false),
        Some((r, b)) if r > 0 && (0..=1).contains(&b) => (r, b == 1),
        _ => return Err(invalid()),
    };
    Ok(RecipientPolicy {
        bot,
        recipient,
        revision,
        blocked,
    })
}
pub fn permits_recipient(
    c: &Connection,
    bot: i64,
    recipient: i64,
    chat: i64,
) -> rusqlite::Result<bool> {
    if bot == recipient
        || !permits(c, bot, Operation::Delegate)?
        || !runs::owner_exists(c, recipient, chat)?
    {
        return Ok(false);
    }
    Ok(!recipient_policy(c, bot, recipient)?.blocked)
}
pub fn toggle_recipient(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    p: &RecipientPolicy,
) -> rusqlite::Result<usize> {
    if p.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?)",
            [p.recipient],
            |r| r.get::<_, bool>(0),
        )?
        || recipient_policy(tx, bot, p.recipient)? != *p
    {
        return Err(invalid());
    }
    if p.revision == 0
        && tx.query_row(
            "SELECT count(*) FROM local_delegate_recipient_policy WHERE bot_id=?",
            [bot],
            |r| r.get::<_, i64>(0),
        )? >= 64
    {
        return Err(invalid());
    }
    let revision = p.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_delegate_recipient_policy VALUES(?,?,?,?) ON CONFLICT(bot_id,recipient) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,p.recipient,revision,!p.blocked])?;
    let mut q=tx.prepare("SELECT id,payload,status FROM agent_runs WHERE bot_id=? AND operation='delegate' AND status IN ('awaiting','approved')")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut changed = 0;
    for (id, raw, status) in rows {
        if !crate::tools::delegate_identity(&raw).is_some_and(|(r, _)| r == p.recipient) {
            continue;
        }
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Local delegation recipient restriction changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, id, next.key())?;
        crate::plans::terminal(tx, id, next)?;
        changed += 1;
    }
    // Disable automatic progression for the source's affected dependency batches
    // on either transition. No silent resumption after restoring eligibility.
    crate::team_batches::hold_recipient(tx, bot, p.recipient)?;
    Ok(changed)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolPolicy {
    pub bot: i64,
    pub endpoint: String,
    pub name: String,
    pub revision: i64,
    pub blocked: bool,
}
pub fn tool_policy(
    c: &Connection,
    bot: i64,
    raw: &str,
    name: &str,
) -> rusqlite::Result<ToolPolicy> {
    if bot < 0 || !crate::tools::valid_tool_name(name) {
        return Err(invalid());
    }
    let endpoint = canonical_endpoint(raw)?;
    let stored:Option<(i64,i64)>=c.query_row("SELECT revision,blocked FROM local_mcp_tool_policy WHERE bot_id=? AND endpoint=? AND name=?",params![bot,endpoint,name],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let (revision, blocked) = match stored {
        None => (0, false),
        Some((r, b)) if r > 0 && (0..=1).contains(&b) => (r, b == 1),
        _ => return Err(invalid()),
    };
    Ok(ToolPolicy {
        bot,
        endpoint,
        name: name.into(),
        revision,
        blocked,
    })
}
pub fn tool_policies(c: &Connection, bot: i64) -> rusqlite::Result<Vec<ToolPolicy>> {
    let mut q=c.prepare("SELECT endpoint,name FROM local_mcp_tool_policy WHERE bot_id=? ORDER BY endpoint,name LIMIT 65")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 64 {
        return Err(invalid());
    }
    rows.into_iter()
        .map(|(ep, name)| {
            let p = tool_policy(c, bot, &ep, &name)?;
            if p.endpoint != ep || p.revision == 0 {
                return Err(invalid());
            }
            Ok(p)
        })
        .collect()
}
pub fn toggle_tool(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &ToolPolicy,
) -> rusqlite::Result<usize> {
    if expected.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || tool_policy(tx, bot, &expected.endpoint, &expected.name)? != *expected
    {
        return Err(invalid());
    }
    if expected.revision == 0 && tool_policies(tx, bot)?.len() >= 64 {
        return Err(invalid());
    }
    let revision = expected.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_mcp_tool_policy VALUES(?,?,?,?,?) ON CONFLICT(bot_id,endpoint,name) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,expected.endpoint,expected.name,revision,!expected.blocked])?;
    let mut q=tx.prepare("SELECT id,payload,status FROM agent_runs WHERE bot_id=? AND operation='mcp_call' AND status IN ('awaiting','approved')")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut changed = 0;
    for (id, raw, status) in rows {
        if !crate::tools::mcp_identity(&raw)
            .is_some_and(|(ep, name)| ep == expected.endpoint && name == expected.name)
        {
            continue;
        }
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Local MCP tool restriction changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, id, next.key())?;
        crate::plans::terminal(tx, id, next)?;
        changed += 1;
    }
    Ok(changed)
}

pub fn toggle_endpoint(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &EndpointPolicy,
) -> rusqlite::Result<usize> {
    if expected.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || endpoint_policy(tx, bot, &expected.endpoint)? != *expected
    {
        return Err(invalid());
    }
    let existing = endpoint_policies(tx, bot)?;
    if expected.revision == 0 && existing.len() >= 64 {
        return Err(invalid());
    }
    let next = expected.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_mcp_endpoint_policy VALUES(?,?,?,?) ON CONFLICT(bot_id,endpoint) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,expected.endpoint,next,!expected.blocked])?;
    let mut q=tx.prepare("SELECT id,operation,payload,status FROM agent_runs WHERE bot_id=? AND operation IN ('mcp_list','mcp_call') AND status IN ('awaiting','approved')")?;
    let pending = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut changed = 0;
    for (id, op, raw, status) in pending {
        let op = if op == "mcp_list" {
            Operation::McpList
        } else {
            Operation::McpCall
        };
        if crate::tools::mcp_endpoint(op, &raw).as_deref() != Some(expected.endpoint.as_str()) {
            continue;
        }
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Local MCP endpoint restriction changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, id, next.key())?;
        crate::plans::terminal(tx, id, next)?;
        changed += 1;
    }
    Ok(changed)
}
pub fn toggle_operation(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: OperationPolicy,
) -> rusqlite::Result<usize> {
    if expected.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || operation_policy(tx, bot, expected.operation)? != expected
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let next = expected.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_operation_policy VALUES(?,?,?,?) ON CONFLICT(bot_id,operation) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,expected.operation.key(),next,!expected.blocked])?;
    if expected.blocked {
        return Ok(0);
    }
    let mut q=tx.prepare("SELECT id,status FROM agent_runs WHERE bot_id=? AND operation=? AND status IN ('awaiting','approved')")?;
    let pending = q
        .query_map(params![bot, expected.operation.key()], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, status) in &pending {
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Operation restricted; fresh proposal required after restoration.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, *id, next.key())?;
        crate::plans::terminal(tx, *id, next)?;
    }
    Ok(pending.len())
}
pub fn review(
    policy: Policy,
) -> Result<connector_scope_review::ScopeReview<'static>, &'static str> {
    for c in catalog() {
        connector_capability_meta::validate_capability(&c)?;
    }
    if policy.blocked {
        connector_scope_review::review_scopes(&[], &SCOPES, &SCOPES)
    } else {
        connector_scope_review::review_scopes(&SCOPES, &[], &SCOPES)
    }
}
pub fn toggle(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Policy,
) -> rusqlite::Result<usize> {
    if expected.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || get(tx, bot)? != expected
        || review(expected).is_err()
    {
        return Err(invalid());
    }
    let next = expected.revision.checked_add(1).ok_or_else(invalid)?;
    tx.execute("INSERT INTO local_mcp_policy VALUES(?,?,?) ON CONFLICT(bot_id) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,next,!expected.blocked])?;
    if expected.blocked {
        return Ok(0);
    }
    let mut q=tx.prepare("SELECT id,status FROM agent_runs WHERE bot_id=? AND operation IN ('mcp_list','mcp_call') AND status IN ('awaiting','approved')")?;
    let pending = q
        .query_map([bot], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, status) in &pending {
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Local MCP access blocked; fresh proposal required after restoration.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, *id, next.key())?;
        crate::plans::terminal(tx, *id, next)?;
    }
    Ok(pending.len())
}

// Scope is one imported text identity and the registered ReadLibrary operation.
// Display, explicit user attachment and other reviewed workflows are separate.
pub(crate) fn library_identity(raw: &str) -> Option<i64> {
    if let Ok(id) = raw.parse::<i64>() {
        return (id > 0).then_some(id);
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Snapshot {
        id: i64,
        name: String,
        sha256: String,
    }
    let v: Snapshot = serde_json::from_str(raw).ok()?;
    (v.id > 0
        && !v.name.is_empty()
        && v.sha256.len() == 64
        && v.sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(v.id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryPolicy {
    pub bot: i64,
    pub id: i64,
    pub name: String,
    pub sha256: String,
    pub revision: i64,
    pub blocked: bool,
}
pub fn library_policy(c: &Connection, bot: i64, id: i64) -> rusqlite::Result<LibraryPolicy> {
    if bot < 0 || id <= 0 {
        return Err(invalid());
    }
    let (name, body): (String, Vec<u8>) = c.query_row(
        "SELECT name,body FROM local_library WHERE bot_id=? AND id=? AND kind='text'",
        params![bot, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if name.is_empty()
        || name.len() > 480
        || body.len() > crate::library::MAX_TEXT
        || std::str::from_utf8(&body).is_err()
    {
        return Err(invalid());
    }
    let row:Option<(i64,i64)>=c.query_row("SELECT revision,blocked FROM local_library_read_policy WHERE bot_id=? AND library_id=?",params![bot,id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let (revision, blocked) = match row {
        None => (0, false),
        Some((rev, b)) if rev > 0 && matches!(b, 0 | 1) => (rev, b == 1),
        _ => return Err(invalid()),
    };
    Ok(LibraryPolicy {
        bot,
        id,
        name,
        sha256: crate::library::digest(&body),
        revision,
        blocked,
    })
}
pub fn toggle_library(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    p: &LibraryPolicy,
) -> rusqlite::Result<usize> {
    if p.bot != bot
        || !runs::owner_exists(tx, bot, chat)?
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
        || library_policy(tx, bot, p.id)? != *p
    {
        return Err(invalid());
    }
    let rev = p.revision.checked_add(1).ok_or_else(invalid)?;
    // Bounded active inventory: deletion retires the restriction with the non-reusable ID.
    tx.execute("DELETE FROM local_library_read_policy WHERE bot_id=? AND NOT EXISTS(SELECT 1 FROM local_library WHERE id=library_id AND bot_id=local_library_read_policy.bot_id)",[bot])?;
    tx.execute("INSERT INTO local_library_read_policy VALUES(?,?,?,?) ON CONFLICT(bot_id,library_id) DO UPDATE SET revision=excluded.revision,blocked=excluded.blocked",params![bot,p.id,rev,!p.blocked])?;
    let mut q=tx.prepare("SELECT id,payload,status FROM agent_runs WHERE bot_id=? AND operation='read_library' AND status IN ('awaiting','approved')")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut count = 0;
    for (id, raw, status) in rows {
        if library_identity(&raw) != Some(p.id) {
            continue;
        }
        let next = if status == "approved" {
            Status::Revoked
        } else {
            Status::Cancelled
        };
        if tx.execute("UPDATE agent_runs SET status=?,error='Local imported text read restriction changed; fresh proposal required.' WHERE id=? AND bot_id=? AND status=?",params![next.key(),id,bot,status])?!=1{return Err(invalid());}
        runs::event(tx, id, next.key())?;
        crate::plans::terminal(tx, id, next)?;
        count += 1;
    }
    Ok(count)
}
