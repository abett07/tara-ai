//! Local, reviewed identity construction. No tool/schedule/provider authority.
use crate::app::{Dialog, State};
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub struct Panel {
    pub instance: u64,
    pub ai_objective: TextEdit,
    pub library: Vec<crate::agent_template_library::Revision>,
    pub restoration_review: Option<(u64, crate::agent_template_library::RestoreReview, Instant)>,
    pub restoration_history: Vec<crate::agent_template_library::Restoration>,
    pub share_source: Option<crate::agent_template_library::Revision>,
    pub share_review: Option<(crate::agent_template_library::Share, Instant)>,
    pub share_provenance: Vec<crate::agent_template_library::Provenance>,
    pub outgoing_shares: Option<(i64, i64, Vec<crate::agent_template_library::OutgoingShare>)>,
    pub share_retirement_review: Option<(
        u64,
        crate::agent_template_library::ShareRetirementReview,
        Instant,
    )>,
    pub library_base: Option<crate::agent_template_library::Revision>,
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
            ai_objective: TextEdit::default(),
            library: Vec::new(),
            restoration_review: None,
            restoration_history: Vec::new(),
            share_source: None,
            share_review: None,
            share_provenance: vec![],
            outgoing_shares: None,
            share_retirement_review: None,
            library_base: None,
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

pub(crate) const TOOL_IDS: &[&str] = &[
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
    library_base: Option<crate::agent_template_library::Revision>,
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
    pub(crate) fn decode(data: &[u8]) -> Result<Self, &'static str> {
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
    pub(crate) fn encode(&self) -> Result<String, &'static str> {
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
        self.refresh_agent_template_library();
    }
    pub fn request_agent_builder_ai(&mut self) {
        self.clear_share_retirement();
        if self.dialog != Dialog::AgentBuilder || !self.live_allowed() || self.current().archived {
            return;
        }
        let task = self.agent_builder.ai_objective.text.trim().to_owned();
        if task.is_empty()
            || task.len() > 1000
            || task.chars().any(char::is_control)
            || !crate::intelligence::safe_identity(&task)
        {
            self.agent_builder.notice =
                Some("Use a nonempty, nonsecret objective within 1000 bytes.");
            return;
        }
        self.checkpoint();
        if self.storage_error.is_some() || !self.backend_snapshot_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self.store.as_mut().unwrap().request_team_assist(
            bot,
            chat,
            &crate::team_ai::Input::AgentTemplate { task },
        );
        if result.is_err() {
            self.agent_builder.notice =
                Some("Cannot prepare proposal; check saved workspace and limits.");
            return;
        }
        self.agent_builder = Panel::default();
        self.dialog = Dialog::None;
        self.show_chat();
        self.show_activity = true;
        self.activity_tab = 1;
        self.mobile_pane = crate::app::MobilePane::Activity;
        self.refresh_runs();
    }
    pub fn review_ai_agent_template(&mut self, run: &crate::runs::Run) {
        if !self.live_allowed()
            || self.current().archived
            || run.bot != self.active_bot_id()
            || run.chat != self.current().id
        {
            return;
        }
        self.checkpoint();
        if self.storage_error.is_some() || !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_ref()
            .unwrap()
            .team_agent_template(run.bot, run.chat, run);
        let Ok(draft) = result else {
            self.run_error = Some(
                "Invalid, stale or unavailable agent template output. Nothing created.".into(),
            );
            return;
        };
        self.agent_builder = Panel::default();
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
        self.agent_builder.notice =
            Some("AI draft only. Edit and review before creating an agent.");
        self.dialog = Dialog::AgentBuilder;
        self.refresh_agent_template_library();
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
                    library_base: self.agent_builder.library_base.clone(),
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
                self.agent_builder.library_base = None;
                self.agent_builder.notice =
                    Some("Imported as editable data only. Review before creating.");
            }
            Err(error) => self.agent_builder.notice = Some(error),
        }
    }
    pub fn review_agent_template_restore(
        &mut self,
        instance: u64,
        chat: i64,
        selected: &crate::agent_template_library::Revision,
    ) {
        self.clear_share_retirement();
        if self.dialog != Dialog::AgentBuilder
            || self.agent_builder.instance != instance
            || self.current().id != chat
            || self.current().archived
            || !self.live_allowed()
            || selected.owner != self.active_bot_id()
            || !self.agent_builder.library.contains(selected)
        {
            return;
        }
        self.agent_builder.restoration_review = None;
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let res = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::agent_template_library::review_restore(tx, bot, chat, selected)
        });
        self.agent_builder.restoration_review = res
            .ok()
            .map(|r| (instance, r, Instant::now() + Duration::from_secs(300)));
        if self.agent_builder.restoration_review.is_none() {
            self.agent_builder.notice = Some("Exact template restoration review unavailable.");
        }
    }
    pub fn confirm_agent_template_restore(&mut self, instance: u64, nonce: &str) {
        if !self
            .agent_builder
            .restoration_review
            .as_ref()
            .is_some_and(|(i, r, _)| *i == instance && r.nonce == nonce)
        {
            return;
        }
        let (_, r, until) = self.agent_builder.restoration_review.take().unwrap();
        if self.dialog != Dialog::AgentBuilder
            || self.agent_builder.instance != instance
            || self.current().id != r.chat
            || self.current().archived
            || !self.live_allowed()
            || r.selected.owner != self.active_bot_id()
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let res = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::agent_template_library::restore(tx, r.selected.owner, r.chat, &r)
        });
        self.refresh_agent_template_library();
        self.agent_builder.notice = Some(if res.is_ok() {
            "Historical template saved as a new inert revision; no permissions changed."
        } else {
            "Exact template, source or review changed; review again."
        });
    }
    pub fn refresh_agent_template_library(&mut self) {
        self.clear_share_retirement();
        self.agent_builder.restoration_review = None;
        self.agent_builder.restoration_history.clear();
        let result = self.store.as_ref().map(|s| {
            let rows =
                crate::agent_template_library::versions(s.connection(), self.active_bot_id())?;
            let origins = crate::agent_template_library::provenance(
                s.connection(),
                self.active_bot_id(),
                &rows,
            )?;
            let restores = crate::agent_template_library::restore_history(
                s.connection(),
                self.active_bot_id(),
            )?;
            Ok::<_, rusqlite::Error>((rows, origins, restores))
        });
        match result {
            Some(Ok((rows, origins, restores))) => {
                self.agent_builder.restoration_history = restores;
                self.agent_builder.library = rows;
                self.agent_builder.share_provenance = origins;
            }
            _ => {
                self.agent_builder.library.clear();
                self.agent_builder.share_provenance.clear();
                self.agent_builder.share_source = None;
                self.agent_builder.share_review = None;
                if self.store.is_some() {
                    self.agent_builder.notice = Some(
                        "Saved template revision or origin evidence unavailable. Library loading and sharing blocked.",
                    );
                }
            }
        }
    }
    pub fn clear_share_retirement(&mut self) {
        self.agent_builder.outgoing_shares = None;
        self.agent_builder.share_retirement_review = None;
    }
    fn share_retirement_scope(&self, instance: u64, owner: i64, chat: i64) -> bool {
        self.dialog == Dialog::AgentBuilder
            && self.agent_builder.instance == instance
            && self.live_allowed()
            && !self.current().archived
            && self.active_bot_id() == owner
            && self.current().id == chat
    }
    pub fn inspect_outgoing_template_shares(&mut self, instance: u64) {
        self.clear_share_retirement();
        let owner = self.active_bot_id();
        let chat = self.current().id;
        if !self.share_retirement_scope(instance, owner, chat) {
            return;
        }
        match crate::agent_template_library::outgoing_shares(
            self.store.as_ref().unwrap().connection(),
            owner,
            chat,
        ) {
            Ok(rows) => self.agent_builder.outgoing_shares = Some((owner, chat, rows)),
            Err(_) => self.agent_builder.notice = Some("Outgoing template provenance unavailable."),
        }
    }
    pub fn review_template_share_retirement(
        &mut self,
        instance: u64,
        expected: &crate::agent_template_library::OutgoingShare,
    ) {
        self.agent_builder.share_retirement_review = None;
        let owner = self.active_bot_id();
        let chat = self.current().id;
        if !self.share_retirement_scope(instance, owner, chat)
            || !self
                .agent_builder
                .outgoing_shares
                .as_ref()
                .is_some_and(|(b, c, rows)| *b == owner && *c == chat && rows.contains(expected))
        {
            return;
        }
        match crate::agent_template_library::preview_retire_share(
            self.store.as_ref().unwrap().connection(),
            owner,
            chat,
            expected,
            crate::runs::unix_now(),
        ) {
            Ok(r) => {
                self.agent_builder.share_retirement_review =
                    Some((instance, r, Instant::now() + Duration::from_secs(300)))
            }
            Err(_) => {
                self.agent_builder.notice =
                    Some("Exact sharing provenance changed or history capacity reached.")
            }
        }
    }
    pub fn confirm_template_share_retirement(&mut self, instance: u64, nonce: &str) {
        if !self
            .agent_builder
            .share_retirement_review
            .as_ref()
            .is_some_and(|(i, r, _)| *i == instance && r.nonce == nonce)
        {
            return;
        }
        let (_, r, until) = self.agent_builder.share_retirement_review.take().unwrap();
        if !self.share_retirement_scope(instance, r.evidence.owner, r.chat)
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                crate::agent_template_library::confirm_retire_share(
                    tx,
                    r.evidence.owner,
                    r.chat,
                    &r,
                    nonce,
                    crate::runs::unix_now(),
                )
            })
            .is_ok();
        self.inspect_outgoing_template_shares(instance);
        self.agent_builder.notice = Some(if ok {
            "Source-side provenance retired. Recipient copy, versions and grants unchanged."
        } else {
            "Provenance changed or review expired."
        });
    }
    pub fn select_template_share(
        &mut self,
        instance: u64,
        source: &crate::agent_template_library::Revision,
    ) {
        if self.dialog != Dialog::AgentBuilder
            || self.agent_builder.instance != instance
            || !self.live_allowed()
            || self.current().archived
            || source.owner != self.active_bot_id()
        {
            return;
        }
        self.refresh_agent_template_library();
        self.agent_builder.share_source = self
            .agent_builder
            .library
            .contains(source)
            .then(|| source.clone());
        self.agent_builder.share_review = None;
    }
    pub fn review_template_share(&mut self, recipient: i64, chat: i64) {
        self.clear_share_retirement();
        self.agent_builder.share_review = None;
        if self.dialog != Dialog::AgentBuilder || !self.live_allowed() || self.current().archived {
            return;
        }
        let Some(source) = self.agent_builder.share_source.as_ref() else {
            return;
        };
        match crate::agent_template_library::preview_share(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            source,
            recipient,
            chat,
        ) {
            Ok(r) => {
                self.agent_builder.share_review =
                    Some((r, Instant::now() + Duration::from_secs(300)))
            }
            Err(_) => {
                self.agent_builder.notice = Some(
                    "Template or recipient unavailable, or this exact revision already shared.",
                )
            }
        }
    }
    pub fn confirm_template_share(&mut self) {
        let Some((r, until)) = self.agent_builder.share_review.take() else {
            return;
        };
        if self.dialog != Dialog::AgentBuilder
            || !self.live_allowed()
            || self.current().archived
            || r.source.owner != self.active_bot_id()
            || r.source_chat != self.current().id
            || self.agent_builder.share_source.as_ref() != Some(&r.source)
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                crate::agent_template_library::share(tx, r.source.owner, r.source_chat, &r)
            })
            .is_ok();
        if ok {
            self.agent_builder.share_source = None;
        }
        self.agent_builder.notice = Some(if ok {
            "Reviewed template copied to recipient library. No agent, grant or schedule created."
        } else {
            "Template share rejected: source/recipient changed or capacity."
        });
    }
    pub fn load_agent_template_revision(
        &mut self,
        instance: u64,
        expected: &crate::agent_template_library::Revision,
    ) {
        if self.dialog != Dialog::AgentBuilder
            || self.agent_builder.instance != instance
            || expected.owner != self.active_bot_id()
            || self.current().archived
            || !self.live_allowed()
        {
            return;
        }
        self.refresh_agent_template_library();
        if !self.agent_builder.library.contains(expected) {
            self.agent_builder.notice = Some("Template revision unavailable.");
            return;
        }
        let draft = expected.draft.clone();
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
        self.agent_builder.library_base = Some(expected.clone());
        self.agent_builder.instance = Panel::default().instance;
        self.agent_builder.share_source = None;
        self.agent_builder.share_review = None;
        self.agent_builder.review = None;
        self.agent_builder.notice = Some(
            "Loaded exact revision. Saving an update requires the latest revision; older revisions may be saved as a new template.",
        );
    }
    pub fn detach_agent_template_revision(&mut self) {
        if self.dialog == Dialog::AgentBuilder {
            self.agent_builder.library_base = None;
            self.agent_builder.review = None;
        }
    }
    pub fn save_agent_template_revision(&mut self) {
        self.clear_share_retirement();
        let Some(review) = self.agent_builder.review.clone() else {
            return;
        };
        if self.dialog != Dialog::AgentBuilderReview
            || !self.live_allowed()
            || self.current().archived
            || review.owner != self.active_bot_id()
            || review.chat != self.current().id
            || Instant::now() >= review.expires
            || Draft::checked(&self.agent_builder).ok().as_ref() != Some(&review.draft)
            || self.agent_builder.library_base != review.library_base
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::agent_template_library::save(
                tx,
                review.owner,
                review.chat,
                review.library_base.as_ref(),
                &review.draft,
            )
        });
        match result {
            Ok(saved) => {
                self.agent_builder.library_base = Some(saved);
                self.agent_builder.review = None;
                self.dialog = Dialog::AgentBuilder;
                self.agent_builder.notice =
                    Some("Reviewed template revision saved. No agent or grant created.");
                self.refresh_agent_template_library();
            }
            Err(_) => {
                self.agent_builder.notice =
                    Some("Template save rejected: stale revision, unchanged draft or capacity.")
            }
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
        self.clear_share_retirement();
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
    fn exact_template_share_inert_copy_replay_recipient_scope_and_reopen() {
        let path = std::env::temp_dir().join(format!(
            "tara-template-share-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        draft(&mut s);
        s.agent_builder.tools.replace_text("draft_note");
        s.agent_builder.schedule.replace_text("Weekly review");
        s.preview_agent_builder();
        s.save_agent_template_revision();
        let old = s.agent_builder.library[0].clone();
        s.agent_builder
            .instructions
            .replace_text("New instructions.");
        s.preview_agent_builder();
        s.save_agent_template_revision();
        s.preview_agent_builder();
        s.confirm_agent_builder();
        s.checkpoint();
        let recipient = s.active_bot_id();
        let target = s.current().id;
        assert_ne!(owner, recipient);
        s.choose_bot(owner);
        s.open_bots();
        s.open_agent_builder();
        s.select_template_share(s.agent_builder.instance, &old);
        s.review_template_share(recipient, chat);
        assert!(s.agent_builder.share_review.is_none());
        s.review_template_share(recipient, target);
        assert!(s.agent_builder.share_review.is_some());
        s.confirm_template_share();
        let store = s.store.as_ref().unwrap();
        let copies =
            crate::agent_template_library::versions(store.connection(), recipient).unwrap();
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].draft, old.draft);
        assert_ne!(copies[0].id, old.id);
        assert!(store.runs().unwrap().is_empty());
        assert!(store.schedules().unwrap().valid.is_empty());
        assert!(store.connector_grants(recipient).unwrap().is_empty());
        s.select_template_share(s.agent_builder.instance, &old);
        s.review_template_share(recipient, target);
        assert!(s.agent_builder.share_review.is_none());
        drop(s);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        s.choose_bot(recipient);
        s.open_bots();
        s.open_agent_builder();
        assert_eq!(s.agent_builder.library, copies);
        assert!(s.agent_builder.share_provenance[0].original);
        assert_eq!(s.agent_builder.share_provenance[0].source, old.id);
        let mut edited = copies[0].draft.clone();
        edited.instructions = "Edited recipient instructions".into();
        let store = s.store.as_mut().unwrap();
        let v2 = store
            .intelligence_write(|tx| {
                crate::agent_template_library::save(
                    tx,
                    recipient,
                    target,
                    Some(&copies[0]),
                    &edited,
                )
            })
            .unwrap();
        let rows = crate::agent_template_library::versions(store.connection(), recipient).unwrap();
        assert_eq!(rows, [v2, copies[0].clone()]);
        assert!(
            crate::agent_template_library::provenance(store.connection(), recipient, &rows)
                .unwrap()[0]
                .original
        );
        store
            .connection()
            .execute(
                "UPDATE local_agent_template_shares SET digest=? WHERE copy_id=?",
                rusqlite::params!["0".repeat(64), copies[0].id],
            )
            .unwrap();
        assert!(crate::agent_template_library::versions(store.connection(), recipient).is_err());
        s.refresh_agent_template_library();
        assert!(s.agent_builder.library.is_empty());
        assert!(s.agent_builder.share_provenance.is_empty());
        s.load_agent_template_revision(s.agent_builder.instance, &copies[0]);
        assert!(s.agent_builder.library_base.is_none());

        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn template_revision_integrity_rejects_missing_head_gap_and_noncanonical() {
        use crate::agent_template_library as l;
        let path = std::env::temp_dir().join(format!(
            "tara-template-integrity-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let chat = s.current().id;
        draft(&mut s);
        s.preview_agent_builder();
        s.save_agent_template_revision();
        let v1 = s.agent_builder.library[0].clone();
        let mut revised = v1.draft.clone();
        revised.instructions = "Synthetic second revision".into();
        let store = s.store.as_mut().unwrap();
        let v2 = store
            .intelligence_write(|tx| l::save(tx, owner, chat, Some(&v1), &revised))
            .unwrap();
        assert_eq!(
            l::versions(store.connection(), owner).unwrap(),
            [v2.clone(), v1.clone()]
        );
        let c = store.connection();
        c.execute(
            "UPDATE local_agent_templates SET revision=3 WHERE id=?",
            [v1.id],
        )
        .unwrap();
        assert!(l::versions(c, owner).is_err());
        c.execute(
            "UPDATE local_agent_templates SET revision=2 WHERE id=?",
            [v1.id],
        )
        .unwrap();
        c.execute(
            "DELETE FROM local_agent_template_versions WHERE template_id=? AND revision=1",
            [v1.id],
        )
        .unwrap();
        assert!(l::versions(c, owner).is_err());
        c.execute(
            "INSERT INTO local_agent_template_versions VALUES(?,1,?)",
            rusqlite::params![v1.id, v1.draft.encode().unwrap() + " "],
        )
        .unwrap();
        assert!(l::versions(c, owner).is_err());
        c.execute(
            "UPDATE local_agent_template_versions SET body=? WHERE template_id=? AND revision=1",
            rusqlite::params![v1.draft.encode().unwrap(), v1.id],
        )
        .unwrap();
        assert_eq!(l::versions(c, owner).unwrap(), [v2, v1]);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn template_library_review_revisions_reopen_and_stale_edit() {
        let path = std::env::temp_dir().join(format!(
            "tara-template-library-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let bots = s.bots.len();
        draft(&mut s);
        s.agent_builder.tools.replace_text("draft_note");
        s.agent_builder.schedule.replace_text("Weekly review");
        s.save_agent_template_revision();
        assert!(s.agent_builder.library.is_empty());
        s.preview_agent_builder();
        s.save_agent_template_revision();
        let v1 = s.agent_builder.library[0].clone();
        assert_eq!(v1.revision, 1);
        assert_eq!(s.bots.len(), bots);
        assert!(s.runs.is_empty());
        s.agent_builder
            .instructions
            .replace_text("Cite supplied records.");
        s.preview_agent_builder();
        s.save_agent_template_revision();
        let v2 = s.agent_builder.library[0].clone();
        assert_eq!(v2.revision, 2);
        assert_eq!(v2.id, v1.id);
        assert_eq!(s.agent_builder.library[1], v1);
        s.load_agent_template_revision(s.agent_builder.instance, &v1);
        s.agent_builder.instructions.replace_text("Stale change.");
        s.preview_agent_builder();
        s.save_agent_template_revision();
        assert!(s.dialog == Dialog::AgentBuilderReview);
        assert_eq!(s.agent_builder.library.len(), 2);
        s.revise_agent_builder();
        s.detach_agent_template_revision();
        s.preview_agent_builder();
        s.save_agent_template_revision();
        assert_eq!(s.agent_builder.library.len(), 3);
        assert_ne!(s.agent_builder.library[0].id, v1.id);
        s.close_dialog();
        drop(s);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.active_bot_id(), owner);
        s.open_bots();
        s.open_agent_builder();
        assert_eq!(s.agent_builder.library.len(), 3);
        assert!(s.agent_builder.library.contains(&v1));
        assert!(s.agent_builder.library.contains(&v2));
        s.load_agent_template_revision(s.agent_builder.instance, &v2);
        s.preview_agent_builder();
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), bots + 1);
        assert!(!s.bots.last().unwrap().instructions.contains("draft_note"));
        assert!(s.bots.last().unwrap().routine.is_empty() && s.runs.is_empty());
        s.checkpoint();
        s.open_bots();
        s.open_agent_builder();
        assert!(s.agent_builder.library.is_empty());
        s.load_agent_template_revision(s.agent_builder.instance, &v1);
        assert!(s.agent_builder.name.text.is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn agent_visibility_persists_without_deleting_or_changing_authority() {
        let path =
            std::env::temp_dir().join(format!("tara-agent-hide-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let original = s.active_bot_id();
        let chat = s.current().id;
        draft(&mut s);
        s.preview_agent_builder();
        s.confirm_agent_builder();
        let new = s.active_bot_id();
        s.open_bots();
        s.set_bot_hidden(new, false);
        assert!(!s.bots.iter().find(|b| b.id == new).unwrap().hidden);
        s.set_bot_hidden(original, false);
        s.set_bot_hidden(original, false);
        assert!(s.bots.iter().find(|b| b.id == original).unwrap().hidden);
        s.checkpoint();
        assert!(s.storage_error.is_none());
        drop(s);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        assert!(s.bots.iter().find(|b| b.id == original).unwrap().hidden);
        assert!(
            s.conversations
                .iter()
                .any(|c| c.id == chat && c.bot_id == original)
        );
        assert_eq!(s.active_bot_id(), new);
        s.open_bots();
        s.set_bot_hidden(original, true);
        s.choose_bot(original);
        assert_eq!(s.active_bot_id(), original);
        s.checkpoint();
        assert!(s.storage_error.is_none());
        drop(s);
        let s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        assert!(!s.bots.iter().find(|b| b.id == original).unwrap().hidden);
        drop(s);
        std::fs::remove_file(path).unwrap();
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
    fn ai_builder_requires_approved_isolated_run_and_review() {
        use crate::runs::{Decision, Execution, Status};
        let path =
            std::env::temp_dir().join(format!("tara-builder-ai-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let before = s.bots.len();
        s.bots[0].instructions = "Synthetic private identity marker".into();
        s.mark_dirty();
        draft(&mut s);
        s.agent_builder
            .ai_objective
            .replace_text("Build a synthetic researcher.");
        s.request_agent_builder_ai();
        assert!(s.dialog == Dialog::None);
        let r = s
            .runs
            .iter()
            .find(|r| r.payload.contains("Build a synthetic researcher."))
            .unwrap()
            .clone();
        assert_eq!(r.status, Status::AwaitingApproval);
        let ctx = r.context.as_ref().unwrap();
        assert!(
            ctx.memory_data.is_empty()
                && ctx.memory_trace.is_empty()
                && ctx.personal_data.is_empty()
                && ctx.resume_data.is_none()
        );
        assert!(
            !ctx.instructions
                .contains("Synthetic private identity marker")
        );
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .team_agent_template(r.bot, r.chat, &r)
                .is_err()
        );
        s.review_ai_agent_template(&r);
        assert_eq!(s.bots.len(), before);
        let store = s.store.as_mut().unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        store.decide_run(r.bot, &r, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!("missing approved run")
        };
        let raw = r#"{"schema_version":1,"draft":{"name":"Synthetic researcher","objective":"Compare supplied records","instructions":"Cite sources.","proposed_tool_ids":["draft_note"],"schedule_description":"Weekly review"}}"#;
        store
            .finish_run(run.id, &claim, &Ok(raw.into()), false)
            .unwrap();
        let complete = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        assert!(
            store
                .team_agent_template(1, complete.chat, &complete)
                .is_err()
        );
        assert!(
            store
                .team_agent_template(complete.bot, complete.chat + 1, &complete)
                .is_err()
        );
        let mut forged = complete.clone();
        forged.result = Some(raw.replace("Cite sources.", "Changed"));
        assert!(
            store
                .team_agent_template(complete.bot, complete.chat, &forged)
                .is_err()
        );
        s.review_ai_agent_template(&complete);
        assert!(s.dialog == Dialog::AgentBuilder);
        assert_eq!(s.bots.len(), before);
        assert_eq!(s.agent_builder.tools.text, "draft_note");
        s.preview_agent_builder();
        s.confirm_agent_builder();
        assert_eq!(s.bots.len(), before + 1);
        let new = s.bots.last().unwrap();
        assert!(!new.instructions.contains("draft_note"));
        assert!(new.routine.is_empty() && !new.notifications);
        s.checkpoint();
        assert!(s.storage_error.is_none());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn ai_builder_invalid_result_and_archived_request_rejected() {
        use crate::runs::{Decision, Execution};
        let path = std::env::temp_dir().join(format!(
            "tara-builder-ai-invalid-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let store = s.store.as_mut().unwrap();
        let input = crate::team_ai::Input::AgentTemplate {
            task: "Synthetic task".into(),
        };
        let r = store.request_team_assist(bot, chat, &input).unwrap();
        store.decide_run(bot, &r, Decision::Approve).unwrap();
        let Execution::Reason { run, claim } = store.execute_run().unwrap() else {
            panic!("missing approved run")
        };
        store.finish_run(run.id,&claim,&Ok(r#"{"schema_version":1,"draft":{"name":"Invalid","objective":"Task","instructions":"Read","proposed_tool_ids":["*"],"schedule_description":null}}"#.into()),false).unwrap();
        let complete = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.id == run.id)
            .unwrap();
        assert!(store.team_agent_template(bot, chat, &complete).is_err());
        store
            .connection()
            .execute(
                "INSERT INTO archived_conversations(chat_id) VALUES(?)",
                [chat],
            )
            .unwrap();
        assert!(store.request_team_assist(bot, chat, &input).is_err());
        drop(s);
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
