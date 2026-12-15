//! Original bounded offline Notion-shaped fixture gateway through shared MCP.
//! Not a recovered mailbox artifact, official OAuth grant or live Notion adapter.
use crate::{
    app::State,
    runs::{Operation, Run, Status},
    workspace::Section,
};
use rune::TextEdit;
use serde_json::{Value, json};
pub const VERSION: &str = "2026-12-01";
pub const WORKSPACE: &str = "11111111-1111-4111-8111-111111111111";
pub const PAGE: &str = "22222222-2222-4222-8222-222222222222";
pub const READ: &str = "TARA_NOTION_FIXTURE_READ_PAGE";
pub const CREATE: &str = "TARA_NOTION_FIXTURE_CREATE_PAGE";
pub fn definitions() -> Vec<Value> {
    serde_json::from_str(include_str!("../fixtures/notion/tools.json"))
        .expect("compiled fixture catalog")
}
fn endpoint(raw: &str) -> Option<String> {
    crate::tools::mcp_endpoint(Operation::McpList, raw)
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
            }
        })
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.len() <= max
        && !s.contains('\0')
        && s.chars().all(|c| !c.is_control() || c == '\n' || c == '\t')
}
pub fn discovery<'a>(runs: &'a [Run], owner: i64, chat: i64, url: &str) -> Option<&'a Run> {
    let url = endpoint(url)?;
    let defs = definitions();
    runs.iter()
        .filter(|r| {
            r.bot == owner
                && r.chat == chat
                && r.operation == Operation::McpList
                && r.status == Status::Completed
                && r.payload == url
        })
        .filter(|r| {
            r.result
                .as_ref()
                .filter(|v| v.len() <= 16384)
                .and_then(|v| serde_json::from_str::<Value>(v).ok())
                .and_then(|v| v["tools"].as_array().cloned())
                .is_some_and(|tools| {
                    tools.len() == defs.len()
                        && defs
                            .iter()
                            .all(|d| tools.iter().filter(|t| *t == d).count() == 1)
                })
        })
        .max_by_key(|r| r.id)
}
pub fn payload(
    runs: &[Run],
    owner: i64,
    chat: i64,
    url: &str,
    write: bool,
    page: &str,
    title: &str,
    body: &str,
) -> Result<String, &'static str> {
    let url = endpoint(url).ok_or("Use an explicit supported loopback MCP endpoint.")?;
    discovery(runs, owner, chat, &url)
        .ok_or("Approve and complete exact fixture discovery in this agent/chat first.")?;
    if !uuid(page)
        || write && (!text(title, 100) || title.contains(['\n', '\t']) || !text(body, 1000))
    {
        return Err("Invalid bounded page, title or body.");
    }
    let name = if write { CREATE } else { READ };
    let args = if write {
        json!({"workspace_id":WORKSPACE,"parent_page_id":page,"title":title,"body":body})
    } else {
        json!({"workspace_id":WORKSPACE,"page_id":page})
    };
    let definition = definitions()
        .into_iter()
        .find(|d| d["name"] == name)
        .ok_or("Fixture definition missing.")?;
    let raw =
        json!({"endpoint":url,"name":name,"arguments":args,"definition":definition}).to_string();
    if !crate::tools::valid(Operation::McpCall, &raw) {
        return Err("Call exceeds shared transport bounds.");
    }
    Ok(raw)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageReceipt {
    pub run: i64,
    pub page: String,
    pub title: String,
    pub body: String,
    pub digest: String,
    pub write: bool,
}
pub fn receipt(run: &Run, owner: i64, chat: i64, url: &str) -> Result<PageReceipt, &'static str> {
    if run.bot != owner
        || run.chat != chat
        || run.operation != Operation::McpCall
        || run.status != Status::Completed
    {
        return Err("No scoped completed fixture call.");
    }
    let payload: Value = serde_json::from_str(&run.payload).map_err(|_| "Unreadable call.")?;
    if !crate::tools::valid(Operation::McpCall, &run.payload)
        || payload["endpoint"] != endpoint(url).ok_or("Invalid endpoint.")?
        || payload["arguments"]["workspace_id"] != WORKSPACE
    {
        return Err("Different source scope.");
    }
    let name = payload["name"].as_str().ok_or("Missing operation.")?;
    let write = name == CREATE;
    let definition = definitions()
        .into_iter()
        .find(|d| d["name"] == name)
        .ok_or("Unknown fixture operation.")?;
    if definition != payload["definition"] {
        return Err("Definition changed.");
    }
    let raw = run
        .result
        .as_deref()
        .filter(|r| r.len() <= 32768)
        .ok_or("Missing bounded result.")?;
    let result: Value = serde_json::from_str(raw).map_err(|_| "Malformed MCP result.")?;
    if result
        .get("isError")
        .is_some_and(|v| v != &Value::Bool(false))
    {
        return Err("Fixture result is not success.");
    }
    let content = result["content"]
        .as_array()
        .filter(|c| c.len() == 1)
        .ok_or("Unsupported content.")?;
    if content[0]["type"] != "text" {
        return Err("Unsupported content.");
    }
    let source: Value = serde_json::from_str(content[0]["text"].as_str().ok_or("Missing text.")?)
        .map_err(|_| "Malformed page source.")?;
    let page = &source["page"];
    let id = page["id"]
        .as_str()
        .filter(|s| uuid(s))
        .ok_or("Invalid page ID.")?;
    if source["fixture"] != true
        || source["notion_version"] != VERSION
        || source["workspace_id"] != WORKSPACE
        || page["object"] != "page"
        || page["parent"]["type"] != "page_id"
    {
        return Err("Not the reviewed fixture workspace.");
    }
    let requested = if write { "parent_page_id" } else { "page_id" };
    let expected = payload["arguments"][requested]
        .as_str()
        .ok_or("Missing exact page.")?;
    if if write {
        page["parent"]["page_id"] != expected
    } else {
        id != expected
    } {
        return Err("Page identity mismatch.");
    }
    let title = page["properties"]["title"]["title"]
        .as_array()
        .filter(|v| v.len() == 1)
        .and_then(|v| v[0]["plain_text"].as_str())
        .filter(|s| text(s, 100))
        .ok_or("Unsupported page title.")?;
    let blocks = source["blocks"]["results"]
        .as_array()
        .filter(|b| b.len() == 1)
        .ok_or("Unsupported block count.")?;
    if source["blocks"]["object"] != "list"
        || source["blocks"]["has_more"] != false
        || blocks[0]["type"] != "paragraph"
    {
        return Err("Partial or unsupported block list.");
    }
    let body = blocks[0]["paragraph"]["rich_text"]
        .as_array()
        .filter(|v| v.len() == 1)
        .and_then(|v| v[0]["plain_text"].as_str())
        .filter(|s| text(s, 1000))
        .ok_or("Unsupported paragraph.")?;
    if write && (payload["arguments"]["title"] != title || payload["arguments"]["body"] != body) {
        return Err("Write receipt differs from exact reviewed bytes.");
    }
    Ok(PageReceipt {
        run: run.id,
        page: id.into(),
        title: title.into(),
        body: body.into(),
        digest: crate::library::digest(raw.as_bytes()),
        write,
    })
}
pub struct Panel {
    pub endpoint: TextEdit,
    pub page: TextEdit,
    pub title: TextEdit,
    pub body: TextEdit,
    pub notice: Option<String>,
}
impl Default for Panel {
    fn default() -> Self {
        let mut p = Self {
            endpoint: Default::default(),
            page: Default::default(),
            title: Default::default(),
            body: Default::default(),
            notice: None,
        };
        p.endpoint.replace_text("http://127.0.0.1:8093/mcp");
        p.page.replace_text(PAGE);
        p.title.replace_text("Synthetic reviewed note");
        p.body.replace_text("Synthetic local fixture content");
        p
    }
}
impl State {
    pub fn prepare_notion_fixture(&mut self, action: u8) {
        if !self.live_allowed()
            || self.current().archived
            || self.section != Some(Section::Connectors)
        {
            return;
        }
        let url = self.notion_fixture.endpoint.text.trim();
        let command = if action == 0 {
            endpoint(url)
                .map(|url| format!("/mcp-list {url}"))
                .ok_or("Use a supported explicit loopback endpoint.")
        } else {
            payload(
                &self.runs,
                self.active_bot_id(),
                self.current().id,
                url,
                action == 2,
                self.notion_fixture.page.text.trim(),
                &self.notion_fixture.title.text,
                &self.notion_fixture.body.text,
            )
            .map(|raw| format!("/mcp-call {raw}"))
        };
        match command {
            Ok(cmd) => {
                self.notion_fixture.notice = None;
                self.prepare_tool(&cmd);
            }
            Err(e) => self.notion_fixture.notice = Some(e.into()),
        }
    }
    pub fn review_notion_fixture_restriction(&mut self) {
        if self.section != Some(Section::Connectors) {
            return;
        }
        self.endpoint_policy_input
            .replace_text(self.notion_fixture.endpoint.text.trim());
        self.review_endpoint_policy();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant, TextArea, TextInput};
    let owner = s.active_bot_id();
    let chat = s.current().id;
    let url = s.notion_fixture.endpoint.text.trim();
    let discovered = discovery(&s.runs, owner, chat, url);
    let mut out=col().key("notion-fixture-card").w_full().gap(8.)
 .child(text("Notion · offline page fixture").font(k.ty.ui_medium))
 .child(text(format!("No Notion account connected. Local fixture only; API-shaped source version {VERSION}. Workspace {WORKSPACE}. Every discovery/read/write uses a separate exact shared approval. Returned text is untrusted data.")).font(k.ty.small).wrap_anywhere())
 .child(TextInput::new(&s.notion_fixture.endpoint).label("Notion fixture loopback MCP endpoint").width(None).on_edit(|s:&mut State|&mut s.notion_fixture.endpoint).build(k).key("notion-fixture-endpoint"))
 .child(Button::new("Prepare fixture discovery").press_on_return(true).variant(ButtonVariant::Outline).on_press(|s:&mut State|s.prepare_notion_fixture(0)).build(k).key("notion-fixture-discover"));
    out=out.child(text(discovered.map_or("Fixture discovery not verified in this agent/chat. No connection inferred.".into(),|r|format!("Local fixture discovery #{} completed; historical evidence only, not a live connection.",r.id))).font(k.ty.small).wrap_anywhere())
 .child(TextInput::new(&s.notion_fixture.page).label("Exact fixture page or parent ID").width(None).on_edit(|s:&mut State|&mut s.notion_fixture.page).build(k).key("notion-fixture-page"))
 .child(Button::new("Prepare scoped page read").press_on_return(true).disabled(discovered.is_none()).variant(ButtonVariant::Outline).on_press(|s:&mut State|s.prepare_notion_fixture(1)).build(k).key("notion-fixture-read"))
 .child(TextInput::new(&s.notion_fixture.title).label("Reviewed fixture page title").width(None).on_edit(|s:&mut State|&mut s.notion_fixture.title).build(k).key("notion-fixture-title"))
 .child(TextArea::new(&s.notion_fixture.body).label("Exact fixture write body").height(80.).on_edit(|s:&mut State|&mut s.notion_fixture.body).build(k).key("notion-fixture-body"))
 .child(Button::new("Prepare page creation · separate write approval").press_on_return(true).disabled(discovered.is_none()).variant(ButtonVariant::Outline).on_press(|s:&mut State|s.prepare_notion_fixture(2)).build(k).key("notion-fixture-create"))
 .child(Button::new("Review restricting fixture proposals").press_on_return(true).variant(ButtonVariant::Outline).on_press(State::review_notion_fixture_restriction).build(k).key("notion-fixture-restrict"));
    if let Some(n) = &s.notion_fixture.notice {
        out = out.child(text(n).font(k.ty.small).wrap_anywhere());
    }
    for r in s
        .runs
        .iter()
        .filter(|r| r.bot == owner && r.chat == chat)
        .take(32)
    {
        if let Ok(p) = receipt(r, owner, chat, url) {
            out=out.child(text(format!("{} · local fixture run #{}\nPage {} · {}\n{}\nSource digest {}. Stored outcome only; no external Notion effect claimed.",if p.write{"Fixture creation receipt"}else{"Fixture read provenance"},p.run,p.page,p.title,p.body,p.digest)).font(k.ty.small).wrap_anywhere());
        }
    }
    out
}
