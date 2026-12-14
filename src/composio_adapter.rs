//! P0 M3 Composio connector adapter policy.
//!
//! Composio is reached as a reviewed remote MCP endpoint. This module keeps the
//! provider contract, toolkit scope, schema/version binding, read-first policy,
//! explicit write approval and redacted receipts independent of transport.
//! Only exact allowlisted tool names are admitted; access is never inferred
//! from name tokens. Review/Claim/Receipt fields are private and non-cloneable
//! so an approval cannot be forged or replayed by copying it, and malformed
//! provider responses fail closed as unknown outcomes, never Completed. It
//! never stores an API key, calls the network or executes a tool.
//!
//! Composio Connect exposes meta-tools that can perform hidden discovery,
//! parallel execution or remote workbench actions. Those are denied here. Use a
//! session MCP URL pinned to a direct tool list, or a local mock, then review the
//! exact discovered tool schema and arguments.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const CONNECT_ENDPOINT: &str = "https://connect.composio.dev/mcp";
pub const REVIEW_SECONDS: u64 = 300;
pub const MAX_TOOLS: usize = 200;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    Write,
}

/// Exact reviewed tool allowlist: (toolkit, exact name, access). A discovered
/// tool not listed here is rejected, however its name tokens read. Adding a
/// tool is a reviewed code change, never a discovery-time inference.
const ALLOWED_TOOLS: &[(Toolkit, &str, Access)] = &[
    (Toolkit::Gmail, "GMAIL_FETCH_EMAILS", Access::Read),
    (Toolkit::Gmail, "GMAIL_SEND_EMAIL", Access::Write),
    (Toolkit::Slack, "SLACK_LIST_CHANNELS", Access::Read),
    (Toolkit::Slack, "SLACK_SEND_MESSAGE", Access::Write),
    (
        Toolkit::Calendar,
        "GOOGLECALENDAR_LIST_EVENTS",
        Access::Read,
    ),
    (
        Toolkit::Calendar,
        "GOOGLECALENDAR_CREATE_EVENT",
        Access::Write,
    ),
    (Toolkit::Docs, "GOOGLEDOCS_GET_DOCUMENT", Access::Read),
    (Toolkit::Docs, "GOOGLEDOCS_CREATE_DOCUMENT", Access::Write),
    (Toolkit::Notion, "NOTION_SEARCH", Access::Read),
    (Toolkit::Notion, "NOTION_CREATE_PAGE", Access::Write),
];

fn allowed_tool(name: &str) -> Option<(Toolkit, Access)> {
    ALLOWED_TOOLS
        .iter()
        .find(|(_, allowed, _)| *allowed == name)
        .map(|(toolkit, _, access)| (*toolkit, *access))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolDefinition {
    name: String,
    description: String,
    input_schema: Value,
    schema_digest: String,
    toolkit: Toolkit,
    access: Access,
}

impl ToolDefinition {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn input_schema(&self) -> &Value {
        &self.input_schema
    }
    pub fn schema_digest(&self) -> &str {
        &self.schema_digest
    }
    pub fn toolkit(&self) -> Toolkit {
        self.toolkit
    }
    pub fn access(&self) -> Access {
        self.access
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    tools: Vec<ToolDefinition>,
    digest: String,
}

fn valid_tool_name(name: &str) -> bool {
    (3..=80).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && !name.starts_with('_')
        && !name.ends_with('_')
        && !name.contains("__")
}

fn schema_digest(name: &str, schema: &Value) -> Result<String, &'static str> {
    let bytes = serde_json::to_vec(&(name, schema)).map_err(|_| "schema serialization failed")?;
    if bytes.len() > MAX_SCHEMA_BYTES {
        return Err("tool schema exceeds the bounded size");
    }
    Ok(crate::library::digest(&bytes))
}

/// Parse a direct `tools/list` JSON-RPC result and keep only selected toolkits.
/// Meta-tools, duplicates, unknown verbs, malformed names and oversized schemas
/// are rejected rather than guessed.
pub fn parse_tools_list(value: &Value, selected: &[Toolkit]) -> Result<Catalog, &'static str> {
    if selected.is_empty() || selected.len() > Toolkit::all().len() {
        return Err("select one or more supported toolkits");
    }
    if selected
        .iter()
        .enumerate()
        .any(|(i, t)| selected[..i].contains(t))
    {
        return Err("duplicate selected toolkit");
    }
    let tools = value
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(Value::as_array)
        .ok_or("tools/list result is missing")?;
    if tools.is_empty() || tools.len() > MAX_TOOLS {
        return Err("tool count is outside the bound");
    }
    let mut parsed = Vec::new();
    for tool in tools {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .ok_or("tool name is missing")?;
        if !valid_tool_name(name) || name.starts_with("COMPOSIO_") {
            return Err("tool name is not a direct connector tool");
        }
        let (toolkit, access) = allowed_tool(name).ok_or("tool is not on the exact allowlist")?;
        if !selected.contains(&toolkit) {
            continue;
        }
        let input_schema = tool
            .get("inputSchema")
            .cloned()
            .ok_or("tool input schema is missing")?;
        if !input_schema.is_object()
            || input_schema.get("type").and_then(Value::as_str) != Some("object")
        {
            return Err("tool input schema must be an object schema");
        }
        let description = tool
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if description.len() > 4000 {
            return Err("tool description is not bounded");
        }
        if parsed.iter().any(|t: &ToolDefinition| t.name == name) {
            return Err("duplicate tool name");
        }
        parsed.push(ToolDefinition {
            name: name.to_owned(),
            description: description.to_owned(),
            schema_digest: schema_digest(name, &input_schema)?,
            input_schema,
            toolkit,
            access,
        });
    }
    if parsed.is_empty() {
        return Err("no selected tools were discovered");
    }
    parsed.sort_by(|a, b| a.name.cmp(&b.name));
    let canonical = serde_json::to_vec(
        &parsed
            .iter()
            .map(|t| (&t.name, t.toolkit, t.access, &t.schema_digest))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| "catalog serialization failed")?;
    Ok(Catalog {
        digest: crate::library::digest(&canonical),
        tools: parsed,
    })
}

impl Catalog {
    pub fn tools(&self) -> &[ToolDefinition] {
        &self.tools
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn tool(&self, name: &str) -> Option<&ToolDefinition> {
        self.tools.iter().find(|tool| tool.name == name)
    }

    pub fn for_toolkit(&self, toolkit: Toolkit) -> impl Iterator<Item = &ToolDefinition> {
        self.tools
            .iter()
            .filter(move |tool| tool.toolkit == toolkit)
    }
}

/// Deterministic local fixture discovery result for all five supported toolkits.
/// It exercises the parser/classifier without a network call, credential or
/// provider result. It is not evidence of a live Composio connection.
pub fn fixture_tools_list() -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 0,
        "result": {"tools": [
            {"name": "GMAIL_FETCH_EMAILS", "description": "Read bounded message metadata.", "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "additionalProperties": false}},
            {"name": "GMAIL_SEND_EMAIL", "description": "Send a reviewed message.", "inputSchema": {"type": "object", "properties": {"to": {"type": "string"}, "body": {"type": "string"}}, "required": ["to", "body"], "additionalProperties": false}},
            {"name": "SLACK_LIST_CHANNELS", "description": "List visible channels.", "inputSchema": {"type": "object", "properties": {}}},
            {"name": "SLACK_SEND_MESSAGE", "description": "Send a reviewed channel message.", "inputSchema": {"type": "object", "properties": {"channel": {"type": "string"}, "text": {"type": "string"}}}},
            {"name": "GOOGLECALENDAR_LIST_EVENTS", "description": "List bounded event metadata.", "inputSchema": {"type": "object", "properties": {"timeMin": {"type": "string"}, "timeMax": {"type": "string"}}}},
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
    parse_tools_list(&fixture_tools_list(), &Toolkit::all())
}

/// Bind discovery to an existing active connector grant without storing a
/// token. An inactive or missing grant cannot produce an executable catalog.
#[derive(Debug, PartialEq, Eq)]
pub struct BoundCatalog {
    grant_id: i64,
    grant_revision: i64,
    catalog: Catalog,
}

impl BoundCatalog {
    pub fn grant_id(&self) -> i64 {
        self.grant_id
    }
    pub fn grant_revision(&self) -> i64 {
        self.grant_revision
    }
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
}

pub fn bind_grant(
    grant: &crate::connector_backend::Grant,
    selected: &[Toolkit],
) -> Result<BoundCatalog, &'static str> {
    if !grant.active || grant.id <= 0 || grant.revision <= 0 {
        return Err("connector grant is not active");
    }
    let tools = fixture_tools_list();
    let catalog = parse_tools_list(&tools, selected)?;
    Ok(BoundCatalog {
        grant_id: grant.id,
        grant_revision: grant.revision,
        catalog,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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
            return Err("credential label is not bounded");
        }
        Ok(Self {
            label: label.to_owned(),
        })
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallState {
    Pending,
    Approved,
    Claimed,
    Denied,
    Expired,
}

/// One reviewed call. Deliberately not `Clone` and with private fields: an
/// approved review cannot be copied to replay its claim, nor mutated into a
/// different tool/access/owner after review.
#[derive(Debug, PartialEq, Eq)]
pub struct Review {
    owner: i64,
    agent: i64,
    catalog_digest: String,
    tool: String,
    schema_digest: String,
    access: Access,
    arguments_digest: String,
    reviewed_at: u64,
    expires: u64,
    nonce: String,
    state: CallState,
}

impl Review {
    pub fn propose(
        owner: i64,
        agent: i64,
        catalog: &Catalog,
        tool: &str,
        arguments: &Value,
        now: u64,
        nonce: &str,
    ) -> Result<Self, &'static str> {
        if owner < 0 || agent <= 0 || now == 0 {
            return Err("invalid owner, agent or review time");
        }
        if !valid_nonce(nonce) {
            return Err("invalid review nonce");
        }
        let definition = catalog
            .tool(tool)
            .ok_or("tool is not in the discovered catalog")?;
        if !arguments.is_object() {
            return Err("tool arguments must be an object");
        }
        let arguments =
            serde_json::to_vec(arguments).map_err(|_| "argument serialization failed")?;
        if arguments.len() > MAX_ARGUMENTS_BYTES {
            return Err("tool arguments exceed the bound");
        }
        let expires = now
            .checked_add(REVIEW_SECONDS)
            .ok_or("review expiry overflow")?;
        Ok(Self {
            owner,
            agent,
            catalog_digest: catalog.digest.clone(),
            tool: tool.to_owned(),
            schema_digest: definition.schema_digest.clone(),
            access: definition.access,
            arguments_digest: crate::library::digest(&arguments),
            reviewed_at: now,
            expires,
            nonce: nonce.to_owned(),
            state: CallState::Pending,
        })
    }

    pub fn state(&self) -> CallState {
        self.state
    }
    pub fn owner(&self) -> i64 {
        self.owner
    }
    pub fn agent(&self) -> i64 {
        self.agent
    }
    pub fn tool(&self) -> &str {
        &self.tool
    }
    pub fn access(&self) -> Access {
        self.access
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    pub fn expires(&self) -> u64 {
        self.expires
    }
    pub fn catalog_digest(&self) -> &str {
        &self.catalog_digest
    }
    pub fn schema_digest(&self) -> &str {
        &self.schema_digest
    }
    pub fn arguments_digest(&self) -> &str {
        &self.arguments_digest
    }

    fn live(&self, now: u64) -> Result<(), &'static str> {
        if matches!(
            self.state,
            CallState::Denied | CallState::Claimed | CallState::Expired
        ) {
            return Err("review is no longer available");
        }
        if now < self.reviewed_at || now >= self.expires {
            return Err("review expired");
        }
        Ok(())
    }

    fn validate<'a>(
        &self,
        catalog: &'a Catalog,
        now: u64,
    ) -> Result<&'a ToolDefinition, &'static str> {
        self.live(now)?;
        if catalog.digest != self.catalog_digest {
            return Err("tool catalog changed after review");
        }
        let tool = catalog.tool(&self.tool).ok_or("tool disappeared")?;
        if tool.schema_digest != self.schema_digest {
            return Err("tool schema changed after review");
        }
        Ok(tool)
    }

    /// A write requires the separate explicit `Access::Write` approval. A read
    /// approval can never be widened into a write.
    pub fn approve(
        &mut self,
        catalog: &Catalog,
        now: u64,
        approval: Access,
    ) -> Result<(), &'static str> {
        if self.state != CallState::Pending {
            return Err("review is not pending");
        }
        let tool = self.validate(catalog, now)?;
        if tool.access == Access::Write && approval != Access::Write {
            return Err("write access requires explicit write approval");
        }
        self.state = CallState::Approved;
        Ok(())
    }

    pub fn claim(&mut self, catalog: &Catalog, now: u64) -> Result<Claim, &'static str> {
        if self.state != CallState::Approved {
            return Err("review is not approved");
        }
        self.validate(catalog, now)?;
        self.state = CallState::Claimed;
        Ok(Claim {
            owner: self.owner,
            agent: self.agent,
            tool: self.tool.clone(),
            schema_digest: self.schema_digest.clone(),
            access: self.access,
            arguments_digest: self.arguments_digest.clone(),
            claimed_at: now,
            nonce: self.nonce.clone(),
            consumed: std::cell::Cell::new(false),
        })
    }

    pub fn deny(&mut self) {
        if matches!(self.state, CallState::Pending | CallState::Approved) {
            self.state = CallState::Denied;
        }
    }

    pub fn expire(&mut self, now: u64) {
        if now >= self.expires && matches!(self.state, CallState::Pending | CallState::Approved) {
            self.state = CallState::Expired;
        }
    }
}

/// One-use execution claim. Not `Clone`, fields private, and consuming it for
/// a receipt flips `consumed` so the same claim cannot be parsed twice.
#[derive(Debug)]
pub struct Claim {
    owner: i64,
    agent: i64,
    tool: String,
    schema_digest: String,
    access: Access,
    arguments_digest: String,
    claimed_at: u64,
    nonce: String,
    consumed: std::cell::Cell<bool>,
}

impl Claim {
    pub fn owner(&self) -> i64 {
        self.owner
    }
    pub fn agent(&self) -> i64 {
        self.agent
    }
    pub fn tool(&self) -> &str {
        &self.tool
    }
    pub fn schema_digest(&self) -> &str {
        &self.schema_digest
    }
    pub fn access(&self) -> Access {
        self.access
    }
    pub fn arguments_digest(&self) -> &str {
        &self.arguments_digest
    }
    pub fn claimed_at(&self) -> u64 {
        self.claimed_at
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    pub fn is_consumed(&self) -> bool {
        self.consumed.get()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallOutcome {
    Completed,
    Failed { unknown: bool },
    Denied,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Receipt {
    owner: i64,
    agent: i64,
    nonce: String,
    tool: String,
    access: Access,
    schema_digest: String,
    arguments_digest: String,
    output_digest: String,
    outcome: CallOutcome,
    /// Bounded, non-secret summary; never raw arguments, tokens or bodies.
    summary: String,
    recorded_at: u64,
}

impl Receipt {
    pub fn owner(&self) -> i64 {
        self.owner
    }
    pub fn agent(&self) -> i64 {
        self.agent
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    pub fn tool(&self) -> &str {
        &self.tool
    }
    pub fn access(&self) -> Access {
        self.access
    }
    pub fn schema_digest(&self) -> &str {
        &self.schema_digest
    }
    pub fn arguments_digest(&self) -> &str {
        &self.arguments_digest
    }
    pub fn output_digest(&self) -> &str {
        &self.output_digest
    }
    pub fn outcome(&self) -> &CallOutcome {
        &self.outcome
    }
    pub fn summary(&self) -> &str {
        &self.summary
    }
    pub fn recorded_at(&self) -> u64 {
        self.recorded_at
    }
}

impl Receipt {
    pub fn validate(&self, claim: &Claim, now: u64) -> Result<(), &'static str> {
        if self.owner != claim.owner
            || self.agent != claim.agent
            || self.nonce != claim.nonce
            || self.tool != claim.tool
            || self.access != claim.access
            || self.schema_digest != claim.schema_digest
            || self.arguments_digest != claim.arguments_digest
            || claim.claimed_at == 0
            || self.recorded_at < claim.claimed_at
            || self.recorded_at > now
            || self.summary.len() > 512
            || !self
                .summary
                .chars()
                .all(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        {
            return Err("receipt does not match the consumed claim");
        }
        if self.output_digest.len() != 64
            || !self
                .output_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("receipt output digest is invalid");
        }
        Ok(())
    }
}

/// Parse a bounded JSON-RPC tools/call result, consuming the claim exactly
/// once. Completed requires an explicit `isError: false` plus non-empty typed
/// `content` (or a `structuredContent` object). Every other shape -- missing
/// result, JSON-RPC `error`, missing/non-boolean `isError`, malformed or
/// empty content, oversized payload -- is consumed as Failed{unknown:true}
/// and never reported as success or retried automatically.
pub fn parse_call_response(
    claim: &Claim,
    value: &Value,
    now: u64,
) -> Result<Receipt, &'static str> {
    if now == 0 || now < claim.claimed_at {
        return Err("receipt time precedes the claim");
    }
    if claim.consumed.replace(true) {
        return Err("claim already consumed");
    }
    let encoded = serde_json::to_vec(value).unwrap_or_default();
    let (outcome, summary) = if encoded.len() > MAX_RECEIPT_BYTES {
        (
            CallOutcome::Failed { unknown: true },
            "Tool call result exceeded the receipt bound; outcome unknown.".to_owned(),
        )
    } else {
        match completed_content_count(value) {
            Some(count) => (
                CallOutcome::Completed,
                format!("Tool call completed with {count} bounded content item(s)."),
            ),
            None => {
                let is_error = value
                    .get("result")
                    .and_then(|r| r.get("isError"))
                    .and_then(Value::as_bool)
                    == Some(true);
                (
                    CallOutcome::Failed { unknown: true },
                    if is_error {
                        "Tool call returned an error; outcome is not a success.".to_owned()
                    } else {
                        "Tool call response was malformed; outcome unknown.".to_owned()
                    },
                )
            }
        }
    };
    Ok(Receipt {
        owner: claim.owner,
        agent: claim.agent,
        nonce: claim.nonce.clone(),
        tool: claim.tool.clone(),
        access: claim.access,
        schema_digest: claim.schema_digest.clone(),
        arguments_digest: claim.arguments_digest.clone(),
        output_digest: crate::library::digest(&encoded),
        outcome,
        summary,
        recorded_at: now,
    })
}

/// Some(count) only for a well-formed successful result; None fails closed.
fn completed_content_count(value: &Value) -> Option<usize> {
    if !value.is_object() || value.get("error").is_some() {
        return None;
    }
    let result = value.get("result")?;
    if !result.is_object() || result.get("isError").and_then(Value::as_bool) != Some(false) {
        return None;
    }
    if let Some(content) = result.get("content") {
        let items = content.as_array()?;
        if items.is_empty() || items.len() > 64 {
            return None;
        }
        let typed = items.iter().all(|item| {
            item.is_object()
                && item
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|t| !t.is_empty() && t.len() <= 32)
        });
        return typed.then_some(items.len());
    }
    match result.get("structuredContent") {
        Some(sc) if sc.is_object() && !sc.as_object().is_some_and(|o| o.is_empty()) => Some(1),
        _ => None,
    }
}

fn valid_nonce(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: u64 = 1_700_000_000;
    const NONCE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn catalog() -> Catalog {
        parse_tools_list(
            &json!({"jsonrpc":"2.0","id":1,"result":{"tools":[
                {"name":"GMAIL_FETCH_EMAILS","description":"Read bounded messages","inputSchema":{"type":"object","properties":{"query":{"type":"string"}}}},
                {"name":"GMAIL_SEND_EMAIL","description":"Send mail","inputSchema":{"type":"object","properties":{"to":{"type":"string"},"body":{"type":"string"}}}},
                {"name":"SLACK_LIST_CHANNELS","description":"List channels","inputSchema":{"type":"object"}}
            ]}}),
            &[Toolkit::Gmail],
        )
        .unwrap()
    }

    #[test]
    fn catalog_is_scoped_by_toolkit_and_classifies_read_and_write() {
        let c = catalog();
        assert_eq!(c.tools().len(), 2);
        assert_eq!(c.tool("GMAIL_FETCH_EMAILS").unwrap().access(), Access::Read);
        assert_eq!(c.tool("GMAIL_SEND_EMAIL").unwrap().access(), Access::Write);
        assert!(c.tool("SLACK_LIST_CHANNELS").is_none());
        let f = fixture_catalog().unwrap();
        assert_eq!(
            f.tool("GOOGLECALENDAR_LIST_EVENTS").unwrap().toolkit(),
            Toolkit::Calendar
        );
        assert_eq!(
            f.tool("GOOGLEDOCS_GET_DOCUMENT").unwrap().toolkit(),
            Toolkit::Docs
        );
        assert_eq!(f.tool("NOTION_SEARCH").unwrap().toolkit(), Toolkit::Notion);
    }

    #[test]
    fn meta_tools_unknown_verbs_duplicates_and_malformed_schemas_are_rejected() {
        for tool in [
            json!({"name":"COMPOSIO_MULTI_EXECUTE_TOOL","inputSchema":{}}),
            json!({"name":"GMAIL_UNKNOWN_ACTION","inputSchema":{}}),
            json!({"name":"gmail_fetch_emails","inputSchema":{}}),
            json!({"name":"GMAIL_FETCH_EMAILS","inputSchema":[]}),
            json!({"name":"GMAIL_FETCH_EMAILS"}),
        ] {
            assert!(
                parse_tools_list(&json!({"result":{"tools":[tool]}}), &[Toolkit::Gmail]).is_err()
            );
        }
        assert!(
            parse_tools_list(
                &json!({"result":{"tools":[
                    {"name":"GMAIL_FETCH_EMAILS","inputSchema":{"type":"object"}},
                    {"name":"GMAIL_FETCH_EMAILS","inputSchema":{"type":"object"}}
                ]}}),
                &[Toolkit::Gmail]
            )
            .is_err()
        );
        assert!(parse_tools_list(&json!({"result":{"tools":[]}}), &[Toolkit::Gmail]).is_err());
    }

    #[test]
    fn read_review_executes_once_and_schema_change_invalidates() {
        let c = catalog();
        let args = json!({"query":"is:unread"});
        let mut review =
            Review::propose(0, 7, &c, "GMAIL_FETCH_EMAILS", &args, NOW, NONCE).unwrap();
        assert_eq!(review.state(), CallState::Pending);
        review.approve(&c, NOW + 1, Access::Read).unwrap();
        let claim = review.claim(&c, NOW + 2).unwrap();
        assert_eq!(claim.access(), Access::Read);
        assert!(review.claim(&c, NOW + 2).is_err());
        let changed = parse_tools_list(
            &json!({"result":{"tools":[
                {"name":"GMAIL_FETCH_EMAILS","inputSchema":{"type":"object","properties":{"q":{"type":"string"}}}},
                {"name":"GMAIL_SEND_EMAIL","inputSchema":{"type":"object"}}]}}),
            &[Toolkit::Gmail],
        )
        .unwrap();
        let mut stale = Review::propose(0, 7, &c, "GMAIL_FETCH_EMAILS", &args, NOW, NONCE).unwrap();
        stale.approve(&c, NOW + 1, Access::Read).unwrap();
        assert!(stale.claim(&changed, NOW + 2).is_err());
    }

    #[test]
    fn write_requires_a_separate_write_approval() {
        let c = catalog();
        let args = json!({"to":"synthetic@example.test","body":"Hello"});
        let mut review = Review::propose(0, 7, &c, "GMAIL_SEND_EMAIL", &args, NOW, NONCE).unwrap();
        assert!(review.approve(&c, NOW + 1, Access::Read).is_err());
        assert_eq!(review.state(), CallState::Pending);
        review.approve(&c, NOW + 1, Access::Write).unwrap();
        let claim = review.claim(&c, NOW + 2).unwrap();
        assert_eq!(claim.access(), Access::Write);
    }

    #[test]
    fn review_expiry_unknown_tool_bad_arguments_and_nonce_are_rejected() {
        let c = catalog();
        assert!(Review::propose(0, 7, &c, "GMAIL_DELETE_ALL", &json!({}), NOW, NONCE).is_err());
        assert!(Review::propose(0, 7, &c, "GMAIL_FETCH_EMAILS", &json!([]), NOW, NONCE).is_err());
        assert!(Review::propose(0, 7, &c, "GMAIL_FETCH_EMAILS", &json!({}), NOW, "").is_err());
        let mut review =
            Review::propose(0, 7, &c, "GMAIL_FETCH_EMAILS", &json!({}), NOW, NONCE).unwrap();
        review.expire(NOW + REVIEW_SECONDS);
        assert_eq!(review.state(), CallState::Expired);
        assert!(review.approve(&c, NOW + 1, Access::Read).is_err());
    }

    #[test]
    fn receipts_are_redacted_bound_and_never_retried_on_error() {
        let c = catalog();
        let claim = claimed(&c, "GMAIL_FETCH_EMAILS", Access::Read);
        let ok = parse_call_response(
            &claim,
            &json!({"result":{"content":[{"type":"text","text":"synthetic"}],"isError":false}}),
            NOW + 3,
        )
        .unwrap();
        assert_eq!(ok.outcome(), &CallOutcome::Completed);
        assert!(ok.validate(&claim, NOW + 3).is_ok());
        assert!(!ok.summary().contains("synthetic"));
        assert_eq!(ok.owner(), 0);
        assert_eq!(ok.agent(), 7);
        assert_eq!(ok.nonce(), NONCE);
        // Same claim cannot be parsed twice (replay).
        assert!(
            parse_call_response(
                &claim,
                &json!({"result":{"content":[{"type":"text","text":"again"}],"isError":false}}),
                NOW + 4,
            )
            .is_err()
        );
        // Receipt does not validate against a different claim/nonce.
        let other_nonce = "f".repeat(64);
        let mut review = Review::propose(
            0,
            7,
            &c,
            "GMAIL_FETCH_EMAILS",
            &json!({}),
            NOW,
            &other_nonce,
        )
        .unwrap();
        review.approve(&c, NOW + 1, Access::Read).unwrap();
        let other = review.claim(&c, NOW + 2).unwrap();
        assert!(ok.validate(&other, NOW + 3).is_err());
        let err_claim = claimed(&c, "GMAIL_FETCH_EMAILS", Access::Read);
        let err = parse_call_response(
            &err_claim,
            &json!({"result":{"isError":true,"content":[]}}),
            NOW + 3,
        )
        .unwrap();
        assert_eq!(err.outcome(), &CallOutcome::Failed { unknown: true });
    }

    fn claimed(c: &Catalog, tool: &str, approval: Access) -> Claim {
        let mut review = Review::propose(0, 7, c, tool, &json!({}), NOW, NONCE).unwrap();
        review.approve(c, NOW + 1, approval).unwrap();
        review.claim(c, NOW + 2).unwrap()
    }

    #[test]
    fn exact_allowlist_rejects_token_classified_names() {
        for (name, toolkit) in [
            ("GMAIL_FETCH_TRASH", Toolkit::Gmail),
            ("GMAIL_GET_PURGE", Toolkit::Gmail),
            ("GMAIL_FETCH_EMAILS_EXTRA", Toolkit::Gmail),
            ("GMAIL_SEND_EMAILS", Toolkit::Gmail),
            ("SLACK_LIST_REVOKE", Toolkit::Slack),
            ("NOTION_SEARCH_EXPUNGE", Toolkit::Notion),
            ("GOOGLECALENDAR_LIST_EVENTS_ALL", Toolkit::Calendar),
        ] {
            assert!(
                parse_tools_list(
                    &json!({"result":{"tools":[{"name":name,"description":"x","inputSchema":{"type":"object"}}]}}),
                    &[toolkit]
                )
                .is_err(),
                "unreviewed tool admitted: {name}"
            );
        }
    }

    #[test]
    fn malformed_call_responses_fail_closed_never_completed() {
        let c = catalog();
        for bad in [
            json!({"result":{}}),
            json!({"result":{"content":"x","isError":false}}),
            json!({"result":{"content":[],"isError":"false"}}),
            json!({"result":{"content":[],"isError":false}}),
            json!({"result":{"content":[{"text":"no type"}],"isError":false}}),
            json!({"result":{"content":[{"type":"text"}]}}),
            json!({"error":{"code":-32000,"message":"boom"}}),
            json!({}),
            json!([]),
            json!(null),
        ] {
            let claim = claimed(&c, "GMAIL_FETCH_EMAILS", Access::Read);
            let parsed = parse_call_response(&claim, &bad, NOW + 3).unwrap();
            assert_eq!(
                parsed.outcome(),
                &CallOutcome::Failed { unknown: true },
                "malformed response not failed-closed: {bad}"
            );
            assert!(claim.is_consumed());
        }
        // structuredContent object is the one alternate success shape.
        let claim = claimed(&c, "GMAIL_FETCH_EMAILS", Access::Read);
        let ok = parse_call_response(
            &claim,
            &json!({"result":{"structuredContent":{"count":1},"isError":false}}),
            NOW + 3,
        )
        .unwrap();
        assert_eq!(ok.outcome(), &CallOutcome::Completed);
    }

    #[test]
    fn fixture_catalog_covers_all_five_toolkits_without_network() {
        let c = fixture_catalog().unwrap();
        assert_eq!(c.tools().len(), 10);
        for toolkit in Toolkit::all() {
            let tools: Vec<_> = c.for_toolkit(toolkit).collect();
            assert_eq!(tools.len(), 2, "{toolkit:?}");
            assert!(tools.iter().any(|t| t.access() == Access::Read));
            assert!(tools.iter().any(|t| t.access() == Access::Write));
        }
        assert_eq!(
            c.tool("GOOGLECALENDAR_LIST_EVENTS").unwrap().access(),
            Access::Read
        );
        assert_eq!(
            c.tool("GOOGLECALENDAR_CREATE_EVENT").unwrap().access(),
            Access::Write
        );
        assert_eq!(
            c.tool("GOOGLEDOCS_GET_DOCUMENT").unwrap().access(),
            Access::Read
        );
        assert_eq!(c.tool("NOTION_SEARCH").unwrap().access(), Access::Read);
        assert!(c.tool("COMPOSIO_MULTI_EXECUTE_TOOL").is_none());
    }

    #[test]
    fn discovery_binds_only_to_an_active_connector_grant() {
        let grant = crate::connector_backend::Grant {
            id: 4,
            owner: 0,
            revision: 1,
            binding: "synthetic".into(),
            active: true,
        };
        let bound = bind_grant(&grant, &[Toolkit::Gmail, Toolkit::Notion]).unwrap();
        assert_eq!(bound.grant_id(), 4);
        assert_eq!(bound.catalog().tools().len(), 4);
        assert!(
            bind_grant(
                &crate::connector_backend::Grant {
                    active: false,
                    ..grant.clone()
                },
                &[Toolkit::Gmail]
            )
            .is_err()
        );
        assert!(bind_grant(&grant, &[]).is_err());
    }

    #[test]
    fn credential_reference_never_carries_a_secret() {
        assert!(CredentialRef::new("tara-composio-default").is_ok());
        for bad in ["", "UPPER", "has space", "a".repeat(33).as_str()] {
            assert!(CredentialRef::new(bad).is_err(), "{bad}");
        }
    }
}
