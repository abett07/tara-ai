//! Bounded Composio-shaped catalog and local MCP review adapter.
//!
//! This is a synthetic/direct-tool subset, not live Composio support. Approval,
//! claim exclusivity, leases, pause, cancellation and outcomes belong to the
//! existing shared run/worker tables. No separate approval or claim authority,
//! OAuth grant inference, credential storage, transport or automatic replay.
use crate::runs::{self, Operation, Run, Status};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MAX_TOOLS: usize = 200;
pub const MAX_CATALOG_BYTES: usize = 1024 * 1024;
pub const MAX_SCHEMA_BYTES: usize = 64 * 1024;
pub const MAX_ARGUMENTS_BYTES: usize = 64 * 1024;
pub const MAX_RECEIPT_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Toolkit {
    Gmail,
    Slack,
    Calendar,
    Docs,
    Notion,
}
impl Toolkit {
    pub fn all() -> [Self; 5] {
        [
            Self::Gmail,
            Self::Slack,
            Self::Calendar,
            Self::Docs,
            Self::Notion,
        ]
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Gmail => "Gmail",
            Self::Slack => "Slack",
            Self::Calendar => "Google Calendar",
            Self::Docs => "Google Docs",
            Self::Notion => "Notion",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}
// Exact reviewed synthetic operation set. A prefix/GET/LIST token never grants access.
// These fixture names do not assert current upstream support or live authorization.
fn operation(name: &str) -> Option<(Toolkit, Access)> {
    use Access::{Read, Write};
    use Toolkit::*;
    Some(match name {
        "GMAIL_FETCH_EMAILS" => (Gmail, Read),
        "GMAIL_SEND_EMAIL" => (Gmail, Write),
        "SLACK_LIST_CHANNELS" => (Slack, Read),
        "SLACK_SEND_MESSAGE" => (Slack, Write),
        "GOOGLECALENDAR_EVENTS_LIST" => (Calendar, Read),
        "GOOGLECALENDAR_CREATE_EVENT" => (Calendar, Write),
        "GOOGLEDOCS_GET_DOCUMENT" => (Docs, Read),
        "GOOGLEDOCS_CREATE_DOCUMENT" => (Docs, Write),
        "NOTION_SEARCH" => (Notion, Read),
        "NOTION_CREATE_PAGE" => (Notion, Write),
        _ => return None,
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolDefinition {
    name: String,
    raw: Value,
    digest: String,
    toolkit: Toolkit,
    access: Access,
}
impl ToolDefinition {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn access(&self) -> Access {
        self.access
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    tools: Vec<ToolDefinition>,
    digest: String,
}
impl Catalog {
    pub fn tool(&self, name: &str) -> Option<&ToolDefinition> {
        self.tools.iter().find(|t| t.name == name)
    }
    pub fn tools(&self) -> &[ToolDefinition] {
        &self.tools
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn for_toolkit(&self, t: Toolkit) -> impl Iterator<Item = &ToolDefinition> {
        self.tools.iter().filter(move |v| v.toolkit == t)
    }
}
fn bounded(value: &Value, max: usize) -> Result<Vec<u8>, &'static str> {
    let encoded = serde_json::to_vec(value).map_err(|_| "invalid JSON")?;
    if encoded.len() > max {
        return Err("JSON exceeds bound");
    }
    Ok(encoded)
}
// Deliberately small JSON-schema subset. Unsupported constraints fail closed;
// they are never silently ignored. Unknown arguments are denied even if omitted
// additionalProperties would otherwise permit them in general JSON Schema.
fn schema(schema: &Value) -> Result<(), &'static str> {
    let root = schema.as_object().ok_or("schema must be an object")?;
    if root
        .keys()
        .any(|k| !["type", "properties", "required", "additionalProperties"].contains(&k.as_str()))
        || schema["type"] != "object"
        || root
            .get("additionalProperties")
            .is_some_and(|v| v != &Value::Bool(false))
    {
        return Err("unsupported schema");
    }
    if let Some(p) = root.get("properties") {
        let p = p.as_object().ok_or("properties must be an object")?;
        if p.len() > 32
            || p.iter().any(|(k, v)| {
                k.is_empty()
                    || k.len() > 80
                    || !v
                        .as_object()
                        .is_some_and(|v| v.len() == 1 && matches!(v.get("type"), Some(t) if t == &json!("string") || t == &json!("integer")))
            })
        {
            return Err("unsupported property schema");
        }
    }
    if let Some(required) = root.get("required") {
        let required = required.as_array().ok_or("required must be an array")?;
        let mut seen = std::collections::HashSet::new();
        if required.len() > 32
            || required.iter().any(|v| {
                v.as_str().is_none_or(|k| {
                    !schema["properties"]
                        .as_object()
                        .is_some_and(|p| p.contains_key(k))
                        || !seen.insert(k)
                })
            })
        {
            return Err("invalid required properties");
        }
    }
    Ok(())
}
fn arguments(tool: &ToolDefinition, args: &Value) -> Result<(), &'static str> {
    bounded(args, MAX_ARGUMENTS_BYTES)?;
    let args = args.as_object().ok_or("arguments must be an object")?;
    if args.iter().any(|(k, v)| {
        let props = tool.raw["inputSchema"]["properties"].as_object();
        let kind = props.and_then(|p| p.get(k)).map(|s| s["type"].clone());
        match kind.as_ref().and_then(|t| t.as_str()) {
            Some("string") => !v.as_str().is_some_and(|v| v.len() <= 8192),
            Some("integer") => !v.as_i64().is_some_and(|n| (1..=100).contains(&n)),
            _ => true,
        }
    }) {
        return Err("unsupported argument or type");
    }
    if tool.raw["inputSchema"]["required"]
        .as_array()
        .is_some_and(|r| {
            r.iter()
                .any(|k| !args.contains_key(k.as_str().unwrap_or("")))
        })
    {
        return Err("required argument missing");
    }
    Ok(())
}
fn definition(raw: &Value) -> Result<ToolDefinition, &'static str> {
    let name = raw["name"].as_str().ok_or("tool name missing")?;
    let (toolkit, access) = operation(name).ok_or("tool is not in the exact reviewed set")?;
    let bytes = bounded(raw, MAX_SCHEMA_BYTES)?;
    if !crate::tools::valid_definition(raw) {
        return Err("unsupported tool definition");
    }
    schema(&raw["inputSchema"])?;
    if let Some(props) = raw["inputSchema"]["properties"].as_object() {
        for (k, v) in props {
            if v["type"] == "integer"
                && !(name == "GOOGLECALENDAR_EVENTS_LIST" && k == "max_results")
            {
                return Err("integer property outside exact calendar read");
            }
        }
    }
    Ok(ToolDefinition {
        name: name.into(),
        raw: raw.clone(),
        digest: crate::library::digest(&bytes),
        toolkit,
        access,
    })
}
fn envelope(value: &Value, id: u64) -> Result<&Value, &'static str> {
    let obj = value.as_object().ok_or("response is not an object")?;
    if obj.len() != 3
        || value["jsonrpc"] != "2.0"
        || value["id"].as_u64() != Some(id)
        || !obj.contains_key("result")
    {
        return Err("response identity or envelope mismatch");
    }
    Ok(&value["result"])
}
pub fn parse_tools_list(
    value: &Value,
    selected: &[Toolkit],
    request_id: u64,
) -> Result<Catalog, &'static str> {
    bounded(value, MAX_CATALOG_BYTES)?;
    if selected.is_empty()
        || selected.len() > 5
        || selected
            .iter()
            .enumerate()
            .any(|(i, t)| selected[..i].contains(t))
    {
        return Err("invalid toolkit selection");
    }
    let result = envelope(value, request_id)?;
    if !result
        .as_object()
        .is_some_and(|r| r.len() == 1 && r.contains_key("tools"))
    {
        return Err("unsupported discovery result or pagination");
    }
    let tools = result["tools"].as_array().ok_or("tools missing")?;
    if tools.is_empty() || tools.len() > MAX_TOOLS {
        return Err("tool count outside bound");
    }
    let mut parsed = Vec::new();
    let mut names = std::collections::HashSet::new();
    for raw in tools {
        let tool = definition(raw)?;
        if !names.insert(tool.name.clone()) {
            return Err("duplicate tool");
        }
        if selected.contains(&tool.toolkit) {
            parsed.push(tool);
        }
    }
    if parsed.is_empty() {
        return Err("no selected tools");
    }
    parsed.sort_by(|a, b| a.name.cmp(&b.name));
    let bytes = serde_json::to_vec(
        &parsed
            .iter()
            .map(|t| (&t.name, &t.digest))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| "catalog encoding failed")?;
    Ok(Catalog {
        tools: parsed,
        digest: crate::library::digest(&bytes),
    })
}

pub fn fixture_tools_list() -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 0,
        "result": {"tools": [
            {"name": "GMAIL_FETCH_EMAILS", "description": "Read bounded message metadata.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "additionalProperties": false}},
            {"name": "GMAIL_SEND_EMAIL", "description": "Send a reviewed message.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "body": {"type": "string"}}, "required": ["to", "body"], "additionalProperties": false}},
            {"name": "SLACK_LIST_CHANNELS", "description": "List visible channels.", "inputSchema": {"type": "object", "properties": {}}},
            {"name": "SLACK_SEND_MESSAGE", "description": "Send a reviewed channel message.", "inputSchema": {"type": "object", "properties": {"channel": {"type": "string"}, "text": {"type": "string"}}}},
            {"name": "GOOGLECALENDAR_EVENTS_LIST", "description": "List bounded calendar events.", "inputSchema": {"type": "object", "properties": {"calendar_id": {"type": "string"}, "max_results": {"type": "integer"}}, "required": ["calendar_id", "max_results"], "additionalProperties": false}},
            {"name": "GOOGLECALENDAR_CREATE_EVENT", "description": "Create a reviewed event.", "inputSchema": {"type": "object", "properties": {"summary": {"type": "string"}, "start": {"type": "string"}, "end": {"type": "string"}}}},
            {"name": "GOOGLEDOCS_GET_DOCUMENT", "description": "Read a bounded document.", "inputSchema": {"type": "object", "properties": {"documentId": {"type": "string"}}}},
            {"name": "GOOGLEDOCS_CREATE_DOCUMENT", "description": "Create a reviewed document.", "inputSchema": {"type": "object", "properties": {"title": {"type": "string"}}}},
            {"name": "NOTION_SEARCH", "description": "Search shared pages.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}}},
            {"name": "NOTION_CREATE_PAGE", "description": "Create a reviewed page.", "inputSchema": {"type": "object", "properties": {"parent": {"type": "string"}, "title": {"type": "string"}}}}
        ]}
    })
}

/// Fixture catalog for UI/preview use; no transport, credential or effect.
pub fn fixture_catalog() -> Result<Catalog, &'static str> {
    parse_tools_list(&fixture_tools_list(), &Toolkit::all(), 0)
}

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}

/// A reserved synthetic endpoint identity, never a socket destination.
/// Only this exact empty-argument catalog read is supported in the native fixture.
pub const OFFLINE_FIXTURE_ENDPOINT: &str = "http://127.0.0.1:1/mcp";
pub const OFFLINE_FIXTURE_TOOL: &str = "SLACK_LIST_CHANNELS";
pub fn offline_endpoint(op: Operation, raw: &str) -> bool {
    crate::tools::mcp_endpoint(op, raw).as_deref() == Some(OFFLINE_FIXTURE_ENDPOINT)
}
/// Exact Composio REST read identity. This is not an MCP endpoint and the
/// hosted connect.composio.dev/mcp route remains rejected: only the fixed
/// backend REST base, the one reviewed read tool, empty arguments and the
/// exact fixture definition are admitted through the shared queue.
pub const REST_ENDPOINT: &str = crate::composio_rest::REST_ENDPOINT;
pub const REST_READ_TOOL: &str = crate::composio_rest::READ_TOOL;
pub const REST_CALENDAR_TOOL: &str = crate::composio_rest::CALENDAR_READ_TOOL;
pub fn rest_endpoint(op: Operation, raw: &str) -> bool {
    crate::tools::mcp_endpoint(op, raw).as_deref() == Some(REST_ENDPOINT)
}
pub fn rest_definition_matches(name: &str, args: &Value, definition: Option<&Value>) -> bool {
    let exact = (name == REST_READ_TOOL && args == &json!({}))
        || (name == REST_CALENDAR_TOOL
            && args == &json!({"calendar_id": "primary", "max_results": 1}));
    if !exact {
        return false;
    }
    let Ok(catalog) = fixture_catalog() else {
        return false;
    };
    let Some(tool) = catalog.tool(name) else {
        return false;
    };
    definition == Some(&tool.raw)
}
pub fn rest_payload_allowed(op: Operation, raw: &str) -> bool {
    if op != Operation::McpCall {
        return false;
    }
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    let Some(o) = v.as_object() else { return false };
    o.len() == 4
        && v["endpoint"] == REST_ENDPOINT
        && rest_definition_matches(
            v["name"].as_str().unwrap_or(""),
            &v["arguments"],
            o.get("definition"),
        )
}
pub fn offline_payload_allowed(op: Operation, raw: &str) -> bool {
    if rest_endpoint(op, raw) {
        return rest_payload_allowed(op, raw);
    }
    if !offline_endpoint(op, raw) {
        return true;
    }
    if op != Operation::McpCall {
        return false;
    }
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    let Ok(catalog) = fixture_catalog() else {
        return false;
    };
    let Some(tool) = catalog.tool(OFFLINE_FIXTURE_TOOL) else {
        return false;
    };
    v == json!({"endpoint":OFFLINE_FIXTURE_ENDPOINT,"name":OFFLINE_FIXTURE_TOOL,
                "arguments":{},"definition":tool.raw})
}
pub fn finish_offline_read(
    c: &mut Connection,
    run: &Run,
    claim: &str,
    now: u64,
) -> rusqlite::Result<()> {
    if !offline_endpoint(run.operation, &run.payload)
        || !offline_payload_allowed(run.operation, &run.payload)
    {
        return Err(invalid());
    }
    let scope = CallScope::from_running(c, run, claim, now)?;
    let response = json!({"jsonrpc":"2.0","id":scope.request_id(),
      "result":{"isError":false,"content":[{"type":"text","text":"Synthetic fixture: one local example channel. No account, network, or real Slack data."}]}});
    finish(c, scope, &response, now)?;
    Ok(())
}
fn call_definition(run: &Run) -> Result<(ToolDefinition, Value), &'static str> {
    if run.operation != Operation::McpCall || !crate::tools::valid(Operation::McpCall, &run.payload)
    {
        return Err("not a supported shared MCP call");
    }
    let v: Value = serde_json::from_str(&run.payload).map_err(|_| "invalid call payload")?;
    let tool = definition(&v["definition"])?;
    if v["name"] != tool.name {
        return Err("definition name mismatch");
    }
    arguments(&tool, &v["arguments"])?;
    Ok((tool, v))
}
/// Propose only through the existing exact shared run store. This does not
/// approve, dispatch, register an OAuth grant, or contact the endpoint. The
/// existing endpoint parser continues to permit loopback HTTP /mcp only.
pub fn propose(
    c: &mut Connection,
    owner: i64,
    chat: i64,
    catalog: &Catalog,
    tool: &str,
    args: &Value,
    endpoint: &str,
) -> rusqlite::Result<Run> {
    let def = catalog.tool(tool).ok_or_else(invalid)?;
    arguments(def, args).map_err(|_| invalid())?;
    let payload =
        json!({"endpoint":endpoint,"name":tool,"arguments":args,"definition":def.raw}).to_string();
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if owner < 0
        || chat <= 0
        || tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    let run = runs::insert_proposal(&tx, owner, chat, Operation::McpCall, &payload, None)?;
    tx.commit()?;
    Ok(run)
}
/// The native caller must display the exact shared Run before this explicit
/// decision. Writes require Access::Write. Cloning a Run snapshot cannot copy
/// the authoritative database state; restart does not re-arm a consumed run.
pub fn approve(
    c: &mut Connection,
    owner: i64,
    expected: &Run,
    catalog: &Catalog,
    approval: Access,
) -> rusqlite::Result<Run> {
    let (tool, _) = call_definition(expected).map_err(|_| invalid())?;
    if catalog.tool(&tool.name) != Some(&tool)
        || approval != tool.access
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?)",
            [expected.chat],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid());
    }
    runs::decide(c, owner, expected, runs::Decision::Approve)?;
    runs::find(c, expected.id)?.ok_or_else(invalid)
}
/// Derived scope for a shared runtime claim, not a second claim authority.
/// No Clone/serde/public fields/Debug that could expose or forge the nonce.
pub struct CallScope {
    run: Run,
    nonce: zeroize::Zeroizing<String>,
    request_id: u64,
    tool: ToolDefinition,
    arguments_digest: String,
    bound_at: u64,
}
impl CallScope {
    pub fn from_running(
        c: &Connection,
        run: &Run,
        nonce: &str,
        now: u64,
    ) -> rusqlite::Result<Self> {
        let (tool, v) = call_definition(run).map_err(|_| invalid())?;
        let scope = Self {
            run: run.clone(),
            nonce: zeroize::Zeroizing::new(nonce.into()),
            request_id: u64::try_from(run.id).map_err(|_| invalid())?,
            tool,
            arguments_digest: crate::library::digest(
                &bounded(&v["arguments"], MAX_ARGUMENTS_BYTES).map_err(|_| invalid())?,
            ),
            bound_at: now,
        };
        scope.live(c, now)?;
        Ok(scope)
    }
    pub fn request_id(&self) -> u64 {
        self.request_id
    }
    fn binding(&self) -> String {
        crate::library::digest(
            &serde_json::to_vec(&(
                self.run.id,
                self.run.bot,
                self.run.chat,
                self.nonce.as_str(),
            ))
            .expect("scalar encoding"),
        )
    }
    fn live(&self, c: &Connection, now: u64) -> rusqlite::Result<()> {
        if now == 0
            || now < self.bound_at
            || self.run.id <= 0
            || self.run.bot < 0
            || self.run.chat <= 0
            || self.run.status != Status::Running
            || self.nonce.len() != 32
            || !self
                .nonce
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            || self.run.lease_until.is_none_or(|t| now >= t)
            || runs::find(c, self.run.id)?.as_ref() != Some(&self.run)
            || !runs::approval_matches(c, &self.run)?
            || !runs::owner_exists(c, self.run.bot, self.run.chat)?
            || crate::dispatch_pause::get(c)?.paused
        {
            return Err(invalid());
        }
        let valid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM agent_runs r JOIN backend_worker_leases w ON w.run_id=r.id WHERE r.id=?1 AND r.status='running' AND r.claim=?2 AND r.lease_until>?3 AND w.status='running' AND w.run_claim=?2 AND w.lease_until>?3 AND w.last_at<=?3) AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=?4)",params![self.run.id,self.nonce.as_str(),now,self.run.chat],|r|r.get(0))?;
        if !valid {
            return Err(invalid());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallOutcome {
    Completed,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Receipt {
    run: i64,
    owner: i64,
    chat: i64,
    request_id: u64,
    claim_binding: String,
    tool: String,
    definition_digest: String,
    arguments_digest: String,
    output_digest: String,
    outcome: CallOutcome,
    summary: String,
    recorded_at: u64,
}
impl Receipt {
    pub fn outcome(&self) -> &CallOutcome {
        &self.outcome
    }
    pub fn summary(&self) -> &str {
        &self.summary
    }
    // A receipt is redacted completion evidence, not execution permission.
    pub fn validate(&self, c: &Connection, scope: &CallScope, now: u64) -> rusqlite::Result<()> {
        scope.live(c, now)?;
        if self.run != scope.run.id
            || self.owner != scope.run.bot
            || self.chat != scope.run.chat
            || self.request_id != scope.request_id
            || self.claim_binding != scope.binding()
            || self.tool != scope.tool.name
            || self.definition_digest != scope.tool.digest
            || self.arguments_digest != scope.arguments_digest
            || self.recorded_at < scope.bound_at
            || self.recorded_at > now
            || self.summary.len() > 512
            || self.output_digest.len() != 64
            || !self
                .output_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid());
        }
        Ok(())
    }
}
/// Strict JSON-RPC identity and supported MCP result shape. No untrusted text
/// enters summaries/logs, and tool-reported error never proves no side effects.
pub fn parse_call_response(
    c: &Connection,
    scope: &CallScope,
    value: &Value,
    now: u64,
) -> rusqlite::Result<Receipt> {
    scope.live(c, now)?;
    bounded(value, MAX_RECEIPT_BYTES).map_err(|_| invalid())?;
    let result = envelope(value, scope.request_id).map_err(|_| invalid())?;
    let obj = result.as_object().ok_or_else(invalid)?;
    if obj
        .keys()
        .any(|k| !["content", "isError"].contains(&k.as_str()))
    {
        return Err(invalid());
    }
    let error = match obj.get("isError") {
        // M3 dd00254 fence: missing isError is malformed, never Completed.
        None => return Err(invalid()),
        Some(Value::Bool(v)) => *v,
        _ => return Err(invalid()),
    };
    let content = result["content"].as_array().ok_or_else(invalid)?;
    if content.is_empty()
        || content.len() > 64
        || content.iter().any(|item| {
            !item
                .as_object()
                .is_some_and(|i| i.len() == 2 && item["type"] == "text" && item["text"].is_string())
        })
    {
        return Err(invalid());
    }
    let receipt = Receipt {
        run: scope.run.id,
        owner: scope.run.bot,
        chat: scope.run.chat,
        request_id: scope.request_id,
        claim_binding: scope.binding(),
        tool: scope.tool.name.clone(),
        definition_digest: scope.tool.digest.clone(),
        arguments_digest: scope.arguments_digest.clone(),
        output_digest: crate::library::digest(
            &bounded(result, MAX_RECEIPT_BYTES).map_err(|_| invalid())?,
        ),
        outcome: if error {
            CallOutcome::Unknown
        } else {
            CallOutcome::Completed
        },
        summary: if error {
            "Tool reported an error; external outcome remains unknown.".into()
        } else {
            format!(
                "MCP response verified with {} bounded text item(s); external effect not independently verified.",
                content.len()
            )
        },
        recorded_at: now,
    };
    receipt.validate(c, scope, now)?;
    Ok(receipt)
}
/// Consume the local scope and persist through the shared nonce/lease-fenced
/// terminal transaction. Any malformed/mismatched/error response is unknown,
/// never an automatic retry or a fabricated success. A stale completion fails.
pub fn finish(
    c: &mut Connection,
    scope: CallScope,
    value: &Value,
    now: u64,
) -> rusqlite::Result<Receipt> {
    let parsed = parse_call_response(c, &scope, value, now);
    let result = parsed
        .as_ref()
        .map_err(|_| {
            "Unverified MCP response; reconcile unknown outcome before new work.".to_string()
        })
        .and_then(|r| {
            serde_json::to_string(r)
                .map_err(|_| "Receipt encoding failed; outcome unknown.".to_string())
        });
    let uncertain = !parsed
        .as_ref()
        .is_ok_and(|r| r.outcome == CallOutcome::Completed)
        || result.is_err();
    if !runs::finish_reason(
        c,
        scope.run.id,
        scope.nonce.as_str(),
        &result,
        now,
        uncertain,
    )? {
        return Err(invalid());
    }
    result.map_err(|_| invalid())?;
    parsed
}
#[derive(Clone, PartialEq, Eq)]
pub struct CredentialRef {
    label: String,
}
impl CredentialRef {
    pub fn new(label: &str) -> Result<Self, &'static str> {
        if label.is_empty()
            || label.len() > 32
            || !label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("invalid credential label");
        }
        Ok(Self {
            label: label.into(),
        })
    }
    pub fn label(&self) -> &str {
        &self.label
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        c: Connection,
        path: std::path::PathBuf,
        chat: i64,
        now: u64,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
    fn fixture() -> Fixture {
        let path = std::env::temp_dir().join(format!(
            "tara-m3-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let s = crate::app::State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        drop(s);
        let c = Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        Fixture {
            c,
            path,
            chat,
            now: runs::unix_now(),
        }
    }
    #[test]
    fn offline_reserved_read_consumes_shared_approval_and_receipt_without_transport() {
        let mut f = fixture();
        let catalog = fixture_catalog().unwrap();
        let r = propose(
            &mut f.c,
            0,
            f.chat,
            &catalog,
            OFFLINE_FIXTURE_TOOL,
            &json!({}),
            OFFLINE_FIXTURE_ENDPOINT,
        )
        .unwrap();
        assert_eq!(r.status, Status::AwaitingApproval);
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, f.now, true, 2).unwrap(),
            runs::Execution::Idle
        ));
        assert!(approve(&mut f.c, 1, &r, &catalog, Access::Read).is_err());
        approve(&mut f.c, 0, &r, &catalog, Access::Read).unwrap();
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, f.now, true, 2).unwrap(),
            runs::Execution::Changed
        ));
        let done = runs::find(&f.c, r.id).unwrap().unwrap();
        assert_eq!(done.status, Status::Completed);
        let receipt: Value = serde_json::from_str(done.result.as_deref().unwrap()).unwrap();
        assert_eq!(receipt["tool"], OFFLINE_FIXTURE_TOOL);
        assert_eq!(receipt["outcome"], "completed");
        assert!(approve(&mut f.c, 0, &r, &catalog, Access::Read).is_err());
        assert!(
            propose(
                &mut f.c,
                0,
                f.chat,
                &catalog,
                "NOTION_CREATE_PAGE",
                &json!({"parent":"p","title":"x"}),
                OFFLINE_FIXTURE_ENDPOINT
            )
            .is_err()
        );
        assert!(!offline_payload_allowed(
            Operation::McpList,
            OFFLINE_FIXTURE_ENDPOINT
        ));
    }
    const ENDPOINT: &str = "http://127.0.0.1:8765/mcp";
    fn proposal(f: &mut Fixture) -> Run {
        propose(
            &mut f.c,
            0,
            f.chat,
            &fixture_catalog().unwrap(),
            "GMAIL_FETCH_EMAILS",
            &json!({"query":"synthetic"}),
            ENDPOINT,
        )
        .unwrap()
    }
    fn approved(f: &mut Fixture) -> Run {
        let r = proposal(f);
        approve(&mut f.c, 0, &r, &fixture_catalog().unwrap(), Access::Read).unwrap()
    }
    fn claimed(f: &mut Fixture) -> (Run, String, CallScope) {
        approved(f);
        let runs::Execution::Tool { run, claim } =
            runs::execute_with_capacity(&mut f.c, f.now + 1, true, 1).unwrap()
        else {
            panic!("expected shared MCP claim")
        };
        let scope = CallScope::from_running(&f.c, &run, &claim, f.now + 1).unwrap();
        (*run, claim, scope)
    }
    fn response(scope: &CallScope) -> Value {
        json!({"jsonrpc":"2.0","id":scope.request_id(),"result":{"isError":false,"content":[{"type":"text","text":"SYNTHETIC PRIVATE BODY"}]}})
    }
    #[test]
    fn exact_registry_never_infers_unknown_names_from_tokens() {
        for name in [
            "GMAIL_GET_UNREVIEWED_OPERATION",
            "GMAIL_GET_DELETE_ALL",
            "GMAIL_FETCH_EMAILS_V2",
            "COMPOSIO_MULTI_EXECUTE_TOOL",
            "SLACK_SEARCH_RUN_CODE",
        ] {
            let v = json!({"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":name,"inputSchema":{"type":"object"}}]}});
            assert!(parse_tools_list(&v, &Toolkit::all(), 1).is_err(), "{name}");
        }
        let c = fixture_catalog().unwrap();
        assert_eq!(c.tools().len(), 10);
        for t in Toolkit::all() {
            assert_eq!(c.for_toolkit(t).count(), 2);
        }
    }
    #[test]
    fn discovery_envelope_selection_duplicates_pagination_and_bounds_fail_closed() {
        let v = fixture_tools_list();
        assert!(parse_tools_list(&v, &Toolkit::all(), 999).is_err());
        assert!(parse_tools_list(&v, &[], 0).is_err());
        assert!(parse_tools_list(&v, &[Toolkit::Gmail, Toolkit::Gmail], 0).is_err());
        for field in ["id", "jsonrpc"] {
            let mut bad = v.clone();
            bad[field] = json!("invalid");
            assert!(parse_tools_list(&bad, &Toolkit::all(), 0).is_err());
        }
        let mut bad = v.clone();
        bad["result"]["nextCursor"] = json!("hidden");
        assert!(parse_tools_list(&bad, &Toolkit::all(), 0).is_err());
        let mut bad = v.clone();
        bad["result"]["tools"][1] = bad["result"]["tools"][0].clone();
        assert!(parse_tools_list(&bad, &Toolkit::all(), 0).is_err());
        let mut bad = v.clone();
        bad["result"]["tools"] = json!(vec![v["result"]["tools"][0].clone(); MAX_TOOLS + 1]);
        assert!(parse_tools_list(&bad, &Toolkit::all(), 0).is_err());
        let mut bad = v;
        bad["padding"] = json!("x".repeat(MAX_CATALOG_BYTES));
        assert!(parse_tools_list(&bad, &Toolkit::all(), 0).is_err());
    }
    #[test]
    fn schema_and_arguments_use_a_strict_supported_subset() {
        let mut f = fixture();
        let c = fixture_catalog().unwrap();
        for args in [
            json!([]),
            json!({"query":true}),
            json!({"hidden":"send"}),
            json!({"query":"x".repeat(8193)}),
        ] {
            assert!(
                propose(
                    &mut f.c,
                    0,
                    f.chat,
                    &c,
                    "GMAIL_FETCH_EMAILS",
                    &args,
                    ENDPOINT
                )
                .is_err()
            );
        }
        assert!(
            propose(
                &mut f.c,
                0,
                f.chat,
                &c,
                "GMAIL_SEND_EMAIL",
                &json!({"to":"synthetic@example.test"}),
                ENDPOINT
            )
            .is_err()
        );
        for constraint in [
            json!({"type":"string","pattern":"safe"}),
            json!({"$ref":"https://example.test/schema"}),
            json!({"type":"number"}),
        ] {
            let mut v = fixture_tools_list();
            v["result"]["tools"][0]["inputSchema"]["properties"]["query"] = constraint;
            assert!(parse_tools_list(&v, &Toolkit::all(), 0).is_err());
        }
        let mut v = fixture_tools_list();
        v["result"]["tools"][0]["inputSchema"]["additionalProperties"] = json!(true);
        assert!(parse_tools_list(&v, &Toolkit::all(), 0).is_err());
    }
    #[test]
    fn shared_snapshot_clone_cannot_approve_or_claim_twice_even_after_restart() {
        let mut f = fixture();
        let r = proposal(&mut f);
        let copy = r.clone();
        approve(&mut f.c, 0, &r, &fixture_catalog().unwrap(), Access::Read).unwrap();
        assert!(
            approve(
                &mut f.c,
                0,
                &copy,
                &fixture_catalog().unwrap(),
                Access::Read
            )
            .is_err()
        );
        let mut reopened = Connection::open(&f.path).unwrap();
        let runs::Execution::Tool { run, claim } =
            runs::execute_with_capacity(&mut reopened, f.now + 1, true, 1).unwrap()
        else {
            panic!("first claim")
        };
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, f.now + 2, true, 1).unwrap(),
            runs::Execution::Idle
        ));
        assert!(CallScope::from_running(&reopened, &run, &claim, f.now + 2).is_ok());
        assert_eq!(
            f.c.query_row(
                "SELECT count(*) FROM backend_worker_leases WHERE run_id=?",
                [r.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }
    #[test]
    fn wrong_owner_and_changed_payload_or_definition_cannot_be_approved() {
        let mut f = fixture();
        let r = proposal(&mut f);
        let c = fixture_catalog().unwrap();
        assert!(approve(&mut f.c, 99, &r, &c, Access::Read).is_err());
        let mut forged = r.clone();
        forged.payload.push(' ');
        assert!(approve(&mut f.c, 0, &forged, &c, Access::Read).is_err());
        let mut changed = fixture_tools_list();
        changed["result"]["tools"][0]["description"] = json!("Changed version or instructions");
        let changed = parse_tools_list(&changed, &Toolkit::all(), 0).unwrap();
        assert_ne!(changed.digest(), c.digest());
        assert!(approve(&mut f.c, 0, &r, &changed, Access::Read).is_err());
        assert!(
            propose(
                &mut f.c,
                99,
                f.chat,
                &c,
                "GMAIL_FETCH_EMAILS",
                &json!({}),
                ENDPOINT
            )
            .is_err()
        );
        assert_eq!(
            runs::find(&f.c, r.id).unwrap().unwrap().status,
            Status::AwaitingApproval
        );
    }
    #[test]
    fn writes_need_explicit_write_approval_and_live_endpoint_stays_disabled() {
        let mut f = fixture();
        let c = fixture_catalog().unwrap();
        let args = json!({"to":"synthetic@example.test","body":"Synthetic only"});
        assert!(
            propose(
                &mut f.c,
                0,
                f.chat,
                &c,
                "GMAIL_SEND_EMAIL",
                &args,
                "https://connect.composio.dev/mcp"
            )
            .is_err()
        );
        let r = propose(&mut f.c, 0, f.chat, &c, "GMAIL_SEND_EMAIL", &args, ENDPOINT).unwrap();
        assert!(approve(&mut f.c, 0, &r, &c, Access::Read).is_err());
        assert_eq!(
            runs::find(&f.c, r.id).unwrap().unwrap().status,
            Status::AwaitingApproval
        );
        approve(&mut f.c, 0, &r, &c, Access::Write).unwrap();
    }
    #[test]
    fn scope_requires_exact_shared_running_claim_owner_chat_and_nonce() {
        let mut f = fixture();
        let (run, nonce, _) = claimed(&mut f);
        for change in 0..4 {
            let mut forged = run.clone();
            match change {
                0 => forged.bot = 99,
                1 => forged.chat += 99,
                2 => forged.id += 99,
                _ => forged.status = Status::Approved,
            };
            assert!(CallScope::from_running(&f.c, &forged, &nonce, f.now + 2).is_err());
        }
        assert!(CallScope::from_running(&f.c, &run, &"a".repeat(32), f.now + 2).is_err());
        assert!(CallScope::from_running(&f.c, &run, &nonce, f.now + 302).is_err());
    }
    #[test]
    fn malformed_results_and_foreign_response_ids_never_complete() {
        let mut f = fixture();
        let (_, _, scope) = claimed(&mut f);
        let id = scope.request_id();
        for bad in [
            json!({"result":null}),
            json!({"jsonrpc":"2.0","id":id,"result":null}),
            json!({"jsonrpc":"2.0","id":id,"result":{}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"content":[],"isError":"false"}}),
            json!({"jsonrpc":"2.0","id":id+99,"result":{"content":[]}}),
            json!({"jsonrpc":"2.0","id":id,"error":{"message":"private"}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text"}]}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"image","data":"hidden"}]}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"content":[],"successful":false}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":"x"}]}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"content":[],"isError":false}}),
            json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":"x".repeat(MAX_RECEIPT_BYTES)}]}}),
        ] {
            assert!(parse_call_response(&f.c, &scope, &bad, f.now + 2).is_err());
        }
        let good = parse_call_response(&f.c, &scope, &response(&scope), f.now + 2).unwrap();
        assert_eq!(good.outcome(), &CallOutcome::Completed);
        assert!(!good.summary().contains("PRIVATE"));
    }
    #[test]
    fn receipt_binds_owner_chat_run_nonce_request_and_digests() {
        let mut f = fixture();
        let (_, _, scope) = claimed(&mut f);
        let r = parse_call_response(&f.c, &scope, &response(&scope), f.now + 2).unwrap();
        for change in 0..8 {
            let mut bad = r.clone();
            match change {
                0 => bad.owner += 1,
                1 => bad.chat += 1,
                2 => bad.run += 1,
                3 => bad.claim_binding = "b".repeat(64),
                4 => bad.request_id += 1,
                5 => bad.definition_digest = "b".repeat(64),
                6 => bad.arguments_digest = "b".repeat(64),
                _ => bad.output_digest = "A".repeat(64),
            };
            assert!(bad.validate(&f.c, &scope, f.now + 2).is_err());
        }
    }
    #[test]
    fn valid_finish_is_durable_redacted_and_stale_completion_cannot_overwrite() {
        let mut f = fixture();
        let (run, nonce, scope) = claimed(&mut f);
        let reply = response(&scope);
        let r = finish(&mut f.c, scope, &reply, f.now + 2).unwrap();
        assert_eq!(r.outcome(), &CallOutcome::Completed);
        let completed = runs::find(&f.c, run.id).unwrap().unwrap();
        assert_eq!(completed.status, Status::Completed);
        assert!(!completed.result.as_ref().unwrap().contains("PRIVATE"));
        let reopened = Connection::open(&f.path).unwrap();
        let saved = runs::find(&reopened, run.id).unwrap().unwrap();
        let receipt: Value = serde_json::from_str(saved.result.as_deref().unwrap()).unwrap();
        assert_eq!(receipt["run"], run.id);
        assert_eq!(receipt["owner"], run.bot);
        assert_eq!(receipt["chat"], run.chat);
        assert_eq!(receipt["request_id"], run.id);
        assert_eq!(receipt["outcome"], "completed");
        assert_eq!(
            receipt["output_digest"],
            crate::library::digest(&serde_json::to_vec(&reply["result"]).unwrap())
        );
        assert_eq!(receipt["claim_binding"].as_str().unwrap().len(), 64);
        assert!(!saved.result.as_ref().unwrap().contains(&nonce));
        assert!(
            !runs::finish_reason(
                &mut f.c,
                run.id,
                &nonce,
                &Err("late failure".into()),
                f.now + 3,
                true
            )
            .unwrap()
        );
        assert_eq!(runs::find(&f.c, run.id).unwrap().unwrap(), completed);
        assert!(CallScope::from_running(&f.c, &run, &nonce, f.now + 3).is_err());
    }
    #[test]
    fn malformed_finish_persists_unknown_without_replay() {
        let mut f = fixture();
        let (run, _, scope) = claimed(&mut f);
        assert!(finish(&mut f.c, scope, &json!({"result":{}}), f.now + 2).is_err());
        assert_eq!(
            runs::find(&f.c, run.id).unwrap().unwrap().status,
            Status::OutcomeUnknown
        );
        let mut reopened = Connection::open(&f.path).unwrap();
        assert!(matches!(
            runs::execute_with_capacity(&mut reopened, f.now + 3, true, 1).unwrap(),
            runs::Execution::Idle
        ));
    }
    #[test]
    fn tool_error_persists_unknown_and_does_not_echo_untrusted_content() {
        let mut f = fixture();
        let (run, _, scope) = claimed(&mut f);
        let mut v = response(&scope);
        v["result"]["isError"] = json!(true);
        let r = finish(&mut f.c, scope, &v, f.now + 2).unwrap();
        assert_eq!(r.outcome(), &CallOutcome::Unknown);
        let stored = runs::find(&f.c, run.id).unwrap().unwrap();
        assert_eq!(stored.status, Status::OutcomeUnknown);
        assert!(stored.result.is_none());
        assert!(!stored.error.unwrap().contains("PRIVATE"));
    }
    #[test]
    fn expired_claim_is_recovered_as_unknown_never_replayed() {
        let mut f = fixture();
        let (run, nonce, scope) = claimed(&mut f);
        let v = response(&scope);
        assert!(finish(&mut f.c, scope, &v, f.now + 302).is_err());
        runs::execute_with_capacity(&mut f.c, f.now + 302, true, 1).unwrap();
        assert_eq!(
            runs::find(&f.c, run.id).unwrap().unwrap().status,
            Status::OutcomeUnknown
        );
        assert!(CallScope::from_running(&f.c, &run, &nonce, f.now + 303).is_err());
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, f.now + 303, true, 1).unwrap(),
            runs::Execution::Idle
        ));
    }
    #[test]
    fn revoked_approval_cannot_be_restored_from_a_copied_snapshot() {
        let mut f = fixture();
        let r = approved(&mut f);
        runs::decide(&mut f.c, 0, &r, runs::Decision::Revoke).unwrap();
        assert!(approve(&mut f.c, 0, &r, &fixture_catalog().unwrap(), Access::Read).is_err());
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, f.now + 1, true, 1).unwrap(),
            runs::Execution::Idle
        ));
    }
    #[test]
    fn credential_references_are_labels_only_and_scope_is_not_cloneable() {
        assert_eq!(
            CredentialRef::new("tara-composio-fixture").unwrap().label(),
            "tara-composio-fixture"
        );
        for bad in ["", "UPPER", "has space", "a".repeat(33).as_str()] {
            assert!(CredentialRef::new(bad).is_err());
        }
        // Compile-time negative assertion: adding Clone introduces ambiguity.
        trait AmbiguousIfClone<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfClone<()> for T {}
        impl<T: ?Sized + Clone> AmbiguousIfClone<u8> for T {}
        let _ = <CallScope as AmbiguousIfClone<_>>::check;
    }
    #[test]
    fn simultaneous_workers_share_one_transactional_claim() {
        let mut f = fixture();
        let r = approved(&mut f);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut threads = Vec::new();
        for _ in 0..2 {
            let path = f.path.clone();
            let barrier = barrier.clone();
            let now = f.now;
            threads.push(
                std::thread::Builder::new()
                    .stack_size(8 * 1024 * 1024)
                    .spawn(move || {
                        let mut c = Connection::open(path).unwrap();
                        c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
                        barrier.wait();
                        matches!(
                            runs::execute_with_capacity(&mut c, now + 1, true, 1).unwrap(),
                            runs::Execution::Tool { .. }
                        )
                    })
                    .unwrap(),
            );
        }
        assert_eq!(
            threads
                .into_iter()
                .map(|t| t.join().unwrap())
                .filter(|v| *v)
                .count(),
            1
        );
        assert_eq!(
            runs::find(&f.c, r.id).unwrap().unwrap().status,
            Status::Running
        );
    }
    #[test]
    fn workspace_pause_and_archival_deny_completion_and_preserve_unknown() {
        for archive in [false, true] {
            let mut f = fixture();
            let (run, _, scope) = claimed(&mut f);
            let reply = response(&scope);
            if archive {
                f.c.execute(
                    "INSERT INTO archived_conversations(chat_id) VALUES(?)",
                    [f.chat],
                )
                .unwrap();
            } else {
                let tx = f.c.transaction().unwrap();
                let p = crate::dispatch_pause::get(&tx).unwrap();
                crate::dispatch_pause::set(&tx, p, true).unwrap();
                tx.commit().unwrap();
            }
            assert!(parse_call_response(&f.c, &scope, &reply, f.now + 2).is_err());
            assert!(finish(&mut f.c, scope, &reply, f.now + 2).is_err());
            assert_eq!(
                runs::find(&f.c, run.id).unwrap().unwrap().status,
                Status::OutcomeUnknown
            );
        }
    }
    #[test]
    fn cancel_request_cannot_be_reported_as_success_or_replayed() {
        let mut f = fixture();
        let (run, _, scope) = claimed(&mut f);
        let reply = response(&scope);
        assert!(
            !crate::backend_worker::request_cancel(&mut f.c, run.id, 99, (f.now + 2) as i64)
                .unwrap()
        );
        assert!(
            crate::backend_worker::request_cancel(&mut f.c, run.id, 0, (f.now + 2) as i64).unwrap()
        );
        assert!(finish(&mut f.c, scope, &reply, f.now + 3).is_err());
        runs::execute_with_capacity(&mut f.c, f.now + 302, true, 1).unwrap();
        assert_eq!(
            runs::find(&f.c, run.id).unwrap().unwrap().status,
            Status::OutcomeUnknown
        );
        assert!(matches!(
            runs::execute_with_capacity(&mut f.c, f.now + 303, true, 1).unwrap(),
            runs::Execution::Idle
        ));
    }
    #[test]
    fn native_catalog_is_explicitly_synthetic_at_mobile_and_desktop_widths() {
        for width in [390., 1440.] {
            let f = fixture();
            let mut state =
                crate::app::State::from_store(crate::storage::Store::open(&f.path).unwrap())
                    .unwrap();
            state.open_connectors();
            let mut r = rune::Runtime::new(
                state,
                crate::view::view,
                (width, 900.),
                rune::Env::new(false, 1.),
            );
            r.frame(0.);
            let elements = r.elements();
            assert!(
                elements
                    .iter()
                    .any(|e| e.key.as_deref() == Some("composio-fixture-catalog"))
            );
            let text = elements
                .iter()
                .filter_map(|e| e.text.as_deref())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(text.contains("Composio · synthetic direct-tool catalog"));
            assert!(text.contains("Live Composio is disabled."));
            assert_eq!(
                elements
                    .iter()
                    .filter(|e| e.text.as_ref().is_some_and(
                        |t| t.contains("fixture tool(s) · 1 read / 1 write · discovery only")
                    ))
                    .count(),
                5
            );
            if let Some(out) = std::env::var_os("TARA_M3_EVIDENCE") {
                let values = elements
                    .iter()
                    .filter(|e| {
                        e.key.as_deref() == Some("composio-fixture-catalog")
                            || e.text.as_ref().is_some_and(|t| {
                                t.contains("Composio") || t.contains("fixture tool")
                            })
                    })
                    .map(|e| json!({"key":e.key,"text":e.text,"rect":e.rect,"role":e.role}))
                    .collect::<Vec<_>>();
                std::fs::write(
                    std::path::Path::new(&out)
                        .join(format!("native-catalog-{}.json", width as u32)),
                    serde_json::to_vec_pretty(&values).unwrap(),
                )
                .unwrap();
            }
        }
    }
}
