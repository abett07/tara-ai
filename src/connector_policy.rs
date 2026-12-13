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
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_mcp_policy(bot_id INTEGER PRIMARY KEY,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1))); CREATE TABLE IF NOT EXISTS local_operation_policy(bot_id INTEGER NOT NULL,operation TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),blocked INTEGER NOT NULL CHECK(blocked IN(0,1)),PRIMARY KEY(bot_id,operation));")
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
