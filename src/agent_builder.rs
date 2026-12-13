//! Local, reviewed identity construction. No tool/schedule/provider authority.
use crate::app::{Dialog, State};
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub struct Panel {
    pub instance: u64,
    pub name: TextEdit,
    pub objective: TextEdit,
    pub instructions: TextEdit,
    pub tools: TextEdit,
    pub schedule: TextEdit,
    pub review: Option<Review>,
    pub notice: Option<&'static str>,
}

impl Default for Panel {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            instance: NEXT.fetch_add(1, Ordering::Relaxed),
            name: TextEdit::default(),
            objective: TextEdit::default(),
            instructions: TextEdit::default(),
            tools: TextEdit::default(),
            schedule: TextEdit::default(),
            review: None,
            notice: None,
        }
    }
}

const TOOL_IDS: &[&str] = &[
    "draft_note",
    "draft_checklist",
    "reason",
    "read_library",
    "open_website",
    "fetch_website",
    "open_app",
    "mcp_list",
    "mcp_call",
    "delegate",
];
const MAX_FILE: usize = 32 * 1024;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub name: String,
    pub objective: String,
    pub instructions: String,
    pub proposed_tool_ids: Vec<String>,
    pub schedule_description: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Portable {
    schema_version: u32,
    draft: Draft,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Review {
    pub draft: Draft,
    owner: i64,
    chat: i64,
    expires: Instant,
}
impl Draft {
    fn checked(panel: &Panel) -> Result<Self, &'static str> {
        if panel.tools.text.len() > 2048 || panel.schedule.text.len() > 256 {
            return Err("Proposal fields exceed limits.");
        }
        let proposed_tool_ids = if panel.tools.text.trim().is_empty() {
            Vec::new()
        } else {
            panel
                .tools
                .text
                .split(',')
                .map(|x| x.trim().to_owned())
                .collect()
        };
        let schedule = panel.schedule.text.trim();
        let result = Self {
            name: panel.name.text.trim().into(),
            objective: panel.objective.text.trim().into(),
            instructions: panel.instructions.text.trim().into(),
            proposed_tool_ids,
            schedule_description: (!schedule.is_empty()).then(|| schedule.to_owned()),
        };
        result.validate()?;
        Ok(result)
    }
    fn validate(&self) -> Result<(), &'static str> {
        let ids: Vec<_> = self.proposed_tool_ids.iter().map(String::as_str).collect();
        let review = crate::agent_template_draft::review_template(
            crate::agent_template_draft::TemplateProposal {
                name: &self.name,
                objective: &self.objective,
                instructions: &self.instructions,
                schedule_description: self.schedule_description.as_deref(),
                proposed_tool_ids: &ids,
            },
            TOOL_IDS,
        )?;
        let proposal = review.proposal();
        if proposal.name.chars().count() > 60
            || [&self.name, &self.objective, &self.instructions]
                .iter()
                .any(|s| s.trim() != s.as_str() || !crate::intelligence::safe_identity(s))
            || self
                .schedule_description
                .as_ref()
                .is_some_and(|s| s.trim() != s || !crate::intelligence::safe_identity(s))
            || !crate::intelligence::safe_identity(&self.identity())
        {
            return Err("Invalid or secret-like identity/proposal.");
        }
        Ok(())
    }
    fn decode(data: &[u8]) -> Result<Self, &'static str> {
        if data.len() > MAX_FILE {
            return Err("Template exceeds 32 KiB.");
        }
        let value: Portable = serde_json::from_slice(data).map_err(|_| "Invalid template JSON.")?;
        if value.schema_version != 1 {
            return Err("Unsupported template version.");
        }
        value.draft.validate()?;
        Ok(value.draft)
    }
    fn encode(&self) -> Result<String, &'static str> {
        self.validate()?;
        let value = serde_json::to_string_pretty(&Portable {
            schema_version: 1,
            draft: self.clone(),
        })
        .map_err(|_| "Template encoding failed.")?;
        if value.len() > MAX_FILE {
            return Err("Template exceeds 32 KiB.");
        }
        Ok(value)
    }
    pub fn identity(&self) -> String {
        format!(
            "Objective:\n{}\n\nInstructions:\n{}",
            self.objective, self.instructions
        )
    }
}
impl State {
    pub fn open_agent_builder(&mut self) {
        if self.dialog != Dialog::Bots {
            return;
        }
        self.agent_builder = Panel::default();
        self.dialog = Dialog::AgentBuilder;
    }
    pub fn preview_agent_builder(&mut self) {
        if self.dialog != Dialog::AgentBuilder {
            return;
        }
        self.agent_builder.review = None;
        match Draft::checked(&self.agent_builder) {
            Ok(draft) => {
                self.agent_builder.review = Some(Review {
                    draft,
                    owner: self.active_bot_id(),
                    chat: self.current().id,
                    expires: Instant::now() + Duration::from_secs(300),
                });
                self.agent_builder.notice = None;
                self.dialog = Dialog::AgentBuilderReview;
            }
            Err(error) => self.agent_builder.notice = Some(error),
        }
    }
    pub fn revise_agent_builder(&mut self) {
        if self.dialog == Dialog::AgentBuilderReview {
            self.agent_builder.review = None;
            self.dialog = Dialog::AgentBuilder;
        }
    }
    pub fn agent_template_import_snapshot(&self) -> (u64, i64, i64, [String; 5]) {
        (
            self.agent_builder.instance,
            self.active_bot_id(),
            self.current().id,
            [
                self.agent_builder.name.text.clone(),
                self.agent_builder.objective.text.clone(),
                self.agent_builder.instructions.text.clone(),
                self.agent_builder.tools.text.clone(),
                self.agent_builder.schedule.text.clone(),
            ],
        )
    }
    pub fn import_agent_template(&mut self, snapshot: &(u64, i64, i64, [String; 5]), path: &Path) {
        if self.dialog != Dialog::AgentBuilder || &self.agent_template_import_snapshot() != snapshot
        {
            return;
        }
        let result = crate::library::bytes(path, MAX_FILE)
            .map_err(|_| "Could not read bounded regular template file.")
            .and_then(|data| Draft::decode(&data));
        match result {
            Ok(draft) => {
                self.agent_builder.name.replace_text(draft.name);
                self.agent_builder.objective.replace_text(draft.objective);
                self.agent_builder
                    .instructions
                    .replace_text(draft.instructions);
                self.agent_builder
                    .tools
                    .replace_text(draft.proposed_tool_ids.join(", "));
                self.agent_builder
                    .schedule
                    .replace_text(draft.schedule_description.unwrap_or_default());
                self.agent_builder.review = None;
                self.agent_builder.notice =
                    Some("Imported as editable data only. Review before creating.");
            }
            Err(error) => self.agent_builder.notice = Some(error),
        }
    }
    pub fn export_agent_template(&mut self, snapshot: &Review, path: &Path) {
        let valid = self.dialog == Dialog::AgentBuilderReview
            && self.agent_builder.review.as_ref() == Some(snapshot)
            && snapshot.owner == self.active_bot_id()
            && snapshot.chat == self.current().id
            && Instant::now() < snapshot.expires
            && Draft::checked(&self.agent_builder).ok().as_ref() == Some(&snapshot.draft);
        if !valid {
            return;
        }
        self.agent_builder.notice = Some(match snapshot.draft.encode() {
            Ok(body) => match crate::tools::export_new(path, &body) {
                Ok(()) => "Template exported as new file. Proposals are inert.",
                Err(_) => "Export failed; existing files never overwritten.",
            },
            Err(error) => error,
        });
    }
    pub fn confirm_agent_builder(&mut self) {
        if self.dialog != Dialog::AgentBuilderReview {
            return;
        }
        let Some(review) = self.agent_builder.review.take() else {
            return;
        };
        if Instant::now() >= review.expires
            || review.owner != self.active_bot_id()
            || review.chat != self.current().id
            || Draft::checked(&self.agent_builder).ok().as_ref() != Some(&review.draft)
        {
            self.agent_builder.notice = Some("Review expired or changed. Review again.");
            self.dialog = Dialog::AgentBuilder;
            return;
        }
        self.bot_name.replace_text(review.draft.name.clone());
        self.bot_instructions.replace_text(review.draft.identity());
        // The existing local bot creation path creates an empty independent
        // conversation, no routines or notifications and no execution grants.
        self.create_bot();
        self.agent_builder = Panel::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(s: &mut State) {
        s.open_bots();
        s.open_agent_builder();
        s.agent_builder.name.replace_text("Research assistant");
        s.agent_builder
            .objective
            .replace_text("Compare supplied records.");
        s.agent_builder
            .instructions
            .replace_text("Keep sources. Ask before acting.");
    }
    #[test]
    fn review_is_inert_and_confirm_creates_one_isolated_bot() {
        let mut s = State::default();
        let bots = s.bots.len();
        let chats = s.conversations.len();
        draft(&mut s);
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), bots);
        s.preview_agent_builder();
        assert_eq!(s.bots.len(), bots);
        assert_eq!(s.conversations.len(), chats);
        let identity = s.agent_builder.review.as_ref().unwrap().draft.identity();
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), bots + 1);
        assert_eq!(s.conversations.len(), chats + 1);
        let bot = s.bots.last().unwrap();
        assert_eq!(bot.instructions, identity);
        assert!(!bot.notifications && bot.routine.is_empty());
        assert_eq!(s.current().bot_id, bot.id);
        assert!(s.current().messages.is_empty());
        assert!(s.runs.is_empty());
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), bots + 1);
    }
    #[test]
    fn changed_expired_and_closed_reviews_never_create() {
        let mut s = State::default();
        draft(&mut s);
        let bots = s.bots.len();
        s.preview_agent_builder();
        s.agent_builder.objective.replace_text("Changed objective");
        s.confirm_agent_builder();
        assert!(s.dialog == Dialog::AgentBuilder);
        s.preview_agent_builder();
        s.agent_builder.review.as_mut().unwrap().expires = Instant::now();
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), bots);
        s.preview_agent_builder();
        s.close_dialog();
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), bots);
        assert!(s.agent_builder.review.is_none());
    }
    #[test]
    fn rejects_invalid_or_secret_like_identity() {
        let mut s = State::default();
        draft(&mut s);
        for instructions in ["", "password=synthetic", "invalid\0text"] {
            s.agent_builder.instructions.replace_text(instructions);
            s.preview_agent_builder();
            assert!(s.dialog == Dialog::AgentBuilder);
            assert!(s.agent_builder.review.is_none());
        }
        s.agent_builder
            .instructions
            .replace_text("Compare records.");
        s.agent_builder.name.replace_text("a".repeat(61));
        s.preview_agent_builder();
        assert!(s.agent_builder.review.is_none());
    }
    #[test]
    fn saved_identity_survives_reopen_without_authority() {
        let path =
            std::env::temp_dir().join(format!("tara-builder-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let old_bots = s.bots.len();
        draft(&mut s);
        s.preview_agent_builder();
        s.confirm_agent_builder();
        let id = s.active_bot_id();
        s.checkpoint();
        assert!(s.storage_error.is_none());
        drop(s);
        let reopened = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        assert_eq!(reopened.bots.len(), old_bots + 1);
        let agent = reopened.bots.iter().find(|b| b.id == id).unwrap();
        assert_eq!(
            agent.instructions,
            "Objective:\nCompare supplied records.\n\nInstructions:\nKeep sources. Ask before acting."
        );
        assert!(!agent.notifications && agent.routine.is_empty());
        assert!(reopened.runs.is_empty());
        assert!(reopened.agent_builder.review.is_none());
        assert_eq!(
            reopened
                .conversations
                .iter()
                .filter(|c| c.bot_id == id && c.messages.is_empty())
                .count(),
            1
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn portable_roundtrip_and_inert_proposals() {
        let mut s = State::default();
        draft(&mut s);
        s.agent_builder
            .tools
            .replace_text("draft_note, open_website");
        s.agent_builder
            .schedule
            .replace_text("Weekly reviewed summary");
        s.preview_agent_builder();
        let review = s.agent_builder.review.clone().unwrap();
        let path = std::env::temp_dir().join(format!("tara-template-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        s.export_agent_template(&review, &path);
        let data = std::fs::read(&path).unwrap();
        assert_eq!(Draft::decode(&data).unwrap(), review.draft);
        s.export_agent_template(&review, &path);
        assert_eq!(std::fs::read(&path).unwrap(), data);
        s.revise_agent_builder();
        let snapshot = s.agent_template_import_snapshot();
        s.agent_builder.name.replace_text("Later edit");
        s.import_agent_template(&snapshot, &path);
        assert_eq!(s.agent_builder.name.text, "Later edit");
        let snapshot = s.agent_template_import_snapshot();
        s.import_agent_template(&snapshot, &path);
        assert_eq!(s.agent_builder.tools.text, "draft_note, open_website");
        assert!(s.agent_builder.review.is_none());
        s.preview_agent_builder();
        s.confirm_agent_builder();
        let bot = s.bots.last().unwrap();
        assert!(!bot.instructions.contains("open_website"));
        assert!(!bot.instructions.contains("Weekly reviewed summary"));
        assert!(bot.routine.is_empty() && !bot.notifications && s.runs.is_empty());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn portable_rejects_unknown_duplicate_invalid_and_oversize() {
        let mut s = State::default();
        draft(&mut s);
        let valid = Draft::checked(&s.agent_builder).unwrap().encode().unwrap();
        for body in [
            valid.replace("\"schema_version\": 1", "\"schema_version\": 2"),
            valid.replace(
                "\"schema_version\": 1",
                "\"schema_version\": 1, \"grants\": true",
            ),
            valid.replace(
                "\"schema_version\": 1",
                "\"schema_version\": 1, \"schema_version\": 1",
            ),
        ] {
            assert!(Draft::decode(body.as_bytes()).is_err());
        }
        assert!(Draft::decode(&vec![b' '; MAX_FILE + 1]).is_err());
        for tools in ["*", "admin", "draft_note, draft_note", "draft_note,"] {
            s.agent_builder.tools.replace_text(tools);
            assert!(Draft::checked(&s.agent_builder).is_err());
        }
        s.agent_builder.tools.replace_text("");
        s.agent_builder.schedule.replace_text("password=synthetic");
        assert!(Draft::checked(&s.agent_builder).is_err());
    }
    #[test]
    fn changed_capability_or_schedule_invalidates_review() {
        let mut s = State::default();
        draft(&mut s);
        let count = s.bots.len();
        s.preview_agent_builder();
        s.agent_builder.tools.replace_text("reason");
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), count);
        s.preview_agent_builder();
        s.agent_builder.schedule.replace_text("Weekly");
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), count);
        assert!(s.agent_builder.review.is_none());
    }
    #[test]
    fn changed_chat_cannot_consume_review() {
        let mut s = State::default();
        draft(&mut s);
        let bots = s.bots.len();
        s.preview_agent_builder();
        s.new_conversation();
        s.dialog = Dialog::AgentBuilderReview;
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), bots);
    }
}
