use std::{
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};

use rune::{Key, KeyEvent, TextEdit, Tx, Waker};

use crate::{
    services::{
        Message, MockChat, Role, STARTERS,
        chatgpt::{
            identity::AccountInfo,
            runtime::{self, Action as AuthAction, AuthJob, Model as ChatGptModel},
        },
        provider::{Completion, Event, ProviderConfig, Stream},
    },
    storage::{SaveError, Store, local_path},
    theme::Appearance,
    workspace::{Item, Section},
};

const UNTITLED: &str = "New conversation";

#[derive(Default, PartialEq, Eq)]
pub enum MobilePane {
    #[default]
    Chat,
    History,
    Activity,
}

#[derive(Default, PartialEq, Eq)]
pub enum Dialog {
    #[default]
    None,
    Settings,
    AppearanceSettings,
    DataControls,
    ArchivedChats,
    AttachMenu,
    Rename(i64),
    Delete(i64),
    MessageActions(usize),
    AvatarMenu,
    EditProfile,
    Soul,
    Memories,
    ContextTrace,
    VoicePreview,
    CallPreview,
    InvitePreview,
    EmailPreview,
    WalletPreview,
    GoalCategory,
    PersonalEdit,
    PlanEdit,
    FeedPrompt,
    CreateSpace,
    AppMenu,
    Shortcuts,
    AvatarStudio,
    ProviderSettings,
    Bots,
    CreateBot,
    AgentBuilder,
    AgentBuilderReview,
    GroupDiscussions,
    BotDetails,
    BotComputer,
    BotRoutine,
    EditBot,
    Marketplace,
    MarketplaceDivisions,
    TemplateReview(usize),
}

#[derive(Default)]
pub struct SettingsDraft {
    pub live: bool,
    pub base_url: TextEdit,
    pub model: TextEdit,
    pub chatgpt: bool,
    pub chatgpt_client: Option<String>,
}

pub struct Conversation {
    pub id: i64,
    pub title: String,
    pub messages: Vec<Message>,
    pub draft: TextEdit,
    pub named: bool,
    pub reply_to: Option<usize>,
    pub bot_id: i64,
    pub archived: bool,
    pub parent_chat: Option<i64>,
    /// Last observed message activity; legacy or empty chats have no inferred date.
    pub updated_at_ms: Option<i64>,
}

impl Conversation {
    pub fn new(id: i64, title: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            id,
            title: title.into(),
            messages,
            draft: TextEdit::default(),
            named: false,
            reply_to: None,
            bot_id: 0,
            archived: false,
            parent_chat: None,
            updated_at_ms: None,
        }
    }

    fn record_message_activity(&mut self) {
        let now = jiff::Timestamp::now().as_millisecond();
        if now >= 0 {
            self.updated_at_ms = Some(now);
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct StreamScope {
    owner: i64,
    transcript: String,
    instructions: String,
    provider: ProviderConfig,
}

struct Pending {
    generation: String,
    chat: i64,
    scope: StreamScope,
    stream: Stream,
    text: String,
}

struct PendingRun {
    started: Instant,
    observation: Option<crate::benchmark_store::Observation>,
    next_heartbeat: Instant,
    id: i64,
    claim: String,
    stream: Option<Stream>,
    text: String,
    outcome: Option<Result<String, String>>,
    uncertain: bool,
}

pub struct CandidateEdit {
    pub base: Option<i64>,
    pub source: Option<crate::runs::Run>,
    pub fields: [TextEdit; crate::job_store::LABELS.len()],
}

pub struct JobFieldEdit {
    pub draft_id: i64,
    pub key: TextEdit,
    pub required: bool,
    pub answer_key: Option<String>,
    pub answer: TextEdit,
}
pub struct State {
    pub intelligence: crate::intelligence_app::IntelligenceUi,
    pub conversations: Vec<Conversation>,
    pub active: usize,
    pub appearance: Appearance,
    pub presentation: crate::theme::Presentation,
    pub search: TextEdit,
    pub library_entries: Vec<crate::library::Entry>,
    pub source_records: Vec<crate::records::Record>,
    pub job_shortlist: crate::job_shortlist::Panel,
    pub job_visibility: std::collections::HashMap<i64, crate::job_saved::Visibility>,
    pub job_visibility_review: Option<(crate::job_saved::Review, String, Instant)>,
    pub job_visibility_history: Option<(i64, i64, crate::job_saved::History)>,
    pub show_unsaved_jobs: bool,
    pub matching_jobs_only: bool,
    pub job_match_inspection: Option<crate::job_match::Evidence>,
    pub job_location_filter: TextEdit,
    pub candidate_history: crate::job_store::Panel,
    pub job_data: crate::job_store::Snapshot,
    pub job_edit: Option<CandidateEdit>,
    pub job_field_edit: Option<JobFieldEdit>,
    pub job_notice: Option<String>,
    pub job_evidence: Option<crate::job_store::PreparationEvidence>,
    pub external_job_review: crate::external_job_review::Panel,
    pub ats_reviews: Vec<crate::ats_backend::ReviewRecord>,
    pub local_ats: crate::local_ats_native::Panel,
    pub local_ats_history: Vec<crate::local_ats::History>,
    pub ats_preview: Option<crate::ats_backend::Manifest>,
    pub job_cancel_confirm: Option<crate::job_store::cancellation::Review>,
    pub job_cancel_history: Option<(i64, i64, crate::job_store::cancellation::History)>,
    pub job_removal: Option<(i64, crate::job_store::Removal, std::time::Instant)>,
    pub job_recovery: Option<(i64, crate::job_store::Recovery, std::time::Instant)>,
    pub saved_sources: Vec<i64>,
    pub record_offset: usize,
    pub library_media: bool,
    pub library_query: TextEdit,
    pub library_error: Option<String>,
    pub library_rename: Option<(i64, i64, String)>,
    pub library_rename_text: TextEdit,
    pub library_selected: Option<i64>,
    pub file_export: crate::reviewed_file_export::Panel,
    pub library_remove_confirm: Option<crate::library::RemovalReview>,
    pub library_removal_history: Option<(i64, i64, Vec<crate::library::RemovalReceipt>)>,
    pub library_read_policy_review: Option<(i64, crate::connector_policy::LibraryPolicy, Instant)>,
    pub gmail: crate::gmail_native::Panel,
    pub connector_query: TextEdit,
    pub github_repo: TextEdit,
    pub connector_connected: bool,
    pub connector_policy: Option<crate::connector_policy::Policy>,
    pub connector_policy_review: Option<crate::connector_policy::Policy>,
    pub connector_policy_notice: Option<String>,
    pub connector_history_scope: Option<(i64, crate::connector_backend::Grant)>,
    pub connector_read_policy_review: Option<(i64, crate::connector_backend::Inventory, Instant)>,
    pub preflight_policy: Option<crate::security_preflight::Policy>,
    pub preflight_policy_review: Option<crate::security_preflight::PolicyReview>,
    pub preflight_history: Option<(i64, i64, Vec<crate::security_preflight::Transition>)>,
    pub launcher_policies: Vec<crate::connector_policy::LauncherPolicy>,
    pub launcher_policy_review: Option<(i64, crate::connector_policy::LauncherPolicy, Instant)>,
    pub website_policy_input: TextEdit,
    pub website_policies: Vec<crate::connector_policy::WebsitePolicy>,
    pub website_policy_review: Option<(i64, crate::connector_policy::WebsitePolicy, Instant)>,
    pub recipient_policies: Vec<crate::connector_policy::RecipientPolicy>,
    pub recipient_policy_review: Option<(i64, crate::connector_policy::RecipientPolicy, Instant)>,
    pub tool_policy_name: TextEdit,
    pub tool_policies: Vec<crate::connector_policy::ToolPolicy>,
    pub tool_policy_review: Option<(i64, crate::connector_policy::ToolPolicy, Instant)>,
    pub endpoint_policy_input: TextEdit,
    pub endpoint_policies: Vec<crate::connector_policy::EndpointPolicy>,
    pub endpoint_policy_review: Option<(i64, crate::connector_policy::EndpointPolicy, Instant)>,
    pub operation_policies: Vec<crate::connector_policy::OperationPolicy>,
    pub operation_policy_review: Option<(i64, crate::connector_policy::OperationPolicy, Instant)>,

    pub show_history: bool,
    pub library_split: bool,
    pub library_split_width: f32,
    pub browser_perm_notice: Option<String>,
    pub mic_capture_state: u8,
    pub history_menu: bool,
    pub activity_tab: usize,
    pub section: Option<Section>,
    pub workspace_items: Vec<Item>,
    pub workspace_input: TextEdit,
    pub profile: crate::profile::Profile,
    pub bots: Vec<crate::profile::Bot>,
    pub discussions: crate::group_discussion::Panel,
    pub bot_search: TextEdit,
    pub show_hidden_bots: bool,
    pub catalog_query: TextEdit,
    pub catalog_division: Option<String>,
    pub catalog_page: usize,
    pub agent_builder: crate::agent_builder::Panel,
    pub orbit_action: crate::agent_orbit::ActionPanel,
    pub bot_name: TextEdit,
    pub bot_instructions: TextEdit,
    pub bot_routine: TextEdit,
    pub bot_library: bool,
    pub computer_from_details: bool,
    pub computer_from_activity_tab: bool,
    pub computer_notice: Option<String>,
    pub profile_fixture: crate::profile_fixture::Panel,
    pub computer_preview: Option<(i64, i64, rune::Pixels)>,
    pub computer_live: Option<crate::desktop_live::Viewer>,
    pub browser_dispatch_rx: Option<std::sync::mpsc::Receiver<String>>,
    pub signer_status: Option<String>,
    pub bot_suggestions: bool,
    pub return_to_bot: bool,
    pub profile_draft: TextEdit,
    pub avatar_studio: crate::profile::AvatarStudio,
    pub avatar_live: Option<rune::Pixels>,
    avatar_live_selection: Option<crate::avatar3d::Selection>,
    avatar_live_pose: crate::avatar3d::Pose,
    avatar_live_started: Instant,
    avatar_last_frame: Option<Instant>,
    avatar_snapshot: bool,
    /// Frame-budget ticker interval in ms; 0 stops avatar wakeups.
    avatar_ticker: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Live window focus from the shell root handler. Starts false:
    /// unknown focus maps to the unfocused frame budget.
    pub window_focused: bool,
    /// Latest Rune host preference, observed during view commit.
    pub reduced_motion: std::cell::Cell<bool>,
    /// Actual host visibility at the last poll (hidden/minimized pause).
    /// Starts false: unknown visibility is treated as hidden, per the
    /// frame-budget policy, until the shell reports otherwise.
    avatar_window_visible: bool,
    /// When animation last paused (hidden or reduced-motion static hold);
    /// the animation clock is shifted by this span on resume so the pose
    /// continues instead of jumping by the paused duration.
    avatar_paused_since: Option<Instant>,
    /// Whether the held frame is the canonical static (t=0) frame, as
    /// opposed to an arbitrary animated phase frozen by reduced motion.
    avatar_static_frame: bool,

    pub feed_prompt: TextEdit,
    pub feed_draft: TextEdit,
    pub feed_liked: Vec<usize>,
    pub feed_topic: Option<String>,
    pub feed_generation: u32,
    pub feed_query: TextEdit,
    pub feed_liked_only: bool,
    pub feed_detail: Option<usize>,
    pub mail_view: usize,
    pub mail_draft: TextEdit,
    pub mail_draft_saved: bool,
    pub library_media_kind: usize,
    pub library_media_detail: Option<String>,
    pub goal_category: String,
    pub personal: Vec<crate::personal::Record>,
    pub personal_history: Option<(
        i64,
        i64,
        crate::personal::Record,
        Vec<crate::personal::HistoryVersion>,
    )>,
    pub personal_restore_review: Option<(crate::personal::RestoreReview, Instant)>,
    pub milestone_triggers: Vec<crate::local_event_trigger::Trigger>,
    pub milestone_trigger_review: Option<crate::local_event_trigger::Review>,
    pub milestone_stop: crate::local_event_trigger::Panel,
    pub milestone_stop_until: Option<Instant>,
    pub milestone_stop_history: Option<(
        i64,
        i64,
        i64,
        Option<crate::local_event_trigger::StopReceipt>,
        Option<String>,
    )>,
    pub scoped_suggestions: Vec<crate::scoped_proactive::Suggestion>,
    pub scoped_suggestion_review: Option<(crate::scoped_proactive::Suggestion, std::time::Instant)>,
    pub tracking: Vec<crate::goal_tracking::Item>,
    pub tracking_history: Option<(
        i64,
        crate::goal_tracking::Item,
        Vec<crate::goal_tracking::Version>,
    )>,
    pub tracking_revision: Option<(crate::goal_tracking::Review, Instant)>,
    pub tracking_revision_body: TextEdit,
    pub tracking_revision_due: TextEdit,
    pub projects: Vec<crate::project_store::Project>,
    pub project_history: Option<(
        i64,
        i64,
        crate::project_record::ProjectRecord,
        Vec<crate::project_store::Version>,
    )>,
    pub project_restore: Option<(i64, i64, crate::project_store::RestoreReview, Instant)>,
    pub project_sharing: crate::project_status_sharing::Panel,
    pub project_links: Vec<crate::project_links::Edge>,
    pub project_link_review: Option<crate::project_record::ProjectRecord>,
    pub project_link_id: TextEdit,
    pub deadline_inbox: Vec<crate::deadline_inbox::Item>,
    pub deadline_review: Option<(crate::deadline_inbox::Review, Instant)>,
    pub deadline_history: Option<(i64, i64, Vec<crate::deadline_inbox::Transition>)>,
    pub deadline_monitor: Option<crate::deadline_inbox::Monitor>,
    pub desktop_alert_policy: Option<crate::desktop_deadline_alert::Policy>,
    pub desktop_alert_review: Option<(crate::desktop_deadline_alert::EnableReview, Instant)>,
    pub desktop_alert_history: Option<(i64, i64, crate::desktop_deadline_alert::History)>,
    pub desktop_alert_counts: (i64, i64),
    deadline_poll_at: Option<Instant>,
    pub deadline_notice: Option<String>,
    pub project_events: Vec<crate::project_store::Event>,
    pub project_edit: Option<(i64, Option<crate::project_record::ProjectRecord>)>,
    pub project_title: TextEdit,
    pub project_objective: TextEdit,
    pub project_hours: TextEdit,
    pub project_state: crate::project_record::ProjectState,
    pub project_item: Option<(
        crate::project_record::ProjectRecord,
        crate::goal_tracking::ItemKind,
    )>,
    pub project_item_title: TextEdit,
    pub project_item_hours: TextEdit,
    pub project_notice: Option<String>,
    pub commitment_followup: Box<crate::commitment_followup::Panel>,
    pub tracking_edit: Option<(crate::personal::Record, crate::goal_tracking::ItemKind)>,
    pub tracking_body: TextEdit,
    pub tracking_hours: TextEdit,
    pub calc_left: TextEdit,
    pub calc_right: TextEdit,
    pub calc_target: TextEdit,
    pub calc_notice: Option<String>,
    pub formula_input: TextEdit,
    pub formula_preview: Option<crate::table_formula::Preview>,
    pub calculator_review: Option<(crate::table_formula::CalculatorReview, String, Instant)>,
    pub calculator_input: Option<(
        String,
        crate::artifact_table::ArtifactTable,
        String,
        i64,
        i64,
    )>,
    pub calculator_value: TextEdit,
    pub formula_applied: Option<String>,
    pub formula_auto: bool,
    pub plans: Vec<crate::plans::Plan>,
    pub plan_stop: crate::plans::Panel,
    pub plan_stop_deadline: Option<Instant>,
    pub plan_stop_history: Option<(i64, i64, i64, Option<crate::plans::StopReceipt>)>,
    pub coordinator_requests: Vec<crate::coordinator::Request>,
    pub coordinator_handoffs: Vec<crate::coordinator::Handoff>,
    pub specialist_task: TextEdit,
    pub batch_stop: crate::team_batches::Panel,
    pub team_batches: Vec<crate::team_batches::Batch>,
    pub team_assists: Vec<crate::team_ai::Request>,
    pub team_spec: TextEdit,
    pub team_plan_edit: Option<crate::runs::Run>,
    pub team_plan_text: TextEdit,
    pub procedures: Vec<crate::team_registry::Procedure>,
    pub memory_skill_sources: std::collections::HashMap<i64, crate::memory_skill::Source>,
    pub memory_skill_reuse: Option<crate::team_registry::Procedure>,
    pub memory_skill_task: rune::TextEdit,
    pub skill_evaluations: std::collections::HashMap<i64, String>,
    pub evaluation_edit: Option<crate::team_registry::Procedure>,
    pub controlled_benchmarks: Vec<crate::benchmark_store::Record>,
    pub benchmark_activation: Option<crate::benchmark_store::Activation>,
    pub benchmark_edit: Option<crate::team_registry::Procedure>,
    pub benchmark_cases: TextEdit,
    pub benchmark_rubric: TextEdit,
    pub benchmark_score_edit: Option<(crate::benchmark_store::Record, crate::runs::Run)>,
    pub benchmark_score: TextEdit,
    pub benchmark_evidence: TextEdit,
    pub benchmark_notice: Option<String>,
    pub skill_selections: std::collections::HashMap<String, crate::skill_selection::Selection>,
    pub skill_evidence: std::collections::HashMap<i64, crate::skill_selection::Evidence>,
    pub promoted_skills: Vec<i64>,
    pub promotion_edit: Option<(
        crate::team_registry::Procedure,
        Option<crate::skill_selection::Selection>,
        crate::skill_selection::Evidence,
    )>,
    pub promotion_policy: TextEdit,
    pub evaluation_cases: TextEdit,
    pub shared_results: Vec<crate::team_registry::Shared>,
    pub share_withdrawal: Option<(
        crate::team_registry::Shared,
        crate::team_registry::ShareWithdrawalReview,
        Instant,
    )>,
    pub share_withdrawable: Vec<crate::team_registry::Shared>,
    pub share_withdrawal_receipt: Option<crate::team_registry::ShareWithdrawalReceipt>,

    pub skill_edit: Option<crate::runs::Run>,
    pub share_edit: Option<crate::runs::Run>,
    pub share_text: TextEdit,
    pub skill_name: TextEdit,
    pub skill_text: TextEdit,
    pub coordinator_edit: Option<crate::runs::Run>,
    pub coordinator_text: TextEdit,
    pub personal_error: Option<String>,
    pub personal_grant_review: Option<(crate::personal::GrantReview, Instant)>,
    pub personal_edit: Option<crate::personal::Record>,
    pub personal_input: TextEdit,
    pub space_filter: usize,
    pub space_select: bool,
    pub selected_spaces: Vec<String>,
    pub artifact_title: String,
    pub tables: Vec<crate::table_store::Table>,
    pub table_history: crate::table_store::HistoryPanel,
    pub documents: Vec<crate::document_store::Document>,
    pub document_history: Option<(
        i64,
        crate::document_store::Document,
        Vec<crate::document_store::Version>,
    )>,
    pub document_restore_review: Option<crate::document_store::RestoreReview>,

    pub grounded_report: crate::grounded_report::Panel,
    pub grocery: crate::native_grocery_cart::Panel,
    pub recipe_plan: crate::native_recipe_plan::Panel,
    pub fitness_goal: crate::native_fitness_goal::Panel,
    pub interactive_report: crate::native_dashboard_report::Panel,
    pub itinerary: crate::native_itinerary::Panel,
    pub learning_plan: crate::native_learning_plan::Panel,
    pub living_report: crate::native_living_report::Panel,
    pub arrangement: crate::native_dashboard_arrangement::Panel,
    pub inventory_dashboard: crate::native_inventory_dashboard::Panel,
    pub travel_research: crate::native_travel_research::Panel,
    pub structured_copy: crate::structured_store::CopyPanel,
    pub structured_artifacts: Vec<crate::structured_store::Record>,
    pub structured_edit: Option<(i64, Option<crate::structured_store::Record>)>,
    pub structured_input: TextEdit,
    pub block_edit: Option<crate::document_block_model::DocumentBlock>,
    pub block_text: TextEdit,
    pub slide_edit: Option<(usize, crate::presentation_slide_model::SlideDeck)>,
    pub pitch_scope: Option<(i64, i64)>,
    pub pitch_input: TextEdit,
    pub slide_title: TextEdit,
    pub slide_bullets: TextEdit,
    pub slide_notes: TextEdit,
    pub document_edit: Option<(
        i64,
        Option<crate::document_store::Document>,
        crate::document_store::Kind,
    )>,
    pub document_title: TextEdit,
    pub document_body: TextEdit,
    pub document_remove: Option<crate::document_store::Document>,
    pub dashboard_widgets: Vec<crate::dashboard_store::Widget>,
    pub dashboard_config_history: Option<(
        i64,
        i64,
        crate::dashboard_store::Widget,
        Vec<crate::dashboard_store::Version>,
    )>,
    pub dashboard_config_restore: Option<(i64, i64, crate::dashboard_store::RestoreReview, String)>,
    pub dashboard_events: Vec<crate::dashboard_history::Event>,
    pub dashboard_refresh_policies: Vec<crate::dashboard_refresh::Policy>,
    pub dashboard_refresh_review: Option<crate::dashboard_refresh::Review>,
    pub dashboard_refresh_history: Option<(i64, crate::dashboard_refresh::History)>,
    pub dashboard_refresh_interval: TextEdit,
    dashboard_refresh_poll_at: Option<Instant>,
    pub dashboard_layout: Option<crate::dashboard_layout_store::Layout>,
    pub layout_history: Option<(
        i64,
        crate::dashboard_layout_store::Layout,
        Vec<crate::dashboard_layout_store::Version>,
    )>,
    pub layout_restore: Option<(i64, crate::dashboard_layout_store::RestoreReview, String)>,

    pub dashboard_rect_edit: Option<(
        crate::dashboard_layout_store::Layout,
        crate::dashboard_grid_layout::WidgetRect,
    )>,
    pub dashboard_rect_input: TextEdit,
    pub dashboard_edit: Option<(
        Option<crate::dashboard_store::Widget>,
        crate::table_store::Table,
    )>,
    pub dashboard_title: TextEdit,
    pub dashboard_kind: crate::dashboard_store::Kind,
    pub dashboard_size: crate::dashboard_store::Size,
    pub dashboard_column: usize,
    pub dashboard_aggregate: crate::dashboard_store::Aggregate,
    pub dashboard_label_column: Option<String>,
    pub dashboard_filter_column: Option<String>,
    pub dashboard_filter_value: TextEdit,
    pub table_title: TextEdit,
    pub budget_report_review: Option<(crate::reviewed_budget::Review, Instant, String)>,
    pub budget_report_receipts: Vec<crate::reviewed_budget::Receipt>,
    pub cleaning_review: Option<(crate::reviewed_cleaning::Review, Instant)>,
    pub table_offset: usize,
    pub table_column_offset: usize,
    pub table_grid: bool,
    pub content_plan: crate::content_plan::Panel,
    pub prospect_plan: crate::prospect_plan::Panel,
    pub local_report: crate::reviewed_local_report::Panel,
    pub drive_sheet_fixture: crate::drive_sheet_fixture::Panel,
    pub domain_template: Option<crate::domain_tables::Template>,
    pub domain_input: TextEdit,
    pub table_column: usize,
    pub table_filter_text: TextEdit,
    pub table_filter_exact: bool,
    pub table_cell: Option<(usize, usize, String)>,
    pub table_cell_text: TextEdit,
    pub table_header: Option<(usize, String)>,
    pub table_header_text: TextEdit,
    pub table_csv: TextEdit,
    pub range_first: TextEdit,
    pub range_last: TextEdit,
    pub range_paste: TextEdit,
    pub range_preview: Option<crate::table_range::Paste>,
    pub table_data: TextEdit,
    pub table_edit: Option<(i64, Option<crate::table_store::Table>)>,
    pub table_notice: Option<String>,
    pub activity_collapsed: bool,
    pub activity_expanded_run: Option<i64>,
    pub show_activity: bool,
    pub mobile_pane: MobilePane,
    history_return_focus: &'static str,
    pub dialog: Dialog,
    pub shortcuts_from_settings: bool,
    pub rename: TextEdit,
    pub settings: SettingsDraft,
    pub provider: ProviderConfig,
    pub auth_accounts: Vec<AccountInfo>,
    pub auth_models: Vec<ChatGptModel>,
    pub auth_notice: Option<String>,
    auth_job: Option<AuthJob>,
    auth_exchange_notified: bool,
    pub runs: Vec<crate::runs::Run>,
    pub worker_quarantines: Vec<crate::backend_worker::Quarantine>,
    pub scheduler_presence: Option<crate::scheduler_presence::Presence>,
    pub scheduler_recent: bool,
    pub worker_reconcile_review: Option<crate::backend_worker::Quarantine>,
    pub worker_stop_evidence: TextEdit,
    pub dispatch_pause: Option<crate::dispatch_pause::Pause>,
    pub dispatch_resume_review: Option<crate::dispatch_pause::ResumeReview>,
    pub dispatch_history: Option<Vec<crate::dispatch_pause::Receipt>>,
    pub pending_suggestions: Vec<i64>,
    pub schedules: Vec<crate::schedule::Schedule>,
    pub schedule_cron_labels: Vec<(i64, String)>,
    pub schedule_inspection: Option<crate::schedule::Inspection>,
    pub schedule_lifecycle: crate::schedule::LifecycleUi,
    pub local_routines: crate::local_routine::Panel,
    pub fixture_events: crate::synthetic_event_ingress::Panel,
    pub schedule_edit: Option<crate::schedule::Schedule>,
    pub cron_edit_raw: Option<String>,
    pub cron_edit_review: Option<crate::schedule::CronEditReview>,
    pub calendar_dates: TextEdit,
    pub calendar_offset: TextEdit,
    pub calendar_task: TextEdit,
    pub calendar_briefing: bool,
    pub calendar_preview: Option<crate::calendar_plan::Preview>,
    pub calendar_labels: Vec<(i64, String)>,
    pub scheduled_briefings: Vec<crate::calendar_plan::Briefing>,
    pub briefing_policy_review: Option<crate::calendar_plan::PolicyReview>,
    pub recurring_briefings: Vec<crate::calendar_plan::RecurringBriefing>,
    briefing_poll_at: Option<Instant>,
    pub calendar_read: crate::calendar_read_plan::Panel,
    pub calendar_events: crate::native_calendar_event::Panel,
    pub custom_safety: crate::native_custom_safety::Panel,
    pub independent_review: crate::native_independent_review::Panel,
    pub installed_skills: crate::native_installed_skills::Panel,
    pub calendar_notice: Option<String>,
    pub schedule_edit_text: TextEdit,
    pub schedule_edit_recurring: bool,
    pub unreadable_schedules: Vec<i64>,
    schedule_clock: std::sync::Arc<()>,
    schedule_poll_at: Option<Instant>,
    pub run_error: Option<String>,
    pub unreadable_runs: usize,
    notice: Option<(i64, String)>,
    pub storage_error: Option<String>,
    pub settings_error: Option<String>,
    pub notion_fixture: crate::notion_fixture::Panel,
    pub agent_stop: crate::agent_stop::Panel,
    pending: Option<Pending>,
    streaming_preview: Option<String>,
    pending_runs: Vec<PendingRun>,
    pub(crate) wake: Option<Waker>,
    next_id: i64,
    pub(crate) store: Option<Store>,
    dirty: bool,
    storage_retry_at: Option<Instant>,
    run_retry_at: Option<Instant>,
    storage_blocked: bool,
    pub startup_recovery: Option<std::path::PathBuf>,
    startup_theme: Option<Appearance>,
    startup_retry_at: Option<Instant>,
    detached_edit: TextEdit,
}

impl Default for State {
    fn default() -> Self {
        let mut state = Self {
            intelligence: crate::intelligence_app::IntelligenceUi::default(),
            conversations: Vec::new(),
            active: 0,
            appearance: Appearance::Light,
            presentation: crate::theme::Presentation::default(),
            search: TextEdit::default(),
            library_entries: Vec::new(),
            source_records: Vec::new(),
            job_shortlist: Default::default(),
            job_visibility: Default::default(),
            job_visibility_review: None,
            job_visibility_history: None,
            show_unsaved_jobs: false,
            matching_jobs_only: false,
            job_match_inspection: None,
            job_location_filter: TextEdit::default(),
            candidate_history: Default::default(),
            job_data: crate::job_store::Snapshot::default(),
            job_edit: None,
            job_field_edit: None,
            job_notice: None,
            job_evidence: None,
            external_job_review: Default::default(),
            ats_reviews: Vec::new(),
            local_ats: Default::default(),
            local_ats_history: Vec::new(),
            ats_preview: None,
            job_cancel_confirm: None,
            job_cancel_history: None,
            job_recovery: None,
            job_removal: None,
            saved_sources: Vec::new(),
            record_offset: 0,
            library_media: false,
            library_query: TextEdit::default(),
            library_error: None,
            library_rename: None,
            library_rename_text: TextEdit::default(),
            library_selected: None,
            file_export: Default::default(),
            library_remove_confirm: None,
            library_removal_history: None,
            library_read_policy_review: None,
            gmail: Default::default(),
            connector_query: TextEdit::default(),
            github_repo: TextEdit::default(),
            connector_connected: false,
            connector_policy: None,
            connector_policy_review: None,
            connector_policy_notice: None,
            connector_history_scope: None,
            connector_read_policy_review: None,
            preflight_policy: None,
            preflight_policy_review: None,
            preflight_history: None,
            website_policy_input: TextEdit::default(),
            launcher_policies: vec![],
            launcher_policy_review: None,
            website_policies: vec![],
            website_policy_review: None,
            recipient_policies: vec![],
            recipient_policy_review: None,
            tool_policy_name: TextEdit::default(),
            tool_policies: vec![],
            tool_policy_review: None,
            endpoint_policy_input: TextEdit::default(),
            endpoint_policies: vec![],
            endpoint_policy_review: None,
            operation_policies: Vec::new(),
            operation_policy_review: None,

            show_history: true,
            library_split: false,
            library_split_width: 540.0,
            browser_perm_notice: None,
            mic_capture_state: 0,
            history_menu: false,
            activity_tab: 0,
            section: None,
            workspace_items: Vec::new(),
            workspace_input: TextEdit::default(),
            profile: crate::profile::Profile::default(),
            bots: vec![crate::profile::Bot::new(0, "T.A.R.A".into(), String::new())],
            discussions: Default::default(),
            bot_search: TextEdit::default(),
            show_hidden_bots: false,
            catalog_query: TextEdit::default(),
            catalog_division: None,
            catalog_page: 0,
            agent_builder: Default::default(),
            orbit_action: Default::default(),
            bot_name: TextEdit::default(),
            bot_instructions: TextEdit::default(),
            bot_routine: TextEdit::default(),
            bot_library: false,
            computer_from_details: false,
            computer_from_activity_tab: false,
            computer_notice: None,
            profile_fixture: Default::default(),
            computer_preview: None,
            computer_live: None,
            browser_dispatch_rx: None,
            signer_status: None,
            bot_suggestions: true,
            return_to_bot: false,
            profile_draft: TextEdit::default(),
            avatar_studio: crate::profile::AvatarStudio::default(),
            avatar_live: None,
            avatar_live_selection: None,
            avatar_live_pose: crate::avatar3d::Pose::Idle,
            avatar_live_started: Instant::now(),
            avatar_last_frame: None,
            avatar_snapshot: false,
            avatar_ticker: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            window_focused: false,
            reduced_motion: std::cell::Cell::new(false),
            avatar_window_visible: false,
            avatar_paused_since: None,
            avatar_static_frame: false,

            feed_prompt: TextEdit::new(
                "Make me a feed about my interests. Keep the tone clear and direct, ensure it is quick to skim, and avoid clickbait.",
            ),
            feed_draft: TextEdit::default(),
            feed_liked: Vec::new(),
            feed_topic: None,
            feed_generation: 0,
            feed_query: TextEdit::default(),
            feed_liked_only: false,
            feed_detail: None,
            mail_view: 0,
            mail_draft: TextEdit::default(),
            mail_draft_saved: false,
            library_media_kind: 0,
            library_media_detail: None,
            goal_category: String::new(),
            personal: Vec::new(),
            personal_history: None,
            personal_restore_review: None,
            milestone_triggers: Vec::new(),
            milestone_trigger_review: None,
            milestone_stop: Default::default(),
            milestone_stop_until: None,
            milestone_stop_history: None,
            scoped_suggestions: Vec::new(),
            scoped_suggestion_review: None,
            tracking: Vec::new(),
            tracking_history: None,
            tracking_revision: None,
            tracking_revision_body: Default::default(),
            tracking_revision_due: Default::default(),
            projects: Vec::new(),
            project_history: None,
            project_restore: None,
            project_links: Vec::new(),
            project_sharing: Default::default(),
            project_link_review: None,
            project_link_id: TextEdit::default(),
            deadline_inbox: Vec::new(),
            deadline_review: None,
            deadline_history: None,
            deadline_monitor: None,
            desktop_alert_policy: None,
            desktop_alert_review: None,
            desktop_alert_history: None,
            desktop_alert_counts: (0, 0),
            deadline_poll_at: None,
            deadline_notice: None,
            project_events: Vec::new(),
            project_edit: None,
            project_title: TextEdit::default(),
            project_objective: TextEdit::default(),
            project_hours: TextEdit::default(),
            project_state: crate::project_record::ProjectState::Active,
            project_item: None,
            project_item_title: TextEdit::default(),
            project_item_hours: TextEdit::default(),
            project_notice: None,
            commitment_followup: Default::default(),
            tracking_edit: None,
            tracking_body: TextEdit::default(),
            tracking_hours: TextEdit::default(),
            calc_left: TextEdit::default(),
            calc_right: TextEdit::default(),
            calc_target: TextEdit::default(),
            calc_notice: None,
            formula_input: TextEdit::default(),
            formula_preview: None,
            calculator_review: None,
            calculator_input: None,
            calculator_value: TextEdit::default(),
            formula_applied: None,
            formula_auto: false,
            plans: Vec::new(),
            plan_stop: Default::default(),
            plan_stop_deadline: None,
            plan_stop_history: None,
            coordinator_requests: Vec::new(),
            coordinator_handoffs: Vec::new(),
            specialist_task: TextEdit::default(),
            batch_stop: Default::default(),
            team_batches: Vec::new(),
            team_assists: Vec::new(),
            team_spec: TextEdit::default(),
            team_plan_edit: None,
            team_plan_text: TextEdit::default(),
            procedures: Vec::new(),
            memory_skill_sources: Default::default(),
            memory_skill_reuse: None,
            memory_skill_task: Default::default(),
            skill_evaluations: Default::default(),
            evaluation_edit: None,
            controlled_benchmarks: Vec::new(),
            benchmark_activation: None,
            benchmark_edit: None,
            benchmark_cases: TextEdit::default(),
            benchmark_rubric: TextEdit::default(),
            benchmark_score_edit: None,
            benchmark_score: TextEdit::default(),
            benchmark_evidence: TextEdit::default(),
            benchmark_notice: None,
            skill_selections: Default::default(),
            skill_evidence: Default::default(),
            promoted_skills: Vec::new(),
            promotion_edit: None,
            promotion_policy: TextEdit::default(),
            evaluation_cases: TextEdit::default(),
            shared_results: Vec::new(),
            share_withdrawal: None,
            share_withdrawable: Vec::new(),
            share_withdrawal_receipt: None,
            skill_edit: None,
            share_edit: None,
            share_text: TextEdit::default(),
            skill_name: TextEdit::default(),
            skill_text: TextEdit::default(),
            coordinator_edit: None,
            coordinator_text: TextEdit::default(),
            personal_error: None,
            personal_grant_review: None,
            personal_edit: None,
            personal_input: TextEdit::default(),
            space_filter: 0,
            space_select: false,
            selected_spaces: Vec::new(),
            artifact_title: "Garden planning notes".into(),
            tables: Vec::new(),
            table_history: Default::default(),
            documents: Vec::new(),
            document_history: None,
            document_restore_review: None,
            grounded_report: Default::default(),
            grocery: Default::default(),
            recipe_plan: Default::default(),
            fitness_goal: Default::default(),
            interactive_report: Default::default(),
            itinerary: Default::default(),
            learning_plan: Default::default(),
            living_report: Default::default(),
            arrangement: Default::default(),
            inventory_dashboard: Default::default(),
            travel_research: Default::default(),
            structured_copy: Default::default(),
            structured_artifacts: Vec::new(),
            structured_edit: None,
            structured_input: TextEdit::default(),
            block_edit: None,
            block_text: TextEdit::default(),
            slide_edit: None,
            pitch_scope: None,
            pitch_input: TextEdit::default(),
            slide_title: TextEdit::default(),
            slide_bullets: TextEdit::default(),
            slide_notes: TextEdit::default(),
            document_edit: None,
            document_title: TextEdit::default(),
            document_body: TextEdit::default(),
            document_remove: None,
            dashboard_widgets: Vec::new(),
            dashboard_config_history: None,
            dashboard_config_restore: None,
            dashboard_events: Vec::new(),
            dashboard_refresh_policies: Vec::new(),
            dashboard_refresh_review: None,
            dashboard_refresh_history: None,
            dashboard_refresh_interval: TextEdit::default(),
            dashboard_refresh_poll_at: None,
            dashboard_layout: None,
            layout_history: None,
            layout_restore: None,
            dashboard_rect_edit: None,
            dashboard_rect_input: TextEdit::default(),
            dashboard_edit: None,
            dashboard_title: TextEdit::default(),
            dashboard_kind: crate::dashboard_store::Kind::Table,
            dashboard_size: crate::dashboard_store::Size::M,
            dashboard_column: 0,
            dashboard_aggregate: Default::default(),
            dashboard_label_column: None,
            dashboard_filter_column: None,
            dashboard_filter_value: TextEdit::default(),
            table_title: TextEdit::default(),
            budget_report_review: None,
            budget_report_receipts: vec![],
            cleaning_review: None,
            table_offset: 0,
            table_column_offset: 0,
            table_grid: true,
            content_plan: Default::default(),
            prospect_plan: Default::default(),
            local_report: Default::default(),
            drive_sheet_fixture: Default::default(),
            domain_template: None,
            domain_input: TextEdit::default(),
            table_column: 0,
            table_filter_text: TextEdit::default(),
            table_filter_exact: false,
            table_cell: None,
            table_cell_text: TextEdit::default(),
            table_header: None,
            table_header_text: TextEdit::default(),
            table_csv: TextEdit::default(),
            range_first: TextEdit::default(),
            range_last: TextEdit::default(),
            range_paste: TextEdit::default(),
            range_preview: None,
            table_data: TextEdit::default(),
            table_edit: None,
            table_notice: None,
            activity_collapsed: false,
            activity_expanded_run: None,
            show_activity: true,
            mobile_pane: MobilePane::Chat,
            history_return_focus: "open-history",
            dialog: Dialog::None,
            shortcuts_from_settings: false,
            rename: TextEdit::default(),
            settings: SettingsDraft::default(),
            provider: ProviderConfig::default(),
            auth_accounts: Vec::new(),
            auth_models: Vec::new(),
            auth_notice: None,
            auth_job: None,
            auth_exchange_notified: false,
            runs: Vec::new(),
            worker_quarantines: Vec::new(),
            scheduler_presence: None,
            scheduler_recent: false,
            worker_reconcile_review: None,
            worker_stop_evidence: TextEdit::default(),
            dispatch_pause: None,
            dispatch_resume_review: None,
            dispatch_history: None,
            pending_suggestions: Vec::new(),
            schedules: Vec::new(),
            schedule_cron_labels: Vec::new(),
            schedule_inspection: None,
            schedule_lifecycle: Default::default(),
            local_routines: Default::default(),
            fixture_events: Default::default(),
            schedule_edit: None,
            cron_edit_raw: None,
            cron_edit_review: None,
            calendar_dates: TextEdit::default(),
            calendar_offset: TextEdit::default(),
            calendar_task: TextEdit::default(),
            calendar_briefing: false,
            calendar_preview: None,
            calendar_labels: Vec::new(),
            scheduled_briefings: Vec::new(),
            recurring_briefings: Vec::new(),
            briefing_policy_review: None,
            briefing_poll_at: None,
            calendar_notice: None,
            calendar_read: Default::default(),
            calendar_events: Default::default(),
            custom_safety: Default::default(),
            independent_review: Default::default(),
            installed_skills: Default::default(),
            schedule_edit_text: TextEdit::default(),
            schedule_edit_recurring: false,
            unreadable_schedules: Vec::new(),
            schedule_clock: std::sync::Arc::new(()),
            schedule_poll_at: None,
            run_error: None,
            unreadable_runs: 0,
            notice: None,
            storage_error: None,
            settings_error: None,
            notion_fixture: Default::default(),
            agent_stop: Default::default(),
            pending: None,
            streaming_preview: None,
            pending_runs: Vec::new(),
            wake: None,
            next_id: 1,
            store: None,
            dirty: false,
            storage_retry_at: None,
            run_retry_at: None,
            storage_blocked: false,
            startup_recovery: None,
            startup_theme: None,
            startup_retry_at: None,
            detached_edit: TextEdit::default(),
        };
        for (title, prompt) in STARTERS.into_iter().rev() {
            let mut messages = Vec::new();
            if title == STARTERS[0].0 {
                messages.push(Message::new(
                    Role::User,
                    "Help me explore an idea for a weekend project.",
                ));
                messages.push(MockChat.reply(&messages));
            }
            messages.push(Message::new(Role::User, prompt));
            messages.push(MockChat.reply(&messages));
            state.push_chat(title, messages);
        }
        // Synthetic visual fixture: similar paragraph density without reference account content.
        state.conversations[2].messages = vec![
            Message::new(
                Role::Assistant,
                "I’ll prepare a small garden plan and check the space available.\n\nWe can start with two containers, a sunny corner, and a simple care routine. I’ll collect a few ideas for the first weekend.\n\nI’ll share the next steps shortly.",
            ),
            Message::new(Role::User, "Try the balcony plan"),
            Message::new(
                Role::Assistant,
                "Try this first — put the containers beside the balcony wall and check how much afternoon light reaches them.\n\nThe space is small, so choose a pair of sturdy plants and leave enough room to water them. We can adjust the layout after the first week.\n\nI’ll outline the next steps below.",
            ),
            Message::new(
                Role::Assistant,
                "**A small garden, ready to begin.**\n\nHere’s the plan:\n\n• Start with two containers (about `30 cm` wide), and place them where the morning light reaches the leaves — **keep the walkway clear**.\n\n• Choose **basil and leafy greens** for the first planting. Both fit a small space and make it easy to see what is growing well.\n\n• Check the soil each morning, then water gently when the top layer feels dry.\n\nWhy this works: a small first planting gives you time to learn the light and watering rhythm before adding more plants.\n\n**Next step:** gather the pots, soil and seeds this weekend. Sketch the arrangement, leave room to move, and make a short note of the sunlight each day.",
            ),
        ];
        let active = state.active;
        for title in [
            "Start a new sketch",
            "Learn about herbs",
            "Connect a reading list",
            "Respond to a question",
            "Image ideas for spring",
            "Balcony light study",
            "A realistic weekend plan",
            "Create a small checklist",
            "Edit a short field note",
            "New project reading",
            "Find useful garden tools",
        ] {
            state.push_chat(
                title,
                vec![Message::new(
                    Role::Assistant,
                    "This is a synthetic local conversation. Write a message to continue.",
                )],
            );
        }
        state.active = active;
        state.dirty = false;
        state
    }
}

impl State {
    fn empty_workspace() -> Self {
        let mut state = Self::default();
        state.conversations.clear();
        state.next_id = 1;
        state.active = 0;
        state.push_chat(UNTITLED, Vec::new());
        state.dirty = false;
        state
    }
    pub(crate) fn backend_snapshot_ready(&self) -> bool {
        !self.dirty && !self.storage_blocked
    }
    pub fn live_allowed(&self) -> bool {
        self.store.as_ref().is_some_and(|s| s.persistent())
    }
    pub fn is_demo(&self) -> bool {
        !self.live_allowed() && self.storage_error.is_none()
    }
    pub fn ui_only(&mut self) {
        self.notice = Some((
            self.current().id,
            "UI preview only — this control has no connected integration.".into(),
        ));
    }
    pub fn start() -> Self {
        let deterministic = std::env::args_os().skip(1).any(|arg| {
            arg.to_str().is_some_and(|arg| {
                [
                    "--snap",
                    "--tree",
                    "--scene",
                    "--realtime",
                    "--demo",
                    "--list-scenes",
                ]
                .iter()
                .any(|flag| arg == *flag || arg.starts_with(&format!("{flag}=")))
            })
        });
        // Explicit command-line theme must override the fixture's Light default.
        let args: Vec<String> = std::env::args().skip(1).collect();
        let theme = args
            .iter()
            .enumerate()
            .find_map(|(i, arg)| {
                if arg == "--theme" {
                    args.get(i + 1).map(String::as_str)
                } else {
                    arg.strip_prefix("--theme=")
                }
            })
            .and_then(|theme| match theme {
                "dark" => Some(Appearance::Dark),
                "light" => Some(Appearance::Light),
                "system" => Some(Appearance::System),
                _ => None,
            });
        if deterministic {
            let mut state = Self {
                avatar_snapshot: args.iter().any(|arg| {
                    ["--snap", "--tree", "--list-scenes"]
                        .iter()
                        .any(|flag| arg == flag || arg.starts_with(&format!("{flag}=")))
                }),
                ..Self::default()
            };
            if let Some(appearance) = theme {
                state.appearance = appearance;
            }
            return state;
        }
        Self::start_with_storage(local_path(), theme)
    }

    // Dependency injection for deterministic failure tests; never read a real user workspace in tests.
    fn start_with_storage(
        path: Result<std::path::PathBuf, String>,
        theme: Option<Appearance>,
    ) -> Self {
        let recovery = path.as_ref().ok().cloned();
        match path
            .and_then(|path| Store::open(&path))
            .and_then(Self::from_store)
        {
            Ok(mut state) => {
                if let Some(appearance) = theme {
                    state.appearance = appearance;
                }
                state
            }
            Err(_) => Self {
                storage_error: Some(if recovery.is_some() {
                    "Workspace unavailable. Retrying automatically; no edits are accepted until recovery.".into()
                } else {
                    "Local storage could not be opened. This session is temporary.".into()
                }),
                startup_recovery: recovery,
                startup_theme: theme,
                ..Self::empty_workspace()
            },
        }
    }

    pub fn from_store(mut store: Store) -> Result<Self, String> {
        let saved = store.load().map_err(|e| e.to_string())?;
        let is_new = saved.is_none();
        let mut state = Self::empty_workspace();
        if let Some(saved) = saved {
            state.provider = saved.provider;
            state.workspace_items = saved.items;
            state.feed_prompt.replace_text(saved.feed_prompt);
            state.feed_liked = saved.feed_liked;
            state.feed_generation = saved.feed_generation;
            state.bots = saved.bots;
            let mut primary =
                crate::profile::Bot::new(0, saved.profile.name.clone(), String::new());
            primary.profile = saved.profile;
            if !state.bots.iter().any(|b| b.id == 0) {
                state.bots.insert(0, primary);
            }

            state.appearance = saved.appearance;
            state.presentation = saved.presentation;
            state.conversations = saved.chats;
            state.next_id = state.conversations.last().map_or(1, |chat| chat.id + 1);
            state.active = state
                .conversations
                .iter()
                .position(|chat| chat.id == saved.active && !chat.archived)
                .or_else(|| state.conversations.iter().position(|chat| !chat.archived))
                .unwrap_or(0);
            if state.conversations.is_empty() {
                state.new_conversation();
            }
            state.load_active_bot_profile();
        }
        state.dispatch_pause = Some(store.dispatch_pause().map_err(|e| e.to_string())?);
        let report = store.runs_checked().map_err(|e| e.to_string())?;
        state.runs = report.valid;
        state.saved_sources = store
            .saved_sources(state.active_bot_id())
            .map_err(|e| e.to_string())?;
        state.pending_suggestions = store.pending_suggestions().map_err(|e| e.to_string())?;
        state.unreadable_runs = report.unreadable;
        state.next_id = state.next_id.max(report.max_chat.saturating_add(1));
        // Memory provenance retains conversation IDs even after chat deletion.
        let memory_high_water: i64 = store
            .connection()
            .query_row(
                "SELECT COALESCE(MAX(source_chat),0) FROM memories",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        state.next_id = state.next_id.max(memory_high_water.saturating_add(1));
        state.personal = store.personal().map_err(|e| e.to_string())?;
        state.plans = store.plans().map_err(|e| e.to_string())?;
        state.coordinator_handoffs = store.coordinator_handoffs().map_err(|e| e.to_string())?;
        state.coordinator_requests = store.coordinator_requests().map_err(|e| e.to_string())?;
        let schedules = store.schedules().map_err(|e| e.to_string())?;
        state.next_id = state.next_id.max(schedules.max_chat.saturating_add(1));
        state.schedules = schedules.valid;
        state.unreadable_schedules = schedules.unreadable;
        state.schedule_cron_labels = store
            .schedule_cron_labels(state.active_bot_id())
            .map_err(|e| e.to_string())?;
        state.store = Some(store);
        if state.current().archived {
            state.new_conversation();
        }
        if is_new {
            state.mark_dirty();
        }
        state.checkpoint();
        state.refresh_calendar_events();
        state.refresh_custom_safety();
        state.refresh_independent_review();
        state.refresh_agent_stop_history();
        Ok(state)
    }

    pub fn setup(&mut self, wake: Waker) {
        if self.wake.is_none() {
            // One sleeping clock per app state, stopped when the state is dropped:
            // avatar wakeups at the frame-budget interval poll_avatar sets
            // (83ms focused, 250ms unfocused, 0 = stopped), schedule wake ~2s.
            let clock = std::sync::Arc::downgrade(&self.schedule_clock);
            let ticking = std::sync::Arc::downgrade(&self.avatar_ticker);
            let schedule_live = self.live_allowed();
            let tick = wake.clone();
            std::thread::spawn(move || {
                let mut since_avatar_ms = 0u64;
                let mut since_schedule_ms = 0u64;
                loop {
                    let sleep_ms = ticking
                        .upgrade()
                        .map(|flag| {
                            if flag.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                                250
                            } else {
                                16
                            }
                        })
                        .unwrap_or(250);
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                    since_avatar_ms += sleep_ms;
                    since_schedule_ms += sleep_ms;
                    let (Some(_clock), Some(flag)) = (clock.upgrade(), ticking.upgrade()) else {
                        break;
                    };
                    let interval_ms = flag.load(std::sync::atomic::Ordering::Relaxed);
                    if interval_ms > 0 && since_avatar_ms >= interval_ms {
                        since_avatar_ms = 0;
                        tick();
                    } else if schedule_live && since_schedule_ms >= 2000 {
                        since_schedule_ms = 0;
                        tick();
                    }
                }
            });
        }
        self.wake = Some(wake);
        if self.startup_recovery.is_some() {
            self.schedule_startup_retry();
        }
        if let Some(at) = self.storage_retry_at
            && let Some(wake) = self.wake.clone()
        {
            std::thread::spawn(move || {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                wake();
            });
        }
        if self.runs.iter().any(|r| {
            matches!(
                r.status,
                crate::runs::Status::Approved | crate::runs::Status::Running
            )
        }) && let Some(wake) = &self.wake
        {
            wake();
        }
    }

    fn schedule_startup_retry(&mut self) {
        let delay = Duration::from_millis(750);
        self.startup_retry_at = Some(Instant::now() + delay);
        if let Some(wake) = self.wake.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                wake();
            });
        }
    }
    fn poll_startup(&mut self) -> bool {
        let Some(path) = self.startup_recovery.clone() else {
            return false;
        };
        if self.startup_retry_at.is_some_and(|t| Instant::now() < t) {
            return false;
        }
        match Store::open(&path).and_then(Self::from_store) {
            Ok(mut loaded) => {
                if let Some(theme) = self.startup_theme {
                    loaded.appearance = theme;
                }
                if let Some(wake) = self.wake.clone() {
                    loaded.setup(wake);
                }
                *self = loaded;
                true
            }
            Err(_) => {
                self.schedule_startup_retry();
                false
            }
        }
    }
    pub fn poll(&mut self, _: f64, tx: &mut Tx) -> bool {
        if self.startup_recovery.is_some() {
            return self.poll_startup();
        }
        let mut changed = false;
        if self
            .pending
            .as_ref()
            .is_some_and(|p| self.stream_scope(p.chat).as_ref() != Some(&p.scope))
        {
            self.finish(Err(
                "Response discarded because its conversation context changed.".into(),
            ));
            changed = true;
        }
        if let Some(pending) = &mut self.pending {
            let id = pending.chat;
            loop {
                match pending.stream.events.try_recv() {
                    Ok(Event::Delta(part)) => {
                        pending.text.push_str(&part);
                        changed = true;
                    }
                    Ok(Event::Done(result)) => {
                        self.finish(result);
                        changed = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.finish(Err("The AI worker stopped unexpectedly.".into()));
                        changed = true;
                        break;
                    }
                }
            }
            if changed && id == self.current().id {
                tx.scroll_to_bottom_instant(format!("transcript-{id}"));
            }
        }
        self.set_window_visible(tx.window_visible());
        let changed = changed
            | self.poll_intelligence()
            | self.poll_auth()
            | self.checkpoint()
            | self.poll_run_stream()
            | self.poll_computer_live(tx)
            | self.poll_profile_fixture()
            | self.poll_local_ats()
            | self.poll_gmail()
            | self.poll_calendar_connector()
            | self.poll_schedules()
            | self.poll_deadlines()
            | self.poll_briefings()
            | self.poll_dashboard_refresh()
            | self.poll_runs()
            | self.poll_avatar();
        // Event callbacks are hints, not the only path to drain durable
        // terminal/control events. Coalesced Rune timer while work is active;
        // canceled at idle so avatar/OS motion budgets stay independent.
        const ASYNC_DRAIN: rune::WakeKey = rune::WakeKey::new(0x544152410001);
        if self.pending.is_some() || !self.pending_runs.is_empty() || self.computer_live.is_some() {
            tx.wake_after_key(ASYNC_DRAIN, Duration::from_millis(100));
        } else {
            tx.cancel_wake(ASYNC_DRAIN);
        }
        changed
    }

    pub fn open_mobile_history(&mut self, trigger: &'static str, tx: &mut Tx) {
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.history_return_focus = trigger;
        self.mobile_pane = MobilePane::History;
        tx.focus_when_shown("history-search", true);
    }

    pub fn dismiss_mobile_history(&mut self, tx: &mut Tx) {
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.mobile_pane = MobilePane::Chat;
        tx.focus_when_shown(self.history_return_focus, true);
    }

    fn poll_avatar(&mut self) -> bool {
        use crate::avatar3d::Pose;
        if self.avatar_snapshot {
            return false;
        }
        let studio = self.dialog == Dialog::AvatarStudio;
        let selection = if studio {
            (!self.avatar_studio.custom && self.avatar_studio.animate)
                .then(|| self.avatar_studio.selection())
        } else if matches!(self.dialog, Dialog::CallPreview | Dialog::BotDetails)
            || (self.dialog == Dialog::None
                && self.section.is_none()
                && self.mobile_pane != MobilePane::History)
        {
            self.profile.character
        } else {
            None
        };
        let Some(selection) = selection else {
            self.avatar_ticker
                .store(0, std::sync::atomic::Ordering::Relaxed);
            self.avatar_live_selection = None;
            self.avatar_paused_since = None;
            self.avatar_static_frame = false;
            return self.avatar_live.take().is_some();
        };
        let pose = if studio {
            self.avatar_studio.pose
        } else if self.busy_current()
            || self.pending_runs.iter().any(|p| {
                self.runs
                    .iter()
                    .any(|r| r.id == p.id && r.bot == self.active_bot_id())
            })
        {
            Pose::Thinking
        } else {
            Pose::Idle
        };
        let now = Instant::now();
        if self.avatar_live_selection != Some(selection) || self.avatar_live_pose != pose {
            self.avatar_live_selection = Some(selection);
            self.avatar_live_pose = pose;
            self.avatar_live_started = now;
            self.avatar_last_frame = None;
            self.avatar_paused_since = None;
            self.avatar_static_frame = false;
        }
        // Rune supplies host visibility via Tx and motion preference via Cx.
        let decision =
            crate::avatar_frame_budget::decide(crate::avatar_frame_budget::FrameRequest {
                visibility: if !self.avatar_window_visible {
                    crate::avatar_frame_budget::Visibility::Hidden
                } else if self.window_focused {
                    crate::avatar_frame_budget::Visibility::VisibleFocused
                } else {
                    crate::avatar_frame_budget::Visibility::VisibleUnfocused
                },
                animating: true,
                reduced_motion: self.reduced_motion.get(),
                surface_px: if studio { 224 } else { 128 },
            });
        self.avatar_ticker.store(
            crate::avatar_frame_budget::interval_ms(decision).unwrap_or(0),
            std::sync::atomic::Ordering::Relaxed,
        );
        use crate::avatar_frame_budget::FrameDecision;
        // Pause/resume clock: hidden and static-hold spans never advance
        // the animation phase. On resume, shift the start instant by the
        // paused span and render immediately at the pre-pause phase.
        let animating = matches!(decision, FrameDecision::Animate { .. });
        if animating {
            if let Some(since) = self.avatar_paused_since.take() {
                self.avatar_live_started += now.duration_since(since);
                self.avatar_last_frame = None;
            }
            self.avatar_static_frame = false;
        } else if self.avatar_paused_since.is_none() {
            self.avatar_paused_since = Some(now);
        }
        // A static hold must show the canonical t=0 frame exactly once,
        // even if reduced motion engaged mid-animation (last_frame set).
        let elapsed_ms = if decision == FrameDecision::Static && !self.avatar_static_frame {
            None
        } else {
            self.avatar_last_frame
                .map(|t| now.duration_since(t).as_millis() as u64)
        };
        if !crate::avatar_frame_budget::frame_due(decision, elapsed_ms) {
            return false;
        }
        self.avatar_last_frame = Some(now);
        let size = if studio { 224 } else { 128 };
        let time = if decision == FrameDecision::Static {
            self.avatar_static_frame = true;
            0.0
        } else {
            now.duration_since(self.avatar_live_started).as_secs_f32()
        };
        let bytes = crate::avatar3d::render(selection, pose, time, size);
        self.avatar_live = Some(rune::Pixels::from_rgba(size, size, bytes));
        true
    }
    pub fn live_avatar(&self, selection: crate::avatar3d::Selection) -> Option<&rune::Pixels> {
        if self.avatar_live_selection == Some(selection) {
            self.avatar_live.as_ref()
        } else {
            None
        }
    }
    pub fn on_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.startup_recovery.is_some() {
            return true;
        }
        if event.key == Key::Escape
            && self.mobile_pane == MobilePane::History
            && self.dialog == Dialog::None
        {
            self.dismiss_mobile_history(tx);
            return true;
        }
        if event.is_command('f') && self.dialog == Dialog::None {
            self.open_section(Section::Search);
            tx.focus_when_shown("global-search-input", true);
            return true;
        }
        if event.key == Key::Escape && self.dialog != Dialog::None {
            // Avatar surfaces return focus to their launcher (Bot settings
            // when opened from Bot details, else Edit avatar). AvatarStudio
            // was missing here, so Escape stranded focus on the frame.
            let launcher = matches!(
                self.dialog,
                Dialog::AvatarMenu | Dialog::EditProfile | Dialog::AvatarStudio
            )
            .then_some(if self.return_to_bot {
                "bot-more"
            } else {
                "edit-avatar"
            });
            self.close_dialog();
            if let Some(launcher) = launcher {
                tx.focus_when_shown(launcher, true);
            }
            return true;
        }
        if event.key == Key::Escape && self.section == Some(Section::Search) {
            self.show_chat();
            return true;
        }
        if event.key == Key::Escape && self.current().reply_to.is_some() && self.section.is_none() {
            self.cancel_reply();
            return true;
        }
        if event.is_command('k') && self.dialog == Dialog::None {
            self.open_section(Section::Search);
            tx.focus_when_shown("global-search-input", true);
            return true;
        }
        if event.is_command('/') && self.dialog == Dialog::None {
            self.open_shortcuts();
            tx.focus_when_shown("shortcuts-close", true);
            return true;
        }
        if event.is_command(',') && self.dialog == Dialog::None {
            self.open_settings();
            return true;
        }
        if event.is_command('n') && self.dialog == Dialog::None {
            self.new_conversation();
            tx.focus_when_shown("message-input", true);
            return true;
        }
        false
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn checkpoint(&mut self) -> bool {
        if !self.dirty
            || self.storage_blocked
            || self.storage_retry_at.is_some_and(|at| Instant::now() < at)
        {
            return false;
        }
        self.storage_retry_at = None;
        let id = self.current().id;
        self.sync_bot_profile();
        let Some(store) = &mut self.store else {
            self.dirty = false;
            return false;
        };
        let result = store.save(
            &self.conversations,
            id,
            self.appearance,
            self.presentation,
            &self.provider,
            &self.workspace_items,
            &self.bots,
            &self.feed_prompt.text,
            &self.feed_liked,
            self.feed_generation,
        );
        let error = match result {
            Ok(()) => {
                self.dirty = false;
                // A deleted conversation may cancel pending plan steps during the save.
                self.refresh_runs();
                None
            }
            Err(SaveError::Busy) => {
                // Retain the entire unsaved snapshot in memory. A delayed wake
                // retries without requiring an unrelated user interaction.
                let delay = Duration::from_millis(750);
                self.storage_retry_at = Some(Instant::now() + delay);
                if let Some(wake) = self.wake.clone() {
                    std::thread::spawn(move || {
                        std::thread::sleep(delay);
                        wake();
                    });
                }
                Some("Local storage is busy. Changes are unsaved; retrying automatically.".into())
            }
            Err(SaveError::Conflict) => {
                self.storage_blocked = true;
                Some("Another window saved a newer workspace. Changes remain unsaved in this window; copy them before reopening.".into())
            }
            Err(SaveError::Other) => {
                self.storage_blocked = true;
                Some("Changes could not be saved. They remain in this window; copy unsaved work before reopening.".into())
            }
        };
        if error != self.storage_error {
            self.storage_error = error;
            true
        } else {
            false
        }
    }

    pub fn current(&self) -> &Conversation {
        &self.conversations[self.active]
    }

    pub fn draft_for(&mut self, id: i64) -> &mut TextEdit {
        self.conversations
            .iter_mut()
            .find(|chat| chat.id == id)
            .map(|chat| &mut chat.draft)
            .unwrap_or(&mut self.detached_edit)
    }

    fn push_chat(&mut self, title: &str, messages: Vec<Message>) {
        let bot_id = self.conversations.get(self.active).map_or(0, |c| c.bot_id);
        self.active = self.conversations.len();
        let mut chat = Conversation::new(self.next_id, title, messages);
        chat.bot_id = bot_id;
        self.conversations.push(chat);
        self.next_id += 1;
    }

    pub fn toggle_message_reaction(&mut self, index: usize) {
        if let Some(message) = self.conversations[self.active].messages.get_mut(index) {
            message.reacted = !message.reacted;
            self.mark_dirty();
        }
    }

    pub fn open_message_actions(&mut self, index: usize) {
        if index < self.current().messages.len() {
            self.dialog = Dialog::MessageActions(index);
        }
    }

    pub fn reply_to_message(&mut self, index: usize) {
        if index < self.current().messages.len() {
            self.conversations[self.active].reply_to = Some(index);
            self.close_dialog();
            self.mark_dirty();
        }
    }
    pub fn cancel_reply(&mut self) {
        self.conversations[self.active].reply_to = None;
        self.mark_dirty();
    }
    pub fn collect_message(&mut self, index: usize, section: Section) {
        if let Some(message) = self.current().messages.get(index) {
            let body = message.body.clone();
            self.save_workspace_item(section, body);
            self.close_dialog();
        }
    }

    pub fn attach_text_file(&mut self, chat_id: i64, path: &std::path::Path) {
        use std::io::Read;
        const MAX_BYTES: u64 = 64 * 1024;
        let read = || -> Result<String, String> {
            let file = std::fs::File::open(path).map_err(|_| "Unable to open the chosen file.")?;
            let meta = file
                .metadata()
                .map_err(|_| "Unable to read file metadata.")?;
            if !meta.is_file() || meta.len() > MAX_BYTES {
                return Err("Choose a regular text file under 64 KiB.".into());
            }
            let mut bytes = Vec::new();
            file.take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "Unable to read the chosen file.")?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err("Text attachment exceeds 64 KiB.".into());
            }
            let body =
                String::from_utf8(bytes).map_err(|_| "Only UTF-8 text files are supported.")?;
            if body.contains('\0') {
                return Err("Only plain text files are supported.".into());
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("attachment");
            Ok(format!("\n\n[Text attachment: {name}]\n{body}"))
        };
        match read() {
            Ok(content) => {
                if let Some(chat) = self.conversations.iter_mut().find(|c| c.id == chat_id) {
                    let draft = format!("{}{content}", chat.draft.text);
                    chat.draft.replace_text(draft);
                    self.mark_dirty();
                }
            }
            Err(error) => self.notice = Some((chat_id, error)),
        }
    }

    /// Shell window activation fact, fed by the root `on_window_focus`.
    pub fn set_window_focused(&mut self, focused: bool) {
        self.window_focused = focused;
    }
    /// Shell visibility fact (minimize/hide/restore), fed by Tx each poll
    /// and callable directly by the host. Hiding stops avatar wakeups at
    /// once; restoring wakes one poll so the paused phase resumes without
    /// waiting for an unrelated event.
    pub fn set_window_visible(&mut self, visible: bool) {
        if self.avatar_window_visible == visible {
            return;
        }
        self.avatar_window_visible = visible;
        if !visible {
            self.avatar_ticker
                .store(0, std::sync::atomic::Ordering::Relaxed);
            if self.avatar_paused_since.is_none() {
                self.avatar_paused_since = Some(Instant::now());
            }
        }
        if let Some(wake) = &self.wake {
            wake();
        }
    }
    /// Called by the view on a host preference change. Wake poll once so
    /// an inactive ticker cannot strand a changed preference.
    pub fn set_reduced_motion(&self, reduced: bool) {
        if self.reduced_motion.replace(reduced) != reduced {
            if reduced {
                self.avatar_ticker
                    .store(0, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(wake) = &self.wake {
                wake();
            }
        }
    }
    pub fn open_avatar_studio(&mut self) {
        self.avatar_studio = crate::profile::AvatarStudio::default();
        if let Some(selection) = self.profile.character {
            self.avatar_studio.select_character(selection);
        } else if !self.profile.bytes.is_empty() {
            self.avatar_studio.set_image(self.profile.bytes.clone());
        }
        self.settings_error = None;
        self.dialog = Dialog::AvatarStudio;
    }
    pub fn save_avatar_studio(&mut self) {
        if self.avatar_studio.custom {
            self.profile.set_avatar(self.avatar_studio.bytes.clone());
        } else {
            self.profile.set_character(self.avatar_studio.selection());
        }
        self.avatar_live_selection = None;
        self.avatar_live = None;
        self.mark_dirty();
        self.close_dialog();
    }
    pub fn upload_avatar_studio(&mut self, path: &std::path::Path) {
        match crate::profile::read_avatar(path) {
            Ok(bytes) => {
                self.avatar_studio.set_image(bytes);
                self.settings_error = None;
            }
            Err(e) => self.settings_error = Some(e),
        }
    }
    pub fn edit_profile(&mut self) {
        self.profile_draft.replace_text(self.profile.name.clone());
        self.dialog = Dialog::EditProfile;
    }
    pub fn save_profile_name(&mut self) {
        let name = self.profile_draft.text.trim();
        if !crate::intelligence::safe_identity(name) {
            self.settings_error = Some("Name contains secret-like input.".into());
            return;
        }
        if !name.is_empty() {
            self.profile.name = name.chars().take(60).collect();
            self.mark_dirty();
            self.close_dialog();
        }
    }
    pub fn change_avatar(&mut self, path: &std::path::Path) {
        match crate::profile::read_avatar(path) {
            Ok(bytes) => {
                self.profile.set_avatar(bytes);
                self.settings_error = None;
                self.mark_dirty();
                self.close_dialog();
            }
            Err(error) => {
                self.settings_error = Some(error);
                self.dialog = Dialog::AvatarMenu;
            }
        }
    }
    pub fn reset_avatar(&mut self) {
        self.profile.reset_avatar();
        self.mark_dirty();
        self.close_dialog();
    }
    pub fn active_bot_id(&self) -> i64 {
        self.conversations.get(self.active).map_or(0, |c| c.bot_id)
    }
    pub fn sync_bot_profile(&mut self) {
        let id = self.active_bot_id();
        if let Some(bot) = self.bots.iter_mut().find(|b| b.id == id)
            && (bot.profile.name != self.profile.name
                || bot.profile.bytes != self.profile.bytes
                || bot.profile.character != self.profile.character)
        {
            bot.profile = self.profile.duplicate();
        }
    }
    pub fn load_active_bot_profile(&mut self) {
        let id = self.active_bot_id();
        if let Some(bot) = self.bots.iter().find(|b| b.id == id) {
            self.profile = bot.profile.duplicate();
        }
    }
    pub fn open_computer(&mut self) {
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.computer_preview = None;
        let bot = self.active_bot_id();
        if let Some(r) = self.runs.iter().find(|r| {
            r.bot == bot
                && crate::desktop::is_preview(r)
                && r.status == crate::runs::Status::Completed
        }) {
            if let Some(pixels) = crate::desktop::preview_pixels(r) {
                self.computer_preview = Some((bot, r.id, pixels));
            }
        }
        self.computer_notice = None;
        self.signer_status = Some(crate::browser_dispatch::signer_status_message());
        self.computer_from_details = self.dialog == Dialog::BotDetails;
        self.computer_from_activity_tab = false;
        self.dialog = Dialog::BotComputer;
        self.refresh_profile_fixture();
    }
    pub fn start_computer_live(&mut self) {
        if self.dialog != Dialog::BotComputer
            || !self.live_allowed()
            || self.computer_live.is_some()
            || self.dispatch_is_paused()
        {
            return;
        }
        match crate::desktop_live::Viewer::start(self.active_bot_id(), self.wake.clone()) {
            Ok(v) => {
                self.computer_live = Some(v);
                self.computer_notice = None;
            }
            Err(e) => self.computer_notice = Some(e),
        }
    }
    pub fn stop_computer_live(&mut self) {
        self.computer_live = None;
        self.computer_notice=Some("Viewer closed locally. Worker requests context closure; if unavailable, wait for session expiry.".into());
    }
    pub fn computer_control(&mut self, action: crate::desktop_live::Control) {
        if self.dialog != Dialog::BotComputer || !self.live_allowed() || self.dispatch_is_paused() {
            return;
        }
        let bot = self.active_bot_id();
        if let Some(v) = &mut self.computer_live
            && v.bot == bot
            && !v.control(action)
        {
            self.computer_notice = Some("Control request unavailable.".into());
        }
    }
    fn poll_computer_live(&mut self, tx: &mut Tx) -> bool {
        if let Some(rx) = &self.browser_dispatch_rx {
            match rx.try_recv() {
                Ok(msg) => {
                    self.computer_notice = Some(msg);
                    self.signer_status = Some(crate::browser_dispatch::signer_status_message());
                    self.browser_dispatch_rx = None;
                    return true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.browser_dispatch_rx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let bot = self.active_bot_id();
        if self.computer_live.as_ref().is_some_and(|v| {
            v.bot != bot || self.dialog != Dialog::BotComputer || !self.live_allowed()
        }) {
            self.stop_computer_live();
            return true;
        }
        if let Some(v) = &mut self.computer_live {
            let was_releasing =
                v.waiting && v.state == crate::desktop_session_status::SessionStatus::HumanControl;
            let (changed, err) = v.poll();
            if was_releasing
                && !v.waiting
                && v.state == crate::desktop_session_status::SessionStatus::ReadOnly
            {
                tx.focus_when_shown("live-takeover", true);
            }
            if let Some(e) = err {
                self.computer_notice = Some(e.into());
            }
            return changed;
        }
        false
    }
    /// M2 UI dispatch: user action spawns the custody-gated browser
    /// worker on a background thread (local fixture only, fail closed
    /// when coordinator config is absent); result lands in
    /// computer_notice via poll_computer_live.
    pub fn dispatch_browser_fixture(&mut self) {
        if self.dialog != Dialog::BotComputer
            || !self.live_allowed()
            || self.dispatch_is_paused()
            || self.browser_dispatch_rx.is_some()
        {
            return;
        }
        let bot = self.active_bot_id();
        let (tx, rx) = std::sync::mpsc::channel();
        self.browser_dispatch_rx = Some(rx);
        self.computer_notice = Some("Browser worker dispatch started (local fixture).".into());
        std::thread::spawn(move || {
            let msg = match crate::browser_dispatch::dispatch_from_settings(bot) {
                Ok(status) => status.ui_message,
                Err(e) => format!("Browser worker dispatch blocked: {e}"),
            };
            let _ = tx.send(msg);
        });
    }

    /// M2 signer-rotation UI action: background thread runs the
    /// fence-checked epoch+1 fresh-key rotation (same-key denied,
    /// old key archived 0600 and revoked via settings CAS); the
    /// result, including any denial, lands in computer_notice and
    /// the epoch label refreshes via poll_computer_live.
    pub fn rotate_browser_signer(&mut self) {
        if self.dialog != Dialog::BotComputer
            || !self.live_allowed()
            || self.browser_dispatch_rx.is_some()
        {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.browser_dispatch_rx = Some(rx);
        self.computer_notice = Some("Signer rotation started (epoch+1, fresh key).".into());
        std::thread::spawn(move || {
            let msg = match crate::browser_dispatch::rotate_browser_signer() {
                Ok(message) => message,
                Err(e) => format!("Signer rotation denied: {e}"),
            };
            let _ = tx.send(msg);
        });
    }
    pub fn open_fixture_desktop(&mut self) {
        if self.dialog != Dialog::BotComputer || !self.live_allowed() {
            return;
        }
        self.computer_notice = Some(match crate::desktop::open_fixture() {
            Ok(()) => "System browser handoff started. Enter the local noVNC password there. Screen and login state are not verified.".into(),
            Err(error) => error,
        });
    }
    pub fn edit_bot(&mut self) {
        self.bot_name.replace_text(self.profile.name.clone());
        let id = self.active_bot_id();
        let instructions = self
            .bots
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.instructions.clone())
            .unwrap_or_default();
        self.bot_instructions.replace_text(instructions);
        self.dialog = Dialog::EditBot;
    }
    pub fn save_bot_edit(&mut self) {
        let name: String = self.bot_name.text.trim().chars().take(60).collect();
        if !crate::intelligence::safe_identity(&self.bot_instructions.text)
            || !crate::intelligence::safe_identity(&name)
            || self.bot_instructions.text.len() > 64 * 1024
        {
            self.settings_error =
                Some("Identity contains secret-like input or exceeds the size limit.".into());
            return;
        }
        if name.is_empty() {
            return;
        }
        self.profile.name = name;
        let id = self.active_bot_id();
        if let Some(bot) = self.bots.iter_mut().find(|b| b.id == id) {
            bot.instructions = self.bot_instructions.text.trim().to_owned();
        }
        self.sync_bot_profile();
        self.mark_dirty();
        self.dialog = Dialog::BotDetails;
    }
    pub fn generate_feed_preview(&mut self) {
        self.feed_generation = self.feed_generation.wrapping_add(1);
        self.mark_dirty();
    }
    pub fn open_bots(&mut self) {
        self.sync_bot_profile();
        self.bot_search.replace_text("");
        self.show_hidden_bots = false;
        self.dialog = Dialog::Bots;
    }
    pub fn open_marketplace(&mut self) {
        self.catalog_query.replace_text("");
        self.catalog_division = None;
        self.catalog_page = 0;
        self.dialog = Dialog::Marketplace;
    }
    pub fn select_catalog_division(&mut self, division: Option<String>) {
        self.catalog_division = division;
        self.catalog_page = 0;
        self.dialog = Dialog::Marketplace;
    }
    pub fn review_template(&mut self, index: usize) {
        if self.dialog == Dialog::Marketplace && index < crate::catalog::catalog().templates.len() {
            self.dialog = Dialog::TemplateReview(index);
        }
    }
    pub fn import_template(&mut self, index: usize) {
        // A template cannot create a bot merely by appearing in search results.
        if self.dialog != Dialog::TemplateReview(index) {
            return;
        }
        if let Some(t) = crate::catalog::catalog().templates.get(index) {
            self.bot_name.replace_text(t.name.clone());
            self.bot_instructions
                .replace_text(t.imported_instructions());
            self.create_bot();
        }
    }
    pub fn start_bot(&mut self) {
        self.bot_name.replace_text("");
        self.bot_instructions.replace_text("");
        self.dialog = Dialog::CreateBot;
    }
    pub fn create_bot(&mut self) {
        let name: String = self.bot_name.text.trim().chars().take(60).collect();
        if name.is_empty() {
            return;
        }
        if !crate::intelligence::safe_identity(&name)
            || !crate::intelligence::safe_identity(&self.bot_instructions.text)
            || self.bot_instructions.text.len() > 64 * 1024
        {
            self.settings_error =
                Some("Identity contains secret-like input or exceeds the size limit.".into());
            return;
        }
        self.sync_bot_profile();
        let id = self.bots.iter().map(|b| b.id).max().unwrap_or(0) + 1;
        let mut bot = crate::profile::Bot::new(
            id,
            name.clone(),
            self.bot_instructions.text.trim().to_owned(),
        );
        bot.profile
            .set_character(crate::avatar3d::Selection::default_for_agent(id as usize));
        self.bots.push(bot);
        let mut chat = Conversation::new(self.next_id, "Main chat", Vec::new());
        chat.bot_id = id;
        chat.named = true;
        self.next_id += 1;
        self.conversations.push(chat);
        self.active = self.conversations.len() - 1;
        self.load_active_bot_profile();
        self.section = None;
        self.mobile_pane = MobilePane::Chat;
        self.bot_library = false;
        self.dialog = Dialog::BotDetails;
        self.mark_dirty();
    }
    /// Directory visibility only; never changes execution, memory or ownership.
    pub fn set_bot_hidden(&mut self, id: i64, expected: bool) {
        if self.dialog != Dialog::Bots || id == self.active_bot_id() {
            return;
        }
        if let Some(bot) = self
            .bots
            .iter_mut()
            .find(|b| b.id == id && b.hidden == expected)
        {
            bot.hidden = !expected;
            self.mark_dirty();
        }
    }
    pub fn choose_bot(&mut self, id: i64) {
        self.orbit_action = Default::default();
        self.library_split = false;
        self.grocery.clear();
        self.recipe_plan.clear();
        self.fitness_goal.clear();
        self.interactive_report.clear();
        self.itinerary.clear();
        self.learning_plan.clear();
        self.living_report.clear();
        self.arrangement.clear();
        self.inventory_dashboard.clear();
        self.travel_research.clear();
        self.calendar_events.clear();
        self.custom_safety.clear();
        self.independent_review.clear();
        self.installed_skills.clear();
        self.clear_calculator_review();
        self.calculator_input = None;
        self.clear_pitch_brief();
        self.clear_share_retirement();
        self.clear_desktop_alert_review();
        self.clear_deadline_review();
        self.clear_tracking_history();
        self.clear_fixture_stop();
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.clear_layout_history();
        self.clear_milestone_stop();
        self.clear_document_history();
        self.clear_share_withdrawal();
        self.clear_dispatch_review();
        self.clear_dashboard_config_history();
        self.clear_plan_stop();
        self.project_history = None;
        self.project_restore = None;
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        self.table_history.clear();
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.project_sharing.clear_reviews();
        self.commitment_followup.clear();
        self.schedule_inspection = None;
        self.schedule_lifecycle = Default::default();
        self.personal_grant_review = None;
        self.personal_history = None;
        self.personal_restore_review = None;
        self.stop_gmail_local();
        self.connector_history_scope = None;
        self.connector_read_policy_review = None;
        self.endpoint_policy_review = None;
        self.endpoint_policy_input.replace_text("");
        self.tool_policy_review = None;
        self.tool_policy_name.replace_text("");
        self.website_policy_input.replace_text("");
        self.website_policy_review = None;
        self.launcher_policy_review = None;
        self.recipient_policy_review = None;
        self.job_shortlist = Default::default();
        self.content_plan.clear_draft();
        self.prospect_plan.clear_draft();
        self.candidate_history = Default::default();
        self.batch_stop = Default::default();
        self.intelligence.memory_history = None;
        self.local_report.clear_draft();
        self.structured_copy.clear();
        self.drive_sheet_fixture.clear_draft();
        self.cleaning_review = None;
        self.budget_report_review = None;
        self.calendar_read.connector.stop();
        self.calendar_read.preview = None;
        self.briefing_policy_review = None;
        self.file_export = Default::default();
        self.intelligence.withdrawal_review = None;
        self.intelligence.preparation_review = None;
        self.intelligence.preparations.clear();
        self.intelligence.trace.clear();
        self.grounded_report = Default::default();
        if let Some(index) = self
            .conversations
            .iter()
            .enumerate()
            .rev()
            .find(|(_, c)| c.bot_id == id && !c.archived)
            .map(|(i, _)| i)
        {
            self.open_conversation(index);
            self.bot_library = false;
            self.bot_suggestions = true;
            self.dialog = Dialog::BotDetails;
        } else if self.bots.iter().any(|b| b.id == id) {
            self.sync_bot_profile();
            let mut chat = Conversation::new(self.next_id, UNTITLED, Vec::new());
            self.next_id += 1;
            chat.bot_id = id;
            self.conversations.push(chat);
            self.active = self.conversations.len() - 1;
            self.load_active_bot_profile();
            self.show_chat();
            self.bot_library = false;
            self.bot_suggestions = true;
            self.dialog = Dialog::BotDetails;
            self.mark_dirty();
        }
    }
    pub fn open_bot_chat(&mut self) {
        self.dialog = Dialog::None;
        self.show_chat();
    }
    pub fn bot_details(&mut self) {
        self.orbit_action = Default::default();
        self.bot_library = false;
        self.dialog = Dialog::BotDetails;
    }
    pub fn bot_notifications(&mut self) {
        let id = self.active_bot_id();
        if let Some(bot) = self.bots.iter_mut().find(|b| b.id == id) {
            bot.notifications = !bot.notifications;
            self.mark_dirty();
        }
    }
    pub fn start_bot_routine(&mut self) {
        let id = self.active_bot_id();
        let value = self
            .bots
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.routine.clone())
            .unwrap_or_default();
        self.bot_routine.replace_text(value);
        self.dialog = Dialog::BotRoutine;
    }
    pub fn save_bot_routine(&mut self) {
        let id = self.active_bot_id();
        if let Some(bot) = self.bots.iter_mut().find(|b| b.id == id) {
            bot.routine = self.bot_routine.text.trim().to_owned();
            self.mark_dirty();
        }
        self.dialog = Dialog::BotDetails;
    }
    pub fn open_profile(&mut self) {
        self.return_to_bot = self.dialog == Dialog::BotDetails;
        self.section = None;
        self.show_activity = true;
        self.mobile_pane = MobilePane::Activity;
        self.dialog = Dialog::AvatarMenu;
        self.settings_error = None;
    }
    pub fn edit_feed_prompt(&mut self) {
        self.feed_draft.replace_text(self.feed_prompt.text.clone());
        self.dialog = Dialog::FeedPrompt;
    }
    pub fn save_feed_prompt(&mut self) {
        self.feed_prompt.replace_text(self.feed_draft.text.clone());
        self.mark_dirty();
        self.close_dialog();
    }
    pub fn toggle_feed_like(&mut self, index: usize) {
        if self.feed_liked.contains(&index) {
            self.feed_liked.retain(|i| *i != index);
        } else {
            self.feed_liked.push(index);
        }
        self.mark_dirty();
    }
    pub fn discuss_topic(&mut self, topic: &str) {
        self.new_conversation();
        let id = self.current().id;
        self.draft_for(id)
            .replace_text(format!("Let's discuss: {topic}"));
        self.mark_dirty();
    }
    pub fn begin_space(&mut self) {
        self.settings_error = None;
        self.workspace_input.replace_text("");
        self.dialog = Dialog::CreateSpace;
    }
    pub fn finish_space(&mut self) {
        let name = self.workspace_input.text.trim().to_owned();
        if name.is_empty()
            || (self.is_demo()
                && ["Garden planning notes", "A weekend project brief"].contains(&name.as_str()))
            || self.workspace_items.iter().any(|i| {
                i.bot == self.active_bot_id()
                    && i.section == Section::Spaces
                    && i.body.eq_ignore_ascii_case(&name)
            })
        {
            self.settings_error = Some("Choose a new, unique space name.".into());
            return;
        }
        self.settings_error = None;
        self.save_workspace_item(Section::Spaces, name);
        self.workspace_input.replace_text("");
        self.close_dialog();
        self.open_section(Section::Spaces);
    }
    pub fn table_history_allowed(&self) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Spaces)
            && !self.current().archived
            && self.table_edit.is_none()
            && !self.storage_blocked
    }
    pub fn table_history_action(&mut self, action: crate::table_store::HistoryAction) {
        use crate::table_store::HistoryAction::*;
        if matches!(action, Close) {
            self.table_history.clear();
            return;
        }
        if !self.table_history_allowed() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let (expected_chat, expected) = match &action {
            Inspect { chat, current }
            | Review { chat, current, .. }
            | Confirm { chat, current, .. } => (*chat, current),
            Close => return,
        };
        if expected_chat != chat || expected.bot != bot || !self.tables.contains(expected) {
            return;
        }
        let result = match action {
            Inspect { current, .. } => self
                .store
                .as_ref()
                .ok_or(rusqlite::Error::InvalidQuery)
                .and_then(|st| {
                    self.table_history
                        .inspect(st.connection(), bot, chat, &current)
                }),
            Review {
                current,
                revision,
                digest,
                ..
            } => {
                let Ok(nonce) = crate::native_session_auth::nonce() else {
                    return;
                };
                if !self
                    .table_history
                    .selected
                    .as_ref()
                    .is_some_and(|(ch, t, _)| *ch == chat && *t == current)
                {
                    return;
                }
                self.store
                    .as_ref()
                    .ok_or(rusqlite::Error::InvalidQuery)
                    .and_then(|st| {
                        self.table_history.review(
                            st.connection(),
                            bot,
                            chat,
                            &current,
                            revision,
                            &digest,
                            &nonce,
                        )
                    })
            }
            Confirm { current, nonce, .. } => {
                if !self
                    .table_history
                    .review
                    .as_ref()
                    .is_some_and(|r| r.matches_nonce(&nonce))
                {
                    return;
                }
                let Ok(review) = self.table_history.take_confirmation(chat, &current, &nonce)
                else {
                    return;
                };
                self.checkpoint();
                if !self.backend_snapshot_ready() {
                    return;
                }
                let r =
                    self.store.as_mut().unwrap().intelligence_write(|tx| {
                        crate::table_store::restore(tx, bot, chat, &review)
                    });
                self.refresh_tables();
                r
            }
            Close => return,
        };
        self.table_notice = Some(
            if result.is_ok() {
                "Local table history action completed; no refresh or dispatch authorized."
            } else {
                "Table history action rejected; inspect exact current table again."
            }
            .into(),
        );
    }
    pub fn clear_dashboard_config_history(&mut self) {
        self.dashboard_config_history = None;
        self.dashboard_config_restore = None;
    }
    fn dashboard_config_allowed(
        &self,
        bot: i64,
        chat: i64,
        w: &crate::dashboard_store::Widget,
    ) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.active_bot_id() == bot
            && self.current().id == chat
            && !self.current().archived
            && w.bot == bot
            && self.dashboard_widgets.contains(w)
            && self.dashboard_edit.is_none()
            && self.dashboard_rect_edit.is_none()
    }
    pub fn inspect_dashboard_config_history(
        &mut self,
        bot: i64,
        chat: i64,
        w: &crate::dashboard_store::Widget,
    ) {
        if !self.dashboard_config_allowed(bot, chat, w) {
            return;
        }
        self.clear_dashboard_config_history();
        match self
            .store
            .as_ref()
            .map(|st| crate::dashboard_store::history(st.connection(), bot, chat, w))
        {
            Some(Ok(rows)) => self.dashboard_config_history = Some((bot, chat, w.clone(), rows)),
            _ => self.table_notice = Some("Dashboard configuration history unavailable.".into()),
        }
    }
    pub fn review_dashboard_config_restore(
        &mut self,
        bot: i64,
        chat: i64,
        w: &crate::dashboard_store::Widget,
        v: &crate::dashboard_store::Version,
    ) {
        if !self.dashboard_config_allowed(bot, chat, w)
            || !self
                .dashboard_config_history
                .as_ref()
                .is_some_and(|(b, c, current, rows)| {
                    *b == bot && *c == chat && current == w && rows.contains(v)
                })
        {
            return;
        }
        self.dashboard_config_restore = None;
        let Ok(nonce) = crate::native_session_auth::nonce() else {
            return;
        };
        let result = crate::dashboard_store::preview_restore(
            self.store.as_ref().unwrap().connection(),
            bot,
            chat,
            w,
            v.widget.revision,
            &v.digest,
            &nonce,
        );
        if let Ok(r) = result {
            self.dashboard_config_restore = Some((bot, chat, r, nonce));
        } else {
            self.table_notice = Some(
                "Exact dashboard restoration review rejected: source or configuration changed."
                    .into(),
            );
        }
    }
    pub fn confirm_dashboard_config_restore(&mut self, nonce: &str) {
        if !self
            .dashboard_config_restore
            .as_ref()
            .is_some_and(|(_, _, r, t)| t == nonce && r.matches_nonce(nonce))
        {
            return;
        }
        let (bot, chat, r, _) = self.dashboard_config_restore.take().unwrap();
        if !self.dashboard_config_allowed(bot, chat, r.current()) {
            return;
        }
        let id = r.current().id;
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| crate::dashboard_store::restore(tx, bot, chat, &r, nonce));
        self.refresh_tables();
        if result.is_ok() {
            if let Some(w) = self.dashboard_widgets.iter().find(|w| w.id == id).cloned() {
                self.inspect_dashboard_config_history(bot, chat, &w);
            }
        }
        self.table_notice = Some(
            if result.is_ok() {
                "Configuration restored as new revision; prior refresh authorization disabled."
            } else {
                "Exact configuration/source changed or review expired."
            }
            .into(),
        );
    }
    pub fn refresh_tables(&mut self) {
        self.refresh_grocery();
        self.refresh_recipe_plan();
        self.refresh_itinerary();
        self.refresh_learning_plan();
        self.refresh_living_report();
        self.clear_layout_history();
        self.clear_document_history();
        self.clear_dashboard_config_history();
        self.table_history.clear();
        self.structured_copy.receipts.clear();
        self.tables.clear();
        self.documents.clear();
        self.structured_artifacts.clear();
        self.job_shortlist.receipts.clear();
        self.grounded_report.receipts.clear();
        self.content_plan.receipts.clear();
        self.prospect_plan.receipts.clear();
        self.local_report.receipts.clear();
        self.drive_sheet_fixture.receipts.clear();
        self.budget_report_receipts.clear();
        self.dashboard_widgets.clear();
        self.dashboard_events.clear();
        self.dashboard_refresh_policies.clear();
        self.dashboard_layout = None;
        if let Some(store) = &self.store {
            match crate::reviewed_budget::receipts(store.connection(), self.active_bot_id()) {
                Ok(v) => self.budget_report_receipts = v,
                Err(_) => self.table_notice = Some("Budget report provenance unavailable.".into()),
            }
            match crate::drive_sheet_fixture::receipts(store.connection(), self.active_bot_id()) {
                Ok(v) => self.drive_sheet_fixture.receipts = v,
                Err(_) => {
                    self.table_notice = Some("Synthetic fixture provenance unavailable.".into())
                }
            }
            if let Ok(v) = store.structured_artifacts(self.active_bot_id()) {
                match crate::job_shortlist::receipts(store.connection(), self.active_bot_id()) {
                    Ok(r) => self.job_shortlist.receipts = r,
                    Err(_) => self.table_notice = Some("Shortlist provenance unavailable.".into()),
                }
                match crate::grounded_report::receipts(store.connection(),self.active_bot_id(),&v){
                    Ok(r)=>self.grounded_report.receipts=r,
                    Err(_)=>self.table_notice=Some("Evidence brief provenance unavailable; do not treat reports as source-verified.".into()),
                }
                match crate::reviewed_local_report::receipts(
                    store.connection(),
                    self.active_bot_id(),
                    &v,
                ) {
                    Ok(r) => self.local_report.receipts = r,
                    Err(_) => {
                        self.table_notice = Some("Local report provenance unavailable.".into())
                    }
                }
                match crate::structured_store::copy_receipts(
                    store.connection(),
                    self.active_bot_id(),
                    &v,
                ) {
                    Ok(r) => self.structured_copy.receipts = r,
                    Err(_) => {
                        self.table_notice = Some("Structured copy provenance unavailable.".into())
                    }
                }
                self.structured_artifacts = v;
            } else {
                self.table_notice = Some("Unable to load structured artifacts.".into());
            }
            if let Ok(v) = store.documents(self.active_bot_id()) {
                self.documents = v;
            } else {
                self.table_notice = Some("Unable to load documents.".into());
            }
            if let Ok(v) = store.dashboard_refresh_policies(self.active_bot_id()) {
                self.dashboard_refresh_policies = v;
            }
            if let Ok(v) = store.dashboard_events(self.active_bot_id()) {
                self.dashboard_events = v;
            }
            if let Ok(v) = store.dashboard_widgets(self.active_bot_id()) {
                self.dashboard_layout = store.dashboard_layout(self.active_bot_id(), &v).ok();
                self.dashboard_widgets = v;
            }
            match store.tables(self.active_bot_id()) {
                Ok(t) => {
                    match crate::prospect_plan::receipts(
                        store.connection(),
                        self.active_bot_id(),
                        &t,
                    ) {
                        Ok(v) => self.prospect_plan.receipts = v,
                        Err(_) => {
                            self.table_notice = Some(
                                "Prospect plan provenance unavailable; treat links as historical."
                                    .into(),
                            )
                        }
                    }
                    match crate::content_plan::receipts(
                        store.connection(),
                        self.active_bot_id(),
                        &t,
                    ) {
                        Ok(r) => self.content_plan.receipts = r,
                        Err(_) => self.table_notice = Some(
                            "Local content-plan provenance unavailable; treat links as unreviewed."
                                .into(),
                        ),
                    }
                    self.tables = t;
                }
                Err(_) => self.table_notice = Some("Unable to read local tables.".into()),
            }
        }
        self.refresh_interactive_reports();
        self.refresh_arrangement();
        self.refresh_inventory_dashboard();
        self.refresh_travel_research();
    }
    pub fn clear_pitch_brief(&mut self) {
        self.pitch_scope = None;
        self.pitch_input.replace_text("");
    }
    pub fn begin_pitch_brief(&mut self) {
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || self.structured_edit.is_some()
            || self.document_edit.is_some()
        {
            return;
        }
        self.pitch_scope = Some((self.active_bot_id(), self.current().id));
        self.pitch_input.replace_text(r#"{"title":"","summary":[],"problem":[],"solution":[],"audience":[],"business_model":[],"evidence":[],"go_to_market":[],"ask":[]}"#);
    }
    pub fn create_pitch_draft(&mut self) {
        use crate::presentation_slide_model::{PitchDeckBrief, pitch_deck};
        if self.pitch_scope != Some((self.active_bot_id(), self.current().id))
            || !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || self.structured_edit.is_some()
            || self.document_edit.is_some()
        {
            return;
        }
        let result = if self.pitch_input.text.len() > 64 * 1024 {
            Err("Pitch brief exceeds 64 KiB.".into())
        } else {
            serde_json::from_str::<PitchDeckBrief>(&self.pitch_input.text)
                .map_err(|e| e.to_string())
                .and_then(|b| pitch_deck(b).map_err(str::to_owned))
        };
        match result {
            Ok(d) => {
                self.begin_structured(true, None);
                self.structured_input
                    .replace_text(&crate::structured_store::Content::Presentation(d).encode());
                self.table_notice = Some(
                    "Pitch draft created from supplied text. Review and save explicitly.".into(),
                );
            }
            Err(e) => self.table_notice = Some(e),
        }
    }
    pub fn begin_structured(&mut self, deck: bool, old: Option<&crate::structured_store::Record>) {
        self.clear_pitch_brief();
        self.structured_copy.clear();
        self.file_export = Default::default();
        self.job_shortlist.removal_review = None;
        let bot = self.active_bot_id();
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || old.is_some_and(|r| r.bot != bot || !self.structured_artifacts.contains(r))
        {
            return;
        }
        self.slide_edit = None;
        self.structured_edit = Some((bot, old.cloned()));
        self.document_edit = None;
        self.block_edit = None;
        self.space_filter = 1;
        self.structured_input.replace_text(
            &old.map_or_else(
                || crate::structured_store::Content::starter(deck),
                |r| r.content.clone(),
            )
            .encode(),
        );
    }
    pub fn save_structured(&mut self) {
        let Some((bot, old)) = self.structured_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || bot != self.active_bot_id()
            || self.block_edit.is_some()
            || self.slide_edit.is_some()
        {
            return;
        }
        let content = match crate::structured_store::Content::parse(&self.structured_input.text) {
            Ok(c) => c,
            Err(e) => {
                self.table_notice = Some(e);
                return;
            }
        };
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .save_structured(bot, chat, old.as_ref(), &content)
                .is_ok()
            {
                self.structured_edit = None;
                "Structured artifact saved."
            } else {
                "Save rejected: stale snapshot, invalid content or capacity."
            }
            .into(),
        );
        self.refresh_tables();
    }
    pub fn edit_structured_sequence(
        &mut self,
        expected: &crate::structured_store::Content,
        edit: crate::structured_store::StructureEdit,
    ) {
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self
                .structured_edit
                .as_ref()
                .is_none_or(|(bot, _)| *bot != self.active_bot_id())
            || self.block_edit.is_some()
            || self.slide_edit.is_some()
        {
            return;
        }
        let result =
            crate::structured_store::Content::parse(&self.structured_input.text).and_then(|c| {
                if &c != expected {
                    return Err("Draft changed; review current content.".into());
                }
                c.edit_structure(edit)
            });
        match result {
            Ok(c) => {
                self.structured_input.replace_text(&c.encode());
                self.table_notice = Some("Draft structure updated. Save explicitly.".into());
            }
            Err(e) => self.table_notice = Some(e),
        }
    }
    pub fn begin_block_edit(&mut self, b: &crate::document_block_model::DocumentBlock) {
        if self
            .structured_edit
            .as_ref()
            .is_none_or(|(bot, _)| *bot != self.active_bot_id())
        {
            return;
        }
        self.block_edit = Some(b.clone());
        self.block_text.replace_text(&b.text);
    }
    pub fn apply_block_edit(&mut self) {
        let Some(b) = self.block_edit.clone() else {
            return;
        };
        if self
            .structured_edit
            .as_ref()
            .is_none_or(|(bot, _)| *bot != self.active_bot_id())
        {
            return;
        }
        match crate::structured_store::Content::parse(&self.structured_input.text)
            .and_then(|c| c.replace_block(&b, &self.block_text.text))
        {
            Ok(c) => {
                self.structured_input.replace_text(&c.encode());
                self.block_edit = None;
            }
            Err(e) => self.table_notice = Some(e),
        }
    }
    fn deck_edit_allowed(&self) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Spaces)
            && !self.current().archived
            && self
                .structured_edit
                .as_ref()
                .is_some_and(|(bot, _)| *bot == self.active_bot_id())
    }
    pub fn begin_slide_edit(
        &mut self,
        index: usize,
        expected: &crate::presentation_slide_model::SlideDeck,
    ) {
        use crate::structured_store::Content;
        if !self.deck_edit_allowed()
            || Content::parse(&self.structured_input.text).ok()
                != Some(Content::Presentation(expected.clone()))
        {
            return;
        }
        let Some(slide) = expected.slides.get(index) else {
            return;
        };
        self.slide_edit = Some((index, expected.clone()));
        self.slide_title.replace_text(&slide.title);
        self.slide_bullets.replace_text(&slide.bullets.join("\n"));
        self.slide_notes
            .replace_text(slide.speaker_notes.as_deref().unwrap_or(""));
    }
    pub fn apply_slide_edit(&mut self) {
        use crate::presentation_slide_edit::{DeckEdit, edit_deck};
        use crate::structured_store::Content;
        let Some((index, expected)) = self.slide_edit.clone() else {
            return;
        };
        if !self.deck_edit_allowed() {
            return;
        }
        let result = (|| {
            let Content::Presentation(deck) = Content::parse(&self.structured_input.text)? else {
                return Err("Not a slide deck.".into());
            };
            let old = expected
                .slides
                .get(index)
                .ok_or("Missing reviewed slide.")?;
            let replacement = crate::presentation_slide_model::Slide {
                id: old.id,
                title: self.slide_title.text.trim().into(),
                bullets: self
                    .slide_bullets
                    .text
                    .lines()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .collect(),
                speaker_notes: (!self.slide_notes.text.trim().is_empty())
                    .then(|| self.slide_notes.text.clone()),
            };
            edit_deck(&deck, &expected, DeckEdit::Replace(replacement))
                .map(Content::Presentation)
                .map_err(str::to_owned)
        })();
        match result {
            Ok(c) => {
                self.structured_input.replace_text(&c.encode());
                self.slide_edit = None;
            }
            Err(e) => self.table_notice = Some(e),
        }
    }
    pub fn move_structured_slide(
        &mut self,
        index: usize,
        expected: &crate::presentation_slide_model::SlideDeck,
        to: usize,
    ) {
        use crate::presentation_slide_edit::{DeckEdit, edit_deck};
        use crate::structured_store::Content;
        if !self.deck_edit_allowed() || self.slide_edit.is_some() {
            return;
        }
        let Some(slide) = expected.slides.get(index) else {
            return;
        };
        let result = Content::parse(&self.structured_input.text).and_then(|c| {
            let Content::Presentation(deck) = c else {
                return Err("Not a deck.".into());
            };
            edit_deck(&deck, expected, DeckEdit::Move { id: slide.id, to })
                .map(Content::Presentation)
                .map_err(str::to_owned)
        });
        match result {
            Ok(c) => self.structured_input.replace_text(&c.encode()),
            Err(e) => self.table_notice = Some(e),
        }
    }
    pub fn clear_document_history(&mut self) {
        self.document_history = None;
        self.document_restore_review = None;
    }
    fn document_history_allowed(&self, chat: i64, d: &crate::document_store::Document) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Spaces)
            && !self.current().archived
            && self.current().id == chat
            && self.active_bot_id() == d.bot
            && self.documents.contains(d)
            && self.document_edit.is_none()
            && self.document_remove.is_none()
            && self.structured_edit.is_none()
    }
    pub fn inspect_document_history(&mut self, chat: i64, d: &crate::document_store::Document) {
        self.clear_document_history();
        if !self.document_history_allowed(chat, d) {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        match crate::document_store::history(
            self.store.as_ref().unwrap().connection(),
            d.bot,
            chat,
            d,
        ) {
            Ok(rows) => self.document_history = Some((chat, d.clone(), rows)),
            Err(_) => self.table_notice = Some("Exact document history unavailable.".into()),
        }
    }
    pub fn review_document_restore(
        &mut self,
        chat: i64,
        d: &crate::document_store::Document,
        revision: i64,
        digest: &str,
    ) {
        if !self.document_history_allowed(chat, d)
            || !self
                .document_history
                .as_ref()
                .is_some_and(|(c, current, rows)| {
                    *c == chat
                        && current == d
                        && rows
                            .iter()
                            .any(|v| v.document.revision == revision && v.digest == digest)
                })
        {
            return;
        }
        self.document_restore_review = None;
        let Ok(nonce) = crate::native_session_auth::nonce() else {
            return;
        };
        match crate::document_store::preview_restore(
            self.store.as_ref().unwrap().connection(),
            d.bot,
            chat,
            d,
            revision,
            digest,
            &nonce,
        ) {
            Ok(r) => self.document_restore_review = Some(r),
            Err(_) => self.table_notice = Some("Exact restoration preview unavailable.".into()),
        }
    }
    pub fn confirm_document_restore(&mut self, nonce: &str) {
        if !self
            .document_restore_review
            .as_ref()
            .is_some_and(|r| r.nonce() == nonce)
        {
            return;
        }
        let r = self.document_restore_review.take().unwrap();
        if !self.document_history_allowed(r.chat(), r.current()) {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = r.current().bot;
        let chat = r.chat();
        let id = r.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| crate::document_store::restore(tx, bot, chat, &r));
        self.refresh_tables();
        if result.is_ok() {
            if let Some(d) = self.documents.iter().find(|d| d.id == id).cloned() {
                self.inspect_document_history(chat, &d);
            }
        }
        self.table_notice = Some(
            if result.is_ok() {
                "Historical document restored as a new local revision."
            } else {
                "Exact document evidence changed, expired or capacity reached."
            }
            .into(),
        );
    }
    pub fn begin_document(
        &mut self,
        kind: crate::document_store::Kind,
        old: Option<&crate::document_store::Document>,
    ) {
        self.clear_document_history();
        self.file_export = Default::default();
        let bot = self.active_bot_id();
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || old.is_some_and(|d| d.bot != bot || d.kind != kind || !self.documents.contains(d))
        {
            return;
        }
        self.structured_edit = None;
        self.block_edit = None;
        self.document_edit = Some((bot, old.cloned(), kind));
        self.document_remove = None;
        self.document_title
            .replace_text(old.map_or(kind.label(), |d| &d.title));
        self.document_body
            .replace_text(old.map_or(kind.starter(), |d| &d.body));
        self.space_filter = 1;
    }
    pub fn save_document(&mut self) {
        self.clear_document_history();
        let Some((bot, old, kind)) = self.document_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.active_bot_id() != bot
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .save_document(
                    bot,
                    chat,
                    old.as_ref(),
                    kind,
                    self.document_title.text.trim(),
                    &self.document_body.text,
                )
                .is_ok()
            {
                self.document_edit = None;
                "Text artifact saved."
            } else {
                "Save rejected: invalid content, stale revision or capacity."
            }
            .into(),
        );
        self.refresh_tables();
    }
    pub fn remove_document(&mut self) {
        self.clear_document_history();
        let Some(d) = self.document_remove.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || d.bot != self.active_bot_id()
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .remove_document(d.bot, chat, &d)
                .is_ok()
            {
                "Document removed from local registry."
            } else {
                "Document changed; reopen before removing."
            }
            .into(),
        );
        self.document_remove = None;
        self.document_edit = None;
        self.refresh_tables();
    }
    pub fn export_document(&mut self, d: &crate::document_store::Document, path: &std::path::Path) {
        if !self.live_allowed()
            || d.bot != self.active_bot_id()
            || self.section != Some(Section::Spaces)
        {
            return;
        }
        if !self
            .store
            .as_ref()
            .unwrap()
            .documents(d.bot)
            .is_ok_and(|v| v.contains(d))
        {
            self.table_notice = Some("Document changed; reopen before export.".into());
            return;
        }
        self.table_notice = Some(
            match crate::document_store::export(d).and_then(|s| crate::tools::export_new(path, &s))
            {
                Ok(()) => "Text artifact exported as a new file.".into(),
                Err(e) => e,
            },
        );
    }
    pub fn begin_dashboard_widget(
        &mut self,
        source: &crate::table_store::Table,
        old: Option<&crate::dashboard_store::Widget>,
    ) {
        self.clear_dashboard_config_history();
        self.file_export = Default::default();
        use crate::dashboard_store::{Kind, Size};
        if !self.live_allowed()
            || source.bot != self.active_bot_id()
            || !self.tables.contains(source)
            || old.is_some_and(|w| {
                w.bot != source.bot || w.source != source.id || !self.dashboard_widgets.contains(w)
            })
        {
            return;
        }
        self.dashboard_title.replace_text(&old.map_or_else(
            || format!("Table #{} card", source.id),
            |w| w.config.title.clone(),
        ));
        self.dashboard_kind = old.map_or(Kind::Table, |w| w.config.kind);
        self.dashboard_size = old.map_or(Size::M, |w| w.config.size);
        self.dashboard_column =
            old.map_or(0, |w| w.config.column.min(source.data.columns.len() - 1));
        self.dashboard_aggregate = old.map_or(Default::default(), |w| w.config.aggregate);
        self.dashboard_label_column = old.and_then(|w| w.config.label_column.clone());
        self.dashboard_filter_column =
            old.and_then(|w| w.config.filter.as_ref().map(|f| f.column.clone()));
        self.dashboard_filter_value.replace_text(
            old.and_then(|w| w.config.filter.as_ref().map(|f| f.equals.as_str()))
                .unwrap_or(""),
        );
        self.dashboard_edit = Some((old.cloned(), source.clone()));
        self.space_filter = 0;
    }
    pub fn save_dashboard_widget(&mut self) {
        let Some((old, source)) = self.dashboard_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || source.bot != self.active_bot_id()
            || self.section != Some(Section::Spaces)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let config = crate::dashboard_store::Config {
            title: self.dashboard_title.text.trim().to_owned(),
            kind: self.dashboard_kind,
            size: self.dashboard_size,
            column: self.dashboard_column,
            filter: self.dashboard_filter_column.as_ref().map(|column| {
                crate::dashboard_store::Filter {
                    column: column.clone(),
                    equals: self.dashboard_filter_value.text.clone(),
                }
            }),
            aggregate: if self.dashboard_kind == crate::dashboard_store::Kind::Metric {
                self.dashboard_aggregate
            } else {
                Default::default()
            },
            label_column: if self.dashboard_kind == crate::dashboard_store::Kind::Bar {
                self.dashboard_label_column.clone()
            } else {
                None
            },
        };
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .save_dashboard_widget(source.bot, chat, old.as_ref(), &source, &config)
                .is_ok()
            {
                self.dashboard_edit = None;
                "Local dashboard card saved against exact table revision."
            } else {
                "Card save rejected: stale source, invalid settings or capacity."
            }
            .into(),
        );
        self.refresh_tables();
    }
    pub fn review_dashboard_refresh(&mut self, w: &crate::dashboard_store::Widget) {
        self.begin_dashboard_refresh_review(w, false);
    }
    fn begin_dashboard_refresh_review(&mut self, w: &crate::dashboard_store::Widget, stop: bool) {
        self.dashboard_refresh_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || w.bot != self.active_bot_id()
            || !self.dashboard_widgets.contains(w)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let old = self
            .dashboard_refresh_policies
            .iter()
            .find(|p| p.widget == w.id);
        let result = self
            .store
            .as_ref()
            .ok_or(rusqlite::Error::InvalidQuery)
            .and_then(|store| {
                crate::dashboard_refresh::review(
                    store.connection(),
                    w.bot,
                    self.current().id,
                    w,
                    old,
                    stop,
                    crate::runs::unix_now() as i64,
                )
            });
        match result {
            Ok(mut r) => {
                self.dashboard_refresh_interval
                    .replace_text(&r.interval.to_string());
                if stop {
                    r.previewed = true;
                }
                self.dashboard_refresh_review = Some(r);
            }
            Err(_) => self.table_notice = Some(
                "Refresh review unavailable: reload exact card, source, policy and unpaused chat."
                    .into(),
            ),
        }
    }
    pub fn preview_dashboard_refresh(&mut self, token: u64) {
        if !self.live_allowed() || self.section != Some(Section::Spaces) {
            return;
        }
        let Some(mut r) = self.dashboard_refresh_review.take() else {
            return;
        };
        let interval = self
            .dashboard_refresh_interval
            .text
            .trim()
            .parse::<i64>()
            .unwrap_or(0);
        if r.token != token || r.widget.bot != self.active_bot_id() || r.chat != self.current().id {
            return;
        }
        if self.store.as_ref().is_some_and(|store| {
            crate::dashboard_refresh::preview(
                store.connection(),
                &mut r,
                interval,
                crate::runs::unix_now() as i64,
            )
            .is_ok()
        }) {
            self.dashboard_refresh_review = Some(r);
        } else {
            self.table_notice =
                Some("Preview rejected: interval must be 60–86400; reopen stale reviews.".into());
        }
    }
    pub fn save_dashboard_refresh(&mut self, token: u64) {
        // Spend even a failed token; confirmation never silently recreates a review.
        let Some(r) = self.dashboard_refresh_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || r.widget.bot != self.active_bot_id()
            || r.chat != self.current().id
            || r.token != token
        {
            return;
        }
        let interval = self
            .dashboard_refresh_interval
            .text
            .trim()
            .parse::<i64>()
            .unwrap_or(0);
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let stopped = r.stop;
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::dashboard_refresh::confirm(
                tx,
                r,
                token,
                interval,
                crate::runs::unix_now() as i64,
            )
        });
        self.table_notice = Some(
            if result.is_ok() {
                if stopped {
                    "Reviewed local refresh stopped."
                } else {
                    "Reviewed local refresh enabled."
                }
            } else {
                "Confirmation spent or stale; review the current card/source/policy again."
            }
            .into(),
        );
        self.dashboard_refresh_history = None;
        self.refresh_tables();
    }
    pub fn stop_dashboard_refresh(&mut self, p: &crate::dashboard_refresh::Policy) {
        if !self.dashboard_refresh_policies.contains(p) || !p.active {
            return;
        }
        if let Some(w) = self
            .dashboard_widgets
            .iter()
            .find(|w| w.id == p.widget)
            .cloned()
        {
            self.begin_dashboard_refresh_review(&w, true);
        }
    }
    pub fn inspect_dashboard_refresh_history(&mut self, w: &crate::dashboard_store::Widget) {
        self.dashboard_refresh_history = None;
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || w.bot != self.active_bot_id()
            || !self.dashboard_widgets.contains(w)
        {
            return;
        }
        match self
            .store
            .as_ref()
            .map(|s| crate::dashboard_refresh::history(s.connection(), w.bot, w.id))
        {
            Some(Ok(h)) => self.dashboard_refresh_history = Some((w.id, h)),
            _ => {
                self.table_notice = Some(
                    "Refresh history unavailable or invalid; no success evidence inferred.".into(),
                )
            }
        }
    }
    fn poll_dashboard_refresh(&mut self) -> bool {
        if !self.live_allowed()
            || self.dirty
            || self.storage_blocked
            || self
                .dashboard_refresh_poll_at
                .is_some_and(|t| Instant::now() < t)
        {
            return false;
        }
        self.dashboard_refresh_poll_at = Some(Instant::now() + Duration::from_secs(60));
        let bot = self.active_bot_id();
        match self
            .store
            .as_mut()
            .unwrap()
            .tick_dashboard_refresh(bot, crate::runs::unix_now() as i64)
        {
            Ok(true) => {
                self.dashboard_refresh_history = None;
                if self.section == Some(Section::Spaces) {
                    self.refresh_tables();
                }
                true
            }
            Ok(false) => false,
            Err(_) => {
                self.table_notice = Some("Scheduled local refresh could not be processed.".into());
                true
            }
        }
    }
    pub fn clear_layout_history(&mut self) {
        self.arrangement.clear();
        self.inventory_dashboard.clear();
        self.travel_research.clear();
        self.calendar_events.clear();
        self.custom_safety.clear();
        self.independent_review.clear();
        self.installed_skills.clear();
        self.layout_history = None;
        self.layout_restore = None;
    }
    fn layout_history_allowed(&self, chat: i64, l: &crate::dashboard_layout_store::Layout) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Spaces)
            && !self.current().archived
            && self.current().id == chat
            && l.bot == self.active_bot_id()
            && self.dashboard_layout.as_ref() == Some(l)
            && self.dashboard_rect_edit.is_none()
            && self.dashboard_edit.is_none()
    }
    pub fn inspect_layout_history(&mut self, chat: i64, l: &crate::dashboard_layout_store::Layout) {
        self.clear_layout_history();
        if !self.layout_history_allowed(chat, l) {
            return;
        }
        match crate::dashboard_layout_store::history(
            self.store.as_ref().unwrap().connection(),
            l.bot,
            chat,
            l,
        ) {
            Ok(rows) => self.layout_history = Some((chat, l.clone(), rows)),
            Err(_) => self.table_notice = Some("Exact layout history unavailable.".into()),
        }
    }
    pub fn review_layout_restore(
        &mut self,
        chat: i64,
        l: &crate::dashboard_layout_store::Layout,
        rev: i64,
        digest: &str,
    ) {
        if !self.layout_history_allowed(chat, l)
            || !self
                .layout_history
                .as_ref()
                .is_some_and(|(c, current, rows)| {
                    *c == chat
                        && current == l
                        && rows
                            .iter()
                            .any(|v| v.layout.revision == rev && v.digest == digest)
                })
        {
            return;
        }
        self.layout_restore = None;
        let Ok(nonce) = crate::native_session_auth::nonce() else {
            return;
        };
        match crate::dashboard_layout_store::preview_restore(
            self.store.as_ref().unwrap().connection(),
            l.bot,
            chat,
            l,
            rev,
            digest,
            &nonce,
        ) {
            Ok(r) => self.layout_restore = Some((chat, r, nonce)),
            Err(_) => {
                self.table_notice =
                    Some("Historical geometry or widget identities no longer match.".into())
            }
        }
    }
    pub fn confirm_layout_restore(&mut self, nonce: &str) {
        if !self
            .layout_restore
            .as_ref()
            .is_some_and(|(_, r, t)| t == nonce && r.matches_nonce(nonce))
        {
            return;
        }
        let (chat, r, _) = self.layout_restore.take().unwrap();
        if !self.layout_history_allowed(chat, r.current()) {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = r.current().bot;
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::dashboard_layout_store::restore(tx, bot, chat, &r, nonce)
        });
        self.refresh_tables();
        if result.is_ok() {
            if let Some(l) = self.dashboard_layout.clone() {
                self.inspect_layout_history(chat, &l);
            }
        }
        self.table_notice=Some(if result.is_ok(){"Historical geometry restored as a new layout revision; no widget or refresh change."}else{"Exact layout/widget evidence changed or review expired."}.into());
    }
    pub fn begin_dashboard_rect(&mut self, r: crate::dashboard_grid_layout::WidgetRect) {
        self.clear_layout_history();
        let Some(layout) = self
            .dashboard_layout
            .as_ref()
            .filter(|l| l.bot == self.active_bot_id() && l.rects.contains(&r))
        else {
            return;
        };
        if !self.live_allowed() || self.section != Some(Section::Spaces) {
            return;
        }
        self.dashboard_rect_edit = Some((layout.clone(), r));
        self.dashboard_rect_input.replace_text(&format!(
            "{},{},{},{}",
            r.row + 1,
            r.column + 1,
            r.width,
            r.height
        ));
    }
    pub fn nudge_dashboard_rect(&mut self, axis: usize, delta: isize) {
        let Some((layout, old)) = self.dashboard_rect_edit.as_ref() else {
            return;
        };
        if self.section != Some(Section::Spaces) || layout.bot != self.active_bot_id() {
            return;
        }
        let Ok(mut v) = self
            .dashboard_rect_input
            .text
            .split(',')
            .map(|s| s.trim().parse::<usize>())
            .collect::<Result<Vec<_>, _>>()
        else {
            return;
        };
        if v.len() != 4 || axis >= 4 {
            return;
        }
        let Some(value) = v[axis].checked_add_signed(delta) else {
            return;
        };
        if value == 0 {
            return;
        }
        v[axis] = value;
        if v[0] == 0 || v[1] == 0 {
            return;
        }
        let new = crate::dashboard_grid_layout::WidgetRect {
            id: old.id,
            row: v[0] - 1,
            column: v[1] - 1,
            width: v[2],
            height: v[3],
        };
        match crate::dashboard_layout_edit::edit_layout(60, &layout.rects, *old, new) {
            Ok(_) => {
                self.dashboard_rect_input
                    .replace_text(&format!("{},{},{},{}", v[0], v[1], v[2], v[3]));
                self.table_notice = Some("Valid local rectangle preview; save to apply.".into());
            }
            Err(e) => self.table_notice = Some(e.into()),
        }
    }
    pub fn save_dashboard_rect(&mut self) {
        let Some((layout, old)) = self.dashboard_rect_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || layout.bot != self.active_bot_id()
        {
            return;
        }
        let values = self
            .dashboard_rect_input
            .text
            .split(',')
            .map(|s| s.trim().parse::<usize>())
            .collect::<Result<Vec<_>, _>>();
        let Ok(v) = values else {
            self.table_notice = Some("Enter row,column,width,height as integers.".into());
            return;
        };
        if v.len() != 4 || v[0] == 0 || v[1] == 0 {
            self.table_notice = Some("Row and column start at 1.".into());
            return;
        }
        let new = crate::dashboard_grid_layout::WidgetRect {
            id: old.id,
            row: v[0] - 1,
            column: v[1] - 1,
            width: v[2],
            height: v[3],
        };
        if let Err(e) = crate::dashboard_layout_edit::edit_layout(60, &layout.rects, old, new) {
            self.table_notice = Some(e.into());
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .edit_dashboard_layout(layout.bot, chat, &layout, old, new)
                .is_ok()
            {
                self.dashboard_rect_edit = None;
                "Dashboard rectangle saved."
            } else {
                "Layout changed; reopen and review."
            }
            .into(),
        );
        self.refresh_tables();
    }
    pub fn move_dashboard_card(&mut self, w: &crate::dashboard_store::Widget, earlier: bool) {
        if !self.live_allowed()
            || w.bot != self.active_bot_id()
            || self.section != Some(Section::Spaces)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .move_dashboard_card(w.bot, chat, &self.dashboard_widgets, w, earlier)
                .is_ok()
            {
                "Dashboard order saved."
            } else {
                "Cannot move: layout changed or card is already at edge."
            }
            .into(),
        );
        self.refresh_tables();
    }
    pub fn duplicate_dashboard_widget(&mut self, w: &crate::dashboard_store::Widget) {
        if !self.live_allowed()
            || w.bot != self.active_bot_id()
            || self.section != Some(Section::Spaces)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .duplicate_dashboard_widget(w.bot, chat, w)
                .is_ok()
            {
                "Card duplicated with exact saved source revision."
            } else {
                "Duplicate rejected: stale source, changed card or capacity."
            }
            .into(),
        );
        self.refresh_tables();
    }
    pub fn remove_dashboard_widget(&mut self, w: &crate::dashboard_store::Widget) {
        if !self.live_allowed()
            || w.bot != self.active_bot_id()
            || self.section != Some(Section::Spaces)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.table_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .remove_dashboard_widget(w.bot, chat, w)
                .is_ok()
            {
                "Dashboard card removed; source table unchanged."
            } else {
                "Card changed; reopen Spaces."
            }
            .into(),
        );
        self.refresh_tables();
    }
    pub fn begin_domain_template(&mut self, kind: crate::domain_tables::Template) {
        if !self.live_allowed() || self.section != Some(Section::Spaces) {
            return;
        }
        self.domain_template = Some(kind);
        self.domain_input.replace_text(kind.initial());
        self.space_filter = 0;
    }
    pub fn create_domain_draft(&mut self) {
        let Some(kind) = self.domain_template else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.table_edit.is_some()
        {
            return;
        }
        match crate::domain_tables::build(kind, &self.domain_input.text) {
            Ok(t) => {
                self.begin_table(None);
                self.table_title.replace_text(kind.title());
                self.table_data
                    .replace_text(&crate::table_store::encode(&t));
                self.table_notice =
                    Some("Domain table draft created. Review and save explicitly.".into());
            }
            Err(e) => self.table_notice = Some(e),
        }
    }
    pub fn begin_table(&mut self, table: Option<&crate::table_store::Table>) {
        self.grocery.clear();
        self.recipe_plan.clear();
        self.fitness_goal.clear();
        self.interactive_report.clear();
        self.itinerary.clear();
        self.learning_plan.clear();
        self.living_report.clear();
        self.arrangement.clear();
        self.inventory_dashboard.clear();
        self.travel_research.clear();
        self.calendar_events.clear();
        self.custom_safety.clear();
        self.independent_review.clear();
        self.installed_skills.clear();
        self.clear_calculator_review();
        self.calculator_input = None;
        self.table_history.clear();
        self.file_export = Default::default();
        self.cleaning_review = None;
        self.budget_report_review = None;
        self.formula_preview = None;
        self.formula_auto = false;
        self.formula_applied = table.and_then(|t| t.formulas.clone());
        self.formula_input
            .replace_text(self.formula_applied.as_deref().unwrap_or("[]"));
        self.document_edit = None;
        self.document_remove = None;
        self.domain_template = None;
        self.table_column_offset = 0;
        self.table_grid = true;
        self.dashboard_edit = None;
        self.table_offset = 0;
        self.table_column = 0;
        self.table_cell = None;
        self.table_header = None;
        self.table_filter_text.replace_text("");
        self.table_filter_exact = false;
        self.table_csv.replace_text("");
        self.range_first.replace_text("A1");
        self.range_last.replace_text("A1");
        self.range_paste.replace_text("");
        self.range_preview = None;
        self.calc_left.replace_text("A1");
        self.calc_right.replace_text("B1");
        self.calc_target.replace_text("C1");
        self.calc_notice = None;
        if !self.live_allowed() || table.is_some_and(|t| t.bot != self.active_bot_id()) {
            return;
        }
        self.table_title
            .replace_text(table.map_or("", |t| t.title.as_str()));
        self.table_data.replace_text(table.map_or_else(
            || r#"{"columns":["Task","Status"],"rows":[["Example","Open"]]}"#.to_owned(),
            |t| crate::table_store::encode(&t.data),
        ));
        self.table_edit = Some((self.active_bot_id(), table.cloned()));
        self.table_notice = None;
        self.open_section(Section::Artifact);
    }
    fn table_draft(&self) -> Result<crate::artifact_table::ArtifactTable, String> {
        if !self.live_allowed()
            || self
                .table_edit
                .as_ref()
                .is_none_or(|(bot, _)| *bot != self.active_bot_id())
        {
            return Err("No active owned table draft.".into());
        }
        crate::table_store::parse(&self.table_data.text)
    }
    fn write_table_draft(&mut self, t: &crate::artifact_table::ArtifactTable) {
        self.table_data.replace_text(&crate::table_store::encode(t));
        self.table_cell = None;
        self.table_header = None;
        self.table_offset = 0;
        self.table_notice = Some("Local draft changed. Save table to persist.".into());
    }
    fn replace_table_draft(&mut self, t: Result<crate::artifact_table::ArtifactTable, String>) {
        let result=t.and_then(|t|{
            t.validate()?;
            if self.formula_auto{
                let raw=self.formula_applied.as_deref().ok_or("No reviewed definitions.")?;
                if self.formula_input.text!=raw||self.formula_preview.is_some(){return Err("Formula definitions changed or preview pending; review before automatic recalculation.".into());}
                crate::table_formula::recalculate(&t,raw)
            }else{Ok((t,0))}
        });
        match result {
            Ok((t, n)) => {
                self.write_table_draft(&t);
                if self.formula_auto {
                    self.calc_notice = Some(format!(
                        "Automatically recalculated {n} changed formula cells in draft."
                    ));
                }
            }
            Err(e) => self.table_notice = Some(e),
        }
    }
    pub fn toggle_formula_auto(&mut self) {
        if self.formula_auto {
            self.formula_auto = false;
            return;
        }
        let result = self.table_draft().and_then(|t| {
            let raw = self
                .formula_applied
                .as_deref()
                .ok_or("Review and apply formulas first.")?;
            if self.formula_input.text != raw
                || self.formula_preview.is_some()
                || self.table_cell.is_some()
                || self.table_header.is_some()
                || self.range_preview.is_some()
            {
                return Err("Finish pending edits before enabling recalculation.".into());
            }
            crate::table_formula::recalculate(&t, raw)
        });
        match result {
            Ok((t, n)) => {
                self.formula_auto = true;
                self.write_table_draft(&t);
                self.calc_notice = Some(format!(
                    "Automatic recalculation enabled for this draft; {n} results updated."
                ));
            }
            Err(e) => self.calc_notice = Some(e),
        }
    }
    pub fn clear_calculator_review(&mut self) {
        self.formula_preview = None;
        self.calculator_review = None;
    }
    fn calculator_source(&self) -> Result<Option<crate::table_store::Table>, String> {
        if self.section != Some(Section::Artifact)
            || !self.live_allowed()
            || self.current().archived
        {
            return Err("Open an active owned table editor.".into());
        }
        let Some((owner, source)) = &self.table_edit else {
            return Err("No table draft.".into());
        };
        if *owner != self.active_bot_id() {
            return Err("Table owner changed.".into());
        }
        let con = self
            .store
            .as_ref()
            .ok_or("Workspace unavailable.")?
            .connection();
        if !crate::runs::owner_exists(con, *owner, self.current().id)
            .map_err(|_| "Chat unavailable.")?
        {
            return Err("Chat unavailable.".into());
        }
        let tables =
            crate::table_store::list(con, *owner).map_err(|_| "Table inventory unavailable.")?;
        if source.as_ref().is_some_and(|t| !tables.contains(t)) {
            return Err("Saved source changed; reopen.".into());
        }
        Ok(source.clone())
    }
    pub fn begin_calculator_input(
        &mut self,
        cell: &str,
        expected: &crate::artifact_table::ArtifactTable,
        raw: &str,
    ) {
        let result = (|| {
            self.calculator_source()?;
            let t = self.table_draft()?;
            if &t != expected
                || self.formula_input.text != raw
                || self.table_cell.is_some()
                || self.table_header.is_some()
                || self.range_preview.is_some()
            {
                return Err("Draft changed or other edit pending.".into());
            }
            let contract = crate::table_formula::calculator_contract(&t, raw)?;
            if !contract.inputs.iter().any(|x| x == cell) {
                return Err("Not a calculator input.".into());
            }
            let a = crate::grid_cell_reference::parse_cell_reference(cell)
                .map_err(|_| "Invalid input.")?;
            let value = t.rows[a.row][a.column].clone();
            self.clear_calculator_review();
            self.calculator_input = Some((
                cell.into(),
                t,
                raw.into(),
                self.active_bot_id(),
                self.current().id,
            ));
            self.calculator_value.replace_text(&value);
            Ok::<(), String>(())
        })();
        if let Err(e) = result {
            self.calc_notice = Some(e);
        }
    }
    pub fn apply_calculator_input(&mut self) {
        let Some((cell, expected, raw, owner, chat)) = self.calculator_input.clone() else {
            return;
        };
        let result = (|| {
            self.calculator_source()?;
            let current = self.table_draft()?;
            if current != expected
                || self.formula_input.text != raw
                || owner != self.active_bot_id()
                || chat != self.current().id
            {
                return Err("Calculator draft changed; select input again.".into());
            }
            crate::table_formula::edit_calculator_input(
                &current,
                &raw,
                &cell,
                &self.calculator_value.text,
            )
        })();
        match result {
            Ok(t) => {
                self.formula_auto = false;
                self.clear_calculator_review();
                self.calculator_input = None;
                self.write_table_draft(&t);
                self.calc_notice =
                    Some("Input edited; outputs unchanged until reviewed recalculation.".into());
            }
            Err(e) => self.calc_notice = Some(e),
        }
    }
    pub fn preview_formula_batch(&mut self) {
        self.clear_calculator_review();
        if self.table_cell.is_some()
            || self.table_header.is_some()
            || self.range_preview.is_some()
            || self.calculator_input.is_some()
        {
            self.calc_notice = Some("Apply or discard pending edits first.".into());
            return;
        }
        let result = (|| {
            let source = self.calculator_source()?;
            let t = self.table_draft()?;
            let review = crate::table_formula::CalculatorReview::prepare(
                self.active_bot_id(),
                self.current().id,
                source.as_ref(),
                &t,
                &self.formula_input.text,
            )?;
            let token =
                crate::native_session_auth::nonce().map_err(|_| "Review token unavailable.")?;
            Ok::<_, String>((
                review,
                token,
                Instant::now() + std::time::Duration::from_secs(300),
            ))
        })();
        match result {
            Ok((review, token, until)) => {
                self.formula_preview = Some(review.preview().clone());
                self.calculator_review = Some((review, token, until));
                self.calc_notice = Some("Review evaluated values below before applying.".into());
            }
            Err(e) => self.calc_notice = Some(e),
        }
    }
    pub fn confirm_formula_batch(&mut self, token: &str) {
        if self.formula_preview.is_none()
            || self.calculator_review.as_ref().is_none_or(|r| r.1 != token)
        {
            return;
        }
        let (review, _, until) = self.calculator_review.take().unwrap();
        self.formula_preview = None;
        if Instant::now() >= until
            || self.table_cell.is_some()
            || self.table_header.is_some()
            || self.range_preview.is_some()
            || self.calculator_input.is_some()
        {
            self.calc_notice = Some("Review expired or pending edits; preview again.".into());
            return;
        }
        let result = (|| {
            let source = self.calculator_source()?;
            let t = self.table_draft()?;
            review.apply(
                self.active_bot_id(),
                self.current().id,
                source.as_ref(),
                &t,
                &self.formula_input.text,
            )
        })();
        match result {
            Ok(t) => {
                self.write_table_draft(&t);
                self.formula_applied = Some(self.formula_input.text.clone());
                self.calc_notice = Some(
                    "Reviewed definitions and values applied to draft. Save to persist.".into(),
                );
            }
            Err(e) => self.calc_notice = Some(e),
        }
    }
    pub fn clear_formula_definitions(&mut self) {
        self.clear_calculator_review();
        self.calculator_input = None;
        if self.table_draft().is_err() {
            return;
        }
        self.formula_auto = false;
        self.formula_applied = None;
        self.formula_preview = None;
        self.formula_input.replace_text("[]");
        self.calc_notice = Some(
            "Definitions removed from draft. Existing numeric values remain. Save explicitly."
                .into(),
        );
    }
    pub fn calculate_table_value(&mut self, op: crate::numeric_operation::Operation) {
        if self.table_cell.is_some() || self.table_header.is_some() || self.range_preview.is_some()
        {
            self.calc_notice = Some("Apply or discard pending edits first.".into());
            return;
        }
        let result = (|| {
            let mut table = self.table_draft()?;
            let read = |s: &str| -> Result<f64, String> {
                let a = crate::grid_cell_reference::parse_cell_reference(s.trim())
                    .map_err(|_| "Invalid operand cell.")?;
                table
                    .rows
                    .get(a.row)
                    .and_then(|r| r.get(a.column))
                    .ok_or("Operand cell outside table.")?
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| "Operand must contain a finite number.".into())
            };
            let n = crate::numeric_operation::calculate(
                op,
                read(&self.calc_left.text)?,
                read(&self.calc_right.text)?,
            )
            .map_err(|e| format!("Calculation rejected: {e:?}"))?;
            let target =
                crate::grid_cell_reference::parse_cell_reference(self.calc_target.text.trim())
                    .map_err(|_| "Invalid destination cell.")?;
            let cell = table
                .rows
                .get_mut(target.row)
                .and_then(|r| r.get_mut(target.column))
                .ok_or("Destination cell outside table.")?;
            *cell = n.to_string();
            table.validate()?;
            Ok(table)
        })();
        match result {
            Ok(t) => {
                self.replace_table_draft(Ok(t));
                self.calc_notice =
                    Some("Calculated value written to draft only; save explicitly.".into());
            }
            Err(e) => self.calc_notice = Some(e),
        }
    }
    pub fn preview_range_paste(&mut self) {
        match self.table_draft().and_then(|t| {
            crate::table_range::Paste::prepare(
                &t,
                &self.range_first.text,
                &self.range_last.text,
                &self.range_paste.text,
            )
        }) {
            Ok(p) => {
                self.range_preview = Some(p);
                self.table_notice =
                    Some("Review exact paste values and destination before applying.".into());
            }
            Err(e) => {
                self.range_preview = None;
                self.table_notice = Some(e);
            }
        }
    }
    pub fn apply_range_paste(&mut self) {
        let Some(preview) = self.range_preview.clone() else {
            return;
        };
        if self.table_cell.is_some() || self.table_header.is_some() {
            self.table_notice = Some("Apply or discard individual edits first.".into());
            return;
        }
        let result = self.table_draft().and_then(|t| preview.apply(&t));
        self.range_preview = None;
        self.replace_table_draft(result);
    }
    pub fn import_table_csv(&mut self) {
        if self.formula_auto {
            self.table_notice=Some("Disable automatic recalculation and review fixed cell addresses before structural changes.".into());
            return;
        }
        if self.table_draft().is_err() {
            return;
        }
        let result = crate::csv_table_import::parse_csv(&self.table_csv.text)
            .map_err(str::to_owned)
            .and_then(|v| crate::artifact_table::ArtifactTable::new(v.headers, v.rows));
        self.replace_table_draft(result);
    }
    pub fn edit_table_cell(&mut self, r: usize, c: usize, expected: &str) {
        if self.table_draft().is_ok_and(|t| {
            t.rows
                .get(r)
                .and_then(|row| row.get(c))
                .is_some_and(|v| v == expected)
        }) {
            self.table_cell = Some((r, c, expected.into()));
            self.table_cell_text.replace_text(expected);
        }
    }
    pub fn apply_table_cell(&mut self) {
        let Some((r, c, expected)) = self.table_cell.clone() else {
            return;
        };
        let result = self.table_draft().and_then(|mut t| {
            t.rows = crate::table_cell_edit::edit_cell(
                &t.rows,
                r,
                c,
                &expected,
                &self.table_cell_text.text,
            )
            .map_err(str::to_owned)?;
            Ok(t)
        });
        self.replace_table_draft(result);
    }
    pub fn edit_table_header(&mut self, c: usize, expected: &str) {
        if self
            .table_draft()
            .is_ok_and(|t| t.columns.get(c).is_some_and(|v| v == expected))
        {
            self.table_header = Some((c, expected.into()));
            self.table_header_text.replace_text(expected);
        }
    }
    pub fn apply_table_header(&mut self) {
        let Some((c, expected)) = self.table_header.clone() else {
            return;
        };
        let result = self.table_draft().and_then(|mut t| {
            t.columns = crate::table_column_edit::rename_header(
                &t.columns,
                c,
                &expected,
                &self.table_header_text.text,
            )
            .map_err(str::to_owned)?;
            Ok(t)
        });
        self.replace_table_draft(result);
    }
    pub fn append_table_row(&mut self) {
        let result = self.table_draft().and_then(|mut t| {
            t.rows = crate::table_row_edit::append_row(
                &t.rows,
                t.columns.len(),
                &vec![String::new(); t.columns.len()],
            )
            .map_err(str::to_owned)?;
            Ok(t)
        });
        self.replace_table_draft(result);
    }
    pub fn remove_table_row(&mut self, r: usize, expected: &[String]) {
        if self.formula_auto {
            self.table_notice=Some("Disable automatic recalculation and review fixed cell addresses before structural changes.".into());
            return;
        }
        let result = self.table_draft().and_then(|mut t| {
            t.rows = crate::table_row_edit::remove_row(&t.rows, t.columns.len(), r, expected)
                .map_err(str::to_owned)?;
            Ok(t)
        });
        self.replace_table_draft(result);
    }
    pub fn sort_table(&mut self, numeric: bool, descending: bool) {
        if self.formula_auto {
            self.table_notice=Some("Disable automatic recalculation and review fixed cell addresses before structural changes.".into());
            return;
        }
        use crate::table_sort::{Direction, SortMode};
        let result = self.table_draft().and_then(|mut t| {
            let indices = crate::table_sort::sorted_row_indices(
                &t.rows,
                self.table_column,
                if numeric {
                    SortMode::Numeric
                } else {
                    SortMode::Lexicographic
                },
                if descending {
                    Direction::Descending
                } else {
                    Direction::Ascending
                },
            )
            .map_err(str::to_owned)?;
            t.rows = indices.into_iter().map(|i| t.rows[i].clone()).collect();
            Ok(t)
        });
        self.replace_table_draft(result);
    }
    pub fn save_table(&mut self) {
        if self.calculator_input.is_some()
            || self.table_cell.is_some()
            || self.table_header.is_some()
            || self.range_preview.is_some()
            || self.formula_preview.is_some()
        {
            self.table_notice = Some(
                "Apply or discard the pending cell, header, range paste or formula edit first."
                    .into(),
            );
            return;
        }
        let Some((bot, expected)) = self.table_edit.clone() else {
            return;
        };
        if bot != self.active_bot_id() || !self.live_allowed() {
            return;
        }
        let mut data = match crate::table_store::parse(&self.table_data.text) {
            Ok(d) => d,
            Err(e) => {
                self.table_notice = Some(e);
                return;
            }
        };
        if self.formula_input.text != self.formula_applied.as_deref().unwrap_or("[]") {
            self.table_notice=Some("Formula input changed. Preview and apply, or explicitly remove definitions before saving.".into());
            return;
        }
        if let Some(raw) = &self.formula_applied {
            match crate::table_formula::recalculate(&data, raw) {
                Ok((next, 0)) => data = next,
                Ok((next, n)) if self.formula_auto => {
                    data = next;
                    self.calc_notice = Some(format!("Recalculated {n} results for explicit save."));
                }
                _ => {
                    self.table_notice =
                        Some("Formula outputs stale or invalid; recalculate before save.".into());
                    return;
                }
            }
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        let result = self.store.as_mut().unwrap().save_table(
            bot,
            chat,
            expected.as_ref(),
            self.table_title.text.trim(),
            &data,
            self.formula_applied.as_deref(),
        );
        if result.is_ok() {
            self.table_edit = None;
            self.table_data.replace_text("");
            self.table_title.replace_text("");
            self.open_section(Section::Spaces);
            self.table_notice = Some("Table saved locally.".into());
        } else {
            self.table_notice =
                Some("Table changed, is invalid or exceeds the workspace limit.".into());
        }
    }
    pub fn open_artifact(&mut self, title: &str) {
        self.table_edit = None;
        if self.space_select {
            if self.selected_spaces.iter().any(|s| s == title) {
                self.selected_spaces.retain(|s| s != title);
            } else {
                self.selected_spaces.push(title.into());
            }
        } else {
            self.artifact_title = title.into();
            self.open_section(Section::Artifact);
        }
    }
    pub fn toggle_space_select(&mut self) {
        self.file_export = Default::default();
        self.space_select = !self.space_select;
        self.selected_spaces.clear();
    }
    pub fn begin_goal(&mut self, category: &str) {
        self.personal_grant_review = None;
        self.personal_history = None;
        self.personal_restore_review = None;
        self.personal_error = None;
        self.goal_category = category.into();
        self.workspace_input.replace_text("");
        self.dialog = Dialog::GoalCategory;
    }
    pub fn finish_goal(&mut self) {
        let goal = self.workspace_input.text.trim().to_owned();
        if goal.is_empty() {
            return;
        }
        if let Some(store) = &mut self.store {
            if store
                .create_personal(
                    crate::context_access::Kind::Goal,
                    &self.goal_category,
                    &goal,
                )
                .is_err()
            {
                self.personal_error = Some(
                    "Could not save goal. Try again with nonempty text up to 4096 bytes.".into(),
                );
                return;
            }
            self.refresh_personal();
        } else if self.is_demo() {
            self.save_workspace_item(Section::Goals, format!("{} · {}", self.goal_category, goal));
        } else {
            self.personal_error = Some("A saved workspace is required.".into());
            return;
        }
        self.workspace_input.replace_text("");
        self.close_dialog();
    }

    pub fn open_library(&mut self) {
        self.file_export = Default::default();
        self.library_rename = None;
        self.job_edit = None;
        self.job_field_edit = None;
        self.job_notice = None;
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.job_recovery = None;
        self.job_evidence = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        self.job_removal = None;
        self.dialog = Dialog::None;
        self.library_query.replace_text("");
        self.show_unsaved_jobs = false;
        self.matching_jobs_only = false;
        self.job_location_filter.replace_text("");
        self.library_selected = None;
        self.library_remove_confirm = None;
        self.library_media = false;
        self.open_section(Section::Library);
        self.refresh_library();
    }
    pub fn refresh_library(&mut self) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        self.candidate_history = Default::default();
        self.job_match_inspection = None;
        self.job_evidence = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        self.refresh_external_job_reviews();
        self.ats_reviews.clear();
        self.ats_preview = None;
        self.library_entries.clear();
        self.source_records.clear();
        self.job_visibility.clear();
        self.job_data = crate::job_store::Snapshot::default();
        self.record_offset = 0;
        self.library_error = None;
        let bot = self.active_bot_id();
        if let Some(store) = &self.store {
            match store.source_records(bot) {
                Ok(records) => self.source_records = records,
                Err(_) => self.library_error = Some("Unable to read saved source records.".into()),
            }
            match store.job_visibility(bot) {
                Ok(v) => self.job_visibility = v,
                Err(_) => {
                    self.source_records.clear();
                    self.library_error = Some("Unable to read saved-job visibility.".into());
                }
            }
            match crate::local_ats::history(store.connection(), bot) {
                Ok(v) => self.local_ats_history = v,
                Err(_) => {
                    self.local_ats_history.clear();
                    self.library_error = Some(
                        "Fixture transfer history unreadable; recovery and deletion blocked."
                            .into(),
                    );
                }
            }
            if let Ok(v) = store.ats_reviews(bot) {
                self.ats_reviews = v;
            }
            match store.job_snapshot(bot) {
                Ok(data) => self.job_data = data,
                Err(_) => {
                    self.library_error =
                        Some("Unable to read candidate or application records.".into())
                }
            }
            match store.library(bot) {
                Ok(entries) => self.library_entries = entries,
                Err(_) => self.library_error = Some("Unable to read the local library.".into()),
            }
        }
    }
    pub(crate) fn job_write_ready(&mut self, bot: i64) -> bool {
        if self.section != Some(Section::Library)
            || self.library_media
            || self.active_bot_id() != bot
            || !self.live_allowed()
        {
            return false;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            self.job_notice = Some("Save the workspace before changing job records.".into());
            return false;
        }
        true
    }
    pub fn preview_ats_fixture(&mut self, draft: &crate::job_store::Draft, detection: i64) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        let bot = self.active_bot_id();
        if !self.job_write_ready(bot) || draft.bot != bot {
            return;
        }
        let Some(answers) = self
            .job_data
            .candidate
            .as_ref()
            .and_then(crate::ats_backend::preview_answers)
        else {
            self.job_notice=Some("Fixture requires an exact saved name and the literal experience option three. No inferred eligibility.".into());
            return;
        };
        match self
            .store
            .as_mut()
            .unwrap()
            .prepare_ats_manifest(bot, draft, detection, answers)
        {
            Ok(m) => {
                self.ats_preview = Some(m);
                self.job_notice = Some(
                    "Review this synthetic manifest. No browser entry, upload or submission."
                        .into(),
                );
            }
            Err(_) => {
                self.ats_preview = None;
                self.job_notice = Some(
                    "Fixture evidence, original resume or pinned inputs unavailable or changed."
                        .into(),
                );
            }
        }
    }
    pub fn save_ats_fixture_review(&mut self) {
        let Some(m) = self.ats_preview.clone() else {
            return;
        };
        if !self.job_write_ready(m.owner) {
            return;
        }
        self.job_notice = Some(
            match self
                .store
                .as_mut()
                .unwrap()
                .propose_ats_manifest(m.owner, &m)
            {
                Ok(id) => format!("Fixture manifest #{id} saved for separate approval."),
                Err(_) => "Manifest changed, duplicated or invalid.".into(),
            },
        );
        self.refresh_library();
    }
    pub fn advance_ats_fixture(&mut self, r: &crate::ats_backend::ReviewRecord) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        let bot = self.active_bot_id();
        if r.manifest.owner != bot || !self.job_write_ready(bot) || !self.ats_reviews.contains(r) {
            return;
        }
        let store = self.store.as_mut().unwrap();
        let result = match r.status.as_str() {
            "proposed" => store
                .approve_ats_manifest(bot, r.id, &r.manifest)
                .map(|_| "Fixture manifest approved for local validation only.".to_owned()),
            "approved" => store.validate_ats_fixture(bot, r.id, &r.manifest).map(|v| {
                format!(
                    "Local validation receipt {}. No external submission.",
                    v.action
                )
            }),
            _ => return,
        };
        self.job_notice = Some(
            result.unwrap_or_else(|_| "Fixture review stale, paused or already consumed.".into()),
        );
        self.refresh_library();
    }
    pub fn edit_candidate(&mut self) {
        if !self.live_allowed() || self.section != Some(Section::Library) || self.library_media {
            return;
        }
        self.job_edit = Some(CandidateEdit {
            base: self.job_data.candidate.as_ref().map(|c| c.id),
            source: None,
            fields: std::array::from_fn(|i| {
                let mut field = TextEdit::default();
                if let Some(candidate) = &self.job_data.candidate {
                    field.replace_text(candidate.facts[i].clone());
                }
                field
            }),
        });
        self.job_notice = None;
    }
    pub fn review_resume_extraction(&mut self, run: &crate::runs::Run) {
        if self.job_edit.is_some() {
            self.run_error = Some("Save or cancel the existing profile edit first.".into());
            return;
        }
        if !self.live_allowed() || run.bot != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let result = self
            .store
            .as_ref()
            .unwrap()
            .resume_suggestions(run.bot, run);
        match result {
            Ok(fields)=>{
                self.open_library();
                self.edit_candidate();
                if let Some(edit)=&mut self.job_edit {
                    edit.source=Some(run.clone());
                    for (i,value) in fields.iter().enumerate(){
                        if !value.is_empty(){edit.fields[i].replace_text(value);}
                    }
                }
                self.job_notice=Some("Review all AI-suggested excerpts and existing facts, edit any field, then explicitly save. Blank suggestions did not overwrite existing facts.".into());
            }
            Err(_)=>self.run_error=Some("Extraction is malformed, unsupported by the selected resume, stale or unavailable. No profile changed.".into())
        }
    }
    pub fn candidate_field(&mut self, i: usize) -> &mut TextEdit {
        if let Some(edit) = &mut self.job_edit {
            &mut edit.fields[i]
        } else {
            &mut self.detached_edit
        }
    }
    pub fn save_candidate(&mut self, bot: i64) {
        if !self.job_write_ready(bot) {
            return;
        }
        let Some(edit) = &self.job_edit else {
            return;
        };
        let facts = std::array::from_fn(|i| edit.fields[i].text.clone());
        let store = self.store.as_mut().unwrap();
        let result = if let Some(run) = &edit.source {
            store.save_reviewed_resume_profile(bot, run, edit.base, facts)
        } else {
            store.save_candidate(edit.base, facts)
        };
        if result.is_ok() {
            self.job_edit = None;
            self.refresh_library();
            self.job_notice = Some(
                "Candidate revision saved locally after your review. No further provider request was made.".into(),
            );
        } else {
            self.job_notice = Some("Could not save candidate: name required, each field up to 2048 bytes, or profile changed. Your edits remain; cancel and reopen to review the latest revision.".into());
        }
    }
    pub fn select_job_resume(&mut self, bot: i64, id: i64) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        if !self.job_write_ready(bot) {
            return;
        }
        let result = self.store.as_mut().unwrap().select_job_resume(bot, id);
        self.refresh_library();
        self.job_notice = Some(if result.is_ok() {
            "Text resume reference saved for this agent. No upload or provider access.".into()
        } else {
            "Could not select this resume. Choose an available, nonempty local text file.".into()
        });
    }
    pub fn inspect_job_match(&mut self, r: &crate::records::Record, candidate: i64) {
        self.job_match_inspection = None;
        if !self.live_allowed()
            || self.section != Some(Section::Library)
            || self.library_media
            || self.current().archived
            || r.bot != self.active_bot_id()
        {
            return;
        }
        let store = self.store.as_ref().unwrap();
        match crate::job_match::inspect(store.connection(),r.bot,self.current().id,r,candidate){
            Ok(e)=>self.job_match_inspection=Some(e),
            Err(_)=>self.job_notice=Some("Match inspection unavailable: current saved observation, source evidence, candidate or visibility changed.".into()),
        }
    }
    pub fn inspect_job_visibility_history(&mut self, bot: i64, chat: i64, id: i64) {
        self.job_visibility_history = None;
        if self.current().archived || self.current().id != chat || !self.job_write_ready(bot) {
            return;
        }
        match crate::job_saved::history(self.store.as_ref().unwrap().connection(), bot, chat, id) {
            Ok(h) => self.job_visibility_history = Some((bot, chat, h)),
            Err(_) => self.job_notice = Some("Saved-list visibility history unavailable.".into()),
        }
    }
    pub fn review_job_visibility(
        &mut self,
        bot: i64,
        record: &crate::records::Record,
        expected: crate::job_saved::Visibility,
        hidden: bool,
    ) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        if self.current().archived || !self.job_write_ready(bot) {
            return;
        }
        match crate::job_saved::preview(
            self.store.as_ref().unwrap().connection(),
            bot,
            self.current().id,
            record,
            expected,
            hidden,
        ) {
            Ok(r) => {
                let token = r.nonce().to_owned();
                self.job_visibility_review =
                    Some((r, token, Instant::now() + Duration::from_secs(300)));
            }
            Err(_) => {
                self.job_notice =
                    Some("Saved job observation or visibility changed; review again.".into())
            }
        }
    }
    pub fn confirm_job_visibility(&mut self, token: &str) {
        if !self
            .job_visibility_review
            .as_ref()
            .is_some_and(|(_, t, _)| t == token)
        {
            return;
        }
        let Some((r, _, until)) = self.job_visibility_review.take() else {
            return;
        };
        if self.current().archived
            || self.current().id != r.chat
            || Instant::now() >= until
            || !self.job_write_ready(r.record.bot)
        {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::job_saved::confirm_nonce(tx, r.record.bot, r.chat, &r, token)
        });
        self.refresh_library();
        if result.is_ok() {
            self.job_shortlist
                .selected
                .retain(|v| v.record.id != r.record.id);
            self.job_shortlist.review = None;
        }
        self.job_notice = Some(
            if result.is_err() {
                "Saved job changed; review again."
            } else if r.hidden {
                "Job unsaved. Source history and pinned drafts retained."
            } else {
                "Job restored to saved listings. No source re-fetch."
            }
            .into(),
        );
    }
    pub fn prepare_job(
        &mut self,
        bot: i64,
        record: &crate::records::Record,
        candidate: i64,
        resume: i64,
    ) {
        if !self.job_write_ready(bot) {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .prepare_job(bot, record, candidate, resume);
        self.refresh_library();
        self.job_notice = Some(if result.is_ok() {
            "Application draft saved. Nothing was submitted, and no browser was opened.".into()
        } else {
            "Could not create draft: record, candidate or resume changed, a draft already exists, or the limit was reached.".into()
        });
    }
    pub fn open_job_fields(&mut self, bot: i64, id: i64) {
        if self.section != Some(Section::Library)
            || self.library_media
            || self.active_bot_id() != bot
            || !self
                .job_data
                .drafts
                .iter()
                .any(|d| d.bot == bot && d.id == id && d.status == crate::jobs::Status::Queued)
        {
            return;
        }
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.job_field_edit = Some(JobFieldEdit {
            draft_id: id,
            key: TextEdit::default(),
            required: true,
            answer_key: None,
            answer: TextEdit::default(),
        });
        self.job_notice = None;
    }
    pub fn job_field_input(&mut self, answer: bool) -> &mut TextEdit {
        if let Some(edit) = &mut self.job_field_edit {
            if answer {
                &mut edit.answer
            } else {
                &mut edit.key
            }
        } else {
            &mut self.detached_edit
        }
    }
    pub fn edit_job_answer(&mut self, bot: i64, id: i64, key: &str) {
        if self.active_bot_id() != bot
            || self.section != Some(Section::Library)
            || self.library_media
        {
            return;
        }
        let Some(edit) = self.job_field_edit.as_mut().filter(|e| e.draft_id == id) else {
            return;
        };
        let Some(field) = self
            .job_data
            .drafts
            .iter()
            .find(|d| d.bot == bot && d.id == id)
            .and_then(|d| d.field_review.fields.iter().find(|f| f.key == key))
        else {
            return;
        };
        edit.answer_key = Some(key.into());
        edit.answer
            .replace_text(field.answer.as_deref().unwrap_or(""));
    }
    pub fn add_job_field(&mut self, bot: i64, draft: &crate::job_store::Draft) {
        let Some(edit) = self
            .job_field_edit
            .as_ref()
            .filter(|e| e.draft_id == draft.id)
        else {
            return;
        };
        let action = crate::job_store::FieldAction::Add {
            key: edit.key.text.clone(),
            required: edit.required,
        };
        self.change_job_fields(bot, draft, action);
    }
    pub fn save_job_answer(&mut self, bot: i64, draft: &crate::job_store::Draft) {
        let Some(edit) = self
            .job_field_edit
            .as_ref()
            .filter(|e| e.draft_id == draft.id)
        else {
            return;
        };
        let Some(key) = edit.answer_key.clone() else {
            return;
        };
        let action = crate::job_store::FieldAction::Answer {
            key,
            answer: edit.answer.text.clone(),
        };
        self.change_job_fields(bot, draft, action);
    }
    pub fn change_job_fields(
        &mut self,
        bot: i64,
        draft: &crate::job_store::Draft,
        action: crate::job_store::FieldAction,
    ) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        use crate::job_store::FieldAction;
        if !self
            .job_field_edit
            .as_ref()
            .is_some_and(|e| e.draft_id == draft.id)
            || !self.job_write_ready(bot)
        {
            return;
        }
        let add = matches!(&action, FieldAction::Add { .. });
        let answer = matches!(
            &action,
            FieldAction::Answer { .. } | FieldAction::Remove { .. }
        );
        let review = matches!(&action, FieldAction::Review);
        let result = self
            .store
            .as_mut()
            .unwrap()
            .change_job_fields(bot, draft, action);
        self.refresh_library();
        if result.is_ok() {
            if let Some(edit) = &mut self.job_field_edit {
                if add {
                    edit.key.replace_text("");
                }
                if answer {
                    edit.answer_key = None;
                    edit.answer.replace_text("");
                }
            }
            self.job_notice = Some(if review {
                "Local answer review recorded. This is not permission to submit or share data."
                    .into()
            } else {
                "Local application fields saved. Confirm answers and review again after changes."
                    .into()
            });
        } else {
            self.job_notice=Some("Could not save: field invalid, draft changed, inputs outdated, or review incomplete. Check current details; no external action occurred.".into());
        }
    }
    pub fn review_job_removal(&mut self, bot: i64, kind: crate::job_store::RemovalKind) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.job_removal = None;
        if !self.job_write_ready(bot) || self.current().archived {
            return;
        }
        match crate::job_store::removal(self.store.as_ref().unwrap().connection(),bot,kind){
            Ok(r)=>self.job_removal=Some((self.current().id,r,std::time::Instant::now()+std::time::Duration::from_secs(300))),
            Err(_)=>self.job_notice=Some("Deletion unavailable: referenced records, transfer history, active extraction, or no matching data. History is retained.".into()),
        }
    }
    pub fn confirm_job_removal(&mut self) {
        let Some((chat, review, expiry)) = self.job_removal.take() else {
            return;
        };
        if self.current().id != chat
            || self.current().archived
            || std::time::Instant::now() >= expiry
            || !self.job_write_ready(review.owner)
        {
            return;
        }
        let result =
            self.store.as_mut().unwrap().intelligence_write(|tx| {
                crate::job_store::remove_reviewed(tx, review.owner, &review)
            });
        self.job_edit = None;
        self.job_field_edit = None;
        self.job_recovery = None;
        self.job_evidence = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        self.refresh_library();
        self.job_notice=Some(if result.is_ok(){"Reviewed local records removed. Files, run history, backups and external copies are not erased."}else{"Deletion rejected: dependency or exact reviewed records changed."}.into());
    }
    pub fn review_job_recovery(&mut self, bot: i64, draft: &crate::job_store::Draft) {
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.job_recovery = None;
        self.job_evidence = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        self.job_removal = None;
        if !self.job_write_ready(bot) || self.current().archived {
            return;
        }
        match crate::job_store::recovery(self.store.as_ref().unwrap().connection(),bot,draft){
            Ok(r)=>self.job_recovery=Some((self.current().id,r,std::time::Instant::now()+std::time::Duration::from_secs(300))),
            Err(_)=>self.job_notice=Some("Recovery unavailable: current inputs, listing visibility or transfer history prevent safe local reset.".into()),
        }
    }
    pub fn confirm_job_recovery(&mut self) {
        let Some((chat, review, expires)) = self.job_recovery.take() else {
            return;
        };
        let bot = review.previous.bot;
        if self.current().id != chat
            || self.current().archived
            || std::time::Instant::now() >= expires
            || !self.job_write_ready(bot)
        {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| crate::job_store::recover(tx, bot, &review));
        self.job_field_edit = None;
        self.refresh_library();
        self.job_notice = Some(
            if result.is_ok() {
                "Local preparation reset. All answers require fresh review; no external attempt."
            } else {
                "Recovery rejected; inputs or transfer history changed."
            }
            .into(),
        );
    }
    pub fn inspect_job_cancel_history(&mut self, bot: i64, chat: i64) {
        self.job_cancel_history = None;
        if self.current().id != chat
            || self.current().archived
            || self.library_media
            || !self.job_write_ready(bot)
        {
            return;
        }
        match crate::job_store::cancellation::history(
            self.store.as_ref().unwrap().connection(),
            bot,
            chat,
        ) {
            Ok(h) => self.job_cancel_history = Some((bot, chat, h)),
            Err(_) => self.job_notice = Some("Local cancellation history unavailable.".into()),
        }
    }
    pub fn review_job_cancel(&mut self, bot: i64, chat: i64, draft: &crate::job_store::Draft) {
        self.job_cancel_confirm = None;
        if self.current().id != chat
            || self.current().archived
            || self.library_media
            || !self.job_write_ready(bot)
        {
            return;
        }
        match crate::job_store::cancellation::preview(
            self.store.as_ref().unwrap().connection(),
            bot,
            chat,
            draft,
        ) {
            Ok(r) => self.job_cancel_confirm = Some(r),
            Err(_) => {
                self.job_notice = Some("Exact local cancellation evidence unavailable.".into())
            }
        }
    }
    pub fn confirm_job_cancel(&mut self, nonce: &str) {
        if !self
            .job_cancel_confirm
            .as_ref()
            .is_some_and(|r| r.nonce() == nonce)
        {
            return;
        }
        let r = self.job_cancel_confirm.take().unwrap();
        let bot = self.active_bot_id();
        let chat = self.current().id;
        if r.expired()
            || self.current().archived
            || self.library_media
            || r.evidence().owner != bot
            || r.evidence().chat != chat
            || !self.job_write_ready(bot)
        {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::job_store::cancellation::confirm(tx, bot, chat, &r, nonce)
        });
        self.job_recovery = None;
        self.job_evidence = None;
        self.job_removal = None;
        self.job_field_edit = None;
        self.refresh_library();
        if result.is_ok() {
            self.inspect_job_cancel_history(bot, chat);
        }
        self.job_notice=Some(if result.is_ok(){"Local application preparation cancelled. No actual employer withdrawal or submission."}else{"Cancellation evidence changed or review expired; review again."}.into());
    }
    pub fn import_library(&mut self, bot: i64, path: &std::path::Path, media: bool) {
        if self.section != Some(Section::Library)
            || bot != self.active_bot_id()
            || !self.live_allowed()
        {
            return;
        }
        let item = match crate::library::read(path, media) {
            Ok(item) => item,
            Err(e) => {
                self.library_error = Some(e);
                return;
            }
        };
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            self.library_error = Some("Save the workspace before importing.".into());
            return;
        }
        match self.store.as_mut().unwrap().import_library(bot, item) {
            Ok(()) => self.refresh_library(),
            Err(_) => {
                self.library_error =
                    Some("Import failed. Check storage and the 48-item limit per agent.".into())
            }
        }
    }
    pub fn begin_library_rename(&mut self, bot: i64, id: i64, old: &str) {
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        if !self.live_allowed()
            || self.active_bot_id() != bot
            || self.section != Some(Section::Library)
            || !self
                .library_entries
                .iter()
                .any(|e| e.id == id && e.bot == bot && e.name == old)
        {
            return;
        }
        self.library_rename = Some((bot, id, old.into()));
        self.library_rename_text.replace_text(old);
    }
    pub fn save_library_rename(&mut self) {
        let Some((bot, id, old)) = self.library_rename.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.active_bot_id() != bot
            || self.section != Some(Section::Library)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        if self
            .store
            .as_mut()
            .unwrap()
            .rename_library(bot, id, &old, &self.library_rename_text.text)
            .is_ok()
        {
            self.library_rename = None;
            self.refresh_library();
        } else {
            self.library_error = Some(
                "Rename rejected: invalid name, stale item or resume version references this file."
                    .into(),
            );
        }
    }
    fn library_removal_allowed(&self, bot: i64, chat: i64, id: i64) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Library)
            && !self.current().archived
            && self.active_bot_id() == bot
            && self.current().id == chat
            && self.library_selected == Some(id)
            && self
                .library_entries
                .iter()
                .any(|e| e.bot == bot && e.id == id)
            && self.library_rename.is_none()
    }
    pub fn review_library_removal(&mut self, bot: i64, chat: i64, id: i64) {
        if !self.library_removal_allowed(bot, chat, id) {
            return;
        }
        self.library_remove_confirm = None;
        self.library_remove_confirm = self
            .store
            .as_ref()
            .and_then(|st| crate::library::preview_removal(st.connection(), bot, chat, id).ok());
        if self.library_remove_confirm.is_none() {
            self.library_error = Some("Exact removal preview unavailable; refresh Library.".into());
        }
    }
    pub fn confirm_library_removal(&mut self, id: i64, nonce: &str) {
        if !self
            .library_remove_confirm
            .as_ref()
            .is_some_and(|r| r.impact.id == id && r.nonce == nonce)
        {
            return;
        }
        let r = self.library_remove_confirm.take().unwrap();
        let bot = r.impact.bot;
        let chat = r.impact.chat;
        if !self.library_removal_allowed(bot, chat, id) || r.expired() {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| crate::library::confirm_removal(tx, bot, chat, &r, nonce));
        self.library_selected = None;
        self.refresh_library();
        self.refresh_runs();
        if result.is_err() {
            self.library_error=Some("Removal rejected: file, original, scope, queue, dependencies or receipt changed. Review again.".into());
        } else {
            self.inspect_library_removal_history();
        }
    }
    pub fn inspect_library_removal_history(&mut self) {
        self.library_removal_history = None;
        if !self.live_allowed() || self.section != Some(Section::Library) || self.current().archived
        {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        match self
            .store
            .as_ref()
            .map(|st| crate::library::removal_history(st.connection(), bot, chat))
        {
            Some(Ok(v)) => self.library_removal_history = Some((bot, chat, v)),
            _ => self.library_error = Some("Removal receipt history unavailable.".into()),
        }
    }
    pub fn review_library_read_policy(&mut self, id: i64) {
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        if !self.live_allowed()
            || self.section != Some(Section::Library)
            || self.library_media
            || self.current().archived
            || self.library_selected != Some(id)
        {
            return;
        }
        if let Ok(p) = crate::connector_policy::library_policy(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            id,
        ) {
            self.library_read_policy_review = Some((
                self.current().id,
                p,
                Instant::now() + Duration::from_secs(300),
            ));
        }
    }
    pub fn confirm_library_read_policy(&mut self, token: Instant) {
        if self
            .library_read_policy_review
            .as_ref()
            .map(|(_, _, until)| *until)
            != Some(token)
        {
            return;
        }
        let Some((chat, p, until)) = self.library_read_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Library)
            || self.library_media
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != p.bot
            || self.library_selected != Some(p.id)
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result =
            self.store.as_mut().unwrap().intelligence_write(|tx| {
                crate::connector_policy::toggle_library(tx, p.bot, chat, &p)
            });
        self.refresh_runs();
        self.library_error = Some(match result {
            Ok(n) => format!(
                "Registered text-read restriction changed; {n} queued decisions invalidated. Manual attachment and other workflows are separate."
            ),
            Err(_) => "Source or restriction changed; review again.".into(),
        });
    }
    pub fn prepare_library_read(&mut self, id: i64) {
        if self.section == Some(Section::Library)
            && self
                .library_entries
                .iter()
                .any(|e| e.id == id && e.bot == self.active_bot_id() && e.text.is_some())
        {
            self.prepare_tool(&format!("/read-library {id}"));
        }
    }
    pub fn attach_library(&mut self, id: i64) {
        let bot = self.active_bot_id();
        if self.section != Some(Section::Library) || self.current().archived {
            return;
        }
        // Exact current owner only. The model never chooses what to attach.
        let Some(entry) = self
            .library_entries
            .iter()
            .find(|e| e.id == id && e.bot == bot)
        else {
            return;
        };
        let Some(body) = &entry.text else {
            return;
        };
        let draft = format!(
            "{}\n\n[Text attachment: {}]\n{}",
            self.current().draft.text,
            entry.name,
            body
        );
        if draft.len() > 128 * 1024 {
            self.library_error =
                Some("Draft exceeds 128 KiB; remove text before attaching.".into());
            return;
        }
        self.conversations[self.active].draft.replace_text(draft);
        self.mark_dirty();
        self.show_chat();
    }
    pub fn refresh_connector_policy(&mut self) {
        self.launcher_policies = self
            .store
            .as_ref()
            .and_then(|s| {
                crate::connector_policy::launcher_policies(s.connection(), self.active_bot_id())
                    .ok()
            })
            .unwrap_or_default();
        self.website_policies = self
            .store
            .as_ref()
            .and_then(|s| {
                crate::connector_policy::website_policies(s.connection(), self.active_bot_id()).ok()
            })
            .unwrap_or_default();
        let owner = self.active_bot_id();
        self.recipient_policies = self
            .store
            .as_ref()
            .map(|store| {
                self.bots
                    .iter()
                    .filter(|b| b.id != owner)
                    .filter_map(|b| {
                        crate::connector_policy::recipient_policy(store.connection(), owner, b.id)
                            .ok()
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.tool_policies = self
            .store
            .as_ref()
            .and_then(|s| {
                crate::connector_policy::tool_policies(s.connection(), self.active_bot_id()).ok()
            })
            .unwrap_or_default();
        self.endpoint_policies = self
            .store
            .as_ref()
            .and_then(|s| {
                crate::connector_policy::endpoint_policies(s.connection(), self.active_bot_id())
                    .ok()
            })
            .unwrap_or_default();
        self.preflight_policy = self.store.as_ref().and_then(|s| {
            crate::security_preflight::policy(s.connection(), self.active_bot_id()).ok()
        });
        self.operation_policies = self
            .store
            .as_ref()
            .and_then(|s| s.operation_policies(self.active_bot_id()).ok())
            .unwrap_or_default();
        self.connector_policy = self
            .store
            .as_ref()
            .and_then(|s| s.local_mcp_policy(self.active_bot_id()).ok());
    }
    pub fn inspect_connector_history(&mut self, g: &crate::connector_backend::Grant) {
        self.connector_history_scope = None;
        if self.section == Some(Section::Connectors)
            && self.live_allowed()
            && !self.current().archived
            && g.owner == self.active_bot_id()
        {
            self.connector_history_scope = Some((self.current().id, g.clone()));
        }
    }
    pub fn review_connector_read_restriction(
        &mut self,
        expected: &crate::connector_backend::Inventory,
    ) {
        self.connector_history_scope = None;
        self.connector_read_policy_review = None;
        self.endpoint_policy_review = None;
        self.endpoint_policy_input.replace_text("");
        self.tool_policy_review = None;
        self.tool_policy_name.replace_text("");
        self.website_policy_input.replace_text("");
        self.website_policy_review = None;
        self.launcher_policy_review = None;
        self.recipient_policy_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || expected.grant.owner != self.active_bot_id()
            || !expected.grant.active
        {
            return;
        }
        if self.store.as_ref().is_some_and(|s| {
            crate::connector_backend::inventory(
                s.connection(),
                self.active_bot_id(),
                &expected.grant,
            )
            .as_ref()
                == Ok(expected)
        }) {
            self.connector_read_policy_review = Some((
                self.current().id,
                expected.clone(),
                Instant::now() + Duration::from_secs(300),
            ));
        }
    }
    pub fn confirm_connector_read_restriction(&mut self) {
        let Some((chat, expected, until)) = self.connector_read_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != expected.grant.owner
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::connector_backend::toggle_read_restriction(
                tx,
                expected.grant.owner,
                chat,
                &expected,
            )
        });
        self.connector_policy_notice = Some(match result {
            Ok((q, r)) => format!(
                "Local read restriction updated. {q} queued reads cancelled, {r} dispatched reads held unknown. No OAuth scope changed; no remote effect recalled."
            ),
            Err(_) => "Grant or read history changed; review again.".into(),
        });
        self.refresh_gmail();
    }
    pub fn review_launcher_policy(&mut self, p: &crate::connector_policy::LauncherPolicy) {
        self.launcher_policy_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || p.bot != self.active_bot_id()
        {
            return;
        }
        self.refresh_connector_policy();
        if self.launcher_policies.contains(p) {
            self.launcher_policy_review = Some((
                self.current().id,
                p.clone(),
                Instant::now() + Duration::from_secs(300),
            ));
        }
    }
    pub fn save_launcher_policy(&mut self) {
        let Some((chat, p, until)) = self.launcher_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != p.bot
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result =
            self.store.as_mut().unwrap().intelligence_write(|tx| {
                crate::connector_policy::toggle_launcher(tx, p.bot, chat, &p)
            });
        self.connector_policy_notice = Some(match result {
            Ok(n) => format!(
                "Registered launcher restriction changed; {n} queued decisions invalidated. No application launched."
            ),
            Err(_) => "Launcher policy changed or unavailable; review again.".into(),
        });
        self.refresh_connector_policy();
        self.refresh_runs();
    }
    pub fn review_website_policy(&mut self) {
        self.website_policy_review = None;
        self.launcher_policy_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
        {
            return;
        }
        match crate::connector_policy::website_policy(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.website_policy_input.text.trim(),
        ) {
            Ok(p) => {
                self.website_policy_input
                    .replace_text(&format!("https://{}/", p.host));
                self.website_policy_review = Some((
                    self.current().id,
                    p,
                    Instant::now() + Duration::from_secs(300),
                ));
            }
            Err(_) => self.connector_policy_notice = Some(
                "Use an explicit HTTPS host root without path, query, credentials or custom port."
                    .into(),
            ),
        }
    }
    pub fn save_website_policy(&mut self) {
        let Some((chat, p, until)) = self.website_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != p.bot
            || self.website_policy_input.text != format!("https://{}/", p.host)
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result =
            self.store.as_mut().unwrap().intelligence_write(|tx| {
                crate::connector_policy::toggle_website(tx, p.bot, chat, &p)
            });
        self.connector_policy_notice = Some(match result {
            Ok(n) => format!(
                "Exact website host restriction changed; {n} queued decisions invalidated. No network access granted."
            ),
            Err(_) => "Host policy changed or capacity reached; review again.".into(),
        });
        self.refresh_connector_policy();
        self.refresh_runs();
    }
    pub fn review_recipient_policy(&mut self, p: &crate::connector_policy::RecipientPolicy) {
        self.recipient_policy_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || p.bot != self.active_bot_id()
        {
            return;
        }
        self.refresh_connector_policy();
        if self.recipient_policies.contains(p) {
            self.recipient_policy_review = Some((
                self.current().id,
                p.clone(),
                Instant::now() + Duration::from_secs(300),
            ));
        }
    }
    pub fn save_recipient_policy(&mut self) {
        let Some((chat, p, until)) = self.recipient_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != p.bot
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::connector_policy::toggle_recipient(tx, p.bot, chat, &p)
        });
        self.connector_policy_notice = Some(match result {
            Ok(n) => format!(
                "Recipient restriction changed; {n} queued handoffs invalidated. Affected automatic batch progression stopped."
            ),
            Err(_) => "Recipient or policy changed; review again.".into(),
        });
        self.refresh_connector_policy();
        self.refresh_runs();
    }
    pub fn review_tool_policy(&mut self) {
        self.tool_policy_review = None;
        self.endpoint_policy_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
        {
            return;
        }
        match crate::connector_policy::tool_policy(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.endpoint_policy_input.text.trim(),
            self.tool_policy_name.text.trim(),
        ) {
            Ok(p) => {
                self.endpoint_policy_input.replace_text(&p.endpoint);
                self.tool_policy_name.replace_text(&p.name);
                self.tool_policy_review = Some((
                    self.current().id,
                    p,
                    Instant::now() + Duration::from_secs(300),
                ));
            }
            Err(_) => {
                self.connector_policy_notice =
                    Some("Use a supported loopback MCP endpoint and exact valid tool name.".into())
            }
        }
    }
    pub fn save_tool_policy(&mut self) {
        let Some((chat, p, until)) = self.tool_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != p.bot
            || self.endpoint_policy_input.text != p.endpoint
            || self.tool_policy_name.text != p.name
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| crate::connector_policy::toggle_tool(tx, p.bot, chat, &p));
        self.connector_policy_notice = Some(match result {
            Ok(n) => format!(
                "Exact tool restriction changed; {n} queued decisions invalidated. No access granted."
            ),
            Err(_) => "Tool policy changed or capacity reached; review again.".into(),
        });
        self.refresh_connector_policy();
        self.refresh_runs();
    }
    pub fn review_endpoint_policy(&mut self) {
        self.tool_policy_review = None;
        self.endpoint_policy_review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
        {
            return;
        }
        let bot = self.active_bot_id();
        match crate::connector_policy::endpoint_policy(
            self.store.as_ref().unwrap().connection(),
            bot,
            self.endpoint_policy_input.text.trim(),
        ) {
            Ok(p) => {
                self.endpoint_policy_input.replace_text(&p.endpoint);
                self.endpoint_policy_review = Some((
                    self.current().id,
                    p,
                    Instant::now() + Duration::from_secs(300),
                ));
            }
            Err(_) => {
                self.connector_policy_notice = Some(
                    "Invalid local MCP endpoint; use an explicit supported loopback URL.".into(),
                )
            }
        }
    }
    pub fn save_endpoint_policy(&mut self) {
        let Some((chat, expected, until)) = self.endpoint_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || self.current().id != chat
            || self.active_bot_id() != expected.bot
            || self.endpoint_policy_input.text != expected.endpoint
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::connector_policy::toggle_endpoint(tx, expected.bot, chat, &expected)
        });
        self.connector_policy_notice = Some(match result {
            Ok(n) => format!(
                "Local MCP destination restriction updated; {n} queued decisions invalidated. No remote access or approval granted."
            ),
            Err(_) => "Endpoint policy changed or capacity reached; review again.".into(),
        });
        self.refresh_connector_policy();
        self.refresh_runs();
    }
    pub fn review_operation_policy(&mut self, expected: crate::connector_policy::OperationPolicy) {
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().archived
            || expected.bot != self.active_bot_id()
        {
            return;
        }
        self.refresh_connector_policy();
        self.operation_policy_review = self.operation_policies.contains(&expected).then(|| {
            (
                self.current().id,
                expected,
                Instant::now() + Duration::from_secs(300),
            )
        });
    }
    pub fn save_operation_policy(&mut self) {
        let Some((chat, expected, expires)) = self.operation_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.current().id != chat
            || self.current().archived
            || expected.bot != self.active_bot_id()
            || Instant::now() >= expires
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.connector_policy_notice = Some(
            match self
                .store
                .as_mut()
                .unwrap()
                .toggle_operation_policy(expected.bot, chat, expected)
            {
                Ok(n) => format!(
                    "Reviewed operation restriction changed. {n} queued proposals/approvals cancelled or revoked. Restoring eligibility never restores approval."
                ),
                Err(_) => "Operation restriction changed or unavailable; review again.".into(),
            },
        );
        self.refresh_connector_policy();
        self.refresh_runs();
    }
    pub fn review_connector_policy(&mut self) {
        self.refresh_connector_policy();
        if self.live_allowed() {
            self.connector_policy_review = self.connector_policy;
        }
    }
    pub fn save_connector_policy(&mut self) {
        let Some(expected) = self.connector_policy_review else {
            return;
        };
        let bot = self.active_bot_id();
        if !self.live_allowed() || expected.bot != bot || self.section != Some(Section::Connectors)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.connector_policy_notice = Some(
            match self
                .store
                .as_mut()
                .unwrap()
                .toggle_local_mcp(bot, chat, expected)
            {
                Ok(n) => {
                    if expected.blocked {
                        "Local MCP proposal access restored. Fresh approval required.".into()
                    } else {
                        format!(
                            "Local MCP access blocked. {n} queued approvals cancelled or revoked. Already dispatched effects may continue."
                        )
                    }
                }
                Err(_) => "Access change rejected: review current policy again.".into(),
            },
        );
        self.connector_policy_review = None;
        self.operation_policy_review = None;
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.refresh_connector_policy();
        self.refresh_runs();
    }
    pub fn open_connectors(&mut self) {
        self.connector_history_scope = None;
        self.refresh_connector_policy();
        self.connector_policy_review = None;
        self.operation_policy_review = None;
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.connector_policy_notice = None;
        self.dialog = Dialog::None;
        self.connector_query.replace_text("");
        self.github_repo.replace_text("");
        self.connector_connected = false;
        self.open_section(Section::Connectors);
        self.refresh_custom_safety();
        self.refresh_independent_review();
        self.refresh_gmail();
    }

    pub fn refresh_deadline_inbox(&mut self) {
        self.refresh_calendar();
        let bot = self.active_bot_id();
        self.deadline_inbox.clear();
        self.deadline_monitor = None;
        self.desktop_alert_policy = None;
        self.desktop_alert_counts = (0, 0);
        if let Some(store) = &self.store {
            self.desktop_alert_policy =
                crate::desktop_deadline_alert::policy(store.connection(), bot)
                    .ok()
                    .flatten();
            self.desktop_alert_counts =
                crate::desktop_deadline_alert::counts(store.connection(), bot).unwrap_or((0, 0));
            self.deadline_monitor = crate::deadline_inbox::monitor(store.connection(), bot)
                .ok()
                .flatten();
            match store.deadline_inbox(bot) {
                Ok(v) => self.deadline_inbox = v,
                Err(_) => {
                    self.deadline_notice = Some("Unable to load local deadline inbox.".into())
                }
            }
        }
    }
    pub fn scan_deadlines(&mut self) {
        if !self.live_allowed() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        self.deadline_notice = Some(
            match self.store.as_mut().unwrap().scan_deadlines(
                bot,
                chat,
                crate::runs::unix_now() as i64,
            ) {
                Ok(n) => format!("{n} new local deadline records."),
                Err(_) => {
                    "Deadline scan failed or inbox limit reached (200 active / 4096 retained per agent, 65536 global).".into()
                }
            },
        );
        self.refresh_deadline_inbox();
    }
    pub fn toggle_deadline_monitor(&mut self) {
        if !self.live_allowed() {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let expected = self.deadline_monitor.filter(|m| m.bot == bot);
        let enabled = !expected.is_some_and(|m| m.enabled);
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::deadline_inbox::set_monitor(
                tx,
                bot,
                chat,
                expected,
                enabled,
                crate::runs::unix_now() as i64,
            )
        });
        self.deadline_notice=Some(if result.is_ok(){if enabled{"Persistent local deadline monitoring enabled. The installed proposal worker records due items. Desktop alerts are separately opt-in."}else{"Persistent monitoring disabled."}}else{"Monitor changed or unavailable; refresh Inbox."}.into());
        self.deadline_poll_at = None;
        self.refresh_deadline_inbox();
    }
    fn poll_deadlines(&mut self) -> bool {
        if !self.live_allowed()
            || self.dirty
            || self.storage_blocked
            || self.deadline_poll_at.is_some_and(|at| Instant::now() < at)
        {
            return false;
        }
        self.deadline_poll_at = Some(Instant::now() + Duration::from_secs(60));
        let before = (
            self.deadline_inbox.clone(),
            self.deadline_monitor,
            self.desktop_alert_policy,
            self.desktop_alert_counts,
        );
        self.refresh_deadline_inbox();
        let old_shares = self.project_sharing.rows.clone();
        if self.section == Some(Section::Goals) {
            self.project_sharing.rows = self
                .store
                .as_ref()
                .and_then(|s| {
                    crate::project_status_sharing::list(s.connection(), self.active_bot_id()).ok()
                })
                .unwrap_or_default();
        }
        before
            != (
                self.deadline_inbox.clone(),
                self.deadline_monitor,
                self.desktop_alert_policy,
                self.desktop_alert_counts,
            )
            || old_shares != self.project_sharing.rows
    }
    pub fn clear_deadline_review(&mut self) {
        self.deadline_review = None;
        self.deadline_history = None;
    }
    fn deadline_review_scope(&self, bot: i64, chat: i64) -> bool {
        self.live_allowed()
            && self.active_bot_id() == bot
            && self.current().id == chat
            && !self.current().archived
            && self.activity_tab == 3
            && (self.show_activity || self.mobile_pane == MobilePane::Activity)
    }
    pub fn change_deadline(&mut self, item: &crate::deadline_inbox::Item, dismiss: bool) {
        self.clear_deadline_review();
        let bot = self.active_bot_id();
        let chat = self.current().id;
        if !self.deadline_review_scope(bot, chat) {
            return;
        }
        match crate::deadline_inbox::preview(
            self.store.as_ref().unwrap().connection(),
            bot,
            chat,
            item,
            dismiss,
            crate::runs::unix_now(),
        ) {
            Ok(r) => self.deadline_review = Some((r, Instant::now() + Duration::from_secs(300))),
            Err(_) => self.deadline_notice = Some("Deadline record changed; refresh.".into()),
        }
    }
    pub fn confirm_deadline_change(&mut self, nonce: &str) {
        if !self
            .deadline_review
            .as_ref()
            .is_some_and(|(r, _)| r.nonce == nonce)
        {
            return;
        }
        let (r, until) = self.deadline_review.take().unwrap();
        let bot = r.evidence.bot;
        let chat = r.evidence.chat;
        if !self.deadline_review_scope(bot, chat) || Instant::now() >= until {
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
                crate::deadline_inbox::confirm(tx, bot, chat, &r, nonce, crate::runs::unix_now())
            })
            .is_ok();
        self.refresh_deadline_inbox();
        self.deadline_notice = Some(
            if ok {
                "Reviewed local inbox transition recorded; not evidence of display."
            } else {
                "Deadline review expired or changed."
            }
            .into(),
        );
        if ok {
            self.inspect_deadline_history();
        }
    }
    pub fn inspect_deadline_history(&mut self) {
        self.deadline_history = None;
        let bot = self.active_bot_id();
        let chat = self.current().id;
        if !self.deadline_review_scope(bot, chat) {
            return;
        }
        match crate::deadline_inbox::history(self.store.as_ref().unwrap().connection(), bot, chat) {
            Ok(rows) => self.deadline_history = Some((bot, chat, rows)),
            Err(_) => self.deadline_notice = Some("Deadline history unavailable.".into()),
        }
    }
    fn project_history_allowed(
        &self,
        bot: i64,
        chat: i64,
        p: &crate::project_record::ProjectRecord,
    ) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Goals)
            && self.active_bot_id() == bot
            && self.current().id == chat
            && !self.current().archived
            && p.key.owner_agent == bot
            && self.projects.iter().any(|v| v.record == *p)
            && self.project_edit.is_none()
            && self.project_item.is_none()
    }
    pub fn inspect_project_history(
        &mut self,
        bot: i64,
        chat: i64,
        p: &crate::project_record::ProjectRecord,
    ) {
        if !self.project_history_allowed(bot, chat, p) {
            return;
        }
        self.project_history = None;
        self.project_restore = None;
        match self
            .store
            .as_ref()
            .map(|st| crate::project_store::history(st.connection(), bot, p))
        {
            Some(Ok(rows)) => self.project_history = Some((bot, chat, p.clone(), rows)),
            _ => self.project_notice = Some("Project history unavailable.".into()),
        }
    }
    pub fn review_project_restore(
        &mut self,
        bot: i64,
        chat: i64,
        p: &crate::project_record::ProjectRecord,
        v: &crate::project_store::Version,
    ) {
        if !self.project_history_allowed(bot, chat, p)
            || !self
                .project_history
                .as_ref()
                .is_some_and(|(b, c, r, rows)| {
                    *b == bot && *c == chat && r == p && rows.contains(v)
                })
        {
            return;
        }
        self.project_restore = None;
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::project_store::review_restore(
                tx,
                bot,
                chat,
                p,
                v,
                crate::runs::unix_now() as i64,
            )
        });
        self.project_restore = result
            .ok()
            .map(|r| (bot, chat, r, Instant::now() + Duration::from_secs(300)));
        if self.project_restore.is_none() {
            self.project_notice = Some("Exact project restoration review rejected.".into());
        }
    }
    pub fn confirm_project_restore(&mut self, nonce: &str) {
        if !self
            .project_restore
            .as_ref()
            .is_some_and(|(_, _, r, _)| r.nonce == nonce)
        {
            return;
        }
        let (bot, chat, r, until) = self.project_restore.take().unwrap();
        if Instant::now() >= until || !self.project_history_allowed(bot, chat, &r.current.record) {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::project_store::confirm_restore(
                tx,
                bot,
                chat,
                &r,
                nonce,
                crate::runs::unix_now() as i64,
            )
        });
        self.refresh_projects();
        if let Ok(p) = result {
            self.inspect_project_history(bot, chat, &p);
            self.project_notice=Some("Project restored as a new revision; milestones, commitments and prior grants unchanged.".into());
        } else {
            self.project_notice = Some("Exact project evidence changed or review expired.".into());
        }
    }
    pub fn close_project_history(&mut self) {
        self.project_history = None;
        self.project_restore = None;
    }
    pub fn refresh_projects(&mut self) {
        self.project_history = None;
        self.project_restore = None;
        self.refresh_project_shares();
        self.refresh_deadline_inbox();
        let bot = self.active_bot_id();
        self.projects.clear();
        self.project_links.clear();
        self.project_events.clear();
        if let Some(s) = &self.store {
            match (s.projects(bot), s.project_events(bot), s.project_links(bot)) {
                (Ok(p), Ok(e), Ok(links)) => {
                    self.project_links = links;
                    self.projects = p;
                    self.project_events = e;
                }
                _ => {
                    self.project_notice = Some("Could not load project records or history.".into())
                }
            }
        }
    }
    pub fn review_project_link(&mut self, p: &crate::project_record::ProjectRecord) {
        self.project_history = None;
        self.project_restore = None;
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.key.owner_agent != self.active_bot_id()
            || !self.projects.iter().any(|v| v.record == *p)
        {
            return;
        }
        self.project_link_review = Some(p.clone());
        self.project_link_id.replace_text("");
    }
    pub fn save_project_link(&mut self) {
        let Some(p) = self.project_link_review.clone() else {
            return;
        };
        let Ok(id) = self.project_link_id.text.trim().parse::<i64>() else {
            self.project_notice = Some("Enter an existing project ID.".into());
            return;
        };
        let Some(q) = self
            .projects
            .iter()
            .find(|v| v.record.key.id == id)
            .map(|v| v.record.clone())
        else {
            self.project_notice = Some("Prerequisite project unavailable.".into());
            return;
        };
        self.change_project_link(&p, &q, true);
    }
    pub fn change_project_link(
        &mut self,
        p: &crate::project_record::ProjectRecord,
        q: &crate::project_record::ProjectRecord,
        add: bool,
    ) {
        let bot = self.active_bot_id();
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.key.owner_agent != bot
            || q.key.owner_agent != bot
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.project_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .change_project_link(bot, chat, &self.project_links, p, q, add)
                .is_ok()
            {
                self.project_link_review = None;
                "Project dependency saved. No automatic dispatch."
            } else {
                "Dependency rejected: stale snapshot, cycle, scope or capacity."
            }
            .into(),
        );
        self.refresh_projects();
    }
    pub fn begin_project(&mut self, p: Option<&crate::project_record::ProjectRecord>) {
        self.project_history = None;
        self.project_restore = None;
        self.project_sharing.clear_reviews();
        self.commitment_followup.clear();
        let bot = self.active_bot_id();
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.is_some_and(|p| {
                p.key.owner_agent != bot || !self.projects.iter().any(|v| v.record == *p)
            })
        {
            return;
        }
        self.project_edit = Some((bot, p.cloned()));
        self.project_title
            .replace_text(p.map_or("", |p| p.title.as_str()));
        self.project_objective
            .replace_text(p.map_or("", |p| p.objective.as_str()));
        self.project_hours.replace_text("");
        self.project_state = p.map_or(crate::project_record::ProjectState::Active, |p| p.state);
        self.project_item = None;
        self.project_notice = None;
    }
    pub fn save_project(&mut self) {
        use crate::project_record::ProjectEdit;
        let Some((bot, old)) = self.project_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || bot != self.active_bot_id()
            || self.section != Some(Section::Goals)
            || self.current().archived
        {
            return;
        }
        let now = crate::runs::unix_now() as i64;
        // Blank keeps existing due date; the explicit word clear removes it.
        let raw = self.project_hours.text.trim();
        let due = if raw == "clear" {
            None
        } else if raw.is_empty() {
            old.as_ref().and_then(|p| p.due)
        } else {
            let Ok(due) = crate::goal_tracking::due_after(now, raw) else {
                self.project_notice =
                    Some("Use 1–8760 hours, clear, or blank to preserve deadline.".into());
                return;
            };
            due
        };
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        let edit = ProjectEdit {
            title: self.project_title.text.trim(),
            objective: self.project_objective.text.trim(),
            state: self.project_state,
            due,
        };
        self.project_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .save_project(bot, chat, old.as_ref(), edit, now)
                .is_ok()
            {
                self.project_edit = None;
                "Project saved locally. No task dispatched."
            } else {
                "Project save rejected: invalid input, stale revision or capacity."
            }
            .into(),
        );
        self.refresh_projects();
    }
    pub fn begin_project_item(
        &mut self,
        p: &crate::project_record::ProjectRecord,
        kind: crate::goal_tracking::ItemKind,
    ) {
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.key.owner_agent != self.active_bot_id()
            || p.state != crate::project_record::ProjectState::Active
            || !self.projects.iter().any(|v| v.record == *p)
        {
            return;
        }
        self.project_edit = None;
        self.project_item = Some((p.clone(), kind));
        self.project_item_title.replace_text("");
        self.project_item_hours.replace_text("");
    }
    pub fn save_project_item(&mut self) {
        let Some((p, kind)) = self.project_item.clone() else {
            return;
        };
        let bot = self.active_bot_id();
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.key.owner_agent != bot
            || self.current().archived
        {
            return;
        }
        let now = crate::runs::unix_now() as i64;
        let Ok(due) = crate::goal_tracking::due_after(now, &self.project_item_hours.text) else {
            self.project_notice = Some("Invalid item deadline.".into());
            return;
        };
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.project_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .add_project_item(
                    bot,
                    chat,
                    &p,
                    kind,
                    self.project_item_title.text.trim(),
                    due,
                    now,
                )
                .is_ok()
            {
                self.project_item = None;
                "Project responsibility recorded."
            } else {
                "Cannot add item: changed project, invalid entry or capacity."
            }
            .into(),
        );
        self.refresh_projects();
    }
    pub fn change_project_milestone(&mut self, m: &crate::milestone_record::MilestoneRecord) {
        use crate::milestone_record::MilestoneAction;
        let bot = self.active_bot_id();
        if !self.live_allowed() || self.section != Some(Section::Goals) || m.key.owner_agent != bot
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.project_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .change_project_milestone(
                    bot,
                    m,
                    if m.completed_at.is_some() {
                        MilestoneAction::Reopen
                    } else {
                        MilestoneAction::Complete
                    },
                    crate::runs::unix_now() as i64,
                )
                .is_ok()
            {
                "Milestone updated."
            } else {
                "Milestone changed or unavailable."
            }
            .into(),
        );
        self.refresh_projects();
    }
    pub fn change_project_commitment(
        &mut self,
        project: i64,
        m: &crate::commitment_record::CommitmentRecord,
        action: crate::commitment_record::CommitmentAction,
    ) {
        let bot = self.active_bot_id();
        if !self.live_allowed() || self.section != Some(Section::Goals) || m.key.agent != bot {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.project_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .change_project_commitment(bot, project, m, action, crate::runs::unix_now() as i64)
                .is_ok()
            {
                "Responsibility updated."
            } else {
                "Responsibility changed or unavailable."
            }
            .into(),
        );
        self.refresh_projects();
    }
    fn personal_history_allowed(&self, bot: i64, chat: i64) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Goals)
            && self.active_bot_id() == bot
            && self.current().id == chat
            && !self.current().archived
            && self.personal_edit.is_none()
    }
    pub fn inspect_personal_history(
        &mut self,
        bot: i64,
        chat: i64,
        record: &crate::personal::Record,
    ) {
        if !self.personal_history_allowed(bot, chat) || !self.personal.contains(record) {
            return;
        }
        self.personal_history = None;
        self.personal_restore_review = None;
        match self
            .store
            .as_ref()
            .map(|st| crate::personal::history(st.connection(), bot, chat, record))
        {
            Some(Ok(rows)) => self.personal_history = Some((bot, chat, record.clone(), rows)),
            _ => {
                self.personal_error =
                    Some("Personal history unavailable; refresh exact record.".into())
            }
        }
    }
    pub fn review_personal_restore(
        &mut self,
        bot: i64,
        chat: i64,
        current: &crate::personal::Record,
        selected: &crate::personal::HistoryVersion,
    ) {
        if !self.personal_history_allowed(bot, chat)
            || current.archived
            || !self
                .personal_history
                .as_ref()
                .is_some_and(|(b, c, r, rows)| {
                    *b == bot && *c == chat && r == current && rows.contains(selected)
                })
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let res = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::personal::preview_restore(tx, bot, chat, current, selected)
        });
        self.personal_restore_review = res
            .ok()
            .map(|r| (r, Instant::now() + std::time::Duration::from_secs(300)));
        if self.personal_restore_review.is_none() {
            self.personal_error = Some("Personal restore preview rejected.".into());
        }
    }
    pub fn confirm_personal_restore(&mut self, nonce: &str) {
        if !self
            .personal_restore_review
            .as_ref()
            .is_some_and(|(r, _)| r.nonce == nonce)
        {
            return;
        }
        let Some((r, until)) = self.personal_restore_review.take() else {
            return;
        };
        if !self.personal_history_allowed(r.owner, r.chat) || Instant::now() >= until {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::personal::confirm_restore(tx, r.owner, r.chat, &r, nonce)
        });
        self.refresh_personal();
        self.refresh_runs();
        self.personal_error = Some(
            if result.is_ok() {
                "Restored as a new private revision; previous grants invalidated."
            } else {
                "Restore rejected; inspect current record again."
            }
            .into(),
        );
    }
    pub fn close_personal_history(&mut self) {
        if let Some((r, _)) = self.personal_restore_review.take() {
            if self.personal_history_allowed(r.owner, r.chat) && self.backend_snapshot_ready() {
                let _ = self.store.as_mut().unwrap().intelligence_write(|tx| {
                    crate::personal::cancel_restore(tx, r.owner, r.chat, &r)
                });
            }
        }
        self.personal_history = None;
    }
    pub fn refresh_personal(&mut self) {
        self.clear_tracking_history();
        self.personal_history = None;
        self.personal_restore_review = None;
        self.refresh_milestone_triggers();
        self.refresh_projects();
        self.scoped_suggestions = self
            .store
            .as_ref()
            .and_then(|store| {
                crate::scoped_proactive::suggestions(
                    store.connection(),
                    self.active_bot_id(),
                    self.current().id,
                )
                .ok()
            })
            .unwrap_or_default();
        if let Some(store) = &self.store {
            self.tracking.clear();
            if let Ok(v) = store.goal_tracking() {
                self.tracking = v;
            }
            match (store.personal(), store.plans()) {
                (Ok(records), Ok(plans)) => {
                    self.personal = records;
                    self.plans = plans;
                    self.personal_error = None;
                }
                _ => self.personal_error = Some("Could not refresh personal context.".into()),
            }
        }
        self.refresh_fitness_goal();
    }
    pub fn clear_tracking_history(&mut self) {
        self.tracking_history = None;
        self.tracking_revision = None;
        self.tracking_revision_body.replace_text("");
        self.tracking_revision_due.replace_text("");
    }
    pub fn inspect_tracking_history(&mut self, item: &crate::goal_tracking::Item) {
        self.clear_tracking_history();
        let chat = self.current().id;
        if !self.personal_history_allowed(0, chat) {
            return;
        }
        match crate::goal_tracking::history(
            self.store.as_ref().unwrap().connection(),
            0,
            chat,
            item,
        ) {
            Ok(rows) => {
                self.tracking_history = Some((chat, item.clone(), rows));
                self.tracking_revision_body.replace_text(&item.body);
                self.tracking_revision_due
                    .replace_text(&item.due.map(|v| v.to_string()).unwrap_or_default());
            }
            Err(_) => self.personal_error = Some("Private tracking history unavailable.".into()),
        }
    }
    pub fn review_tracking_revision(&mut self, selected: Option<i64>) {
        self.tracking_revision = None;
        let Some((chat, item, rows)) = self.tracking_history.clone() else {
            return;
        };
        if !self.personal_history_allowed(0, chat) {
            return;
        }
        let (body, due) = if let Some(rev) = selected {
            let Some(v) = rows.iter().find(|v| v.item.revision == rev) else {
                return;
            };
            (v.item.body.clone(), v.item.due)
        } else {
            let raw = self.tracking_revision_due.text.trim();
            let due = if raw.is_empty() {
                None
            } else {
                match raw.parse::<i64>() {
                    Ok(v) if v >= 0 => Some(v),
                    _ => {
                        self.personal_error =
                            Some("Enter exact UTC epoch seconds or blank.".into());
                        return;
                    }
                }
            };
            (self.tracking_revision_body.text.trim().to_owned(), due)
        };
        match crate::goal_tracking::preview(
            self.store.as_ref().unwrap().connection(),
            0,
            chat,
            &item,
            &body,
            due,
            selected,
            crate::runs::unix_now(),
        ) {
            Ok(r) => {
                self.tracking_revision =
                    Some((r, Instant::now() + std::time::Duration::from_secs(300)))
            }
            Err(_) => {
                self.personal_error = Some(
                    "Revision changed, unavailable, same content, or different completion state."
                        .into(),
                )
            }
        }
    }
    pub fn confirm_tracking_revision(&mut self, nonce: &str) {
        if !self
            .tracking_revision
            .as_ref()
            .is_some_and(|(r, _)| r.nonce == nonce)
        {
            return;
        }
        let (r, until) = self.tracking_revision.take().unwrap();
        if !self.personal_history_allowed(0, r.chat) || Instant::now() >= until {
            return;
        }
        if r.selected.is_none()
            && (self.tracking_revision_body.text.trim() != r.body
                || self.tracking_revision_due.text.trim()
                    != r.due.map(|v| v.to_string()).unwrap_or_default())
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
                crate::goal_tracking::confirm(tx, 0, r.chat, &r, nonce, crate::runs::unix_now())
            })
            .is_ok();
        self.refresh_personal();
        self.refresh_runs();
        self.personal_error = Some(
            if ok {
                "Saved new private revision; no completion trigger fired."
            } else {
                "Tracking review changed or expired."
            }
            .into(),
        );
    }
    pub fn begin_tracking(
        &mut self,
        g: &crate::personal::Record,
        kind: crate::goal_tracking::ItemKind,
    ) {
        if !self.live_allowed() || g.done || !self.personal.contains(g) {
            return;
        }
        self.tracking_edit = Some((g.clone(), kind));
        self.tracking_body.replace_text("");
        self.tracking_hours.replace_text("");
    }
    pub fn save_tracking(&mut self) {
        let Some((g, kind)) = self.tracking_edit.clone() else {
            return;
        };
        if !self.live_allowed() || self.section != Some(Section::Goals) {
            return;
        }
        let Ok(due) = crate::goal_tracking::due_after(
            crate::runs::unix_now() as i64,
            &self.tracking_hours.text,
        ) else {
            self.personal_error = Some("Enter a deadline in 1–8760 hours or leave blank.".into());
            return;
        };
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        if self
            .store
            .as_mut()
            .unwrap()
            .create_tracking(&g, kind, self.tracking_body.text.trim(), due)
            .is_ok()
        {
            self.tracking_edit = None;
            self.refresh_personal();
        } else {
            self.personal_error =
                Some("Invalid tracking item, changed goal or capacity reached.".into());
        }
    }
    pub fn change_tracking(&mut self, item: &crate::goal_tracking::Item, remove: bool) {
        if !self.live_allowed() || self.section != Some(Section::Goals) {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        if self
            .store
            .as_mut()
            .unwrap()
            .change_tracking(item, remove)
            .is_ok()
        {
            self.refresh_personal();
            self.refresh_runs();
        } else {
            self.personal_error = Some("Tracking item changed; reopen Goals.".into());
        }
    }
    pub fn begin_preference(&mut self) {
        self.clear_tracking_history();
        self.personal_grant_review = None;
        self.personal_history = None;
        self.personal_restore_review = None;
        self.personal_error = None;
        self.personal_edit = None;
        self.personal_input.replace_text("");
        self.dialog = Dialog::PersonalEdit;
    }
    pub fn edit_personal(&mut self, record: &crate::personal::Record) {
        self.clear_tracking_history();
        self.personal_grant_review = None;
        self.personal_history = None;
        self.personal_restore_review = None;
        self.personal_error = None;
        self.personal_edit = Some(record.clone());
        self.personal_input.replace_text(&record.body);
        self.dialog = Dialog::PersonalEdit;
    }
    pub fn save_personal(&mut self) {
        let body = self.personal_input.text.trim().to_owned();
        let result = self.store.as_mut().ok_or(()).and_then(|s| {
            if let Some(record) = &self.personal_edit {
                s.change_personal(record, crate::personal::Change::Edit(&body))
            } else {
                s.create_personal(
                    crate::context_access::Kind::Preference,
                    "Personal preference",
                    &body,
                )
            }
            .map_err(|_| ())
        });
        if result.is_ok() {
            self.refresh_runs();
            self.personal_edit = None;
            self.close_dialog();
        } else {
            self.personal_error =
                Some("Could not save; check text, storage or stale revision.".into());
        }
    }
    pub fn change_personal(
        &mut self,
        record: &crate::personal::Record,
        change: crate::personal::Change<'_>,
    ) {
        if let crate::personal::Change::Share(recipient, allow) = change {
            self.review_personal_grant(record, recipient, allow);
            return;
        }
        self.personal_grant_review = None;
        self.personal_history = None;
        self.personal_restore_review = None;
        self.checkpoint();
        let result = if self.dirty || self.storage_blocked {
            Err(())
        } else {
            self.store
                .as_mut()
                .ok_or(())
                .and_then(|s| s.change_personal(record, change).map_err(|_| ()))
        };
        self.refresh_runs();
        if result.is_err() {
            self.personal_error =
                Some("Change rejected; refresh and review the current record.".into());
        }
    }
    pub fn refresh_registry(&mut self) {
        self.controlled_benchmarks.clear();
        self.team_batches.clear();
        self.team_assists.clear();
        self.procedures.clear();
        self.memory_skill_sources.clear();
        self.skill_evaluations.clear();
        self.skill_selections.clear();
        self.skill_evidence.clear();
        self.promoted_skills.clear();
        self.shared_results.clear();
        let bot = self.active_bot_id();
        if let Some(s) = &self.store {
            if let Ok(v) = s.controlled_benchmarks(bot) {
                self.controlled_benchmarks = v;
            }
            if let Ok(v) = s.team_assists(bot) {
                self.team_assists = v;
            }
            if let Ok(v) = s.team_batches(bot) {
                self.team_batches = v;
            }
            if let Ok(v) = s.skill_selections(bot) {
                self.skill_selections = v;
            }
            if let Ok(v) = s.skill_evidence(bot) {
                self.skill_evidence = v;
            }
            if let Ok(v) = s.promoted_skills(bot) {
                self.promoted_skills = v;
            }
            if let Ok(v) = s.skill_evaluations(bot) {
                self.skill_evaluations = v;
            }
            if let Ok(v) = s.procedures(bot) {
                for p in &v {
                    match crate::memory_skill::source(s.connection(), p) {
                        Ok(Some(source)) => {
                            self.memory_skill_sources.insert(p.id, source);
                        }
                        Ok(None) => {}
                        Err(_) => {
                            self.memory_skill_sources.insert(
                                p.id,
                                crate::memory_skill::Source {
                                    memory: p.source,
                                    revision: 0,
                                    owner: p.bot,
                                    current: false,
                                },
                            );
                        }
                    }
                }
                self.procedures = v;
            }
            if let Ok(v) = s.shared_results(bot) {
                self.shared_results = v;
            }
        }
    }
    pub fn request_team_assist(&mut self, input: crate::team_ai::Input) {
        if !self.live_allowed() || self.current().archived {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        match self
            .store
            .as_mut()
            .unwrap()
            .request_team_assist(bot, chat, &input)
        {
            Ok(_) => {
                self.show_chat();
                self.show_activity = true;
                self.activity_tab = 1;
                self.mobile_pane = MobilePane::Activity;
                self.run_error = None;
            }
            Err(_) => {
                self.run_error=Some("Cannot prepare reviewed AI assistance: input exceeds bounds, no eligible source, or workspace changed.".into());
                self.personal_error = self.run_error.clone();
            }
        }
        self.refresh_runs();
    }
    pub fn request_specialist_ai(&mut self) {
        self.request_team_assist(crate::team_ai::Input::Select {
            task: self.specialist_task.text.trim().to_owned(),
        });
    }
    pub fn request_team_plan(&mut self) {
        self.request_team_assist(crate::team_ai::Input::Plan {
            task: self.specialist_task.text.trim().to_owned(),
        });
    }
    pub fn review_team_plan(&mut self, r: &crate::runs::Run) {
        if !self.live_allowed() || r.bot != self.active_bot_id() || r.chat != self.current().id {
            return;
        }
        if self.team_plan_edit.is_some() {
            self.run_error = Some("Apply or discard the existing team plan draft first.".into());
            return;
        }
        match self.store.as_ref().unwrap().team_plan_draft(r.bot, r) {
            Ok(v) => {
                self.team_plan_edit = Some(r.clone());
                self.team_plan_text.replace_text(&v);
                self.run_error = None;
            }
            Err(_) => {
                self.run_error = Some(
                    "Team proposal invalid, already accepted, or specialist list changed.".into(),
                )
            }
        }
    }
    pub fn discard_team_plan(&mut self) {
        self.team_plan_edit = None;
        self.team_plan_text.replace_text("");
    }
    pub fn save_team_plan(&mut self) {
        let Some(r) = self.team_plan_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
            || self.current().archived
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        match self
            .store
            .as_mut()
            .unwrap()
            .accept_team_plan(r.bot, &r, &self.team_plan_text.text)
        {
            Ok(id) => {
                self.discard_team_plan();
                self.run_error = Some(format!(
                    "Team #{id} saved in Goals. Manual queue mode; no tasks dispatched."
                ));
            }
            Err(_) => {
                self.run_error = Some(
                    "Cannot save: invalid graph, changed recipients, capacity or used proposal."
                        .into(),
                )
            }
        }
        self.refresh_registry();
    }
    pub fn review_specialist_ai(&mut self, r: &crate::runs::Run) {
        if !self.live_allowed() || r.bot != self.active_bot_id() || r.chat != self.current().id {
            return;
        }
        match self.store.as_ref().unwrap().team_selection(r.bot, r) {
            Ok(Some((bot, chat, task))) => {
                self.specialist_task.replace_text(&task);
                self.prepare_specialist_handoff(bot, chat);
            }
            Ok(None) => {
                self.run_error = Some("No specialist recommended. Choose manually in Goals.".into())
            }
            Err(_) => {
                self.run_error =
                    Some("Recommendation invalid or available specialists changed.".into())
            }
        }
    }
    pub fn review_extracted_skill(&mut self, r: &crate::runs::Run) {
        if !self.live_allowed() || r.bot != self.active_bot_id() || r.chat != self.current().id {
            return;
        }
        match self.store.as_ref().unwrap().team_skill_draft(r.bot, r) {
            Ok((name, body)) => {
                self.skill_edit = Some(r.clone());
                self.skill_name.replace_text(&name);
                self.skill_text.replace_text(&body);
                self.run_error = None;
            }
            Err(_) => {
                self.run_error =
                    Some("Skill suggestion invalid or source changed. No skill saved.".into())
            }
        }
    }
    pub fn create_team_batch(&mut self) {
        if !self.live_allowed() || self.current().archived {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        self.personal_error = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .create_team_batch(bot, chat, &self.team_spec.text)
                .is_ok()
            {
                self.team_spec.replace_text("");
                "Team batch saved. Queue ready tasks for review."
            } else {
                "Invalid batch, cycle, recipient or capacity."
            }
            .into(),
        );
        self.refresh_registry();
    }
    pub fn set_team_auto(&mut self, b: &crate::team_batches::Batch, enabled: bool) {
        if !self.live_allowed() || b.bot != self.active_bot_id() || b.chat != self.current().id {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.personal_error=Some(if self.store.as_mut().unwrap().set_team_auto(b.bot,b,enabled).is_ok(){
            if enabled{"Automatic proposal progression enabled. Every handoff and recipient still needs separate approval."}else{"Automatic progression paused. Existing proposals are unchanged."}
        }else{"Batch changed; reopen and try again."}.into());
        self.refresh_registry();
    }
    pub fn set_team_worker(&mut self, b: &crate::team_batches::Batch, enabled: bool) {
        if !self.live_allowed() || b.bot != self.active_bot_id() || b.chat != self.current().id {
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
                crate::team_batches::set_worker(
                    tx,
                    b.bot,
                    b,
                    enabled,
                    crate::runs::unix_now() as i64,
                )
            })
            .is_ok();
        self.personal_error=Some(if ok{if enabled{"Supervised proposal progression enabled for 24 hours. Separate approvals remain required."}else{"Supervised progression disabled."}}else{"Batch or pause changed; review again."}.into());
        self.refresh_registry();
    }
    pub fn retry_team_failed(
        &mut self,
        b: &crate::team_batches::Batch,
        a: &crate::team_batches::FailedAttempt,
    ) {
        if !self.live_allowed() || b.bot != self.active_bot_id() || b.chat != self.current().id {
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
            .intelligence_write(|tx| crate::team_batches::retry_failed(tx, b.bot, b, a))
            .is_ok();
        self.personal_error = Some(
            if ok {
                "New handoff proposal created; both approvals required. Auto progression paused."
            } else {
                "Retry unavailable or changed; no replay."
            }
            .into(),
        );
        self.refresh_runs();
        self.refresh_registry();
    }
    pub fn queue_team_batch(&mut self, b: &crate::team_batches::Batch) {
        if !self.live_allowed() || b.bot != self.active_bot_id() || b.chat != self.current().id {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        match self.store.as_mut().unwrap().propose_ready_tasks(b.bot, b) {
            Ok(n) => {
                self.personal_error =
                    Some(format!("{n} source handoffs await individual approval."));
                self.show_chat();
                self.show_activity = true;
                self.activity_tab = 1;
                self.mobile_pane = MobilePane::Activity;
            }
            Err(_) => self.personal_error = Some("Batch changed or no tasks ready.".into()),
        }
        self.refresh_runs();
    }
    pub fn aggregate_shared_results(&mut self) {
        if !self.live_allowed() || self.table_edit.is_some() {
            return;
        }
        let bot = self.active_bot_id();
        let Ok(shares) = self.store.as_ref().unwrap().shared_results(bot) else {
            return;
        };
        let rows = shares
            .iter()
            .take(20)
            .map(|r| {
                let mut body = r.body.as_str();
                if body.len() > 1000 {
                    let mut end = 1000;
                    while !body.is_char_boundary(end) {
                        end -= 1;
                    }
                    body = &body[..end];
                }
                vec![
                    r.parent.to_string(),
                    r.child.to_string(),
                    body.to_owned(),
                    if body.len() < r.body.len() {
                        "Excerpt"
                    } else {
                        "Full result"
                    }
                    .into(),
                ]
            })
            .collect();
        match crate::artifact_table::ArtifactTable::new(
            vec![
                "Handoff".into(),
                "Recipient run".into(),
                "Shared result".into(),
                "Coverage".into(),
            ],
            rows,
        ) {
            Ok(table) => {
                self.begin_table(None);
                self.table_title.replace_text("Shared specialist results");
                self.table_data
                    .replace_text(&crate::table_store::encode(&table));
                self.table_notice=Some("Latest 20 explicitly shared results; longer values shown as bounded excerpts. Review and save locally.".into());
            }
            Err(e) => self.personal_error = Some(e),
        }
    }
    pub fn begin_skill_promotion(&mut self, p: &crate::team_registry::Procedure) {
        if !self.live_allowed()
            || p.bot != self.active_bot_id()
            || !self.procedures.contains(p)
            || p.kind != "skill"
        {
            return;
        }
        if let Some(e) = self.skill_evidence.get(&p.id) {
            self.promotion_edit = Some((
                p.clone(),
                self.skill_selections.get(&p.name).cloned(),
                e.clone(),
            ));
            self.promotion_policy.replace_text(
                r#"{"minimum_complete_pairs":3,"minimum_mean_improvement":5,"maximum_losses":1}"#,
            );
        }
    }
    pub fn save_skill_promotion(&mut self) {
        let Some((p, expected, e)) = self.promotion_edit.clone() else {
            return;
        };
        let Ok(policy) =
            serde_json::from_str::<crate::skill_selection::Policy>(&self.promotion_policy.text)
        else {
            return;
        };
        if !self.live_allowed() || p.bot != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        if self
            .store
            .as_mut()
            .unwrap()
            .change_skill_selection(
                p.bot,
                &p,
                expected.as_ref(),
                crate::skill_selection::Action::Promote,
                Some((&e, &policy)),
            )
            .is_ok()
        {
            self.promotion_edit = None;
            self.personal_error = Some(
                "Preferred skill revision selected. Reuse still requires explicit action.".into(),
            );
        } else {
            self.personal_error = Some(
                "Promotion rejected: evidence, selection or policy changed or does not qualify."
                    .into(),
            );
        }
        self.refresh_registry();
    }
    pub fn change_preferred_skill(
        &mut self,
        p: &crate::team_registry::Procedure,
        expected: Option<&crate::skill_selection::Selection>,
        action: crate::skill_selection::Action,
    ) {
        if !self.live_allowed() || p.bot != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.personal_error = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .change_skill_selection(p.bot, p, expected, action, None)
                .is_ok()
            {
                "Preferred revision updated; history retained."
            } else {
                "Selection changed or revision was not previously promoted."
            }
            .into(),
        );
        self.refresh_registry();
    }
    pub fn begin_controlled_benchmark(&mut self, p: &crate::team_registry::Procedure) {
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.bot != self.active_bot_id()
            || p.kind != "skill"
            || !self.procedures.contains(p)
        {
            return;
        }
        self.benchmark_edit = Some(p.clone());
        self.benchmark_cases.replace_text("[]");
        self.benchmark_rubric.replace_text("");
        self.benchmark_notice = None;
    }
    pub fn save_controlled_benchmark(&mut self) {
        let Some(p) = self.benchmark_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.bot != self.active_bot_id()
            || self.current().archived
            || self.benchmark_cases.text.len() > 16384
        {
            return;
        }
        let Ok(cases) =
            serde_json::from_str::<Vec<crate::skill_benchmark::Case>>(&self.benchmark_cases.text)
        else {
            self.benchmark_notice = Some("Invalid case array.".into());
            return;
        };
        if cases.is_empty() || cases.len() > 6 {
            self.benchmark_notice = Some("Use 1–6 cases per native review.".into());
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let chat = self.current().id;
        self.benchmark_notice = Some(
            match self.store.as_mut().unwrap().create_reviewed_benchmark(
                p.bot,
                chat,
                &p,
                cases,
                self.benchmark_rubric.text.clone(),
            ) {
                Ok(id) => {
                    self.benchmark_edit = None;
                    format!(
                        "Benchmark #{id} saved. Each baseline/skill run requires separate approval."
                    )
                }
                Err(_) => {
                    "Benchmark rejected: invalid case, context mismatch, changed skill or limit."
                        .into()
                }
            },
        );
        self.refresh_runs();
    }
    pub fn review_benchmark_score(
        &mut self,
        b: &crate::benchmark_store::Record,
        r: &crate::runs::Run,
    ) {
        if !self.live_allowed()
            || b.bot != self.active_bot_id()
            || r.bot != b.bot
            || r.status != crate::runs::Status::Completed
            || !self.controlled_benchmarks.contains(b)
            || !self.runs.contains(r)
            || b.rubric.is_none()
            || b.scored.contains(&r.id)
            || !b.pairs.iter().any(|(_, a, z)| *a == r.id || *z == r.id)
        {
            return;
        }
        self.benchmark_score_edit = Some((b.clone(), r.clone()));
        self.benchmark_score.replace_text("");
        self.benchmark_evidence.replace_text("");
    }
    pub fn save_benchmark_score(&mut self) {
        let Some((b, r)) = self.benchmark_score_edit.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || b.bot != self.active_bot_id()
            || !self.controlled_benchmarks.contains(&b)
            || !self.runs.contains(&r)
        {
            return;
        }
        let Ok(score) = self.benchmark_score.text.trim().parse::<u16>() else {
            self.benchmark_notice = Some("Enter integer score 0–10000.".into());
            return;
        };
        let Some(result) = r.result.as_ref() else {
            return;
        };
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let review = crate::skill_benchmark::Review {
            run_id: r.id,
            output_hash: crate::benchmark_store::sha(result.as_bytes()),
            rubric_hash: b.rubric_hash,
            reviewer: "owner-reviewer".into(),
            evidence: self.benchmark_evidence.text.trim().into(),
            score,
        };
        self.benchmark_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .score_benchmark(b.bot, b.id, review)
                .is_ok()
            {
                self.benchmark_score_edit = None;
                "Explicit owner score recorded. No automatic promotion."
            } else {
                "Score rejected: stale or invalid evidence."
            }
            .into(),
        );
        self.refresh_registry();
    }
    pub fn review_benchmark_activation(&mut self, b: &crate::benchmark_store::Record) {
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || b.bot != self.active_bot_id()
            || !self.controlled_benchmarks.contains(b)
        {
            return;
        }
        self.benchmark_activation = None;
        match self.store.as_ref().unwrap().preview_benchmark_activation(b.bot,b.id){
            Ok(p)=>self.benchmark_activation=Some(p),
            Err(_)=>self.benchmark_notice=Some("Activation unavailable: requires complete independently scored pairs, unchanged skill revision, at least three pairs and no losses.".into())
        }
    }
    pub fn confirm_benchmark_activation(&mut self) {
        let Some(p) = self.benchmark_activation.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.procedure.bot != self.active_bot_id()
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.benchmark_notice=Some(if self.store.as_mut().unwrap().activate_benchmark(p.procedure.bot,&p).is_ok(){
            self.benchmark_activation=None;"Reviewed skill revision activated. Existing skill controls provide deactivation and rollback."
        }else{"Activation rejected: evidence, selected revision or review changed."}.into());
        self.refresh_registry();
    }
    pub fn summarize_controlled_benchmark(&mut self, b: &crate::benchmark_store::Record) {
        if !self.live_allowed()
            || b.bot != self.active_bot_id()
            || !self.controlled_benchmarks.contains(b)
        {
            return;
        }
        self.benchmark_notice = Some(
            match self.store.as_mut().unwrap().benchmark_summary(b.bot, b.id) {
                Ok(v) => format!(
                    "Benchmark #{}: {} scored pairs · {} wins · {} ties · {} losses · {} missing · {} unreviewed. No automatic activation.",
                    b.id, v.paired, v.wins, v.ties, v.losses, v.missing_pairs, v.unreviewed_pairs
                ),
                Err(_) => "Benchmark evidence unavailable or inconsistent.".into(),
            },
        );
    }
    pub fn begin_skill_evaluation(&mut self, p: &crate::team_registry::Procedure) {
        if !self.live_allowed()
            || p.bot != self.active_bot_id()
            || p.kind != "skill"
            || !self.procedures.contains(p)
        {
            return;
        }
        self.evaluation_edit = Some(p.clone());
        self.evaluation_cases.replace_text("");
    }
    pub fn save_skill_evaluation(&mut self) {
        let Some(p) = self.evaluation_edit.clone() else {
            return;
        };
        if !self.live_allowed() || p.bot != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        match self.store.as_mut().unwrap().save_skill_evaluation(
            p.bot,
            &p,
            &self.evaluation_cases.text,
        ) {
            Ok(()) => {
                self.evaluation_edit = None;
                self.evaluation_cases.replace_text("");
                self.personal_error =
                    Some("Owner-scored evaluation saved. No automatic promotion.".into());
            }
            Err(_) => {
                self.personal_error =
                    Some("Invalid evaluation, stale skill or evaluation limit reached.".into())
            }
        }
        self.refresh_registry();
    }
    pub fn save_workflow_template(&mut self, p: &crate::plans::Plan) {
        if !self.live_allowed() || p.bot != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.personal_error = Some(
            if self.store.as_mut().unwrap().save_workflow(p.bot, p).is_ok() {
                "Workflow template saved; no execution authorized."
            } else {
                "Only completed local drafting/reasoning plans can be saved."
            }
            .into(),
        );
        self.refresh_registry();
    }
    pub fn is_memory_skill_run(&self, id: i64) -> bool {
        self.store
            .as_ref()
            .is_some_and(|s| crate::memory_skill::linked(s.connection(), id).unwrap_or(true))
    }
    pub fn begin_skill(&mut self, r: &crate::runs::Run) {
        if self.is_memory_skill_run(r.id) {
            self.personal_error=Some("Derived output retains its original source; recursive extraction is not supported.".into());
            return;
        }
        if !self.live_allowed() || r.bot != self.active_bot_id() || r.chat != self.current().id {
            return;
        }
        self.skill_edit = Some(r.clone());
        self.skill_name.replace_text("");
        self.skill_text.replace_text("");
    }
    pub fn save_skill(&mut self) {
        let Some(r) = self.skill_edit.clone() else {
            return;
        };
        if !self.live_allowed() || r.bot != self.active_bot_id() || r.chat != self.current().id {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        if self
            .store
            .as_mut()
            .unwrap()
            .save_skill(
                r.bot,
                &r,
                self.skill_name.text.trim(),
                &self.skill_text.text,
            )
            .is_ok()
        {
            self.skill_edit = None;
            self.run_error = None;
        } else {
            self.run_error = Some(
                "Skill rejected; use a name and 1–12 short reviewed instruction lines.".into(),
            );
        }
        self.refresh_registry();
    }
    pub fn reuse_procedure(&mut self, p: &crate::team_registry::Procedure) {
        if !self.live_allowed() || p.bot != self.active_bot_id() || !self.procedures.contains(p) {
            return;
        }
        match self
            .store
            .as_ref()
            .map(|s| crate::memory_skill::source(s.connection(), p))
        {
            Some(Ok(Some(src))) => {
                if src.current
                    && self.section == Some(Section::Goals)
                    && self
                        .skill_selections
                        .get(&p.name)
                        .is_some_and(|s| s.active && s.procedure == p.id)
                {
                    self.memory_skill_reuse = Some(p.clone());
                    self.memory_skill_task.replace_text("");
                } else {
                    self.personal_error=Some("Memory-derived skill needs current source and controlled preferred selection.".into());
                }
                return;
            }
            Some(Ok(None)) => {}
            _ => return,
        }
        if !self.current().draft.text.trim().is_empty() {
            self.personal_error = Some("Existing draft kept.".into());
            return;
        }
        // Copy inert text, never send or execute automatically.
        self.show_chat();
        self.conversations[self.active].draft.replace_text(&format!(
            "Reviewed {} reference (not authorization):\n{}",
            p.kind, p.body
        ));
        self.mark_dirty();
    }
    pub fn propose_memory_skill_reuse(&mut self) {
        let Some(p) = self.memory_skill_reuse.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Goals)
            || p.bot != self.active_bot_id()
            || self.current().archived
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let chat = self.current().id;
        let task = self.memory_skill_task.text.clone();
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::memory_skill::propose_reuse(tx, p.bot, chat, &p, &task)
        });
        self.personal_error = Some(
            if result.is_ok() {
                self.memory_skill_reuse = None;
                self.memory_skill_task.replace_text("");
                "Skill task proposed; review and approve separately in Activity."
            } else {
                "Skill source, selection or task changed; no proposal."
            }
            .into(),
        );
        self.refresh_runs();
    }
    pub fn clear_share_withdrawal(&mut self) {
        self.share_withdrawal = None;
        self.share_withdrawable.clear();
        self.share_withdrawal_receipt = None;
    }
    fn withdrawal_allowed(&self, bot: i64, chat: i64) -> bool {
        self.live_allowed()
            && (self.section.is_none() || self.section == Some(Section::Search))
            && (self.show_activity || self.mobile_pane == MobilePane::Activity)
            && self.activity_tab == 1
            && self.active_bot_id() == bot
            && self.current().id == chat
            && !self.current().archived
    }
    pub fn inspect_share_withdrawal(&mut self, bot: i64, chat: i64, parent: i64) {
        self.clear_share_withdrawal();
        if !self.withdrawal_allowed(bot, chat) {
            return;
        }
        let st = self.store.as_ref().unwrap();
        match crate::team_registry::share_withdrawal_receipt(st.connection(), bot, chat, parent) {
            Ok(Some(r)) => self.share_withdrawal_receipt = Some(r),
            Ok(None) => match crate::team_registry::withdrawable_shares(st.connection(), bot, chat)
            {
                Ok(rows) => {
                    self.share_withdrawable =
                        rows.into_iter().filter(|r| r.parent == parent).collect()
                }
                Err(_) => self.run_error = Some("Exact share unavailable.".into()),
            },
            Err(_) => self.run_error = Some("Withdrawal receipt unavailable.".into()),
        }
    }
    pub fn review_share_withdrawal(
        &mut self,
        bot: i64,
        chat: i64,
        shared: &crate::team_registry::Shared,
    ) {
        if !self.withdrawal_allowed(bot, chat) || !self.share_withdrawable.contains(shared) {
            return;
        }
        self.share_withdrawal = None;
        self.share_edit = None;
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::team_registry::preview_share_withdrawal(
                tx,
                bot,
                chat,
                shared,
                crate::runs::unix_now() as i64,
            )
        });
        self.share_withdrawal = result
            .ok()
            .map(|r| (shared.clone(), r, Instant::now() + Duration::from_secs(300)));
        if self.share_withdrawal.is_none() {
            self.run_error = Some("Exact share changed; review unavailable.".into());
        }
    }
    pub fn confirm_share_withdrawal(&mut self, nonce: &str) {
        if !self
            .share_withdrawal
            .as_ref()
            .is_some_and(|(_, r, _)| r.nonce == nonce)
        {
            return;
        }
        let (_, r, until) = self.share_withdrawal.take().unwrap();
        if Instant::now() >= until || !self.withdrawal_allowed(r.source_bot, r.source_chat) {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::team_registry::confirm_share_withdrawal(
                tx,
                r.source_bot,
                r.source_chat,
                &r,
                nonce,
                crate::runs::unix_now() as i64,
            )
        });
        self.clear_share_withdrawal();
        self.refresh_registry();
        match result {
            Ok(receipt) => {
                self.share_withdrawal_receipt = Some(receipt);
                self.run_error =
                    Some("Local excerpt withdrawn. Prior effects are not recalled.".into());
            }
            Err(_) => {
                self.run_error =
                    Some("Withdrawal rejected: exact evidence changed or expired.".into())
            }
        }
    }
    pub fn begin_handoff_share(&mut self, r: &crate::runs::Run) {
        self.clear_share_withdrawal();
        if !self.live_allowed()
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
            || r.status != crate::runs::Status::Completed
            || !self.coordinator_handoffs.iter().any(|h| h.child == r.id)
        {
            return;
        }
        self.share_edit = Some(r.clone());
        self.share_text.replace_text(
            r.result
                .as_deref()
                .filter(|v| v.len() <= 2000)
                .unwrap_or(""),
        );
    }
    pub fn save_handoff_share(&mut self) {
        let Some(r) = self.share_edit.clone() else {
            return;
        };
        if !self.live_allowed() || r.bot != self.active_bot_id() || r.chat != self.current().id {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .share_handoff(r.bot, &r, &self.share_text.text);
        if result.is_ok() {
            self.share_edit = None;
            self.share_text.replace_text("");
            self.run_error = None;
        } else {
            self.run_error=Some("Share rejected: use an exact nonempty excerpt up to 2000 bytes, not previously shared.".into());
        }
        self.refresh_registry();
    }
    pub fn prepare_specialist_handoff(&mut self, bot: i64, chat: i64) {
        if !self.live_allowed()
            || bot == self.active_bot_id()
            || !self
                .conversations
                .iter()
                .any(|c| c.id == chat && c.bot_id == bot && !c.archived)
        {
            return;
        }
        let task = self.specialist_task.text.trim();
        if task.is_empty() || task.len() > 3000 || task.chars().any(char::is_control) {
            self.personal_error =
                Some("Enter an explicit single-line task of 1–3000 bytes.".into());
            return;
        }
        let command = format!("/delegate {bot}/{chat} {task}");
        if !self.current().draft.text.trim().is_empty() {
            self.personal_error = Some("Existing chat draft kept; send or clear it first.".into());
            return;
        }
        self.prepare_tool(&command);
        self.specialist_task.replace_text("");
    }
    pub fn prepare_plan_tracker(&mut self, plan: &crate::plans::Plan) {
        if !self.live_allowed()
            || plan.bot != self.active_bot_id()
            || !self.plans.contains(plan)
            || self.table_edit.is_some()
        {
            return;
        }
        match crate::coordinator::tracker(plan, &self.runs) {
            Ok(table) => {
                self.begin_table(None);
                self.table_title
                    .replace_text(&format!("Plan #{} status snapshot", plan.id));
                self.table_data
                    .replace_text(&crate::table_store::encode(&table));
                self.table_notice = Some(
                    "Review and save this local status snapshot. It does not change the live plan."
                        .into(),
                );
            }
            Err(e) => self.personal_error = Some(e),
        }
    }
    pub fn request_adaptive_plan(
        &mut self,
        goal: &crate::personal::Record,
        predecessor: Option<i64>,
    ) {
        if !self.live_allowed() || self.current().archived {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .request_plan(bot, chat, goal, predecessor);
        if result.is_ok() {
            self.show_chat();
            self.show_activity = true;
            self.activity_tab = 1;
            self.mobile_pane = MobilePane::Activity;
            self.run_error = None;
        } else {
            self.personal_error=Some("Plan proposal unavailable: check goal grant, current conversation, active plan, pending request or uncertain prior outcome.".into());
        }
        self.refresh_runs();
    }
    pub fn revise_blocked_plan(&mut self, plan: &crate::plans::Plan) {
        if plan.bot != self.active_bot_id()
            || plan.chat != self.current().id
            || plan.status != "blocked"
            || !self.plans.contains(plan)
        {
            return;
        }
        if let Some(goal) = self.personal.iter().find(|g| g.id == plan.goal).cloned() {
            self.request_adaptive_plan(&goal, Some(plan.id));
        }
    }
    pub fn begin_coordinator_review(&mut self, run: &crate::runs::Run) {
        if run.bot != self.active_bot_id() || run.chat != self.current().id || !self.live_allowed()
        {
            return;
        }
        if self.coordinator_edit.is_some() {
            self.run_error = Some("Save or discard the existing plan edit first.".into());
            return;
        }
        match crate::coordinator::parse(run.result.as_deref().unwrap_or("")) {
            Ok(text) => {
                self.coordinator_text.replace_text(&text);
                self.coordinator_edit = Some(run.clone());
                self.run_error = None;
            }
            Err(e) => self.run_error = Some(e),
        }
    }
    pub fn discard_coordinator_edit(&mut self) {
        self.coordinator_edit = None;
        self.coordinator_text.replace_text("");
    }
    pub fn save_coordinator_plan(&mut self) {
        let Some(run) = self.coordinator_edit.clone() else {
            return;
        };
        if !self.live_allowed() || run.bot != self.active_bot_id() || run.chat != self.current().id
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let result =
            self.store
                .as_mut()
                .unwrap()
                .accept_plan(run.bot, &run, &self.coordinator_text.text);
        match result{Ok(id)=>{self.discard_coordinator_edit();self.run_error=None;self.notice=Some((self.current().id,format!("Plan #{id} created. First step awaits separate approval.")));},Err(_)=>self.run_error=Some("Plan review rejected: stale goal, grant, context, invalid steps or already used proposal.".into())}
        self.refresh_runs();
    }
    pub fn dismiss_coordinator_plan(&mut self, run: &crate::runs::Run) {
        if !self.live_allowed() || run.bot != self.active_bot_id() || run.chat != self.current().id
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        if self
            .store
            .as_mut()
            .unwrap()
            .dismiss_plan(run.bot, run)
            .is_ok()
        {
            self.discard_coordinator_edit();
            self.run_error = None;
        } else {
            self.run_error = Some("Plan suggestion changed or is unavailable.".into());
        }
        self.refresh_runs();
    }
    pub fn begin_plan(&mut self, goal: &crate::personal::Record) {
        self.personal_error = None;
        self.personal_edit = Some(goal.clone());
        self.personal_input.replace_text("");
        self.dialog = Dialog::PlanEdit;
    }
    pub fn use_workflow_starter(&mut self, index: usize) {
        if self.dialog != Dialog::PlanEdit {
            return;
        }
        if !self.personal_input.text.trim().is_empty() {
            self.personal_error =
                Some("Existing plan draft kept. Clear it before selecting a starter.".into());
            return;
        }
        if let Some(starter) = crate::workflows::STARTERS.get(index) {
            self.personal_input.replace_text(starter.steps);
            self.personal_error = None;
        }
    }
    pub fn save_plan(&mut self) {
        let Some(goal) = self.personal_edit.clone() else {
            return;
        };
        self.checkpoint();
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = if self.dirty || self.storage_blocked {
            Err(())
        } else {
            self.store.as_mut().ok_or(()).and_then(|s| {
                s.create_plan(&goal, bot, chat, &self.personal_input.text)
                    .map_err(|_| ())
            })
        };
        if result.is_ok() {
            self.refresh_runs();
            self.personal_edit = None;
            self.close_dialog();
            self.show_chat();
            self.show_activity = true;
            self.activity_tab = 1;
            self.mobile_pane = MobilePane::Activity;
        } else {
            self.personal_error=Some("Plan rejected. Share the current goal with this agent, then enter up to 12 valid typed steps.".into());
        }
    }
    pub fn clear_plan_stop(&mut self) {
        self.plan_stop = Default::default();
        self.plan_stop_deadline = None;
        self.plan_stop_history = None;
    }
    fn plan_stop_allowed(&self, p: &crate::plans::Plan) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Goals)
            && !self.current().archived
            && self.active_bot_id() == p.bot
            && self.current().id == p.chat
            && self.plans.contains(p)
    }
    pub fn cancel_plan(&mut self, plan: &crate::plans::Plan) {
        if !self.plan_stop_allowed(plan) {
            return;
        }
        self.clear_plan_stop();
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::plans::preview_stop(
                tx,
                plan.bot,
                plan.chat,
                plan,
                crate::runs::unix_now() as i64,
            )
        });
        self.plan_stop.review = result.ok();
        self.plan_stop_deadline = self
            .plan_stop
            .review
            .as_ref()
            .map(|_| Instant::now() + Duration::from_secs(300));
        if self.plan_stop.review.is_none() {
            self.personal_error =
                Some("Plan stop review unavailable; inspect current plan.".into());
        }
    }
    pub fn confirm_plan_stop(&mut self, nonce: &str) {
        if !self
            .plan_stop
            .review
            .as_ref()
            .is_some_and(|r| r.nonce == nonce)
        {
            return;
        }
        let r = self.plan_stop.review.take().unwrap();
        if !self
            .plan_stop_deadline
            .take()
            .is_some_and(|until| Instant::now() < until)
            || !self.plan_stop_allowed(&r.plan)
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::plans::confirm_stop(
                tx,
                r.plan.bot,
                r.plan.chat,
                &r,
                nonce,
                crate::runs::unix_now() as i64,
            )
        });
        self.refresh_runs();
        if result.is_ok() {
            if let Some(p) = self.plans.iter().find(|p| p.id == r.plan.id).cloned() {
                self.inspect_plan_stop(&p);
            }
        }
        self.personal_error = Some(
            if result.is_ok() {
                "Plan permanently stopped; prior effects not recalled."
            } else {
                "Exact plan evidence changed; review again."
            }
            .into(),
        );
    }
    pub fn inspect_plan_stop(&mut self, p: &crate::plans::Plan) {
        self.plan_stop_history = None;
        if !self.plan_stop_allowed(p) {
            return;
        }
        match crate::plans::stop_receipt(
            self.store.as_ref().unwrap().connection(),
            p.bot,
            p.chat,
            p.id,
        ) {
            Ok(r) => self.plan_stop_history = Some((p.bot, p.chat, p.id, r)),
            Err(_) => self.personal_error = Some("Plan stop history unavailable.".into()),
        }
    }
    pub fn open_section(&mut self, section: Section) {
        self.library_split = false;
        self.grocery.clear();
        self.recipe_plan.clear();
        self.fitness_goal.clear();
        self.interactive_report.clear();
        self.itinerary.clear();
        self.learning_plan.clear();
        self.living_report.clear();
        self.arrangement.clear();
        self.inventory_dashboard.clear();
        self.travel_research.clear();
        self.calendar_events.clear();
        self.custom_safety.clear();
        self.independent_review.clear();
        self.installed_skills.clear();
        self.clear_calculator_review();
        self.calculator_input = None;
        self.clear_pitch_brief();
        self.clear_share_retirement();
        self.clear_desktop_alert_review();
        self.clear_deadline_review();
        self.clear_tracking_history();
        self.clear_fixture_stop();
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.clear_layout_history();
        self.clear_milestone_stop();
        self.clear_document_history();
        self.clear_share_withdrawal();
        self.clear_dispatch_review();
        self.clear_dashboard_config_history();
        self.clear_plan_stop();
        self.project_history = None;
        self.project_restore = None;
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        self.table_history.clear();
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.project_sharing.clear_reviews();
        self.commitment_followup.clear();
        self.schedule_inspection = None;
        self.schedule_lifecycle = Default::default();
        self.personal_grant_review = None;
        self.personal_history = None;
        self.personal_restore_review = None;
        self.job_evidence = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        self.stop_gmail_local();
        self.connector_history_scope = None;
        self.connector_read_policy_review = None;
        self.endpoint_policy_review = None;
        self.endpoint_policy_input.replace_text("");
        self.tool_policy_review = None;
        self.tool_policy_name.replace_text("");
        self.website_policy_input.replace_text("");
        self.website_policy_review = None;
        self.launcher_policy_review = None;
        self.recipient_policy_review = None;
        self.job_shortlist = Default::default();
        self.content_plan.clear_draft();
        self.prospect_plan.clear_draft();
        self.candidate_history = Default::default();
        self.batch_stop = Default::default();
        self.intelligence.memory_history = None;
        self.local_report.clear_draft();
        self.structured_copy.clear();
        self.drive_sheet_fixture.clear_draft();
        self.cleaning_review = None;
        self.budget_report_review = None;
        self.calendar_read.connector.stop();
        self.calendar_read.preview = None;
        self.briefing_policy_review = None;
        self.file_export = Default::default();
        self.grounded_report = Default::default();
        self.scoped_suggestion_review = None;
        self.milestone_trigger_review = None;
        self.clear_memory_skill();
        self.memory_skill_reuse = None;
        self.memory_skill_task.replace_text("");
        if section != Section::Connectors {
            self.calendar_read = Default::default();
        }
        if section != Section::Goals {
            self.project_sharing = Default::default();
        }
        if section != Section::Library {
            self.external_job_review = Default::default();
        }
        if section != Section::Connectors {
            self.clear_gmail_inbox();
            self.gmail.review = None;
        }
        if section == Section::Connectors {
            self.refresh_gmail();
            self.refresh_connector_policy();
            self.connector_policy_review = None;
            self.operation_policy_review = None;
            self.preflight_policy_review = None;
            self.preflight_history = None;
        }
        if section == Section::Spaces {
            self.table_edit = None;
            self.refresh_tables();
        }
        if section == Section::Goals {
            self.refresh_registry();
            self.refresh_personal();
        }
        if section == Section::Spaces && self.section != Some(Section::Artifact) {
            self.search.replace_text("");
            self.space_select = false;
            self.selected_spaces.clear();
            self.space_filter = 0;
        }
        self.section = Some(section);
        self.history_menu = false;
        self.workspace_input.replace_text("");
        self.mobile_pane = MobilePane::Chat;
    }

    pub fn show_chat(&mut self) {
        self.library_split = false;
        self.grocery.clear();
        self.recipe_plan.clear();
        self.fitness_goal.clear();
        self.interactive_report.clear();
        self.itinerary.clear();
        self.learning_plan.clear();
        self.living_report.clear();
        self.arrangement.clear();
        self.inventory_dashboard.clear();
        self.travel_research.clear();
        self.calendar_events.clear();
        self.custom_safety.clear();
        self.independent_review.clear();
        self.installed_skills.clear();
        self.clear_calculator_review();
        self.calculator_input = None;
        self.clear_pitch_brief();
        self.clear_share_retirement();
        self.clear_desktop_alert_review();
        self.clear_deadline_review();
        self.clear_tracking_history();
        self.clear_fixture_stop();
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.clear_layout_history();
        self.clear_milestone_stop();
        self.clear_document_history();
        self.clear_share_withdrawal();
        self.clear_dispatch_review();
        self.clear_dashboard_config_history();
        self.clear_plan_stop();
        self.project_history = None;
        self.project_restore = None;
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        self.table_history.clear();
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        self.schedule_inspection = None;
        self.schedule_lifecycle = Default::default();
        self.personal_grant_review = None;
        self.personal_history = None;
        self.personal_restore_review = None;
        self.stop_gmail_local();
        self.connector_history_scope = None;
        self.connector_read_policy_review = None;
        self.endpoint_policy_review = None;
        self.endpoint_policy_input.replace_text("");
        self.tool_policy_review = None;
        self.tool_policy_name.replace_text("");
        self.website_policy_input.replace_text("");
        self.website_policy_review = None;
        self.launcher_policy_review = None;
        self.recipient_policy_review = None;
        self.job_shortlist = Default::default();
        self.content_plan.clear_draft();
        self.prospect_plan.clear_draft();
        self.candidate_history = Default::default();
        self.batch_stop = Default::default();
        self.intelligence.memory_history = None;
        self.local_report.clear_draft();
        self.structured_copy.clear();
        self.drive_sheet_fixture.clear_draft();
        self.cleaning_review = None;
        self.budget_report_review = None;
        self.calendar_read.connector.stop();
        self.calendar_read.preview = None;
        self.briefing_policy_review = None;
        self.file_export = Default::default();
        self.grounded_report = Default::default();
        self.calendar_read = Default::default();
        self.project_sharing = Default::default();
        self.external_job_review = Default::default();
        self.clear_gmail_inbox();
        self.gmail.review = None;
        self.benchmark_activation = None;
        self.worker_reconcile_review = None;
        self.worker_quarantines.clear();
        self.benchmark_edit = None;
        self.benchmark_score_edit = None;
        self.controlled_benchmarks.clear();
        self.benchmark_notice = None;
        self.project_link_review = None;
        self.project_links.clear();
        self.ats_preview = None;
        self.ats_reviews.clear();
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.dashboard_refresh_policies.clear();
        self.dashboard_refresh_poll_at = None;
        self.calendar_preview = None;
        self.calendar_dates.replace_text("");
        self.calendar_task.replace_text("");
        self.calendar_offset.replace_text("");
        self.calendar_labels.clear();
        self.scheduled_briefings.clear();
        self.recurring_briefings.clear();
        self.calendar_notice = None;
        self.briefing_poll_at = None;
        self.dashboard_rect_edit = None;
        self.dashboard_layout = None;
        self.structured_edit = None;
        self.slide_edit = None;
        self.structured_artifacts.clear();
        self.structured_input.replace_text("");
        self.block_edit = None;
        self.block_text.replace_text("");
        self.formula_preview = None;
        self.formula_applied = None;
        self.formula_auto = false;
        self.formula_input.replace_text("");
        self.connector_policy = None;
        self.connector_policy_review = None;
        self.operation_policy_review = None;
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.connector_policy_notice = None;
        self.deadline_inbox.clear();
        self.deadline_notice = None;
        self.document_edit = None;
        self.document_remove = None;
        self.documents.clear();
        self.document_body.replace_text("");
        self.project_edit = None;
        self.project_item = None;
        self.projects.clear();
        self.project_events.clear();
        self.project_notice = None;
        self.domain_template = None;
        self.tracking_edit = None;
        self.dashboard_edit = None;
        self.dashboard_widgets.clear();
        self.range_preview = None;
        self.promotion_edit = None;
        self.discard_team_plan();
        self.share_edit = None;
        self.evaluation_edit = None;
        self.library_rename = None;
        self.team_spec.replace_text("");
        self.skill_edit = None;
        self.clear_memory_skill();
        self.memory_skill_reuse = None;
        self.memory_skill_task.replace_text("");
        self.specialist_task.replace_text("");
        self.discard_coordinator_edit();
        self.table_edit = None;
        self.tables.clear();
        self.discard_schedule_edit();
        if self.section == Some(Section::Search) {
            self.search.replace_text("");
        }
        self.section = None;
        self.mobile_pane = MobilePane::Chat;
    }

    pub fn add_workspace_item(&mut self) {
        let Some(section) = self.section else {
            return;
        };
        let body = self.workspace_input.text.trim().to_owned();
        if body.is_empty() || section == Section::Search {
            return;
        }
        self.save_workspace_item(section, body);
        self.workspace_input.replace_text("");
    }

    pub fn save_workspace_item(&mut self, section: Section, body: String) {
        let id = self.workspace_items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        self.workspace_items.push(Item {
            id,
            bot: self.active_bot_id(),
            section,
            body,
            done: false,
        });
        self.mark_dirty();
    }

    pub fn toggle_workspace_item(&mut self, id: i64) {
        let bot = self.active_bot_id();
        if let Some(item) = self
            .workspace_items
            .iter_mut()
            .find(|item| item.id == id && item.bot == bot)
        {
            item.done = !item.done;
            self.mark_dirty();
        }
    }

    pub fn remove_workspace_item(&mut self, id: i64) {
        let bot = self.active_bot_id();
        if !self
            .workspace_items
            .iter()
            .any(|item| item.id == id && item.bot == bot)
        {
            return;
        }
        self.workspace_items
            .retain(|item| !(item.id == id && item.bot == bot));
        self.mark_dirty();
    }

    pub fn open_named_chat(&mut self, name: &str) {
        if let Some(index) = self
            .conversations
            .iter()
            .position(|c| c.title == name && c.bot_id == self.active_bot_id() && !c.archived)
        {
            self.open_conversation(index);
        } else {
            self.push_chat(name, Vec::new());
            self.conversations[self.active].named = true;
            self.show_chat();
            self.mark_dirty();
        }
    }

    /// Only a local navigation relationship. Never copies transcript, drafts,
    /// approvals or source context into the new conversation.
    pub fn start_side_chat(&mut self, owner: i64, parent: i64) {
        if self.dialog != Dialog::None
            || self.section.is_some()
            || self.current().id != parent
            || self.active_bot_id() != owner
            || self.current().archived
            || self.busy()
            || self.next_id <= parent
            || !self.bots.iter().any(|b| b.id == owner)
        {
            return;
        }
        // Distinguishable titles: every child used to be plain "Side chat",
        // so sidebar/search/thread links could not tell siblings apart.
        let parent_title = self.current().title.trim().to_owned();
        let siblings = self
            .conversations
            .iter()
            .filter(|c| c.parent_chat == Some(parent) && c.bot_id == owner)
            .count();
        self.new_conversation();
        self.conversations[self.active].parent_chat = Some(parent);
        // Topic first: a "Side chat \u{b7} <topic>" prefix truncates to the
        // same sidebar label for every sibling at history width.
        self.conversations[self.active].title =
            if parent_title.is_empty() || parent_title == UNTITLED {
                if siblings == 0 {
                    "Side chat".to_owned()
                } else {
                    format!("Side chat ({})", siblings + 1)
                }
            } else {
                let short: String = parent_title.chars().take(60).collect();
                if siblings == 0 {
                    format!("{short} (side chat)")
                } else {
                    format!("{short} (side chat {})", siblings + 1)
                }
            };
        self.history_menu = false;
        self.mark_dirty();
    }
    pub fn open_owned_chat(&mut self, owner: i64, id: i64) {
        self.schedule_inspection = None;
        self.schedule_lifecycle = Default::default();
        if self.active_bot_id() != owner {
            return;
        }
        if let Some(index) = self
            .conversations
            .iter()
            .position(|c| c.bot_id == owner && c.id == id && !c.archived)
        {
            self.open_conversation(index);
        }
    }
    pub fn open_thread_parent(&mut self, owner: i64, child: i64, parent: i64) {
        if self.current().id != child
            || self.active_bot_id() != owner
            || self.current().parent_chat != Some(parent)
        {
            return;
        }
        self.open_owned_chat(owner, parent);
    }
    pub fn new_conversation(&mut self) {
        self.orbit_action = Default::default();
        self.grocery.clear();
        self.recipe_plan.clear();
        self.fitness_goal.clear();
        self.interactive_report.clear();
        self.itinerary.clear();
        self.learning_plan.clear();
        self.living_report.clear();
        self.arrangement.clear();
        self.inventory_dashboard.clear();
        self.travel_research.clear();
        self.calendar_events.clear();
        self.custom_safety.clear();
        self.independent_review.clear();
        self.installed_skills.clear();
        self.clear_calculator_review();
        self.calculator_input = None;
        self.clear_pitch_brief();
        self.clear_share_retirement();
        self.clear_desktop_alert_review();
        self.clear_deadline_review();
        self.clear_tracking_history();
        self.clear_fixture_stop();
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.clear_layout_history();
        self.clear_milestone_stop();
        self.clear_document_history();
        self.clear_share_withdrawal();
        self.clear_dispatch_review();
        self.clear_dashboard_config_history();
        self.clear_plan_stop();
        self.project_history = None;
        self.project_restore = None;
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        self.schedule_lifecycle = Default::default();
        self.personal_history = None;
        self.personal_restore_review = None;
        self.table_history.clear();
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.stop_gmail_local();
        self.connector_history_scope = None;
        self.connector_read_policy_review = None;
        self.endpoint_policy_review = None;
        self.endpoint_policy_input.replace_text("");
        self.tool_policy_review = None;
        self.tool_policy_name.replace_text("");
        self.website_policy_input.replace_text("");
        self.website_policy_review = None;
        self.launcher_policy_review = None;
        self.recipient_policy_review = None;
        self.job_shortlist = Default::default();
        self.content_plan.clear_draft();
        self.prospect_plan.clear_draft();
        self.candidate_history = Default::default();
        self.batch_stop = Default::default();
        self.intelligence.memory_history = None;
        self.local_report.clear_draft();
        self.structured_copy.clear();
        self.drive_sheet_fixture.clear_draft();
        self.cleaning_review = None;
        self.budget_report_review = None;
        self.calendar_read.connector.stop();
        self.calendar_read.preview = None;
        self.section = None;
        self.push_chat(UNTITLED, Vec::new());
        self.mobile_pane = MobilePane::Chat;
        self.notice = None;
        self.mark_dirty();
    }

    pub fn open_conversation(&mut self, index: usize) {
        self.orbit_action = Default::default();
        self.library_split = false;
        self.grocery.clear();
        self.recipe_plan.clear();
        self.fitness_goal.clear();
        self.interactive_report.clear();
        self.itinerary.clear();
        self.learning_plan.clear();
        self.living_report.clear();
        self.arrangement.clear();
        self.inventory_dashboard.clear();
        self.travel_research.clear();
        self.calendar_events.clear();
        self.custom_safety.clear();
        self.independent_review.clear();
        self.installed_skills.clear();
        self.clear_share_retirement();
        self.clear_desktop_alert_review();
        self.clear_deadline_review();
        self.clear_tracking_history();
        self.clear_fixture_stop();
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.clear_layout_history();
        self.clear_milestone_stop();
        self.clear_document_history();
        self.clear_share_withdrawal();
        self.clear_dispatch_review();
        self.clear_dashboard_config_history();
        self.clear_plan_stop();
        self.project_history = None;
        self.project_restore = None;
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        self.schedule_lifecycle = Default::default();
        self.personal_history = None;
        self.personal_restore_review = None;
        self.table_history.clear();
        self.preflight_policy_review = None;
        self.preflight_history = None;
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.project_sharing.clear_reviews();
        self.commitment_followup.clear();
        self.stop_gmail_local();
        self.connector_history_scope = None;
        self.connector_read_policy_review = None;
        self.endpoint_policy_review = None;
        self.endpoint_policy_input.replace_text("");
        self.tool_policy_review = None;
        self.tool_policy_name.replace_text("");
        self.website_policy_input.replace_text("");
        self.website_policy_review = None;
        self.launcher_policy_review = None;
        self.recipient_policy_review = None;
        self.job_shortlist = Default::default();
        self.content_plan.clear_draft();
        self.prospect_plan.clear_draft();
        self.candidate_history = Default::default();
        self.batch_stop = Default::default();
        self.intelligence.memory_history = None;
        self.local_report.clear_draft();
        self.structured_copy.clear();
        self.drive_sheet_fixture.clear_draft();
        self.cleaning_review = None;
        self.budget_report_review = None;
        self.calendar_read.connector.stop();
        self.calendar_read.preview = None;
        self.briefing_policy_review = None;
        self.file_export = Default::default();
        self.intelligence.withdrawal_review = None;
        self.intelligence.preparation_review = None;
        self.intelligence.preparations.clear();
        self.intelligence.trace.clear();
        self.grounded_report = Default::default();
        self.scoped_suggestions.clear();
        self.scoped_suggestion_review = None;
        self.milestone_trigger_review = None;
        self.job_edit = None;
        self.job_field_edit = None;
        self.job_data = crate::job_store::Snapshot::default();
        self.job_notice = None;
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.job_recovery = None;
        self.job_evidence = None;
        self.job_visibility_review = None;
        self.job_visibility_history = None;
        self.job_removal = None;
        self.library_entries.clear();
        self.library_selected = None;
        self.library_remove_confirm = None;
        if index >= self.conversations.len() || self.conversations[index].archived {
            return;
        }
        self.sync_bot_profile();
        self.section = None;
        self.active = index;
        self.load_active_bot_profile();
        self.mobile_pane = MobilePane::Chat;
        self.mark_dirty();
    }

    pub fn open_appearance_settings(&mut self) {
        self.dialog = Dialog::AppearanceSettings;
    }
    pub fn open_data_controls(&mut self) {
        self.dialog = Dialog::DataControls;
        self.settings_error = None;
    }
    pub fn open_archived_chats(&mut self) {
        self.dialog = Dialog::ArchivedChats;
        self.settings_error = None;
    }
    pub fn archive_current(&mut self) {
        self.clear_share_retirement();
        self.clear_desktop_alert_review();
        self.clear_deadline_review();
        self.clear_tracking_history();
        self.clear_fixture_stop();
        self.job_cancel_confirm = None;
        self.job_cancel_history = None;
        self.clear_layout_history();
        self.clear_milestone_stop();
        self.clear_document_history();
        self.clear_share_withdrawal();
        self.clear_dispatch_review();
        self.clear_dashboard_config_history();
        self.clear_plan_stop();
        self.project_history = None;
        self.project_restore = None;
        self.library_remove_confirm = None;
        self.library_removal_history = None;
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.project_sharing.clear_reviews();
        self.commitment_followup.clear();
        self.stop_gmail_local();
        self.history_menu = false;
        if self.busy() {
            self.notice = Some((
                self.current().id,
                "Stop the current response or task before archiving.".into(),
            ));
            return;
        }
        let id = self.current().id;
        let bot = self.active_bot_id();
        self.conversations[self.active].archived = true;
        if let Some(index) = self
            .conversations
            .iter()
            .rposition(|c| c.bot_id == bot && !c.archived && c.id != id)
        {
            self.open_conversation(index);
        } else {
            self.new_conversation();
        }
        self.notice = None;
        self.mark_dirty();
    }
    pub fn restore_archived(&mut self, id: i64) {
        if self.dialog != Dialog::ArchivedChats {
            return;
        }
        let bot = self.active_bot_id();
        if let Some(index) = self
            .conversations
            .iter()
            .position(|c| c.id == id && c.bot_id == bot && c.archived)
        {
            self.conversations[index].archived = false;
            self.dialog = Dialog::None;
            self.open_conversation(index);
        }
    }
    pub fn reset_presentation(&mut self) {
        self.presentation = crate::theme::Presentation::default();
        self.mark_dirty();
    }
    pub fn cycle_theme(&mut self) {
        self.appearance = self.appearance.next();
        self.mark_dirty();
    }

    pub fn open_settings(&mut self) {
        self.settings.live = self.live_allowed() && self.provider.live;
        self.settings.chatgpt = self.settings.live && self.provider.chatgpt_client.is_some();
        self.settings.chatgpt_client = self.provider.chatgpt_client.clone();
        self.settings
            .base_url
            .replace_text(self.provider.base_url.clone());
        self.settings
            .model
            .replace_text(self.provider.model.clone());
        self.settings_error = None;
        self.dialog = Dialog::Settings;
    }

    pub fn open_provider_settings(&mut self) {
        self.dialog = Dialog::ProviderSettings;
        self.auth_models.clear();
        self.auth_notice = None;
        // Fixtures and deterministic scenes must never access the real credential vault.
        if self.live_allowed() && !cfg!(test) {
            match runtime::accounts() {
                Ok(accounts) => self.auth_accounts = accounts,
                Err(error) => self.auth_notice = Some(error),
            }
        }
    }
    pub fn open_chatgpt_usage(&mut self) {
        if self.live_allowed()
            && let Err(error) = runtime::open_usage()
        {
            self.auth_notice = Some(error);
        }
    }
    pub fn auth_cancellable(&self) -> bool {
        self.auth_job.as_ref().is_some_and(AuthJob::cancellable)
    }
    pub fn auth_busy(&self) -> bool {
        self.auth_job.is_some()
    }
    pub fn select_provider_mode(&mut self, live: bool, chatgpt: bool) {
        if self.auth_busy() {
            return;
        }
        if live && !self.live_allowed() {
            self.settings_error=Some("Live providers require a saved workspace. Demo and temporary sessions are offline only.".into());
            return;
        }
        self.settings.live = live;
        self.settings.chatgpt = chatgpt;
        self.settings_error = None;
    }
    pub fn start_auth(&mut self, action: AuthAction) {
        if !self.live_allowed() || cfg!(test) {
            self.auth_notice = Some(
                "Sign in requires a real saved workspace; unavailable in demo or tests.".into(),
            );
            return;
        }
        if self.auth_busy() || self.busy() {
            self.auth_notice = Some("Stop the current request before changing accounts.".into());
            return;
        }
        self.settings.chatgpt = true;
        self.settings.live = true;
        match runtime::start(action, self.wake.clone()) {
            Ok(job) => {
                self.auth_exchange_notified = !job.cancellable();
                self.auth_job = Some(job);
                self.auth_notice=Some("Working on ChatGPT account. Complete any requested authorization in your browser.".into());
            }
            Err(error) => self.auth_notice = Some(error),
        }
    }
    pub fn cancel_auth(&mut self) {
        if let Some(job) = &self.auth_job
            && job.request_cancel()
        {
            self.auth_notice =
                Some("Cancellation requested. Waiting for the account operation to finish.".into());
        }
    }
    pub fn choose_chatgpt_model(&mut self, slug: &str) {
        if self.auth_models.iter().any(|m| m.slug == slug) {
            self.settings.model.replace_text(slug);
        }
    }
    fn poll_auth(&mut self) -> bool {
        let Some(result) = self.auth_job.as_ref().and_then(AuthJob::poll) else {
            if self.auth_job.as_ref().is_some_and(AuthJob::exchanging)
                && !self.auth_exchange_notified
            {
                self.auth_exchange_notified = true;
                self.auth_notice=Some("Browser authorization received. Finishing token verification and protected storage; cancellation is no longer available.".into());
                return true;
            }
            return false;
        };
        self.auth_job.take();
        match result {
            Ok(result) => {
                self.auth_accounts = result.accounts;
                self.auth_notice = Some(result.notice);
                if let Some(id) = result.signed_out {
                    if self.provider.chatgpt_client.as_deref() == Some(&id) {
                        self.provider.live = false;
                        self.provider.chatgpt_client = None;
                        self.mark_dirty();
                    }
                    if self.settings.chatgpt_client.as_deref() == Some(&id) {
                        self.settings.chatgpt_client = None;
                        self.auth_models.clear();
                    }
                }
                if let Some(id) = result.selected {
                    self.settings.chatgpt_client = Some(id);
                    self.auth_models = result.models;
                    if !self
                        .auth_models
                        .iter()
                        .any(|m| m.slug == self.settings.model.text)
                    {
                        self.settings.model.replace_text(
                            self.auth_models
                                .first()
                                .map(|m| m.slug.as_str())
                                .unwrap_or(""),
                        );
                    }
                }
            }
            Err(error) => self.auth_notice = Some(error),
        }
        true
    }

    pub fn save_settings(&mut self) {
        if self.settings.live && !self.live_allowed() {
            self.settings_error=Some("Live providers require a saved workspace. Demo and temporary sessions are offline only.".into());
            return;
        }
        let base_url = self.settings.base_url.text.trim();
        let model = self.settings.model.text.trim();
        if self.auth_busy() {
            self.settings_error =
                Some("Wait for the account operation to finish or cancel it.".into());
            return;
        }
        if self.settings.live && self.settings.chatgpt {
            let Some(id) = self.settings.chatgpt_client.clone() else {
                self.settings_error = Some("Connect or select a ChatGPT account first.".into());
                return;
            };
            if model.is_empty()
                || !self
                    .auth_accounts
                    .iter()
                    .any(|a| a.client_id == id && a.signed_in && a.plan)
            {
                self.settings_error =
                    Some("An authorized ChatGPT account and model are required.".into());
                return;
            }
            let verified_choice = self.auth_models.iter().any(|m| m.slug == model)
                || (self.provider.chatgpt_client.as_deref() == Some(&id)
                    && self.provider.model == model);
            if !verified_choice {
                self.settings_error = Some("Select an available ChatGPT model.".into());
                return;
            }
            self.provider = ProviderConfig {
                live: true,
                base_url: "https://api.openai.com/v1".into(),
                model: model.into(),
                chatgpt_client: Some(id),
            };
            self.close_dialog();
            self.mark_dirty();
            return;
        }
        let settings = ProviderConfig {
            live: self.settings.live,
            base_url: base_url.into(),
            model: model.into(),
            chatgpt_client: None,
        };
        // Validate a saved endpoint even in mock mode to keep embedded credentials out of SQLite.
        let validated = ProviderConfig {
            model: if !settings.live && model.is_empty() {
                "unused".into()
            } else {
                settings.model.clone()
            },
            ..settings.clone()
        };
        if let Err(error) = validated.endpoint() {
            self.settings_error = Some(error);
            return;
        }
        self.provider = settings;
        self.close_dialog();
        self.mark_dirty();
    }

    pub fn open_shortcuts(&mut self) {
        self.shortcuts_from_settings = self.dialog == Dialog::Settings;
        self.dialog = Dialog::Shortcuts;
    }
    pub fn close_dialog(&mut self) {
        self.intelligence.memory_history = None;
        self.batch_stop = Default::default();
        self.candidate_history = Default::default();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.intelligence.withdrawal_review = None;
        self.intelligence.preparation_review = None;
        self.intelligence.preparations.clear();
        self.intelligence.trace.clear();
        self.clear_memory_skill();
        if self.dialog == Dialog::GroupDiscussions {
            self.discussions = Default::default();
            self.dialog = Dialog::Bots;
            return;
        }
        if matches!(
            self.dialog,
            Dialog::AgentBuilder | Dialog::AgentBuilderReview
        ) {
            self.agent_builder = Default::default();
            self.dialog = Dialog::Bots;
            return;
        }
        if self.return_to_bot
            && matches!(
                self.dialog,
                Dialog::AvatarMenu
                    | Dialog::AvatarStudio
                    | Dialog::EditProfile
                    | Dialog::VoicePreview
            )
        {
            self.return_to_bot = false;
            self.dialog = Dialog::BotDetails;
            return;
        }
        if matches!(
            self.dialog,
            Dialog::TemplateReview(_) | Dialog::MarketplaceDivisions
        ) {
            self.dialog = Dialog::Marketplace;
        } else if matches!(
            self.dialog,
            Dialog::Marketplace | Dialog::CreateBot | Dialog::BotDetails
        ) {
            self.dialog = Dialog::Bots;
        } else if self.dialog == Dialog::BotComputer {
            if self.computer_live.is_some() {
                self.stop_computer_live();
            }
            self.dialog = if self.computer_from_details {
                Dialog::BotDetails
            } else {
                Dialog::None
            };
        } else if matches!(self.dialog, Dialog::BotRoutine | Dialog::EditBot) {
            self.dialog = Dialog::BotDetails;
        } else if self.dialog == Dialog::ArchivedChats {
            self.dialog = Dialog::DataControls;
        } else if matches!(
            self.dialog,
            Dialog::AppearanceSettings | Dialog::DataControls
        ) {
            self.dialog = Dialog::Settings;
        } else if self.dialog == Dialog::Shortcuts && self.shortcuts_from_settings {
            self.shortcuts_from_settings = false;
            self.dialog = Dialog::Settings;
        } else {
            self.dialog = Dialog::None;
        }
    }

    pub fn start_rename(&mut self) {
        self.rename.replace_text(self.current().title.clone());
        self.rename.set_selection(0, self.rename.text.len());
        self.dialog = Dialog::Rename(self.current().id);
    }

    pub fn commit_rename(&mut self) {
        let Dialog::Rename(id) = self.dialog else {
            return;
        };
        let title = self.rename.text.trim();
        if title.is_empty() {
            return;
        }
        if let Some(chat) = self.conversations.iter_mut().find(|chat| chat.id == id) {
            chat.title = title.chars().take(120).collect();
            chat.named = true;
        }
        self.close_dialog();
        self.mark_dirty();
    }

    pub fn request_delete(&mut self) {
        self.dialog = Dialog::Delete(self.current().id);
    }

    pub fn confirm_delete(&mut self) {
        let Dialog::Delete(id) = self.dialog else {
            return;
        };
        if self
            .runs
            .iter()
            .any(|r| r.chat == id && r.status == crate::runs::Status::Running)
        {
            self.notice = Some((
                id,
                "Stop or reconcile the running task before deleting its conversation.".into(),
            ));
            self.close_dialog();
            return;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.chat == id)
        {
            self.pending = None;
        }
        let bot = self.active_bot_id();
        self.sync_bot_profile();
        self.conversations.retain(|chat| chat.id != id);
        // Keep surviving side chats, but never retain a dangling parent link.
        for chat in &mut self.conversations {
            if chat.parent_chat == Some(id) {
                chat.parent_chat = None;
            }
        }
        if let Some(index) = self
            .conversations
            .iter()
            .position(|c| c.bot_id == bot && !c.archived)
        {
            self.active = index;
        } else {
            self.active = self.conversations.len();
            let mut chat = Conversation::new(self.next_id, UNTITLED, Vec::new());
            chat.bot_id = bot;
            self.conversations.push(chat);
            self.next_id += 1;
        }
        self.load_active_bot_profile();
        self.notice = None;
        self.close_dialog();
        self.mark_dirty();
    }

    pub fn send_draft(&mut self) -> bool {
        let prompt = self.current().draft.text.trim().to_owned();
        if self.busy() || prompt.is_empty() {
            return false;
        }
        if let Some(body) = prompt.strip_prefix("/remember ") {
            let done = self.remember_from_chat(body);
            if done {
                self.conversations[self.active].draft.replace_text("");
                self.mark_dirty();
            }
            return done;
        }
        if prompt == "/browser takeover" || prompt == "/browser resume" {
            use crate::desktop_session_status::takeover_review::{Handoff, native_request};
            let direction = if prompt == "/browser takeover" {
                Handoff::TakeoverByOwner
            } else {
                Handoff::ResumeAgent
            };
            let msg = native_request(direction)
                .expect_err("unavailable worker must deny handoff")
                .to_owned();
            self.run_error = Some(msg.clone());
            self.notice = Some((self.current().id, msg));
            return false;
        }
        if prompt == "/browser action" || prompt.starts_with("/browser action ") {
            // There is no registered trusted semantic worker or durable action-claim ledger.
            // Do not silently route an automated action command to a provider or existing MCP.
            self.run_error =
                Some(crate::native_browser_action::blocked_request(&prompt).to_owned());
            self.notice = Some((
                self.current().id,
                crate::native_browser_action::blocked_request(&prompt).to_owned(),
            ));
            return false;
        }
        if prompt == "/browser preview" {
            return self.propose_run(
                crate::runs::Operation::McpCall,
                &crate::desktop::preview_proposal(),
                &prompt,
            );
        }
        if prompt == "/browser fixture" {
            return self.propose_run(
                crate::runs::Operation::McpCall,
                &crate::desktop::fixture_proposal(),
                &prompt,
            );
        }
        for (prefix, refresh) in [("/jobs search ", false), ("/jobs refresh ", true)] {
            if let Some(query) = prompt.strip_prefix(prefix) {
                let Some(payload) = crate::search::job_proposal(query, refresh) else {
                    self.notice = Some((
                        self.current().id,
                        "Enter an explicit public job search query of 1–512 bytes.".into(),
                    ));
                    return false;
                };
                return self.propose_run(crate::runs::Operation::McpCall, &payload, &prompt);
            }
        }
        for (prefix, mode) in [("/scout search ", "scout"), ("/search-web ", "web")] {
            if let Some(query) = prompt.strip_prefix(prefix) {
                let Some(payload) = crate::search::proposal(mode, query) else {
                    self.notice = Some((
                        self.current().id,
                        "Enter an explicit public search query of 1–512 bytes.".into(),
                    ));
                    return false;
                };
                return self.propose_run(crate::runs::Operation::McpCall, &payload, &prompt);
            }
        }
        if let Some(raw) = prompt.strip_prefix("/github repo ") {
            let Some(review) = raw.trim().split_once('/').and_then(|(owner, repo)| {
                crate::github_public::connector::repository_review(
                    owner,
                    repo,
                    None,
                    crate::github_public::connector::Action::RepositoryMetadata,
                )
                .ok()
            }) else {
                self.notice = Some((
                    self.current().id,
                    "Use /github repo OWNER/REPO for a public repository.".into(),
                ));
                return false;
            };
            if !self.live_allowed() {
                return false;
            }
            return self.propose_run(review.operation(), review.destination(), &prompt);
        }
        if let Some(raw) = prompt.strip_prefix("/jobs ") {
            let Some(source) = crate::records::Source::command(raw) else {
                self.notice = Some((
                    self.current().id,
                    "Use /jobs greenhouse BOARD, /jobs lever BOARD, /jobs lever-eu BOARD, /jobs workable BOARD or /jobs ashby BOARD.".into(),
                ));
                return false;
            };
            if !self.live_allowed() {
                self.notice = Some((
                    self.current().id,
                    "Job retrieval requires a saved workspace.".into(),
                ));
                return false;
            }
            return self.propose_run(crate::runs::Operation::FetchWebsite, &source.url, &prompt);
        }
        if prompt.starts_with("/resume-extract ") {
            if !self.live_allowed() {
                return false;
            }
            return self.propose_run(crate::runs::Operation::Reason, "", &prompt);
        }
        if crate::suggestions::is_command(&prompt) {
            if !self.live_allowed() {
                self.run_error = Some("Action suggestions require a saved workspace.".into());
                return false;
            }
            return self.propose_run(crate::runs::Operation::Reason, "", &prompt);
        }
        if let Some(raw) = prompt.strip_prefix("/schedule ") {
            return self.schedule_run(raw, &prompt, false);
        }
        if let Some(raw) = prompt.strip_prefix("/every ") {
            return self.schedule_run(raw, &prompt, true);
        }
        if let Some(raw) = prompt.strip_prefix("/cron ") {
            return self.schedule_cron_run(raw, &prompt);
        }
        for (prefix, operation) in [
            ("/checklist ", crate::runs::Operation::DraftChecklist),
            ("/note ", crate::runs::Operation::DraftNote),
            ("/reason ", crate::runs::Operation::Reason),
            ("/read-library ", crate::runs::Operation::ReadLibrary),
            ("/open-web ", crate::runs::Operation::OpenWebsite),
            ("/read-web ", crate::runs::Operation::FetchWebsite),
            ("/open-app ", crate::runs::Operation::OpenApp),
            ("/mcp-list ", crate::runs::Operation::McpList),
            ("/mcp-call ", crate::runs::Operation::McpCall),
            ("/delegate ", crate::runs::Operation::Delegate),
        ] {
            if let Some(payload) = prompt.strip_prefix(prefix) {
                return self.propose_run(operation, payload.trim(), &prompt);
            }
        }
        if !self.send(&prompt) {
            return false;
        }
        self.conversations[self.active].draft.replace_text("");
        self.mark_dirty();
        true
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some() || !self.pending_runs.is_empty()
    }

    pub fn busy_current(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.chat == self.current().id)
    }

    pub fn streaming_text(&self) -> Option<&str> {
        self.pending
            .as_ref()
            .filter(|pending| pending.chat == self.current().id)
            .map(|pending| pending.text.as_str())
            .or(self.streaming_preview.as_deref())
    }

    /// Synthetic streaming text for screenshot scenes/tests only; never set
    /// by a provider dispatch, so it cannot masquerade as a live reply.
    pub fn preview_streaming(&mut self) {
        self.streaming_preview = Some("Here is the reply arriving token by token\u{2026}".into());
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice
            .as_ref()
            .filter(|(id, _)| *id == self.current().id)
            .map(|(_, message)| message.as_str())
    }

    fn refresh_agent_stop_history(&mut self) {
        let owner = self.active_bot_id();
        let chat = self.current().id;
        if self.agent_stop.owner != Some(owner) {
            self.agent_stop = Default::default();
            self.agent_stop.owner = Some(owner);
            self.agent_stop.chat = Some(chat);
        } else if self.agent_stop.chat != Some(chat) {
            // Chat switch isolates the panel: a review/notice from another
            // chat must not resurface or stay confirmable here.
            self.agent_stop.review = None;
            self.agent_stop.notice = None;
            self.agent_stop.chat = Some(chat);
        }
        if self.agent_stop.review.as_ref().is_some_and(|r| {
            r.owner != owner || r.chat != chat || crate::runs::unix_now() >= r.expires
        }) {
            self.agent_stop.review = None;
        }
        self.agent_stop.history = self
            .store
            .as_ref()
            .and_then(|s| crate::agent_stop::history(s.connection(), owner).ok())
            .unwrap_or_default();
    }
    pub(crate) fn refresh_runs(&mut self) {
        self.refresh_agent_stop_history();
        self.refresh_custom_safety();
        self.refresh_independent_review();
        self.preflight_policy = self.store.as_ref().and_then(|s| {
            crate::security_preflight::policy(s.connection(), self.active_bot_id()).ok()
        });
        self.refresh_fixture_events();
        self.refresh_local_routines();
        self.refresh_scheduler_presence();
        self.worker_quarantines = self
            .store
            .as_ref()
            .and_then(|s| s.worker_quarantines(self.active_bot_id()).ok())
            .unwrap_or_default();
        self.refresh_calendar();
        self.refresh_registry();
        self.refresh_personal();
        let bot = self.active_bot_id();
        self.saved_sources.clear();
        if let Some(store) = &self.store {
            if let Ok(ids) = store.saved_sources(bot) {
                self.saved_sources = ids;
            }
            if let Ok(links) = store.coordinator_handoffs() {
                self.coordinator_handoffs = links;
            }
            if let Ok(requests) = store.coordinator_requests() {
                self.coordinator_requests = requests;
            }
            if let Ok(ids) = store.pending_suggestions() {
                self.pending_suggestions = ids;
            }
            if let Ok(labels) = store.schedule_cron_labels(bot) {
                self.schedule_cron_labels = labels;
            } else {
                self.schedule_cron_labels.clear();
            }
            if let Ok(schedules) = store.schedules() {
                self.schedules = schedules.valid;
                if self
                    .schedule_inspection
                    .as_ref()
                    .is_some_and(|v| !self.schedules.contains(&v.schedule))
                {
                    self.schedule_inspection = None;
                    self.schedule_lifecycle = Default::default();
                }
                self.unreadable_schedules = schedules.unreadable;
            }
            match store.runs_checked() {
                Ok(report) => {
                    self.runs = report.valid;
                    self.unreadable_runs = report.unreadable;
                }
                Err(_) => self.run_error = Some("Could not load durable runs.".into()),
            }
        }
    }
    pub fn propose_composio_offline_read(&mut self) {
        if !self.live_allowed()
            || self.current().archived
            || self.section != Some(Section::Connectors)
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .propose_composio_offline_read(bot, chat);
        self.run_error = result
            .err()
            .map(|_| "Synthetic read unavailable; scope or policy changed.".into());
        self.show_chat();
        self.show_activity = true;
        self.mobile_pane = MobilePane::Activity;
        self.activity_tab = 1;
        self.refresh_runs();
    }
    pub fn propose_composio_rest_read(&mut self) {
        if !self.live_allowed()
            || self.current().archived
            || self.section != Some(Section::Connectors)
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .propose_composio_rest_read(bot, chat);
        self.run_error = result
            .err()
            .map(|_| "Composio REST read unavailable; scope or policy changed.".into());
        self.show_chat();
        self.show_activity = true;
        self.mobile_pane = MobilePane::Activity;
        self.activity_tab = 1;
        self.refresh_runs();
    }
    pub fn propose_composio_calendar_read(&mut self) {
        if !self.live_allowed()
            || self.current().archived
            || self.section != Some(Section::Connectors)
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .propose_composio_calendar_read(bot, chat);
        self.run_error = result
            .err()
            .map(|_| "Composio Calendar read unavailable; scope or policy changed.".into());
        self.show_chat();
        self.show_activity = true;
        self.mobile_pane = MobilePane::Activity;
        self.activity_tab = 1;
        self.refresh_runs();
    }
    pub fn prepare_tool(&mut self, command: &str) {
        self.dialog = Dialog::None;
        self.show_chat();
        if !self.live_allowed() {
            self.notice = Some((self.current().id, "Tools require a saved workspace.".into()));
            return;
        }
        if !self.current().draft.text.trim().is_empty() {
            self.notice = Some((
                self.current().id,
                "Existing draft kept. Send or clear it before preparing a tool.".into(),
            ));
            return;
        }
        self.conversations[self.active].draft.replace_text(command);
        self.mark_dirty();
    }
    fn schedule_run(&mut self, raw: &str, command: &str, recurring: bool) -> bool {
        if !self.live_allowed() {
            return false;
        }
        self.mark_dirty();
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return false;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .schedule_proposal(bot, chat, raw, command, recurring);
        if result.is_ok() {
            self.conversations[self.active].draft.replace_text("");
        }
        self.show_activity = true;
        self.activity_tab = 1;
        self.mobile_pane = MobilePane::Activity;
        self.run_error = result.as_ref().err().map(|_| {
            "Schedule requires seconds (1–31536000; recurring minimum 60) and note:, checklist: or reason: text.".into()
        });
        self.refresh_runs();
        result.is_ok()
    }
    fn schedule_cron_run(&mut self, raw: &str, command: &str) -> bool {
        if !self.live_allowed() {
            return false;
        }
        self.mark_dirty();
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return false;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .schedule_cron(bot, chat, raw, command);
        if result.is_ok() {
            self.conversations[self.active].draft.replace_text("");
        }
        self.show_activity = true;
        self.activity_tab = 1;
        self.mobile_pane = MobilePane::Activity;
        self.run_error = result.as_ref().err().map(|_| {
            "Cron requires: <5 fields> | <IANA zone> | earlier|later | note:|checklist:|reason: text. No names, seconds or macros.".into()
        });
        self.refresh_runs();
        result.is_ok()
    }
    pub fn refresh_calendar(&mut self) {
        self.refresh_calendar_events();
        let bot = self.active_bot_id();
        self.calendar_labels.clear();
        self.scheduled_briefings.clear();
        self.recurring_briefings.clear();
        if let Some(s) = &self.store {
            if let Ok(v) = s.calendar_labels(bot) {
                self.calendar_labels = v;
            }
            if let Ok(v) = s.recurring_briefings(bot) {
                self.recurring_briefings = v;
            } else {
                self.calendar_notice = Some("Cannot read recurring briefings.".into());
            }
            if let Ok(v) = s.briefings(bot) {
                self.scheduled_briefings = v;
            } else {
                self.calendar_notice = Some("Cannot read scheduled briefings.".into());
            }
        }
    }
    pub fn preview_calendar(&mut self) {
        if !self.live_allowed() || self.current().archived {
            return;
        }
        match crate::calendar_plan::Preview::prepare(
            self.active_bot_id(),
            self.current().id,
            crate::runs::unix_now() as i64,
            &self.calendar_dates.text,
            &self.calendar_offset.text,
            self.calendar_briefing,
            &self.calendar_task.text,
        ) {
            Ok(p) => {
                self.calendar_preview = Some(p);
                self.calendar_notice = Some("Review exact dates and operation below.".into());
            }
            Err(e) => {
                self.calendar_preview = None;
                self.calendar_notice = Some(e);
            }
        }
    }
    pub fn save_calendar(&mut self) {
        let Some(p) = self.calendar_preview.clone() else {
            return;
        };
        if !self.live_allowed()
            || self.current().archived
            || p.bot != self.active_bot_id()
            || p.chat != self.current().id
            || p.input != self.calendar_dates.text
            || p.offset_input != self.calendar_offset.text
            || p.briefing != self.calendar_briefing
            || (!p.briefing && p.task != self.calendar_task.text.trim())
        {
            self.calendar_notice = Some("Calendar draft changed; preview again.".into());
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.calendar_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .save_calendar(&p, crate::runs::unix_now() as i64)
                .is_ok()
            {
                self.calendar_preview = None;
                "Reviewed dates saved. No external operation approved."
            } else {
                "Schedule rejected: dates changed/passed, duplicate briefing, or capacity."
            }
            .into(),
        );
        self.refresh_runs();
    }
    fn poll_briefings(&mut self) -> bool {
        if !self.live_allowed()
            || self.dirty
            || self.storage_blocked
            || self.briefing_poll_at.is_some_and(|t| Instant::now() < t)
        {
            return false;
        }
        self.briefing_poll_at = Some(Instant::now() + Duration::from_secs(60));
        let bot = self.active_bot_id();
        match self
            .store
            .as_mut()
            .unwrap()
            .tick_briefing(bot, crate::runs::unix_now() as i64)
        {
            Ok(true) => {
                self.refresh_calendar();
                self.calendar_notice = Some("A scheduled local briefing is ready in Inbox.".into());
                true
            }
            Ok(false) => {
                let old = (
                    self.scheduled_briefings.clone(),
                    self.recurring_briefings.clone(),
                );
                self.refresh_calendar();
                old != (
                    self.scheduled_briefings.clone(),
                    self.recurring_briefings.clone(),
                )
            }
            Err(_) => {
                self.calendar_notice =
                    Some("Local briefing generation pending; storage unavailable.".into());
                true
            }
        }
    }
    pub fn review_briefing_policy(&mut self, b: &crate::calendar_plan::RecurringBriefing) {
        self.briefing_policy_review = None;
        if !self.live_allowed()
            || self.current().archived
            || b.bot != self.active_bot_id()
            || b.chat != self.current().id
        {
            return;
        }
        self.briefing_policy_review = crate::calendar_plan::review_policy(
            self.store.as_ref().unwrap().connection(),
            b.bot,
            b.chat,
            b,
            crate::runs::unix_now() as i64,
        )
        .ok();
        if self.briefing_policy_review.is_none() {
            self.calendar_notice =
                Some("Briefing changed, paused globally or unavailable; review again.".into());
        }
    }
    pub fn apply_briefing_policy(&mut self) {
        let Some(r) = self.briefing_policy_review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.current().archived
            || r.briefing.bot != self.active_bot_id()
            || r.briefing.chat != self.current().id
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
                crate::calendar_plan::apply_policy(
                    tx,
                    r.briefing.bot,
                    r.briefing.chat,
                    &r,
                    crate::runs::unix_now() as i64,
                )
            })
            .is_ok();
        self.calendar_notice = Some(
            if ok {
                "Reviewed briefing policy updated; missed paused dates not replayed."
            } else {
                "Briefing changed or review expired; no change."
            }
            .into(),
        );
        self.refresh_calendar();
    }
    pub fn cancel_recurring_briefing(&mut self, b: &crate::calendar_plan::RecurringBriefing) {
        if !self.live_allowed() || b.bot != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.calendar_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .cancel_recurring_briefing(b.bot, b)
                .is_ok()
            {
                "Recurring briefing cancelled; latest snapshot retained."
            } else {
                "Briefing changed; refresh Inbox."
            }
            .into(),
        );
        self.refresh_calendar();
    }
    pub fn cancel_briefing(&mut self, b: &crate::calendar_plan::Briefing) {
        if !self.live_allowed() || b.bot != self.active_bot_id() {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.calendar_notice = Some(
            if self
                .store
                .as_mut()
                .unwrap()
                .cancel_briefing(b.bot, b)
                .is_ok()
            {
                "Briefing cancelled."
            } else {
                "Briefing changed; reopen Inbox."
            }
            .into(),
        );
        self.refresh_calendar();
    }
    pub fn start_schedule_edit(&mut self, expected: &crate::schedule::Schedule) {
        if !self.live_allowed()
            || self.active_bot_id() != expected.bot
            || !matches!(expected.status.as_str(), "pending" | "paused")
        {
            return;
        }
        let op = match expected.operation {
            crate::runs::Operation::DraftNote => "note",
            crate::runs::Operation::DraftChecklist => "checklist",
            crate::runs::Operation::Reason => "reason",
            _ => return,
        };
        self.discard_schedule_edit();
        // Cached labels are presentation only: a cold or stale cache must
        // never downgrade a named rule to the ordinary interval editor.
        let labels = match self
            .store
            .as_ref()
            .unwrap()
            .schedule_cron_labels(expected.bot)
        {
            Ok(labels) => labels,
            Err(_) => {
                self.run_error = Some("Schedule rule unavailable; no edit prepared.".into());
                return;
            }
        };
        self.schedule_cron_labels = labels;
        if let Some((_, raw)) = self
            .schedule_cron_labels
            .iter()
            .find(|(id, _)| *id == expected.id)
        {
            if self.current().id != expected.chat || self.current().archived {
                return;
            }
            let Ok(rule) = serde_json::from_str::<crate::schedule_cron::Rule>(raw) else {
                self.run_error = Some("Named cron rule unavailable; no edit prepared.".into());
                return;
            };
            let fold = match rule.fold {
                crate::schedule_cron::Fold::Earlier => "earlier",
                crate::schedule_cron::Fold::Later => "later",
            };
            self.schedule_edit_text.replace_text(format!(
                "{} | {} | {} | {op}: {}",
                rule.expression, rule.zone, fold, expected.payload
            ));
            self.cron_edit_raw = Some(raw.clone());
            self.schedule_edit = Some(expected.clone());
            self.run_error = None;
            return;
        }
        let delay = expected
            .interval
            .unwrap_or_else(|| expected.due.saturating_sub(crate::runs::unix_now()).max(1));
        self.schedule_edit_text
            .replace_text(format!("{delay} {op}: {}", expected.payload));
        self.schedule_edit_recurring = expected.interval.is_some();
        self.schedule_edit = Some(expected.clone());
        self.run_error = None;
    }
    pub fn discard_schedule_edit(&mut self) {
        self.schedule_lifecycle = Default::default();
        self.schedule_edit = None;
        self.cron_edit_raw = None;
        self.cron_edit_review = None;
        self.schedule_edit_text.replace_text("");
    }
    pub fn review_cron_edit(&mut self) {
        self.cron_edit_review = None;
        let (Some(expected), Some(old)) =
            (self.schedule_edit.as_ref(), self.cron_edit_raw.as_ref())
        else {
            return;
        };
        if !self.live_allowed()
            || self.current().archived
            || self.current().id != expected.chat
            || self.active_bot_id() != expected.bot
        {
            return;
        }
        match crate::schedule::prepare_cron_edit(
            self.store.as_ref().unwrap().connection(),
            expected.bot,
            expected.chat,
            expected,
            old,
            &self.schedule_edit_text.text,
            crate::runs::unix_now(),
        ) {
            Ok(r) => {
                self.cron_edit_review = Some(r);
                self.run_error = None;
            }
            Err(_) => self.run_error = Some(
                "Named cron edit unavailable: invalid rule, due or changed scope. Reopen review."
                    .into(),
            ),
        }
    }
    pub fn save_schedule_edit(&mut self) {
        self.schedule_lifecycle = Default::default();
        let Some(expected) = self.schedule_edit.clone() else {
            return;
        };
        if !self.live_allowed() || self.active_bot_id() != expected.bot {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let result = if self.cron_edit_raw.is_some() {
            if self.current().archived || self.current().id != expected.chat {
                return;
            }
            let Some(review) = self.cron_edit_review.as_ref() else {
                return;
            };
            self.store.as_mut().unwrap().confirm_cron_edit(
                expected.bot,
                expected.chat,
                review,
                &self.schedule_edit_text.text,
            )
        } else {
            self.store.as_mut().unwrap().edit_schedule(
                expected.bot,
                &expected,
                &self.schedule_edit_text.text,
                self.schedule_edit_recurring,
            )
        };
        if result.is_ok() {
            self.discard_schedule_edit();
        }
        self.run_error = result.err().map(|_| {
            "Schedule changed, is due, or is unavailable. Reopen the schedule before editing."
                .into()
        });
        self.refresh_runs();
    }
    fn schedule_lifecycle_allowed(&self, s: &crate::schedule::Schedule) -> bool {
        self.live_allowed()
            && (self.section.is_none() || self.section == Some(Section::Search))
            && (self.show_activity || self.mobile_pane == MobilePane::Activity)
            && self.activity_tab == 1
            && self.active_bot_id() == s.bot
            && self.current().id == s.chat
            && !self.current().archived
            && self.schedules.contains(s)
    }
    pub fn inspect_schedule_lifecycle(&mut self, s: &crate::schedule::Schedule) {
        if !self.schedule_lifecycle_allowed(s) {
            return;
        }
        self.schedule_lifecycle = Default::default();
        self.schedule_lifecycle.history = self.store.as_ref().and_then(|st| {
            crate::schedule::lifecycle_history(st.connection(), s.bot, s.chat, s).ok()
        });
        if self.schedule_lifecycle.history.is_none() {
            self.schedule_lifecycle.notice = Some("Schedule lifecycle history unavailable.".into());
        }
    }
    pub fn review_schedule_lifecycle(
        &mut self,
        s: &crate::schedule::Schedule,
        action: crate::schedule::LifecycleAction,
    ) {
        if !self.schedule_lifecycle_allowed(s) {
            return;
        }
        self.schedule_lifecycle = Default::default();
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let r = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::schedule::prepare_lifecycle(
                tx,
                s.bot,
                s.chat,
                s,
                action,
                crate::runs::unix_now(),
            )
        });
        self.schedule_lifecycle.review = r.ok();
        if self.schedule_lifecycle.review.is_none() {
            self.schedule_lifecycle.notice = Some(
                "Exact schedule review unavailable; check current scope, due time and status."
                    .into(),
            );
        }
    }
    pub fn confirm_schedule_lifecycle(&mut self, r: &crate::schedule::LifecycleReview) {
        if self.schedule_lifecycle.review.as_ref() != Some(r)
            || !self.schedule_lifecycle_allowed(&r.evidence.schedule)
        {
            return;
        }
        let r = self.schedule_lifecycle.review.take().unwrap();
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let s = &r.evidence.schedule;
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::schedule::confirm_lifecycle(tx, s.bot, s.chat, &r, crate::runs::unix_now())
        });
        self.refresh_runs();
        self.schedule_lifecycle = Default::default();
        if result.is_ok() {
            if let Some(current) = self.schedules.iter().find(|v| v.id == s.id).cloned() {
                self.inspect_schedule_lifecycle(&current);
            }
        }
        self.schedule_lifecycle.notice = Some(
            if result.is_ok() {
                "Reviewed schedule change recorded; no dispatch authorized."
            } else {
                "Exact schedule evidence changed or review expired; review again."
            }
            .into(),
        );
    }
    pub fn discard_schedule_lifecycle(&mut self) {
        self.schedule_lifecycle = Default::default();
    }
    pub fn cancel_schedule(&mut self, id: i64) {
        let bot = self.active_bot_id();
        let result = self
            .store
            .as_mut()
            .ok_or(())
            .and_then(|s| s.cancel_schedule(bot, id).map_err(|_| ()));
        self.run_error = result
            .err()
            .map(|_| "Schedule already changed or is unavailable.".into());
        self.refresh_runs();
    }
    pub fn pause_schedule(&mut self, id: i64, pause: bool) {
        let bot = self.active_bot_id();
        let result = self
            .store
            .as_mut()
            .ok_or(())
            .and_then(|s| s.pause_schedule(bot, id, pause).map_err(|_| ()));
        self.run_error = result
            .err()
            .map(|_| "Schedule changed or is unavailable.".into());
        self.refresh_runs();
    }
    pub(crate) fn dispatch_is_paused(&self) -> bool {
        self.live_allowed()
            && self
                .store
                .as_ref()
                .is_none_or(|s| s.dispatch_pause().map_or(true, |p| p.paused))
    }
    fn stop_local_streams(&mut self) {
        self.clear_milestone_stop();
        self.local_routines.clear_replacement();
        self.profile_fixture.history_scope = None;
        self.intelligence.grant_inventory_scope = None;
        self.library_read_policy_review = None;
        self.job_match_inspection = None;
        self.dashboard_refresh_review = None;
        self.dashboard_refresh_history = None;
        self.local_routines.preview = None;
        self.stop_gmail_local();
        self.calendar_read.preview = None;
        self.calendar_read.connector.stop();
        self.external_job_review.preview = None;
        self.hold_profile_fixture();
        self.hold_local_ats_on_pause();
        self.finish(Err("Response stopped by workspace pause.".into()));
        if self.computer_live.is_some() {
            self.stop_computer_live();
        }
        for p in &mut self.pending_runs {
            if p.stream.take().is_some() {
                p.uncertain = true;
                p.outcome = Some(Err(
                    "Workspace paused; dispatched outcome may be unknown.".into()
                ));
            }
        }
    }
    pub fn clear_milestone_stop(&mut self) {
        self.milestone_stop = Default::default();
        self.milestone_stop_until = None;
        self.milestone_stop_history = None;
    }
    fn milestone_stop_allowed(&self, t: &crate::local_event_trigger::Trigger) -> bool {
        self.live_allowed()
            && self.section == Some(Section::Goals)
            && !self.current().archived
            && self.current().id == t.chat
            && self.active_bot_id() == t.bot
            && self.milestone_triggers.contains(t)
    }
    pub fn review_milestone_stop(&mut self, t: &crate::local_event_trigger::Trigger) {
        self.clear_milestone_stop();
        if !self.milestone_stop_allowed(t) {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::local_event_trigger::preview_stop(
                tx,
                t.bot,
                t.chat,
                t,
                crate::runs::unix_now() as i64,
            )
        });
        self.milestone_stop.review = result.ok();
        self.milestone_stop_until = self
            .milestone_stop
            .review
            .as_ref()
            .map(|_| Instant::now() + Duration::from_secs(300));
        if self.milestone_stop.review.is_none() {
            self.personal_error = Some("Exact milestone stop evidence unavailable.".into());
        }
    }
    pub fn confirm_milestone_stop(&mut self, nonce: &str) {
        if !self
            .milestone_stop
            .review
            .as_ref()
            .is_some_and(|r| r.nonce == nonce)
        {
            return;
        }
        let r = self.milestone_stop.review.take().unwrap();
        if !self
            .milestone_stop_until
            .take()
            .is_some_and(|until| Instant::now() < until)
            || !self.milestone_stop_allowed(&r.evidence.trigger)
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let t = &r.evidence.trigger;
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::local_event_trigger::confirm_stop(
                tx,
                t.bot,
                t.chat,
                &r,
                nonce,
                crate::runs::unix_now() as i64,
            )
        });
        self.refresh_milestone_triggers();
        self.refresh_runs();
        if result.is_ok() {
            if let Some(t) = self
                .milestone_triggers
                .iter()
                .find(|v| v.id == t.id)
                .cloned()
            {
                self.inspect_milestone_stop(&t);
            }
        }
        self.personal_error = Some(
            if result.is_ok() {
                "Milestone trigger permanently stopped; prior effects are not recalled."
            } else {
                "Exact trigger evidence changed or expired."
            }
            .into(),
        );
    }
    pub fn inspect_milestone_stop(&mut self, t: &crate::local_event_trigger::Trigger) {
        self.milestone_stop_history = None;
        if !self.milestone_stop_allowed(t) {
            return;
        }
        match crate::local_event_trigger::stop_receipt(
            self.store.as_ref().unwrap().connection(),
            t.bot,
            t.chat,
            t.id,
        ) {
            Ok(r) => match crate::local_event_trigger::stop_origin(
                self.store.as_ref().unwrap().connection(),
                t.bot,
                t.chat,
                t.id,
            ) {
                Ok(origin) => self.milestone_stop_history = Some((t.bot, t.chat, t.id, r, origin)),
                Err(_) => {
                    self.personal_error = Some("Milestone stop provenance unavailable.".into())
                }
            },
            Err(_) => self.personal_error = Some("Milestone stop receipt unavailable.".into()),
        }
    }
    pub fn clear_dispatch_review(&mut self) {
        self.dispatch_resume_review = None;
        self.dispatch_history = None;
    }
    fn dispatch_review_allowed(&self) -> bool {
        self.live_allowed()
            && (self.section.is_none() || self.section == Some(Section::Search))
            && (self.show_activity || self.mobile_pane == MobilePane::Activity)
            && self.activity_tab == 1
            && !self.current().archived
    }
    pub fn toggle_dispatch_pause(&mut self) {
        if !self.live_allowed() {
            return;
        }
        self.clear_dispatch_review();
        let Some(expected) = self.dispatch_pause else {
            return;
        };
        let bot = self.active_bot_id();
        let chat = self.current().id;
        if expected.paused {
            if !self.dispatch_review_allowed() {
                return;
            }
            self.dispatch_resume_review = crate::dispatch_pause::preview_resume(
                self.store.as_ref().unwrap().connection(),
                bot,
                chat,
                expected,
            )
            .ok();
            if self.dispatch_resume_review.is_none() {
                self.run_error =
                    Some("Exact resume review unavailable. Workspace remains paused.".into());
            }
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            self.stop_local_streams();
            self.run_error =
                Some("Local streams stopped; durable workspace pause not confirmed.".into());
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| crate::dispatch_pause::pause_now(tx, expected, bot, chat));
        self.dispatch_pause = self.store.as_ref().unwrap().dispatch_pause().ok();
        self.stop_local_streams();
        self.run_error=Some(match result {
            Ok(true)=>"Workspace dispatch paused. Existing external effects may be unknown.",
            Ok(false)=>"Workspace dispatch paused; supplemental receipt unavailable. Prior history may be incomplete.",
            Err(_)=>"Local streams stopped; durable pause update rejected or unavailable.",
        }.into());
    }
    pub fn confirm_dispatch_resume(&mut self, nonce: &str) {
        if !self
            .dispatch_resume_review
            .as_ref()
            .is_some_and(|r| r.nonce == nonce)
        {
            return;
        }
        let r = self.dispatch_resume_review.take().unwrap();
        if !self.dispatch_review_allowed()
            || r.bot != self.active_bot_id()
            || r.chat != self.current().id
            || r.expired()
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::dispatch_pause::resume_reviewed(tx, r.bot, r.chat, &r, nonce)
        });
        self.dispatch_pause = self.store.as_ref().unwrap().dispatch_pause().ok();
        if self.dispatch_pause.is_none_or(|p| p.paused) {
            self.stop_local_streams();
        }
        self.run_error=Some(if result.is_ok(){"Workspace resumed. Existing exact approvals and claim fences still apply; no new authority."}else{"Resume rejected; current evidence changed or unavailable. Review again."}.into());
    }
    pub fn inspect_dispatch_history(&mut self) {
        self.dispatch_history = None;
        if !self.dispatch_review_allowed() {
            return;
        }
        match crate::dispatch_pause::history(self.store.as_ref().unwrap().connection()) {
            Ok(rows) => self.dispatch_history = Some(rows),
            Err(_) => self.run_error = Some("Workspace pause history unavailable.".into()),
        }
    }
    fn refresh_scheduler_presence(&mut self) -> bool {
        let old = (self.scheduler_presence, self.scheduler_recent);
        self.scheduler_presence = self
            .store
            .as_ref()
            .and_then(|s| s.scheduler_presence().ok())
            .flatten();
        self.scheduler_recent = self
            .scheduler_presence
            .is_some_and(|p| p.recent(crate::runs::unix_now() as i64));
        old != (self.scheduler_presence, self.scheduler_recent)
    }
    fn poll_schedules(&mut self) -> bool {
        if !self.live_allowed()
            || self.dirty
            || self.storage_blocked
            || self.schedule_poll_at.is_some_and(|at| Instant::now() < at)
        {
            return false;
        }
        self.schedule_poll_at = Some(Instant::now() + Duration::from_secs(2));
        let worker_changed = self.refresh_scheduler_presence();
        let old_local = self.local_routines.rows.clone();
        let old_history = self.local_routines.history.clone();
        self.refresh_local_routines();
        let local_changed =
            old_local != self.local_routines.rows || old_history != self.local_routines.history;
        let before = self.dispatch_pause;
        self.dispatch_pause = self.store.as_ref().and_then(|s| s.dispatch_pause().ok());
        if before != self.dispatch_pause {
            self.clear_dispatch_review();
            if self.dispatch_pause.is_none_or(|p| p.paused) {
                self.stop_local_streams();
            }
            return true;
        }
        let store = self.store.as_mut().unwrap();
        if store.tick_schedule().is_err() {
            self.run_error = Some("Scheduled proposal pending; retrying storage.".into());
            return true;
        }
        let queued = match store.tick_team_auto() {
            Ok(n) => n,
            Err(_) => {
                self.run_error = Some(
                    "Automatic batch proposal check failed; no new batch tasks queued.".into(),
                );
                return true;
            }
        };
        let Ok(schedules) = store.schedules() else {
            return false;
        };
        if schedules.valid == self.schedules && schedules.unreadable == self.unreadable_schedules {
            if queued > 0 {
                self.refresh_runs();
                return true;
            }
            // Refresh only if a batch changed (e.g. automatically paused).
            let old = self.team_batches.clone();
            self.refresh_registry();
            return worker_changed || local_changed || old != self.team_batches;
        }
        let ready = schedules.valid.iter().any(|s| {
            s.bot == self.active_bot_id()
                && s.run.is_some()
                && self
                    .schedules
                    .iter()
                    .find(|old| old.id == s.id)
                    .is_none_or(|old| old.run != s.run)
        });
        self.refresh_runs();
        if ready {
            self.notice = Some((
                self.current().id,
                "A scheduled proposal is ready for review in Activity.".into(),
            ));
        }
        true
    }
    fn propose_run(
        &mut self,
        operation: crate::runs::Operation,
        payload: &str,
        command: &str,
    ) -> bool {
        self.show_activity = true;
        self.activity_tab = 1;
        self.mobile_pane = MobilePane::Activity;
        if operation.is_tool() && !self.live_allowed() {
            self.run_error = Some("Tools require a saved workspace; demo remains offline.".into());
            return false;
        }
        // Save the exact draft snapshot, then consume it atomically with the proposal.
        self.mark_dirty();
        self.checkpoint();
        if self.dirty || self.storage_blocked || self.store.is_none() {
            self.run_error = Some("A saved workspace is required for durable execution.".into());
            return false;
        }
        let bot = self.active_bot_id();
        let chat = self.current().id;
        let result = self
            .store
            .as_mut()
            .unwrap()
            .propose_run(bot, chat, operation, payload, command);
        self.show_activity = true;
        self.activity_tab = 1;
        self.mobile_pane = MobilePane::Activity;
        self.run_error = if result.is_err() {
            Some(if command.starts_with("/resume-extract ") {
                "Choose an available selected resume, saved workspace and authorized ChatGPT plan/model. No resume sent.".into()
            } else if crate::suggestions::is_command(command) {
                "Could not prepare suggestions. Use a saved workspace, a completed discovery from this conversation, selected tool names and a task within the 4096-byte prompt limit.".into()
            } else {
                "Could not create proposal. Check the operation, destination, agent ownership and 4096-byte payload limit.".into()
            })
        } else {
            None
        };
        if result.is_ok() {
            self.conversations[self.active].draft.replace_text("");
        }
        self.refresh_runs();
        result.is_ok()
    }
    pub fn save_source_records(&mut self, run: &crate::runs::Run) {
        if !self.live_allowed() || self.active_bot_id() != run.bot {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let bot = self.active_bot_id();
        match self.store.as_mut().unwrap().save_source(bot,run){
            Ok(count)=>{
                self.run_error=None;
                self.notice=Some((self.current().id,format!("Saved {count} source observations. Browse them in Library. No application submitted.")));
            },
            Err(_)=>self.run_error=Some("Source cannot be saved: invalid, stale, already saved, too large or unavailable. No partial records imported.".into()),
        }
        self.refresh_runs();
    }
    pub fn review_suggestions(&mut self, parent: &crate::runs::Run) {
        if !self.live_allowed() || parent.bot != self.active_bot_id() {
            return;
        }
        // Current UI edits and context must be durable before revalidation.
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        let bot = self.active_bot_id();
        match self.store.as_mut().unwrap().expand_suggestions(bot,parent){
            Ok(ids)=>{
                self.run_error=None;
                self.notice=Some((self.current().id,if ids.is_empty(){"The model suggested no actions. Nothing was queued.".into()}else{format!("{} suggested actions await individual approval. Nothing has been executed.",ids.len())}));
            }
            Err(_)=>self.run_error=Some("Suggestions are invalid, stale, already reviewed or unavailable. No new action was authorized.".into()),
        }
        self.refresh_runs();
    }
    pub fn export_run_result(&mut self, snapshot: &crate::runs::Run, path: &std::path::Path) {
        let same = self.live_allowed()
            && snapshot.bot == self.active_bot_id()
            && self.runs.iter().any(|r| r == snapshot);
        if !same || snapshot.status != crate::runs::Status::Completed {
            self.run_error =
                Some("Export no longer belongs to the selected agent; no file written.".into());
            return;
        }
        self.run_error = match snapshot.result.as_deref() {
            Some(body) => crate::tools::export_new(path, body).err(),
            None => Some("No complete result to export.".into()),
        };
        if self.run_error.is_none() {
            self.notice = Some((self.current().id, "Result exported as a new file.".into()));
        }
    }
    pub fn decide_run(&mut self, run: &crate::runs::Run, decision: crate::runs::Decision) {
        let bot = self.active_bot_id();
        let result = self
            .store
            .as_mut()
            .ok_or(())
            .and_then(|s| s.decide_run(bot, run, decision).map_err(|_| ()));
        self.run_error = if result.is_err() {
            Some("Approval changed or is unavailable. Review the current run.".into())
        } else {
            None
        };
        self.refresh_runs();
        if let Some(wake) = &self.wake {
            wake();
        }
    }
    fn run_wake_after(&mut self, delay: Duration) {
        self.run_retry_at = Some(Instant::now() + delay);
        if let Some(wake) = self.wake.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                wake();
            });
        }
    }
    pub fn review_worker_reconciliation(&mut self, q: &crate::backend_worker::Quarantine) {
        if !self.live_allowed()
            || q.owner != self.active_bot_id()
            || !self.worker_quarantines.contains(q)
        {
            return;
        }
        self.worker_reconcile_review = Some(q.clone());
        self.worker_stop_evidence.replace_text("");
    }
    pub fn confirm_worker_stopped(&mut self) {
        let Some(q) = self.worker_reconcile_review.clone() else {
            return;
        };
        if !self.live_allowed()
            || q.owner != self.active_bot_id()
            || !self.worker_quarantines.contains(&q)
            || self.pending_runs.iter().any(|p| p.id == q.run)
        {
            return;
        }
        self.checkpoint();
        if self.dirty || self.storage_blocked {
            return;
        }
        self.run_error=Some(if self.store.as_mut().unwrap().reconcile_worker(q.owner,&q,true,self.worker_stop_evidence.text.trim()).is_ok(){self.worker_reconcile_review=None;"Capacity released after owner-confirmed stop. Original outcome remains unknown; no retry."}else{"Reconciliation rejected: changed evidence or missing confirmation."}.into());
        self.refresh_runs();
    }
    fn agent_stream_binding(&self, owner: i64) -> Option<String> {
        self.pending
            .as_ref()
            .filter(|p| p.scope.owner == owner)
            .map(|p| {
                crate::library::digest(
                    serde_json::to_string(&(p.chat, &p.generation, owner))
                        .unwrap()
                        .as_bytes(),
                )
            })
    }
    pub fn review_agent_stop(&mut self) {
        self.agent_stop = Default::default();
        self.agent_stop.owner = Some(self.active_bot_id());
        self.agent_stop.chat = Some(self.current().id);
        if !self.live_allowed() || self.current().archived {
            self.agent_stop.notice = Some("Exact stop review unavailable in this scope.".into());
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            self.agent_stop.notice =
                Some("Exact stop review unavailable; storage not ready.".into());
            return;
        }
        let owner = self.active_bot_id();
        let chat = self.current().id;
        let stream = self.agent_stream_binding(owner);
        match self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::agent_stop::prepare(tx, owner, chat, stream, crate::runs::unix_now())
        }) {
            Ok(r) => self.agent_stop.review = Some(r),
            Err(_) => {
                self.agent_stop.notice =
                    Some("No current work, or exact stop review unavailable.".into())
            }
        }
        self.agent_stop.history =
            crate::agent_stop::history(self.store.as_ref().unwrap().connection(), owner)
                .unwrap_or_default();
    }
    pub fn discard_agent_stop(&mut self) {
        let Some(r) = self.agent_stop.review.take() else {
            return;
        };
        self.agent_stop.owner = Some(r.owner);
        self.agent_stop.chat = Some(r.chat);
        self.agent_stop.notice = None;
        if self.active_bot_id() == r.owner {
            if let Some(store) = self.store.as_mut() {
                let _ = store
                    .intelligence_write(|tx| crate::agent_stop::discard(tx, r.owner, &r.nonce));
            }
        }
    }
    pub fn confirm_agent_stop(&mut self, nonce: &str) {
        let Some(r) = self.agent_stop.review.clone().filter(|r| r.nonce == nonce) else {
            return;
        };
        if !self.live_allowed()
            || self.current().archived
            || self.active_bot_id() != r.owner
            || self.current().id != r.chat
        {
            // Scope moved: the review is stale and must not stay confirmable.
            self.agent_stop = Default::default();
            self.agent_stop.owner = Some(self.active_bot_id());
            self.agent_stop.chat = Some(self.current().id);
            self.agent_stop.notice =
                Some("Stop review discarded: scope changed. Review again.".into());
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            self.agent_stop.notice =
                Some("Stop not applied; storage not ready. Review again.".into());
            return;
        }
        let stream = self.agent_stream_binding(r.owner);
        match self.store.as_mut().unwrap().intelligence_write(|tx| {
            crate::agent_stop::confirm(
                tx,
                r.owner,
                r.chat,
                &r,
                nonce,
                stream,
                crate::runs::unix_now(),
            )
        }) {
            Ok(_) => {
                if r.stream.is_some() {
                    self.pending.take();
                }
                self.pending_runs
                    .retain(|p| !r.targets.iter().any(|t| t.id == p.id));
                self.agent_stop.review = None;
                self.agent_stop.owner = Some(r.owner);
                self.agent_stop.chat = Some(r.chat);
                self.agent_stop.notice=Some("Exact selected-agent work cancelled or stop requested. Running outcomes remain unknown; no automatic replay. Other agents and future policies remain unchanged.".into());
                self.refresh_runs();
                self.agent_stop.history =
                    crate::agent_stop::history(self.store.as_ref().unwrap().connection(), r.owner)
                        .unwrap_or_default();
            }
            Err(_) => {
                // Rejected = stale/foreign/expired: clear it so the same
                // review cannot be retried; focus returns to Review.
                self.agent_stop.review = None;
                self.agent_stop.owner = Some(r.owner);
                self.agent_stop.chat = Some(r.chat);
                self.agent_stop.notice =
                    Some("Stop rejected: scope, work or review changed. Review again.".into())
            }
        }
    }
    pub fn can_stop_run(&self, id: i64) -> bool {
        self.pending_runs
            .iter()
            .any(|p| p.id == id && p.stream.is_some())
    }
    pub fn stop_run(&mut self, id: i64) {
        if self
            .runs
            .iter()
            .any(|r| r.id == id && r.bot == self.active_bot_id())
            && let Some(p) = self
                .pending_runs
                .iter_mut()
                .find(|p| p.id == id && p.stream.is_some())
        {
            if let Some(store) = &mut self.store {
                let _ = store.cancel_worker(
                    self.runs
                        .iter()
                        .find(|r| r.id == id)
                        .map(|r| r.bot)
                        .unwrap_or(-1),
                    id,
                );
            }
            p.stream.take();
            p.uncertain = true;
            p.outcome = Some(Err(
                "Stopped by user; provider usage may have occurred; external effects may be unknown.".into(),
            ));
            if let Some(wake) = &self.wake {
                wake();
            }
        }
    }
    fn poll_run_stream(&mut self) -> bool {
        let mut changed = false;
        // Bound lease writes independently of rendering/event rate. The final
        // receipt still rechecks authority transactionally, including cancellation.
        for p in &mut self.pending_runs {
            if p.outcome.is_some() || Instant::now() < p.next_heartbeat {
                continue;
            }
            p.next_heartbeat = Instant::now() + Duration::from_secs(2);
            if !self
                .store
                .as_mut()
                .is_some_and(|s| s.heartbeat_run(p.id, &p.claim).unwrap_or(false))
            {
                p.stream.take();
                p.uncertain = true;
                p.outcome = Some(Err(
                    "Worker authority lost; outcome unknown. Review before new work.".into(),
                ));
            } else if let Some(wake) = self.wake.clone() {
                // One timer per live lease per interval, not per frame or delta.
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    wake();
                });
            }
        }
        // Drain every independent stream, even while storage is locked.
        for p in &mut self.pending_runs {
            if p.outcome.is_some() {
                continue;
            }
            if let Some(stream) = &p.stream {
                loop {
                    match stream.events.try_recv() {
                        Ok(Event::Delta(text)) => {
                            if p.text.len().saturating_add(text.len()) > 2 * 1024 * 1024 {
                                p.uncertain = stream.may_have_dispatched();
                                p.outcome = Some(Err("Run output exceeded local bound.".into()));
                                break;
                            }
                            p.text.push_str(&text);
                        }
                        Ok(Event::Done(result)) => {
                            p.uncertain = result.is_err() && stream.uncertain_failure();
                            p.outcome = Some(result.map(|_| std::mem::take(&mut p.text)));
                            break;
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            p.uncertain = stream.may_have_dispatched();
                            p.outcome=Some(Err("Execution worker stopped unexpectedly; external outcome is unknown.".into()));
                            break;
                        }
                    }
                }
            }
            if p.outcome.is_some() {
                if let Some(o) = &mut p.observation {
                    o.elapsed_ms = p.started.elapsed().as_millis().min(86_400_000) as u64;
                }
                p.stream.take();
            }
        }
        if self.run_retry_at.is_some_and(|at| Instant::now() < at) {
            return false;
        }
        let mut i = 0;
        while i < self.pending_runs.len() {
            let p = &self.pending_runs[i];
            let Some(outcome) = &p.outcome else {
                i += 1;
                continue;
            };
            match self.store.as_mut().map(|s| {
                s.finish_run_observed(p.id, &p.claim, outcome, p.uncertain, p.observation.as_ref())
            }) {
                Some(Ok(saved)) => {
                    self.pending_runs.remove(i);
                    self.run_retry_at = None;
                    if !saved {
                        self.run_error =
                            Some("Run ownership expired; late result was not saved.".into());
                    }
                    changed = true;
                }
                _ => {
                    self.run_error = Some("Execution result is unsaved; retrying storage.".into());
                    self.run_wake_after(Duration::from_millis(750));
                    break;
                }
            }
        }
        if changed {
            self.refresh_runs();
            if let Some(wake) = &self.wake {
                wake();
            }
        }
        changed
    }
    fn poll_runs(&mut self) -> bool {
        if !self.runs.iter().any(|r| {
            matches!(
                r.status,
                crate::runs::Status::Approved | crate::runs::Status::Running
            )
        }) || self.dirty
            || self.storage_blocked
            || self.pending.is_some()
            || self.pending_runs.len() >= 2
            || self.auth_busy()
            || self.run_retry_at.is_some_and(|at| Instant::now() < at)
        {
            return false;
        }
        self.run_retry_at = None;
        let result = self.store.as_mut().map(|s| s.execute_parallel_run());
        match result {
            Some(Ok(crate::runs::Execution::Changed)) => {
                self.run_error = None;
                self.refresh_runs();
                if let Some(wake) = &self.wake {
                    wake();
                }
                true
            }
            Some(Ok(crate::runs::Execution::Tool { run, claim })) => {
                let (stream, outcome) = match crate::services::provider::start_tool(
                    run.operation,
                    run.payload,
                    self.wake.clone(),
                ) {
                    Ok(stream) => (Some(stream), None),
                    Err(e) => (None, Some(Err(e))),
                };
                self.pending_runs.push(PendingRun {
                    started: Instant::now(),
                    observation: None,
                    next_heartbeat: Instant::now(),
                    id: run.id,
                    claim,
                    stream,
                    text: String::new(),
                    outcome,
                    uncertain: false,
                });
                self.refresh_runs();
                if let Some(wake) = &self.wake {
                    wake();
                }
                true
            }
            Some(Ok(crate::runs::Execution::Reason { run, claim })) => {
                let context = run.context.as_ref().expect("validated reasoning context");
                let mut history = vec![Message::new(
                    Role::User,
                    if let Some(text) = &context.resume_data {
                        crate::resume_review::user_prompt(text)
                    } else {
                        crate::personal::contextual_prompt(&context.personal_data, &run.payload)
                    },
                )];
                if !context.memory_data.is_empty() {
                    history.insert(0, Message::new(Role::User, &context.memory_data));
                }
                let offline = ProviderConfig::default();
                let provider = if self.live_allowed() {
                    &context.provider
                } else {
                    &offline
                };
                let started = Instant::now();
                let actual_provider = provider.clone();
                let completion = provider.start(&history, &context.instructions, self.wake.clone());
                let (stream, outcome) = match completion {
                    Ok(Completion::Immediate(m)) => (None, Some(Ok(m.body))),
                    Ok(Completion::Streaming(s)) => (Some(s), None),
                    Err(e) => (None, Some(Err(e))),
                };
                let observation = Some(crate::benchmark_store::Observation {
                    provider: actual_provider,
                    elapsed_ms: 0,
                    streamed: stream.is_some(),
                });
                self.pending_runs.push(PendingRun {
                    started,
                    observation,
                    next_heartbeat: Instant::now(),
                    id: run.id,
                    claim,
                    stream,
                    text: String::new(),
                    outcome,
                    uncertain: false,
                });
                self.refresh_runs();
                if let Some(wake) = &self.wake {
                    wake();
                }
                true
            }
            Some(Ok(crate::runs::Execution::Idle)) => {
                self.refresh_runs();
                if self
                    .runs
                    .iter()
                    .any(|r| r.status == crate::runs::Status::Running)
                {
                    self.run_wake_after(Duration::from_secs(2));
                }
                true
            }
            Some(Err(_)) => {
                self.run_error =
                    Some("Run remains queued; storage unavailable. Retrying automatically.".into());
                self.run_wake_after(Duration::from_millis(750));
                true
            }
            None => false,
        }
    }

    pub fn send(&mut self, prompt: &str) -> bool {
        let prompt = prompt.trim();
        if prompt.is_empty() || self.busy() {
            return false;
        }
        let conversation = &mut self.conversations[self.active];
        if conversation.messages.is_empty() && !conversation.named {
            conversation.title = prompt
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(120)
                .collect();
        }
        let mut message = Message::new(Role::User, prompt);
        message.reply_to = conversation.reply_to.take();
        conversation.messages.push(message);
        conversation.record_message_activity();
        self.mark_dirty();
        self.retry_inner(false);
        true
    }

    // Resolve from the conversation owner, never from the currently visible profile or
    // another bot. Only the selected conversation and that bot's instructions are sent.
    fn provider_context(&self) -> Result<(&[Message], &str), String> {
        let conversation = self.current();
        let bot = self
            .bots
            .iter()
            .find(|bot| bot.id == conversation.bot_id)
            .ok_or("This conversation's bot is unavailable.")?;
        Ok((&conversation.messages, &bot.instructions))
    }

    pub fn can_retry_reply(&self) -> bool {
        !self.current().archived
            && !self.busy()
            && !self.dispatch_is_paused()
            // A live retry needs a durable, exact prior no-dispatch receipt.
            // An old/unknown/closed claim and a legacy unrecorded turn deny.
            && (!self.live_allowed() || !self.provider.live || self
                .reply_binding(self.current().id)
                .zip(self.store.as_ref())
                .is_some_and(|(b,s)| crate::provider_reply_receipts::can_retry(s.connection(),&b)))
            && self.current().messages.last().is_some_and(|m| {
                m.role == Role::User
                    && !m.body.trim().is_empty()
                    && !m.body.trim_start().starts_with('/')
            })
    }

    pub fn retry(&mut self) {
        if self.can_retry_reply() {
            self.retry_inner(true);
        }
    }

    fn retry_inner(&mut self, explicit_retry: bool) {
        if self.dispatch_is_paused() {
            self.notice = Some((
                self.current().id,
                "Workspace dispatch paused. Resume explicitly in Activity.".into(),
            ));
            return;
        }
        if self.current().archived {
            return;
        }
        self.sync_bot_profile();
        let needs_identity_save = self.store.as_ref().is_some_and(|store| {
            let id = self.current().bot_id;
            let saved = crate::intelligence::soul(store.connection(), id).ok();
            self.bots.iter().find(|b| b.id == id).is_none_or(|b| {
                saved.is_none_or(|s| s.name != b.profile.name || s.instructions != b.instructions)
            })
        });
        if needs_identity_save {
            self.checkpoint();
            if self.dirty {
                self.notice = Some((
                    self.current().id,
                    "Save pending or conflicted. Identity context dispatch paused.".into(),
                ));
                return;
            }
        }
        let conversation = self.current();
        if self.busy()
            || !conversation
                .messages
                .last()
                .is_some_and(|message| message.role == Role::User)
        {
            return;
        }
        let id = conversation.id;
        self.notice = None;
        let (history, _) = match self.provider_context() {
            Ok(context) => context,
            Err(error) => {
                self.notice = Some((id, error));
                return;
            }
        };
        let history = history
            .iter()
            .map(|m| {
                let mut n = Message::new(
                    if m.role == Role::User {
                        Role::User
                    } else {
                        Role::Assistant
                    },
                    &m.body,
                );
                n.reply_to = m.reply_to;
                n
            })
            .collect::<Vec<_>>();

        let context = match self.assemble_intelligence(&history) {
            Ok(c) => c,
            Err(e) => {
                self.notice = Some((id, e));
                return;
            }
        };
        if self.live_allowed() && self.provider.live {
            self.checkpoint();
            if self.dirty {
                self.notice = Some((
                    id,
                    "Save pending. Request context was not dispatched.".into(),
                ));
                return;
            }
            if let Some(store) = &mut self.store {
                let bot = self.conversations[self.active].bot_id;
                if store
                    .intelligence_write(|tx| {
                        crate::intelligence::record_preparation(
                            tx,
                            bot,
                            id,
                            history
                                .iter()
                                .rev()
                                .find(|m| m.role == Role::User)
                                .map(|m| m.body.as_str())
                                .unwrap_or(""),
                            &context,
                        )
                    })
                    .is_err()
                {
                    self.notice = Some((
                        id,
                        "Context trace could not be recorded. Request was not dispatched.".into(),
                    ));
                    return;
                }
            }
        }
        let mut scoped_history = history;
        if scoped_history.last().is_some_and(|m| m.body.len() > 16384) {
            self.notice = Some((
                id,
                "Message exceeds the 16 KiB context limit. Shorten it before retrying.".into(),
            ));
            return;
        }
        while scoped_history.len() > 48
            || scoped_history.iter().map(|m| m.body.len()).sum::<usize>() > 32768
        {
            scoped_history.remove(0);
        }

        if !context.personal_data.is_empty()
            && let Some(last) = scoped_history.last_mut()
        {
            last.body = crate::personal::contextual_prompt(&context.personal_data, &last.body);
        }
        if !context.data.is_empty() {
            scoped_history.insert(0, Message::new(Role::User, &context.data));
        }
        self.intelligence.last_trace_scope = Some((self.active_bot_id(), id));
        self.intelligence.last_trace =
            serde_json::to_string_pretty(&context.trace).unwrap_or_default();

        let offline = ProviderConfig::default();
        let provider = if self.live_allowed() {
            &self.provider
        } else {
            &offline
        };
        let Some(scope) = self.stream_scope(id) else {
            return;
        };
        let Ok(generation) = crate::native_session_auth::nonce() else {
            self.notice = Some((
                id,
                "Stream identity unavailable; request not dispatched.".into(),
            ));
            return;
        };
        let provider = provider.clone();
        let live = provider.live && self.live_allowed();
        if live {
            let Some(binding) = self.reply_binding(id) else {
                return;
            };
            let request = crate::library::digest(
                &serde_json::to_vec(&(
                    &context.instructions,
                    scoped_history
                        .iter()
                        .map(|m| (m.role == Role::User, &m.body, m.reply_to))
                        .collect::<Vec<_>>(),
                ))
                .unwrap_or_default(),
            );
            let claimed = self.store.as_mut().is_some_and(|s| {
                s.intelligence_write(|tx| {
                    crate::provider_reply_receipts::claim(
                        tx,
                        &binding,
                        &request,
                        &generation,
                        explicit_retry,
                    )
                })
                .is_ok()
            });
            if !claimed {
                self.notice=Some((id,"Exact live reply claim unavailable or prior outcome uncertain. No request dispatched.".into()));
                return;
            }
        }
        match provider.start(&scoped_history, &context.instructions, self.wake.clone()) {
            Ok(Completion::Immediate(message)) => {
                self.conversations[self.active].messages.push(message);
                self.conversations[self.active].record_message_activity();
                self.mark_dirty();
            }
            Ok(Completion::Streaming(stream)) => {
                self.pending = Some(Pending {
                    generation,
                    chat: id,
                    scope,
                    stream,
                    text: String::new(),
                })
            }
            Err(error) => {
                // ProviderConfig::start returns Err only during synchronous
                // validation or failed thread spawn; no worker was created.
                // If recording fails, the durable claim remains ambiguous.
                if live {
                    if let Some(s) = self.store.as_mut() {
                        let _ = s.intelligence_write(|tx| {
                            crate::provider_reply_receipts::record(
                                tx,
                                &generation,
                                "not_dispatched",
                            )
                        });
                    }
                }
                self.notice = Some((id, error));
            }
        }
    }

    fn reply_binding(&self, id: i64) -> Option<crate::provider_reply_receipts::Binding> {
        let s = self.stream_scope(id)?;
        let scope = crate::library::digest(
            &serde_json::to_vec(&(
                s.owner,
                &s.instructions,
                s.provider.live,
                &s.provider.base_url,
                &s.provider.model,
                &s.provider.chatgpt_client,
            ))
            .ok()?,
        );
        Some(crate::provider_reply_receipts::Binding {
            owner: s.owner,
            chat: id,
            transcript: s.transcript,
            scope,
        })
    }

    // Bind completion to authoritative chat state, not the currently selected view.
    // UI-only reaction and draft changes do not invalidate an in-flight response.
    fn stream_scope(&self, id: i64) -> Option<StreamScope> {
        let chat = self
            .conversations
            .iter()
            .find(|c| c.id == id && !c.archived)?;
        let bot = self.bots.iter().find(|b| b.id == chat.bot_id)?;
        let transcript = chat
            .messages
            .iter()
            .map(|m| (m.role == Role::User, &m.body, m.reply_to))
            .collect::<Vec<_>>();
        Some(StreamScope {
            owner: chat.bot_id,
            transcript: crate::library::digest(&serde_json::to_vec(&transcript).ok()?),
            instructions: crate::library::digest(bot.instructions.as_bytes()),
            provider: if self.live_allowed() {
                self.provider.clone()
            } else {
                ProviderConfig::default()
            },
        })
    }

    pub fn stop(&mut self) {
        if self.busy_current() {
            self.finish(Err("Response stopped.".into()));
        }
    }

    fn finish(&mut self, result: Result<(), String>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        // "closed" means local handling ended, not remote non-execution.
        // Stop, disconnect, partial stream and normal terminal never enable retry.
        if pending.scope.provider.live && self.live_allowed() {
            if let Some(s) = self.store.as_mut() {
                let _ = s.intelligence_write(|tx| {
                    crate::provider_reply_receipts::record(tx, &pending.generation, "closed")
                });
            }
        }
        if self.stream_scope(pending.chat).as_ref() != Some(&pending.scope) {
            self.notice = Some((
                pending.chat,
                "Response discarded because its conversation context changed.".into(),
            ));
            return;
        }
        if result.is_ok() && !pending.text.is_empty() {
            if let Some(chat) = self
                .conversations
                .iter_mut()
                .find(|chat| chat.id == pending.chat)
            {
                chat.messages
                    .push(Message::new(Role::Assistant, pending.text));
                chat.record_message_activity();
                self.mark_dirty();
            }
        } else if result.is_ok() {
            self.notice = Some((
                pending.chat,
                "The provider returned an empty response.".into(),
            ));
            return;
        }
        self.notice = result.err().map(|error| (pending.chat, error));
    }
}

#[cfg(test)]
mod provider_context_tests {
    use super::*;

    #[test]
    fn demo_soul_does_not_unlock_live_provider_or_real_library() {
        let mut state = State::default();
        state.open_soul();
        assert!(state.store.is_some() && state.is_demo() && !state.live_allowed());
        state.close_dialog();
        state.open_settings();
        state.select_provider_mode(true, true);
        assert!(!state.settings.live);
        state.open_library();
        state.import_library(0, std::path::Path::new("/nonexistent"), false);
        assert!(state.library_entries.is_empty());
    }
    #[test]
    fn one_live_avatar_tracks_selection_pose_and_pause() {
        use crate::avatar3d::{Pose, Selection};
        let mut s = State::default();
        s.open_avatar_studio();
        // Unknown visibility at startup is paused until the shell reports.
        assert!(!s.poll_avatar());
        s.set_window_visible(true);
        assert!(s.poll_avatar());
        let initial = s.avatar_live.as_ref().unwrap().rgba();
        s.avatar_live_started = Instant::now() - Duration::from_millis(1680);
        s.avatar_last_frame = None;
        assert!(s.poll_avatar());
        assert_ne!(initial, s.avatar_live.as_ref().unwrap().rgba());
        let selection = Selection { shape: 7, color: 4 };
        s.avatar_studio.select_character(selection);
        s.avatar_studio.pose = Pose::Talking;
        assert!(s.poll_avatar());
        assert!(s.live_avatar(selection).is_some());
        assert!(s.live_avatar(Selection::default()).is_none());
        s.avatar_studio.animate = false;
        assert!(s.poll_avatar());
        assert!(s.avatar_live.is_none());
        assert_eq!(
            s.avatar_ticker.load(std::sync::atomic::Ordering::Relaxed),
            0
        );
        s.avatar_studio.animate = true;
        assert!(s.poll_avatar());
        s.close_dialog();
        s.open_settings();
        assert!(s.poll_avatar());
        assert!(s.avatar_live.is_none());
    }
    #[test]
    fn avatar_frame_budget_uses_live_focus_and_reduced_motion() {
        let mut s = State::default();
        s.open_avatar_studio();
        s.set_window_visible(true);
        // Focus unknown at startup maps to visible-unfocused: 250ms budget.
        assert!(s.poll_avatar());
        assert_eq!(
            s.avatar_ticker.load(std::sync::atomic::Ordering::Relaxed),
            crate::avatar_frame_budget::UNFOCUSED_FRAME_INTERVAL_MS
        );
        s.avatar_last_frame = Some(Instant::now() - Duration::from_millis(100));
        assert!(!s.poll_avatar(), "100ms is inside the unfocused budget");
        s.set_window_focused(true);
        assert!(s.poll_avatar(), "100ms passes the focused 83ms budget");
        assert_eq!(
            s.avatar_ticker.load(std::sync::atomic::Ordering::Relaxed),
            crate::avatar_frame_budget::MIN_FRAME_INTERVAL_MS
        );
        // Reduced motion mid-animation: exactly one canonical static
        // frame (no manual last_frame reset), ticker stopped.
        s.set_reduced_motion(true);
        assert!(s.poll_avatar());
        assert!(s.avatar_static_frame);
        assert_eq!(
            s.avatar_ticker.load(std::sync::atomic::Ordering::Relaxed),
            0
        );
        s.avatar_last_frame = Some(Instant::now() - Duration::from_secs(60));
        assert!(!s.poll_avatar(), "static frame is held, not re-rendered");
    }
    #[test]
    fn avatar_host_visibility_pauses_and_restores_frame_budget() {
        let mut s = State::default();
        s.open_avatar_studio();
        s.set_window_visible(true);
        assert!(s.poll_avatar());
        // Simulate 2s of animation, then hide for a simulated 60s: the
        // restored frame must resume the pre-hide phase, not jump 60s.
        s.avatar_live_started = Instant::now() - Duration::from_secs(2);
        s.avatar_last_frame = None;
        assert!(s.poll_avatar());
        let pre_hide = s.avatar_live.as_ref().unwrap().rgba().to_vec();
        s.set_window_visible(false);
        assert_eq!(
            s.avatar_ticker.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "hide stops wakeups immediately, before the next poll"
        );
        // Age the start instant by the simulated hidden span too.
        s.avatar_live_started -= Duration::from_secs(60);
        s.avatar_paused_since = Some(Instant::now() - Duration::from_secs(60));
        assert!(!s.poll_avatar());
        s.set_window_visible(true);
        assert!(s.poll_avatar(), "restore renders immediately");
        let resumed_age = Instant::now().duration_since(s.avatar_live_started);
        assert!(
            resumed_age < Duration::from_secs(10),
            "hidden span excluded from animation clock: {resumed_age:?}"
        );
        let resumed = s.avatar_live.as_ref().unwrap().rgba();
        // Mean absolute byte difference: millisecond phase jitter rounds
        // many shaded pixels by one unit, a phase jump does not.
        let total_diff: u64 = pre_hide
            .iter()
            .copied()
            .zip(resumed.iter().copied())
            .map(|(a, b)| u64::from(a.abs_diff(b)))
            .sum();
        assert!(
            total_diff < pre_hide.len() as u64 * 2,
            "resumed frame diverged: mean byte diff {}",
            total_diff as f64 / pre_hide.len() as f64
        );
        assert!(s.avatar_ticker.load(std::sync::atomic::Ordering::Relaxed) > 0);
        s.set_reduced_motion(true);
        assert_eq!(
            s.avatar_ticker.load(std::sync::atomic::Ordering::Relaxed),
            0
        );
        assert!(s.poll_avatar(), "canonical static frame renders once");
        assert!(s.avatar_static_frame);
        assert!(!s.poll_avatar(), "static frame does not repeat");
    }
    #[test]
    fn demo_and_temporary_dispatch_are_mock_only_even_with_live_config() {
        for mut state in [
            State::default(),
            State::start_with_storage(Err("fixture".into()), None),
        ] {
            assert!(!state.live_allowed());
            state.open_settings();
            state.select_provider_mode(true, false);
            assert!(!state.settings.live);
            state.settings.live = true;
            state.save_settings();
            assert!(!state.provider.live);
            state.provider = ProviderConfig {
                live: true,
                base_url: "http://127.0.0.1:9/v1".into(),
                model: "synthetic".into(),
                chatgpt_client: None,
            };
            state.new_conversation();
            assert!(state.send("synthetic offline turn"));
            assert_eq!(state.current().messages.len(), 2);
            assert!(!state.busy());
            state.conversations[state.active].messages.pop();
            state.retry();
            assert_eq!(state.current().messages.len(), 2);
            assert!(!state.busy());
        }
    }
    #[test]
    fn blocked_upgrade_reopens_without_editable_temporary_workspace() {
        let path = std::env::temp_dir().join(format!(
            "tara-startup-recovery-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut original = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(original.send("Saved fixture before migration"));
        original.checkpoint();
        drop(original);
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("DROP TABLE core_reliability_migrations; BEGIN IMMEDIATE;")
            .unwrap();
        let mut s = State::start_with_storage(Ok(path.clone()), None);
        assert!(s.startup_recovery.is_some());
        assert!(!s.live_allowed());
        db.execute_batch("ROLLBACK").unwrap();
        assert!(s.poll_startup());
        assert!(s.startup_recovery.is_none());
        assert!(s.live_allowed());
        assert_eq!(
            s.current().messages[0].body,
            "Saved fixture before migration"
        );
        drop(s);
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn history_timestamp_migrates_legacy_null_and_persists_observed_message_activity() {
        let path = std::env::temp_dir().join(format!(
            "tara-history-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(s.send("Legacy message fixture"));
        s.checkpoint();
        drop(s);
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("ALTER TABLE chats DROP COLUMN updated_at_ms;")
            .unwrap();
        drop(db);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().updated_at_ms, None);
        assert_eq!(s.current().messages[0].body, "Legacy message fixture");
        s.mark_dirty();
        s.checkpoint();
        assert!(s.send("Observed new activity"));
        let stamp = s.current().updated_at_ms.expect("new message timestamp");
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().updated_at_ms, Some(stamp));
        s.mark_dirty();
        s.checkpoint();
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().updated_at_ms, Some(stamp));
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn startup_storage_failure_is_explicit_and_temporary() {
        let mut s = State::start_with_storage(Err("fixture unavailable".into()), None);
        assert_eq!(
            s.storage_error.as_deref(),
            Some("Local storage could not be opened. This session is temporary.")
        );
        assert!(s.store.is_none());
        assert!(s.send("Local test prompt"));
        s.checkpoint();
        assert!(s.storage_error.is_some());
    }

    #[test]
    fn linked_threads_persist_without_parent_context_and_detach_on_delete() {
        let path =
            std::env::temp_dir().join(format!("tara-linked-thread-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let owner = s.active_bot_id();
        let parent = s.current().id;
        s.send("Private parent fixture");
        s.conversations[s.active].draft.replace_text("Parent draft");
        s.start_side_chat(owner, parent);
        let child = s.current().id;
        assert_ne!(child, parent);
        assert_eq!(s.current().parent_chat, Some(parent));
        assert!(s.current().messages.is_empty() && s.current().draft.text.is_empty());
        assert!(s.provider_context().unwrap().0.is_empty());
        s.start_side_chat(owner, parent);
        assert_eq!(s.current().id, child);
        s.open_thread_parent(owner, child, parent);
        assert_eq!(s.current().id, parent);
        assert_eq!(s.current().draft.text, "Parent draft");
        s.open_owned_chat(owner, child);
        s.send("Independent child fixture");
        s.checkpoint();
        assert!(s.storage_error.is_none());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, child);
        assert_eq!(s.current().parent_chat, Some(parent));
        assert!(
            s.current()
                .messages
                .iter()
                .all(|m| !m.body.contains("Private parent fixture"))
        );
        s.open_thread_parent(owner, child, parent);
        s.request_delete();
        s.confirm_delete();
        assert_eq!(s.current().id, child);
        assert_eq!(s.current().parent_chat, None);
        s.checkpoint();
        assert!(s.storage_error.is_none());
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, child);
        assert_eq!(s.current().parent_chat, None);
        assert!(
            s.current()
                .messages
                .iter()
                .any(|m| m.body == "Independent child fixture")
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn linked_threads_reject_cross_owner_and_quarantine_bad_links() {
        let path = std::env::temp_dir().join(format!(
            "tara-linked-thread-invalid-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let parent = s.current().id;
        let owner = s.active_bot_id();
        s.start_side_chat(owner + 1, parent);
        assert_eq!(s.current().id, parent);
        s.start_side_chat(owner, parent);
        let child = s.current().id;
        s.open_thread_parent(owner + 1, child, parent);
        assert_eq!(s.current().id, child);
        s.checkpoint();
        let db = s.store.as_ref().unwrap().connection();
        db.execute("UPDATE chats SET parent_chat=id WHERE id=?", [child])
            .unwrap();
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, child);
        assert_eq!(s.current().parent_chat, None);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn side_chat_titles_name_the_parent_and_number_siblings() {
        let mut s = State::default();
        let owner = s.active_bot_id();
        let parent = s.current().id;
        s.conversations[s.active].title = "Trip plan".into();
        s.start_side_chat(owner, parent);
        let first = s.current().id;
        assert_eq!(s.current().title, "Trip plan (side chat)");
        s.open_thread_parent(owner, first, parent);
        s.start_side_chat(owner, parent);
        assert_eq!(s.current().title, "Trip plan (side chat 2)");
        // Untitled parents keep the plain label, still numbered.
        let mut s = State::default();
        let owner = s.active_bot_id();
        let parent = s.current().id;
        s.conversations[s.active].title = UNTITLED.into();
        s.start_side_chat(owner, parent);
        let first = s.current().id;
        assert_eq!(s.current().title, "Side chat");
        s.open_thread_parent(owner, first, parent);
        s.start_side_chat(owner, parent);
        assert_eq!(s.current().title, "Side chat (2)");
    }
    #[test]
    fn provider_context_is_owned_by_selected_bot_and_chat() {
        let mut s = State::default();
        s.bots[0].instructions = "Primary-only instructions".into();
        s.new_conversation();
        let primary_id = s.current().id;
        assert!(s.send("Primary-only prompt"));
        s.start_bot();
        s.bot_name.replace_text("Specialist");
        s.bot_instructions
            .replace_text("Specialist-only instructions");
        s.create_bot();
        let specialist_id = s.active_bot_id();
        assert!(s.send("Specialist-only prompt"));
        let (messages, instructions) = s.provider_context().unwrap();
        assert_eq!(instructions, "Specialist-only instructions");
        let body = s.provider.request_body(messages, instructions);
        let text = body.to_string();
        assert!(text.contains("Specialist-only prompt"));
        assert!(text.contains("Specialist-only instructions"));
        assert!(!text.contains("Primary-only"));
        let primary_index = s
            .conversations
            .iter()
            .position(|c| c.id == primary_id)
            .unwrap();
        s.open_conversation(primary_index);
        let (messages, instructions) = s.provider_context().unwrap();
        let text = s.provider.request_body(messages, instructions).to_string();
        assert!(text.contains("Primary-only prompt"));
        assert!(text.contains("Primary-only instructions"));
        assert!(!text.contains("Specialist-only"));
        s.choose_bot(specialist_id);
        s.bots.retain(|b| b.id != specialist_id);
        assert!(s.provider_context().is_err());
    }
    #[test]
    fn busy_database_retries_without_new_edits_and_persists_once() {
        let path = std::env::temp_dir().join(format!("tara-busy-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        state.new_conversation();
        let chat = state.current().id;
        state.checkpoint();
        let lock = rusqlite::Connection::open(&path).unwrap();
        let (wake_tx, wake_rx) = std::sync::mpsc::channel();
        state.setup(std::sync::Arc::new(move || {
            let _ = wake_tx.send(());
        }));
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert!(state.send("temporary lock fixture"));
        assert!(state.checkpoint());
        assert!(state.dirty);
        assert!(state.storage_error.as_deref().unwrap().contains("busy"));
        lock.execute_batch("ROLLBACK").unwrap();
        wake_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("automatic save retry must wake the app");
        assert!(state.checkpoint());
        assert!(!state.dirty);
        assert!(state.storage_error.is_none());
        drop(state);
        let reopened = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(reopened.current().id, chat);
        assert_eq!(reopened.current().messages.len(), 2);
        assert_eq!(
            reopened.current().messages[0].body,
            "temporary lock fixture"
        );
        drop(reopened);
        drop(lock);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn newer_revision_is_never_overwritten_by_automatic_retry() {
        let path =
            std::env::temp_dir().join(format!("tara-conflict-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut first = State::from_store(Store::open(&path).unwrap()).unwrap();
        let mut stale = State::from_store(Store::open(&path).unwrap()).unwrap();
        first.new_conversation();
        first.send("newer saved turn");
        first.checkpoint();
        stale.new_conversation();
        stale.send("stale unsaved turn");
        assert!(stale.checkpoint());
        assert!(stale.dirty && stale.storage_blocked);
        assert!(
            stale
                .storage_error
                .as_deref()
                .unwrap()
                .contains("newer workspace")
        );
        assert!(!stale.checkpoint());
        drop(stale);
        drop(first);
        let reopened = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(reopened.current().messages[0].body, "newer saved turn");
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod named_cron_cold_reopen_tests {
    use super::*;

    #[inline(never)]
    fn reopen(path: &std::path::Path) -> Box<State> {
        Box::new(State::from_store(Store::open(path).unwrap()).unwrap())
    }

    #[test]
    fn cold_reopen_named_cron_editor_uses_exact_persisted_rule() {
        let path = std::env::temp_dir().join(format!(
            "tara-cron-reopen-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = reopen(&path);
        let command = "/cron 20 14 * * * | America/Chicago | later | note: QA revised schedule";
        s.conversations[s.active].draft.replace_text(command);
        assert!(s.send_draft());
        s.checkpoint();
        assert_eq!(s.schedules.len(), 1);
        let before = s.schedules[0].clone();
        let rule = s.schedule_cron_labels[0].clone();
        drop(s);
        let mut s = reopen(&path);
        assert_eq!(s.schedule_cron_labels, vec![rule.clone()]);
        assert_eq!(s.schedules, vec![before.clone()]);
        s.schedule_cron_labels.clear();
        s.start_schedule_edit(&before);
        assert_eq!(s.cron_edit_raw.as_ref(), Some(&rule.1));
        assert_eq!(
            s.schedule_edit_text.text,
            "20 14 * * * | America/Chicago | later | note: QA revised schedule"
        );
        s.review_cron_edit();
        assert!(s.cron_edit_review.is_some());
        s.discard_schedule_edit();
        assert_eq!(s.schedules, vec![before]);
        assert!(s.runs.is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
#[cfg(test)]
mod p0_workspace_scope_tests {
    use super::*;
    #[test]
    fn equal_space_names_are_private_per_agent_and_foreign_mutations_are_denied() {
        let path = std::env::temp_dir().join(format!(
            "tara-p0-workspace-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.workspace_input.replace_text("Shared spelling");
        s.finish_space();
        let primary = s.workspace_items[0].id;
        s.start_bot();
        s.bot_name.replace_text("Synthetic second agent");
        s.create_bot();
        let second = s.active_bot_id();
        assert_ne!(second, 0);
        s.workspace_input.replace_text("Shared spelling");
        s.finish_space();
        assert_eq!(s.workspace_items.len(), 2);
        let private = s
            .workspace_items
            .iter()
            .find(|i| i.bot == second)
            .unwrap()
            .id;
        s.toggle_workspace_item(primary);
        s.remove_workspace_item(primary);
        assert_eq!(s.workspace_items.len(), 2);
        assert!(
            !s.workspace_items
                .iter()
                .find(|i| i.id == primary)
                .unwrap()
                .done
        );
        s.toggle_workspace_item(private);
        s.checkpoint();
        assert!(!s.dirty);
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(
            crate::workspace::Scope::new(second, &s.workspace_items).total(),
            1
        );
        assert!(
            s.workspace_items
                .iter()
                .find(|i| i.id == private)
                .unwrap()
                .done
        );
        s.workspace_items.push(Item {
            id: 999,
            bot: 999,
            section: Section::Notes,
            body: "Forged owner".into(),
            done: false,
        });
        s.mark_dirty();
        s.checkpoint();
        assert!(s.dirty);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod p0_stream_scope_tests {
    use super::*;
    fn pending(s: &mut State) -> (i64, usize) {
        let id = s.current().id;
        s.conversations[s.active]
            .messages
            .push(Message::new(Role::User, "Synthetic request"));
        let len = s.current().messages.len();
        s.pending = Some(Pending {
            generation: crate::native_session_auth::nonce().unwrap(),
            chat: id,
            scope: s.stream_scope(id).unwrap(),
            stream: crate::services::provider::fixture_stream(vec![]),
            text: "Synthetic answer".into(),
        });
        (id, len)
    }
    #[test]
    fn changed_authoritative_context_rejects_completion() {
        for change in 0..4 {
            let mut s = State::default();
            let (id, n) = pending(&mut s);
            match change {
                0 => s.conversations[s.active].bot_id = 999,
                1 => s.conversations[s.active].archived = true,
                2 => s.conversations[s.active].messages[0]
                    .body
                    .push_str(" changed"),
                _ => {
                    let owner = s.current().bot_id;
                    s.bots
                        .iter_mut()
                        .find(|b| b.id == owner)
                        .unwrap()
                        .instructions
                        .push_str(" changed");
                }
            }
            s.finish(Ok(()));
            assert_eq!(
                s.conversations
                    .iter()
                    .find(|c| c.id == id)
                    .unwrap()
                    .messages
                    .len(),
                n
            );
            assert!(s.pending.is_none());
            assert!(s.notice.as_ref().unwrap().1.contains("discarded"));
        }
    }
    #[test]
    fn live_retry_receipt_survives_reopen_and_blocks_ambiguous_generation() {
        let path = std::env::temp_dir().join(format!(
            "tara-live-retry-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            // Reserved I2 alias is rejected synchronously before key access or network.
            s.provider = ProviderConfig {
                live: true,
                base_url: "http://127.0.0.1:20128/v1".into(),
                model: "auto:free".into(),
                chatgpt_client: None,
            };
            assert!(s.send("Synthetic no-dispatch reply"));
            assert!(!s.busy());
            assert!(s.can_retry_reply());
            assert_eq!(s.store.as_ref().unwrap().connection().query_row(
                "SELECT count(*) FROM provider_reply_outcomes WHERE status='not_dispatched'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        }
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(s.can_retry_reply());
        let n = s.current().messages.len();
        s.retry();
        assert_eq!(s.current().messages.len(), n);
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .connection()
                .query_row(
                    "SELECT count(*) FROM provider_reply_outcomes WHERE status='not_dispatched'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            2
        );
        let b = s.reply_binding(s.current().id).unwrap();
        let request: String = s
            .store
            .as_ref()
            .unwrap()
            .connection()
            .query_row(
                "SELECT request FROM provider_reply_claims ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        s.store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| {
                crate::provider_reply_receipts::claim(
                    tx,
                    &b,
                    &request,
                    "synthetic-crash-before-terminal",
                    true,
                )
            })
            .unwrap();
        assert!(!s.can_retry_reply());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(!s.can_retry_reply());
        s.retry();
        assert!(!s.busy());
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .connection()
                .query_row("SELECT count(*) FROM provider_reply_claims", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            3
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn unanswered_plain_turn_reopens_with_explicit_retry_only() {
        let path = std::env::temp_dir().join(format!(
            "tara-retry-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        {
            let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
            s.conversations[s.active]
                .messages
                .push(Message::new(Role::User, "Unanswered synthetic prompt"));
            s.mark_dirty();
            s.checkpoint();
        }
        let mut s = State::from_store(crate::storage::Store::open(&path).unwrap()).unwrap();
        let n = s.current().messages.len();
        assert!(s.can_retry_reply());
        assert_eq!(s.current().messages.last().unwrap().role, Role::User);
        assert!(!s.busy());
        s.retry();
        assert_eq!(s.current().messages.len(), n + 1);
        s.retry();
        assert_eq!(s.current().messages.len(), n + 1);
        s.conversations[s.active]
            .messages
            .push(Message::new(Role::User, "/mcp-call synthetic"));
        assert!(!s.can_retry_reply());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn terminal_completion_is_immutable_and_duplicate_retry_is_blocked() {
        let mut s = State::default();
        let (id, n) = pending(&mut s);
        assert!(!s.send("Duplicate request"));
        s.retry();
        assert_eq!(s.pending.as_ref().unwrap().chat, id);
        assert_eq!(s.current().messages.len(), n);
        s.finish(Ok(()));
        s.finish(Err("late failure".into()));
        assert_eq!(s.current().messages.len(), n + 1);
        assert_eq!(
            s.current().messages.last().unwrap().body,
            "Synthetic answer"
        );
        assert!(s.notice.is_none());
    }
    #[test]
    fn stop_is_chat_scoped_and_workspace_stop_is_global() {
        let mut s = State::default();
        let (id, n) = pending(&mut s);
        let other = s.conversations.len();
        s.conversations
            .push(Conversation::new(999, "Other", vec![]));
        s.active = other;
        s.stop();
        assert!(s.pending.is_some());
        s.stop_local_streams();
        assert!(s.pending.is_none());
        assert_eq!(
            s.conversations
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .messages
                .len(),
            n
        );
    }
    #[test]
    fn reaction_and_draft_do_not_invalidate_stream() {
        let mut s = State::default();
        let (_, n) = pending(&mut s);
        s.conversations[s.active].messages[0].reacted = true;
        s.conversations[s.active].draft.replace_text("Unsent draft");
        s.finish(Ok(()));
        assert_eq!(s.current().messages.len(), n + 1);
    }
    #[test]
    fn persistent_provider_change_discards_completion() {
        let path = std::env::temp_dir().join(format!(
            "tara-p0-m1-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let (_, n) = pending(&mut s);
        s.provider.model.push_str("-changed");
        s.finish(Ok(()));
        assert_eq!(s.current().messages.len(), n);
        assert!(s.notice.as_ref().unwrap().1.contains("discarded"));
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
