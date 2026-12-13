//! Local, reviewed identity construction. No tool/schedule/provider authority.
use crate::app::{Dialog, State};
use rune::TextEdit;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Panel {
    pub name: TextEdit,
    pub objective: TextEdit,
    pub instructions: TextEdit,
    pub review: Option<Review>,
    pub notice: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub objective: String,
    pub instructions: String,
}
#[derive(Clone)]
pub struct Review {
    pub draft: Draft,
    owner: i64,
    chat: i64,
    expires: Instant,
}
impl Draft {
    fn checked(panel: &Panel) -> Result<Self, &'static str> {
        let review = crate::agent_template_draft::review_template(
            crate::agent_template_draft::TemplateProposal {
                name: panel.name.text.trim(),
                objective: panel.objective.text.trim(),
                instructions: panel.instructions.text.trim(),
                schedule_description: None,
                proposed_tool_ids: &[],
            },
            &[],
        )?;
        let proposal = review.proposal();
        let result = Self {
            name: proposal.name.into(),
            objective: proposal.objective.into(),
            instructions: proposal.instructions.into(),
        };
        if result.name.chars().count() > 60
            || [&result.name, &result.objective, &result.instructions]
                .iter()
                .any(|s| !crate::intelligence::safe_identity(s))
            || !crate::intelligence::safe_identity(&result.identity())
        {
            return Err("Name too long or identity contains secret-like input.");
        }
        Ok(result)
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
