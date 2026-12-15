//! SR-238: bounded, typed additional DENY constraints. No evaluation grants authority.
//!
//! Coverage: the seven registered durable tools, with exact normalized website
//! host, fixed launcher, owned text-library ID, MCP endpoint/tool, or recipient
//! bot/chat selectors. `Any` denies an entire supported action. Overlap is an OR
//! of denials, reported in rule-ID order; there is no allow, exception, priority,
//! regex, script, subdomain, path-prefix, or model-interpreted policy language.
//! Unknown operations/resources and malformed inventory fail closed.
//!
//! Lead integration: declare both new modules; install the store migration and
//! readiness gate; call `check` at proposal/preflight/approval; bind the exact
//! approved run with `bind_approval` in the approval transaction; consume that
//! binding with `consume_for_claim` INSIDE the claim transaction, BEFORE cache,
//! local execution, or external dispatch. Retain every existing approval, pause,
//! grant, preflight, isolation and dispatch fence. Never treat NoAdditionalDenial
//! as authorization. UI reviews must show the full typed rules, revision, scope,
//! and invalidated queue from the store's opaque Review. Matching app/worker
//! deployment and migration gates are required; legacy queued approvals lack a
//! binding and must be cancelled/reviewed afresh, never backfilled as approved.
//!
//! Not covered: direct UI/OS actions, Reason/note/checklist, connector-specific
//! reads, interactive browser navigation/redirects/subresources, OAuth, arbitrary
//! files, running effects or remote revocation. Host matching is not a firewall.
//! No UI, shared runtime wiring, deployment or native acceptance is claimed here.

use crate::runs::Operation;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

pub const MAX_RULES: usize = 64;
pub const MAX_POLICY_BYTES: usize = 32 * 1024;

pub(crate) fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    ReadLibrary,
    OpenWebsite,
    FetchWebsite,
    OpenApp,
    McpList,
    McpCall,
    Delegate,
}
impl Action {
    pub fn from_operation(op: Operation) -> rusqlite::Result<Self> {
        Ok(match op {
            Operation::ReadLibrary => Self::ReadLibrary,
            Operation::OpenWebsite => Self::OpenWebsite,
            Operation::FetchWebsite => Self::FetchWebsite,
            Operation::OpenApp => Self::OpenApp,
            Operation::McpList => Self::McpList,
            Operation::McpCall => Self::McpCall,
            Operation::Delegate => Self::Delegate,
            _ => return Err(invalid()),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Deny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Launcher {
    Calculator,
    TextEditor,
    Files,
}
impl Launcher {
    fn parse(raw: &str) -> rusqlite::Result<Self> {
        match raw {
            "calculator" => Ok(Self::Calculator),
            "text-editor" => Ok(Self::TextEditor),
            "files" => Ok(Self::Files),
            _ => Err(invalid()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Resource {
    Any {},
    WebsiteHost { host: String },
    Launcher { launcher: Launcher },
    Library { id: i64 },
    McpEndpoint { endpoint: String },
    McpTool { endpoint: String, name: String },
    Recipient { bot: i64, chat: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Stable positive user rule identity, not an execution permission.
    pub id: u32,
    pub action: Action,
    pub effect: Effect,
    pub resource: Resource,
}
impl Rule {
    pub fn validate(&self) -> rusqlite::Result<()> {
        use Action as A;
        use Resource as R;
        let valid = match (&self.action, &self.resource) {
            (_, R::Any {}) => true,
            (A::OpenWebsite | A::FetchWebsite, R::WebsiteHost { host }) => {
                // Store only the execution parser's canonical host; no aliases.
                !host.is_empty()
                    && host.len() <= 253
                    && crate::tools::website_host(
                        Operation::OpenWebsite,
                        &format!("https://{host}/"),
                    )
                    .as_ref()
                        == Some(host)
            }
            (A::OpenApp, R::Launcher { .. }) => true,
            (A::ReadLibrary, R::Library { id }) => *id > 0,
            (A::McpList | A::McpCall, R::McpEndpoint { endpoint }) => canonical_endpoint(endpoint),
            (A::McpCall, R::McpTool { endpoint, name }) => {
                canonical_endpoint(endpoint) && crate::tools::valid_tool_name(name)
            }
            (A::Delegate, R::Recipient { bot, chat }) => *bot >= 0 && *chat >= 0,
            _ => false,
        };
        if self.id == 0 || !valid {
            return Err(invalid());
        }
        Ok(())
    }
}
fn canonical_endpoint(raw: &str) -> bool {
    raw.len() <= 256 && crate::tools::mcp_endpoint(Operation::McpList, raw).as_deref() == Some(raw)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub bot: i64,
    pub revision: i64,
    /// Strictly increasing IDs: canonical, deterministic review and conflicts.
    pub rules: Vec<Rule>,
}
impl Policy {
    pub fn validate(&self) -> rusqlite::Result<()> {
        if self.bot < 0
            || self.revision < 0
            || self.rules.len() > MAX_RULES
            || (self.revision == 0 && !self.rules.is_empty())
            || self.rules.windows(2).any(|w| w[0].id >= w[1].id)
        {
            return Err(invalid());
        }
        for rule in &self.rules {
            rule.validate()?;
        }
        if serde_json::to_vec(self).map_err(|_| invalid())?.len() > MAX_POLICY_BYTES {
            return Err(invalid());
        }
        Ok(())
    }
}

/// Optional UI/import parser: bound bytes before deserialization, then enforce
/// strict typed DENY-only syntax and canonical rule ordering. No execution.
pub fn parse_rules(raw: &str) -> rusqlite::Result<Vec<Rule>> {
    if raw.len() > MAX_POLICY_BYTES {
        return Err(invalid());
    }
    let rules: Vec<Rule> = serde_json::from_str(raw).map_err(|_| invalid())?;
    let p = Policy {
        bot: 0,
        revision: 1,
        rules,
    };
    p.validate()?;
    Ok(p.rules)
}

/// Neither variant is an approval or a grant. Errors must also deny execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restriction {
    NoAdditionalDenial,
    Denied { rule_ids: Vec<u32> },
}

pub(crate) fn scope(c: &Connection, bot: i64, chat: i64) -> rusqlite::Result<bool> {
    if bot < 0 || chat < 0 {
        return Ok(false);
    }
    c.query_row("SELECT EXISTS(SELECT 1 FROM chats c JOIN bots b ON b.id=c.bot_id WHERE c.id=? AND b.id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=c.id))", params![chat,bot], |r| r.get(0))
}

/// Parse both proposal and immutable run snapshot identities through the existing
/// registered parsers, checking local ownership before any rule can abstain.
fn resource(c: &Connection, bot: i64, op: Operation, raw: &str) -> rusqlite::Result<Resource> {
    if raw.is_empty() || raw.len() > 256 * 1024 {
        return Err(invalid());
    }
    Ok(match op {
        Operation::ReadLibrary => {
            let id = crate::connector_policy::library_identity(raw).ok_or_else(invalid)?;
            let owned: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM local_library WHERE id=? AND bot_id=? AND kind='text')",params![id,bot],|r|r.get(0))?;
            if !owned {
                return Err(invalid());
            }
            Resource::Library { id }
        }
        Operation::OpenWebsite | Operation::FetchWebsite => Resource::WebsiteHost {
            host: crate::tools::website_host(op, raw).ok_or_else(invalid)?,
        },
        Operation::OpenApp => Resource::Launcher {
            launcher: Launcher::parse(raw)?,
        },
        Operation::McpList => Resource::McpEndpoint {
            endpoint: crate::tools::mcp_endpoint(op, raw).ok_or_else(invalid)?,
        },
        Operation::McpCall => {
            let (endpoint, name) = crate::tools::mcp_identity(raw).ok_or_else(invalid)?;
            Resource::McpTool { endpoint, name }
        }
        Operation::Delegate => {
            let (recipient, chat) = crate::tools::delegate_identity(raw).ok_or_else(invalid)?;
            if recipient == bot || !scope(c, recipient, chat)? {
                return Err(invalid());
            }
            Resource::Recipient {
                bot: recipient,
                chat,
            }
        }
        _ => return Err(invalid()),
    })
}

pub fn evaluate(
    c: &Connection,
    policy: &Policy,
    bot: i64,
    chat: i64,
    op: Operation,
    raw: &str,
) -> rusqlite::Result<Restriction> {
    policy.validate()?;
    if policy.bot != bot || !scope(c, bot, chat)? {
        return Err(invalid());
    }
    let action = Action::from_operation(op)?;
    let actual = resource(c, bot, op, raw)?;
    let ids: Vec<_> = policy.rules.iter().filter(|rule| {
        rule.action == action && (rule.resource == Resource::Any {} || rule.resource == actual
            || matches!((&rule.resource, &actual),
                (Resource::McpEndpoint { endpoint: a }, Resource::McpTool { endpoint: b, .. }) if a == b))
    }).map(|rule| rule.id).collect();
    Ok(if ids.is_empty() {
        Restriction::NoAdditionalDenial
    } else {
        Restriction::Denied { rule_ids: ids }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn connection() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); CREATE TABLE archived_conversations(chat_id INTEGER); CREATE TABLE local_library(id INTEGER,bot_id INTEGER,kind TEXT); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1); INSERT INTO local_library VALUES(1,0,'text'),(2,1,'text');").unwrap();
        c
    }
    fn deny(id: u32, resource: Resource) -> Rule {
        Rule {
            id,
            action: Action::OpenWebsite,
            effect: Effect::Deny,
            resource,
        }
    }
    #[test]
    fn deny_overlap_exact_host_no_subdomain_or_cross_action_expansion() {
        let c = connection();
        let p = Policy {
            bot: 0,
            revision: 1,
            rules: vec![
                deny(1, Resource::Any {}),
                deny(
                    2,
                    Resource::WebsiteHost {
                        host: "example.com".into(),
                    },
                ),
            ],
        };
        assert_eq!(
            evaluate(
                &c,
                &p,
                0,
                10,
                Operation::OpenWebsite,
                "https://EXAMPLE.com.:8443/path"
            )
            .unwrap(),
            Restriction::Denied {
                rule_ids: vec![1, 2]
            }
        );
        assert_eq!(
            evaluate(
                &c,
                &p,
                0,
                10,
                Operation::OpenWebsite,
                "https://sub.example.com/"
            )
            .unwrap(),
            Restriction::Denied { rule_ids: vec![1] }
        );
        assert_eq!(
            evaluate(
                &c,
                &p,
                0,
                10,
                Operation::FetchWebsite,
                "https://example.com/"
            )
            .unwrap(),
            Restriction::NoAdditionalDenial
        );
        let only_exact = Policy {
            rules: vec![p.rules[1].clone()],
            ..p
        };
        assert_eq!(
            evaluate(
                &c,
                &only_exact,
                0,
                10,
                Operation::OpenWebsite,
                "https://example.com.evil/"
            )
            .unwrap(),
            Restriction::NoAdditionalDenial
        );
    }
    #[test]
    fn malformed_unknown_cross_owner_and_unbounded_fail_closed() {
        let c = connection();
        let p = Policy {
            bot: 0,
            revision: 0,
            rules: vec![],
        };
        for (op, raw) in [
            (Operation::Reason, "task"),
            (Operation::OpenApp, "shell"),
            (Operation::ReadLibrary, "2"),
            (Operation::Delegate, "0/10 task"),
            (Operation::McpList, "http://localhost:8080/mcp"),
        ] {
            assert!(evaluate(&c, &p, 0, 10, op, raw).is_err());
        }
        assert!(evaluate(&c, &p, 1, 11, Operation::OpenApp, "files").is_err());
        assert!(evaluate(&c, &p, 0, 11, Operation::OpenApp, "files").is_err());
        assert!(evaluate(&c, &p, 0, 10, Operation::ReadLibrary, "1").is_ok());
        for raw in [
            r#"{"id":1,"action":"open_app","effect":"allow","resource":{"kind":"any"}}"#,
            r#"{"id":1,"action":"shell","effect":"deny","resource":{"kind":"any"}}"#,
            r#"{"id":1,"action":"open_app","effect":"deny","resource":{"kind":"any","bypass":true}}"#,
        ] {
            assert!(serde_json::from_str::<Rule>(raw).is_err());
        }
        let mut bad = Policy {
            bot: 0,
            revision: 1,
            rules: vec![deny(1, Resource::Any {}); MAX_RULES + 1],
        };
        assert!(bad.validate().is_err());
        bad.rules.truncate(2);
        assert!(bad.validate().is_err());
        assert!(
            deny(
                1,
                Resource::WebsiteHost {
                    host: "EXAMPLE.com".into()
                }
            )
            .validate()
            .is_err()
        );
        assert!(deny(1, Resource::Library { id: 1 }).validate().is_err());
    }
    #[test]
    fn mcp_endpoint_and_tool_conflict_always_deny_in_id_order() {
        let c = connection();
        let endpoint = "http://127.0.0.1:8080/mcp".to_string();
        let p = Policy {
            bot: 0,
            revision: 1,
            rules: vec![
                Rule {
                    id: 3,
                    action: Action::McpCall,
                    effect: Effect::Deny,
                    resource: Resource::McpEndpoint {
                        endpoint: endpoint.clone(),
                    },
                },
                Rule {
                    id: 7,
                    action: Action::McpCall,
                    effect: Effect::Deny,
                    resource: Resource::McpTool {
                        endpoint: endpoint.clone(),
                        name: "lookup".into(),
                    },
                },
            ],
        };
        let raw =
            serde_json::json!({"endpoint":endpoint,"name":"lookup","arguments":{}}).to_string();
        assert_eq!(
            evaluate(&c, &p, 0, 10, Operation::McpCall, &raw).unwrap(),
            Restriction::Denied {
                rule_ids: vec![3, 7]
            }
        );
        assert_eq!(
            evaluate(&c, &p, 0, 10, Operation::McpList, &endpoint).unwrap(),
            Restriction::NoAdditionalDenial
        );
    }

    #[test]
    fn library_launcher_and_recipient_match_exact_registered_identity() {
        let c = connection();
        for (action, resource, op, denied, other) in [
            (
                Action::ReadLibrary,
                Resource::Library { id: 1 },
                Operation::ReadLibrary,
                "1",
                "2",
            ),
            (
                Action::OpenApp,
                Resource::Launcher {
                    launcher: Launcher::Files,
                },
                Operation::OpenApp,
                "files",
                "text-editor",
            ),
            (
                Action::Delegate,
                Resource::Recipient { bot: 1, chat: 11 },
                Operation::Delegate,
                "1/11 task",
                "1/12 task",
            ),
        ] {
            let p = Policy {
                bot: 0,
                revision: 1,
                rules: vec![Rule {
                    id: 1,
                    action,
                    effect: Effect::Deny,
                    resource,
                }],
            };
            assert_eq!(
                evaluate(&c, &p, 0, 10, op, denied).unwrap(),
                Restriction::Denied { rule_ids: vec![1] }
            );
            let result = evaluate(&c, &p, 0, 10, op, other);
            if op == Operation::OpenApp {
                assert_eq!(result.unwrap(), Restriction::NoAdditionalDenial);
            } else {
                assert!(result.is_err());
            }
        }
        let p = Policy {
            bot: 0,
            revision: 1,
            rules: vec![Rule {
                id: 1,
                action: Action::Delegate,
                effect: Effect::Deny,
                resource: Resource::Recipient { bot: 1, chat: 11 },
            }],
        };
        c.execute("INSERT INTO chats VALUES(12,1)", []).unwrap();
        assert_eq!(
            evaluate(&c, &p, 0, 10, Operation::Delegate, "1/12 task").unwrap(),
            Restriction::NoAdditionalDenial
        );
        c.execute("INSERT INTO archived_conversations VALUES(11)", [])
            .unwrap();
        assert!(evaluate(&c, &p, 0, 10, Operation::Delegate, "1/11 task").is_err());
        assert!(parse_rules(&" ".repeat(MAX_POLICY_BYTES + 1)).is_err());
        assert!(parse_rules(r#"[{"id":1,"action":"open_app","effect":"deny","resource":{"kind":"any","grant":true}}]"#).is_err());
    }
}
