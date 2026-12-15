use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::{
    app::Conversation,
    services::{Message, Role, provider::ProviderConfig},
    theme::Appearance,
    workspace::{Item, Section},
};

pub struct Store(Connection, Option<i64>, bool);

#[derive(Debug, PartialEq, Eq)]
pub enum SaveError {
    Busy,
    Conflict,
    Other,
}
impl From<rusqlite::Error> for SaveError {
    fn from(error: rusqlite::Error) -> Self {
        if matches!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
        ) {
            Self::Busy
        } else {
            Self::Other
        }
    }
}

pub struct Saved {
    pub chats: Vec<Conversation>,
    pub active: i64,
    pub appearance: Appearance,
    pub presentation: crate::theme::Presentation,
    pub provider: ProviderConfig,
    pub items: Vec<Item>,
    pub profile: crate::profile::Profile,
    pub bots: Vec<crate::profile::Bot>,
    pub feed_prompt: String,
    pub feed_liked: Vec<usize>,
    pub feed_generation: u32,
}

pub fn local_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("STILLROOM_DB_PATH") {
        return Ok(path.into());
    }
    directories::ProjectDirs::from("org", "Stillroom", "Stillroom")
        .map(|dirs| dirs.data_local_dir().join("stillroom.sqlite3"))
        .ok_or("Could not locate the local application data directory.".into())
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with_timeout(path, Duration::from_millis(250))
    }
    /// Explicit foreground migration of a selected private existing workspace.
    /// Caller must keep a verified backup and close other application writers.
    pub fn migrate_selected(path: &Path) -> Result<(), ()> {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::symlink_metadata(path).map_err(|_| ())?;
        if !path.is_absolute()
            || !m.is_file()
            || m.uid() != rustix::process::geteuid().as_raw()
            || m.mode() & 0o077 != 0
            || m.nlink() != 1
        {
            return Err(());
        }
        let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| ())?;
        let v: u32 = c
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|_| ())?;
        if !matches!(v, 10 | 11) {
            return Err(());
        }
        let integrity: String = c
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|_| ())?;
        if integrity != "ok" {
            return Err(());
        }
        drop(c);
        let s = Self::open_with_timeout(path, Duration::from_secs(10)).map_err(|_| ())?;
        let ok:bool=s.0.query_row("SELECT (SELECT user_version FROM pragma_user_version)=11 AND (SELECT quick_check FROM pragma_quick_check LIMIT 1)='ok' AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",[],|r|r.get(0)).map_err(|_|())?;
        if !ok {
            return Err(());
        }
        Ok(())
    }
    pub fn open_scheduler(path: &Path) -> Result<Self, String> {
        // Do not create a workspace or silently upgrade a legacy database from
        // an unattended process. Explicit foreground migration is required.
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::symlink_metadata(path).map_err(|_| "Select an existing workspace.")?;
        if !path.is_absolute()
            || !m.is_file()
            || m.uid() != rustix::process::geteuid().as_raw()
            || m.mode() & 0o077 != 0
            || m.nlink() != 1
        {
            return Err("Worker requires an existing private owned workspace.".into());
        }
        let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| "Cannot validate workspace.")?;
        let v: u32 = c
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|_| "Cannot validate workspace version.")?;
        if v != 11 {
            return Err(
                "Open the selected workspace in the current native app before enabling the worker."
                    .into(),
            );
        }
        drop(c);
        // The opt-in headless worker has no UI thread to block. Allow a
        // bounded longer SQLite lock wait for concurrent proposal workers.
        Self::open_with_timeout(path, Duration::from_secs(10))
    }
    fn open_with_timeout(path: &Path, timeout: Duration) -> Result<Self, String> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(path)
                .map_err(|e| e.to_string())?;
        }
        let connection = Connection::open(path).map_err(|e| e.to_string())?;
        let mut store = Self(connection, None, true);
        store
            .migrate_with_timeout(timeout)
            .map_err(|e| e.to_string())?;
        Ok(store)
    }

    fn migrate_with_timeout(&mut self, timeout: Duration) -> rusqlite::Result<()> {
        self.0.busy_timeout(timeout)?;
        self.0.pragma_update(None, "foreign_keys", "ON")?;
        let version: u32 = self
            .0
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let components:bool=self.0.query_row("SELECT count(*)=170 FROM sqlite_master WHERE (type='table' AND name IN ('agent_run_approvals','local_library','local_library_removals','presentation_preferences','archived_conversations','core_reliability_migrations','agent_souls','soul_versions','memories','memory_versions','memory_history_schema','memory_version_details','memory_restore_reviews','memory_restorations','memory_fingerprints','memory_sources','memory_suppressed_sources','context_preparations','intelligence_migrations','context_read_grants','personal_context','personal_context_migrations','personal_history_schema','personal_context_versions','personal_restore_reviews','task_plans','task_plan_steps','scheduled_proposals','scheduled_occurrences','model_action_requests','model_action_children','schedule_quarantine','source_batches','source_records','source_observations','job_candidate_versions','job_candidate_restores','job_resume_versions','job_resume_restores','job_application_drafts','job_field_reviews','job_preparation_revisions','library_original_documents','job_candidate_extractions','job_search_cache','job_saved_visibility','local_table_artifacts','coordinator_requests','coordinator_handoffs','reusable_procedures','coordinator_shared_results','coordinator_shared_evidence','coordinator_batches','coordinator_batch_runs','coordinator_batch_stop_reviews','coordinator_batch_stops','coordinator_auto_queue','team_assist_requests','skill_evaluations','team_assist_accepted','skill_selection_events','local_dashboard_widgets','personal_goal_tracking','local_milestone_triggers','synthetic_event_sources','synthetic_event_receipts','synthetic_event_routes','source_job_descriptions','workspace_dispatch_pause','agent_projects','agent_project_milestones','agent_project_commitments','agent_project_events','local_documents','dashboard_card_order','dashboard_change_events','local_deadline_inbox','local_mcp_policy','local_operation_policy','local_mcp_endpoint_policy','local_mcp_tool_policy','local_delegate_recipient_policy','local_website_host_policy','local_launcher_policy','local_library_read_policy','local_preflight_policy','local_preflight_receipts','local_preflight_transitions','local_agent_templates','local_agent_template_versions','local_agent_template_shares','local_job_shortlist_receipts','local_application_tracker_receipts','local_discussions','local_discussion_messages','local_discussion_replies','local_discussion_members','local_discussion_lifecycle','local_discussion_lifecycle_head','local_discussion_revocations','local_discussion_review_fences','local_discussion_audience','local_discussion_source_evidence','local_structured_artifacts','local_structured_copy_receipts','local_structured_versions','local_structured_restores','local_grounded_report_receipts','local_grounded_report_sources','local_content_plan_receipts','local_drive_sheet_fixture_receipts','local_cleaning_receipts','local_budget_report_receipts','local_prospect_plan_receipts','local_reviewed_report_receipts','local_table_formulas','local_table_versions','local_table_restores','dashboard_rect_layouts','calendar_occurrence_metadata','local_scheduled_briefings','local_dashboard_refresh','local_dashboard_refresh_epoch','local_dashboard_refresh_history','local_dashboard_refresh_history_state','agent_project_dependencies','zoned_schedule_rules','schedule_cron_rules','recurring_local_briefings','recurring_briefing_receipts','connector_refresh_attempts','connector_read_restrictions','scheduler_presence','fixture_browser_profiles','fixture_browser_actions','fixture_browser_action_evidence','external_job_reviews','deadline_monitor_policies','benchmark_execution_observations','project_status_grants','desktop_deadline_policies','desktop_deadline_deliveries','memory_skill_sources','memory_skill_runs','coordinator_worker_policies','coordinator_failed_attempts','local_output_routines','local_output_occurrences','local_output_replacements','local_output_hold_state','local_output_hold_receipts','local_output_held_slots','local_calendar_agenda_receipts','local_domain_revisions','local_fitness_goal_plans','local_dashboard_report_selections','local_calendar_event_plans','local_calendar_event_receipts')) OR (type='trigger' AND name IN ('agent_run_approvals_immutable','dashboard_refresh_insert_epoch','dashboard_refresh_update_epoch','dashboard_refresh_delete_epoch','dashboard_refresh_archive_epoch','dashboard_refresh_restore_epoch','local_domain_revision_immutable','local_domain_revision_no_delete','local_fitness_goal_plan_delete','dashboard_report_selection_immutable','dashboard_report_selection_no_delete','dashboard_report_selection_cleanup'))",[],|r|r.get(0))?;
        let backend_ready:bool=self.0.query_row("SELECT count(*)=16 FROM sqlite_master WHERE type='table' AND name IN ('backend_worker_leases','backend_worker_events','controlled_benchmarks','controlled_benchmark_pairs','controlled_benchmark_reviews','ats_reviewed_manifests','connector_sessions','connector_read_reviews','local_mcp_policy','backend_worker_reconciliations','local_ats_transfers','local_ats_actions','controlled_benchmark_activations','connector_auth_schema_v1','local_ats_schema_v2','connector_authorizations')",[],|r|r.get(0))?;
        let calendar_ready:bool=self.0.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('calendar_occurrence_metadata') WHERE name='named_label') AND EXISTS(SELECT 1 FROM pragma_table_info('local_scheduled_briefings') WHERE name='named_label') AND EXISTS(SELECT 1 FROM pragma_table_info('recurring_local_briefings') WHERE name='revision') AND EXISTS(SELECT 1 FROM pragma_table_info('recurring_local_briefings') WHERE name='receipt_start') AND EXISTS(SELECT 1 FROM pragma_table_info('local_grounded_report_receipts') WHERE name='source_count') AND EXISTS(SELECT 1 FROM pragma_table_info('context_read_grants') WHERE name='expires_at') AND EXISTS(SELECT 1 FROM pragma_table_info('fixture_browser_actions') WHERE name='lease_started') AND EXISTS(SELECT 1 FROM pragma_table_info('fixture_browser_actions') WHERE name='lease_until')",[],|r|r.get(0))?;
        let connector_ready:bool=self.0.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('connector_read_reviews') WHERE name='pause_revision')",[],|r|r.get(0))?;
        let google_ready:bool=self.0.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='connector_authorizations' AND instr(sql,'calendar')>0)",[],|r|r.get(0))?;
        let threads_ready: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('chats') WHERE name='parent_chat')",
            [],
            |r| r.get(0),
        )?;
        let history_timestamp_ready: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('chats') WHERE name='updated_at_ms')",
            [],
            |r| r.get(0),
        )?;
        let visibility_ready: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('bots') WHERE name='hidden')",
            [],
            |r| r.get(0),
        )?;
        let batch_stop_ready:bool=self.0.query_row("SELECT count(*)=2 FROM sqlite_master WHERE type='trigger' AND name IN ('coordinator_batch_stops_no_update','coordinator_batch_stops_no_delete')",[],|r|r.get(0))?;
        let memory_history_ready=["SELECT version FROM memory_history_schema WHERE version=1", "SELECT id,revision,status,provenance,digest FROM memory_version_details LIMIT 0","SELECT token,bot,chat,memory,current_digest,historical_digest,expires,used FROM memory_restore_reviews LIMIT 0","SELECT memory,revision,from_revision,replaced_revision,source_digest,review_token FROM memory_restorations LIMIT 0"].iter().all(|sql|self.0.prepare(sql).is_ok()) && self.0.query_row("SELECT max(version)=1 FROM memory_history_schema",[],|r|r.get::<_,bool>(0)).unwrap_or(false);
        let routine_hold_ready=["SELECT routine,held,revision FROM local_output_hold_state LIMIT 0","SELECT routine,revision,held,nonce,reviewed,confirmed FROM local_output_hold_receipts LIMIT 0","SELECT routine,ordinal,due,skipped,revision FROM local_output_held_slots LIMIT 0"].iter().all(|sql|self.0.prepare(sql).is_ok());
        let structured_history_ready: bool = self.0.query_row("SELECT count(*)=3 FROM sqlite_master WHERE type='trigger' AND name IN ('structured_versions_immutable','structured_versions_no_delete','structured_history_delete')", [], |r| r.get(0))? && ["SELECT artifact_id,bot_id,revision,content,digest FROM local_structured_versions LIMIT 0","SELECT artifact_id,bot_id,chat_id,revision,source_revision,source_digest,nonce FROM local_structured_restores LIMIT 0"].iter().all(|sql|self.0.prepare(sql).is_ok());
        let preflight_history_ready:bool=self.0.query_row("SELECT count(*)=2 FROM sqlite_master WHERE type='trigger' AND name IN ('preflight_transitions_no_update','preflight_transitions_no_delete')",[],|r|r.get(0))? && self.0.prepare("SELECT bot_id,revision,chat_id,nonce,record,digest FROM local_preflight_transitions LIMIT 0").is_ok();
        let table_history_ready:bool=self.0.query_row("SELECT count(*)=5 FROM sqlite_master WHERE type='trigger' AND name IN ('table_versions_immutable','table_versions_no_delete','table_restores_immutable','table_restores_no_delete','table_history_delete')",[],|r|r.get(0))? && self.0.prepare("SELECT table_id,bot_id,revision,snapshot,digest FROM local_table_versions LIMIT 0").is_ok() && self.0.prepare("SELECT table_id,bot_id,chat_id,revision,source_revision,source_digest,nonce FROM local_table_restores LIMIT 0").is_ok();
        let personal_history_ready:bool=self.0.query_row("SELECT count(*)=3 FROM sqlite_master WHERE type='trigger' AND name IN ('personal_versions_immutable','personal_versions_delete_guard','personal_delete_history')",[],|r|r.get(0))? && self.0.prepare("SELECT archived FROM personal_context LIMIT 0").is_ok() && self.0.query_row("SELECT version=1 FROM personal_history_schema",[],|r|r.get::<_,bool>(0)).unwrap_or(false) && self.0.prepare("SELECT * FROM personal_context_versions LIMIT 0").is_ok() && self.0.prepare("SELECT nonce,record_id,binding,issued,expires FROM personal_restore_reviews LIMIT 0").is_ok();
        let discussion_lifecycle_ready = crate::group_discussion::lifecycle_ready(&self.0)?;
        let schedule_lifecycle_ready = crate::schedule::lifecycle_ready(&self.0)?;
        let library_removal_ready:bool=self.0.query_row("SELECT count(*)=2 FROM sqlite_master WHERE type='trigger' AND name IN ('library_removals_no_update','library_removals_no_delete')",[],|r|r.get(0))? && self.0.prepare("SELECT nonce,bot_id,chat_id,library_id,payload,digest,recorded_at FROM local_library_removals LIMIT 0").is_ok();
        let saved_job_history_ready = crate::job_saved::history_ready(&self.0)?;
        let project_history_ready = crate::project_store::history_ready(&self.0)?;
        let plan_stop_ready = crate::plans::stop_schema_ready(&self.0)?;
        let dashboard_config_history_ready:bool=self.0.query_row("SELECT count(*)=7 FROM sqlite_master WHERE type='trigger' AND name IN ('dashboard_versions_immutable','dashboard_versions_no_delete','dashboard_restores_immutable','dashboard_restores_no_delete','dashboard_version_state_immutable','dashboard_version_state_no_delete','dashboard_versions_cleanup')",[],|r|r.get(0))? && ["SELECT widget_id,bot_id,first_revision,legacy FROM local_dashboard_version_state LIMIT 0","SELECT widget_id,bot_id,revision,snapshot,digest FROM local_dashboard_versions LIMIT 0","SELECT widget_id,bot_id,chat_id,revision,source_revision,source_digest,nonce FROM local_dashboard_restores LIMIT 0"].iter().all(|q|self.0.prepare(q).is_ok());
        let template_restore_ready = crate::agent_template_library::restoration_ready(&self.0);
        let dispatch_history_ready = crate::dispatch_pause::history_ready(&self.0)?;
        let share_withdrawal_ready = crate::team_registry::withdrawal_ready(&self.0)?;
        let plain_document_history_ready = crate::document_store::history_ready(&self.0)?;
        let milestone_stop_ready = crate::local_event_trigger::stop_schema_ready(&self.0)?;
        let layout_history_ready = crate::dashboard_layout_store::ready(&self.0)?;
        let draft_cancellation_ready = crate::job_store::cancellation::ready(&self.0)?;
        let synthetic_stop_ready = crate::synthetic_event_ingress::stop_ready(&self.0)?;
        let tracking_history_ready = crate::goal_tracking::history_ready(&self.0)?;
        let deadline_lifecycle_ready = crate::deadline_inbox::lifecycle_ready(&self.0)?;
        let desktop_history_ready = crate::desktop_deadline_alert::history_ready(&self.0)?;
        let share_retirement_ready = crate::agent_template_library::retirement_ready(&self.0)?;
        let domain_v2_ready:bool=self.0.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='local_domain_revisions' AND type='table' AND instr(sql,'itinerary')>0 AND instr(sql,'learning')>0 AND instr(sql,'living_report')>0 AND instr(sql,'inventory_dashboard')>0 AND instr(sql,'travel_research')>0 AND instr(sql,'travel_request')>0)",[],|r|r.get(0))?;
        let custom_safety_ready = crate::custom_safety_rule_store::ready(&self.0)?;
        let independent_review_ready =
            crate::security_preflight::independent_action_review::ready(&self.0)?;
        let specialist_ready = crate::team_batches::specialist_execution::ready(&self.0)?;
        let workspace_owner_ready: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('workspace_items') WHERE name='bot_id')",
            [],
            |r| r.get(0),
        )?;
        if version == 11
            && crate::agent_stop::ready(&self.0)?
            && crate::provider_reply_receipts::ready(&self.0)?
            && workspace_owner_ready
            && specialist_ready
            && custom_safety_ready
            && independent_review_ready
            && domain_v2_ready
            && share_retirement_ready
            && desktop_history_ready
            && deadline_lifecycle_ready
            && tracking_history_ready
            && synthetic_stop_ready
            && draft_cancellation_ready
            && layout_history_ready
            && milestone_stop_ready
            && plain_document_history_ready
            && share_withdrawal_ready
            && dispatch_history_ready
            && template_restore_ready
            && dashboard_config_history_ready
            && plan_stop_ready
            && project_history_ready
            && saved_job_history_ready
            && library_removal_ready
            && schedule_lifecycle_ready
            && discussion_lifecycle_ready
            && personal_history_ready
            && table_history_ready
            && preflight_history_ready
            && structured_history_ready
            && routine_hold_ready
            && memory_history_ready
            && batch_stop_ready
            && visibility_ready
            && threads_ready
            && history_timestamp_ready
            && components
            && backend_ready
            && calendar_ready
            && connector_ready
            && google_ready
        {
            let ok:bool=self.0.query_row("SELECT (SELECT max(version) FROM intelligence_migrations)=1 AND (SELECT max(version) FROM personal_context_migrations)=1 AND (SELECT max(version) FROM core_reliability_migrations)=1",[],|r|r.get(0))?;
            return if ok {
                Ok(())
            } else {
                Err(rusqlite::Error::InvalidQuery)
            };
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: u32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match version {
            0 => {
                tx.execute_batch(
                    "CREATE TABLE IF NOT EXISTS chats (
                        id INTEGER PRIMARY KEY, title TEXT NOT NULL, draft TEXT NOT NULL,
                        named INTEGER NOT NULL DEFAULT 0
                     );
                     CREATE TABLE IF NOT EXISTS messages (
                        chat_id INTEGER NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
                        position INTEGER NOT NULL, role TEXT NOT NULL CHECK(role IN ('user','assistant')),
                        body TEXT NOT NULL, PRIMARY KEY(chat_id, position)
                     );
                     CREATE TABLE IF NOT EXISTS settings (
                        id INTEGER PRIMARY KEY CHECK(id = 1), active INTEGER NOT NULL,
                        appearance TEXT NOT NULL, live INTEGER NOT NULL, base_url TEXT NOT NULL, model TEXT NOT NULL,
                        revision INTEGER NOT NULL
                     );
                     PRAGMA user_version = 2;",
                )?;
                Ok(())
            }
            1 => {
                tx.execute_batch(
                    "ALTER TABLE settings ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;
                    PRAGMA user_version = 2;",
                )?;
                Ok(())
            }
            2..=11 => Ok(()),
            _ => Err(rusqlite::Error::InvalidQuery),
        }?;
        if version < 3 {
            tx.execute_batch("CREATE TABLE IF NOT EXISTS workspace_items (id INTEGER PRIMARY KEY, section TEXT NOT NULL, body TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0); PRAGMA user_version=3;")?;
        }
        if version < 4 {
            tx.execute_batch("ALTER TABLE messages ADD COLUMN reacted INTEGER NOT NULL DEFAULT 0; PRAGMA user_version=4;")?;
        }
        if version < 5 {
            tx.execute_batch("CREATE TABLE IF NOT EXISTS profile (id INTEGER PRIMARY KEY CHECK(id=1), name TEXT NOT NULL, avatar BLOB NOT NULL); PRAGMA user_version=5;")?;
        }
        if version < 6 {
            tx.execute_batch("ALTER TABLE messages ADD COLUMN reply_to INTEGER; ALTER TABLE chats ADD COLUMN reply_to INTEGER; PRAGMA user_version=6;")?;
        }
        if version < 7 {
            tx.execute_batch("ALTER TABLE chats ADD COLUMN bot_id INTEGER NOT NULL DEFAULT 0; CREATE TABLE bots (id INTEGER PRIMARY KEY, name TEXT NOT NULL, avatar BLOB NOT NULL, instructions TEXT NOT NULL, notifications INTEGER NOT NULL DEFAULT 0, routine TEXT NOT NULL DEFAULT ''); INSERT INTO bots(id,name,avatar,instructions) SELECT 0,name,avatar,'' FROM profile WHERE id=1; PRAGMA user_version=7;")?;
        }
        if version < 8 {
            tx.execute_batch("CREATE TABLE feed_preferences(id INTEGER PRIMARY KEY CHECK(id=1), prompt TEXT NOT NULL, liked TEXT NOT NULL, generation INTEGER NOT NULL); PRAGMA user_version=8;")?;
        }
        if version < 9 {
            crate::runs::migrate(&tx)?;
        }
        if version < 10 {
            tx.execute_batch(
                "ALTER TABLE settings ADD COLUMN chatgpt_client TEXT; PRAGMA user_version=10;",
            )?;
        }
        if version < 11 {
            crate::runs::normalize_legacy_run_columns(&tx)?;
        }
        let visibility_ready: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('bots') WHERE name='hidden')",
            [],
            |r| r.get(0),
        )?;
        if !visibility_ready {
            tx.execute_batch("ALTER TABLE bots ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0 CHECK(hidden IN(0,1));")?;
        }
        let workspace_scoped: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('workspace_items') WHERE name='bot_id')",
            [],
            |r| r.get(0),
        )?;
        if !workspace_scoped {
            // Existing local items belong to the primary agent; the default is
            // part of the migration so upgrades never reassign them.
            tx.execute_batch(
                "ALTER TABLE workspace_items ADD COLUMN bot_id INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
        crate::runs::migrate_receipts(&tx)?;
        crate::library::migrate(&tx)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS avatar_selections(bot_id INTEGER PRIMARY KEY,avatar_id TEXT NOT NULL,color INTEGER NOT NULL CHECK(color>=0 AND color<8));")?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS presentation_preferences(id INTEGER PRIMARY KEY CHECK(id=1),palette TEXT NOT NULL,avatar_scale TEXT NOT NULL,avatar_backdrop TEXT NOT NULL); CREATE TABLE IF NOT EXISTS archived_conversations(chat_id INTEGER PRIMARY KEY);")?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS core_reliability_migrations(version INTEGER PRIMARY KEY);",
        )?;
        let migrated: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM core_reliability_migrations WHERE version=1)",
            [],
            |r| r.get(0),
        )?;
        if !migrated {
            crate::runs::cancel_orphans(&tx)?;
            tx.execute("INSERT INTO core_reliability_migrations VALUES(1)", [])?;
        }
        crate::intelligence::migrate(&tx)?;
        crate::personal::migrate(&tx)?;
        crate::fitness_tracker_template::goal_plan::migrate(&tx)?;
        tx.execute_batch("CREATE TRIGGER IF NOT EXISTS local_fitness_goal_plan_delete AFTER DELETE ON personal_context BEGIN DELETE FROM local_fitness_goal_plans WHERE goal_id=OLD.id; END;")?;
        crate::goal_tracking::migrate(&tx)?;
        crate::project_store::migrate(&tx)?;
        crate::project_status_sharing::migrate(&tx)?;
        crate::project_links::migrate(&tx)?;
        crate::scheduler_presence::migrate(&tx)?;
        crate::profile_fixture::migrate(&tx)?;
        crate::deadline_inbox::migrate(&tx)?;
        crate::deadline_inbox::migrate_monitor(&tx)?;
        crate::desktop_deadline_alert::migrate(&tx)?;
        crate::plans::migrate(&tx)?;
        crate::agent_stop::migrate(&tx)?;
        crate::provider_reply_receipts::migrate(&tx)?;
        if version < 11 {
            crate::runs::migrate_tools(&tx)?;
            // The legacy step-table replacement drops its attached stop guards.
            crate::plans::migrate(&tx)?;
        }
        crate::local_event_trigger::migrate(&tx)?;
        crate::synthetic_event_ingress::migrate(&tx)?;
        crate::plans::reconcile(&tx)?;
        crate::schedule::migrate(&tx)?;
        crate::local_routine::migrate(&tx)?;
        crate::suggestions::migrate(&tx)?;
        crate::records::migrate(&tx)?;
        crate::job_store::migrate(&tx)?;
        crate::job_shortlist::migrate(&tx)?;
        crate::external_job_review::migrate(&tx)?;
        crate::search::migrate(&tx)?;
        crate::job_saved::migrate(&tx)?;
        crate::table_store::migrate(&tx)?;
        crate::document_store::migrate(&tx)?;
        crate::structured_store::migrate(&tx)?;
        crate::domain_revision_store::migrate(&tx)?;
        crate::calendar_plan::event_review::migrate(&tx)?;
        crate::domain_revision_store::purge_orphans(&tx)?;
        crate::native_calendar_event::purge_orphans(&tx)?;
        crate::grounded_report::migrate(&tx)?;
        crate::content_plan::migrate(&tx)?;
        crate::drive_sheet_fixture::migrate(&tx)?;
        crate::reviewed_cleaning::migrate(&tx)?;
        crate::reviewed_budget::migrate(&tx)?;
        crate::prospect_plan::migrate(&tx)?;
        crate::reviewed_local_report::migrate(&tx)?;
        crate::dashboard_store::migrate(&tx)?;
        crate::coordinator::migrate(&tx)?;
        crate::team_registry::migrate(&tx)?;
        crate::memory_skill::migrate(&tx)?;
        crate::skill_selection::migrate(&tx)?;
        crate::team_batches::migrate(&tx)?;
        crate::team_ai::migrate(&tx)?;
        crate::agent_template_library::migrate(&tx)?;
        crate::group_discussion::migrate(&tx)?;
        crate::backend_worker::migrate(&tx)?;
        crate::benchmark_store::migrate(&tx)?;
        crate::benchmark_store::migrate_observations(&tx)?;
        crate::ats_backend::migrate(&tx)?;
        crate::local_ats::migrate(&tx)?;
        crate::connector_backend::migrate(&tx)?;
        crate::calendar_connector::migrate(&tx)?;
        let threads_ready: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('chats') WHERE name='parent_chat')",
            [],
            |r| r.get(0),
        )?;
        if !threads_ready {
            tx.execute_batch("ALTER TABLE chats ADD COLUMN parent_chat INTEGER;")?;
        }
        let history_timestamp_ready: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('chats') WHERE name='updated_at_ms')",
            [],
            |r| r.get(0),
        )?;
        if !history_timestamp_ready {
            // Never backfill legacy rows with migration time.
            tx.execute_batch("ALTER TABLE chats ADD COLUMN updated_at_ms INTEGER CHECK(updated_at_ms IS NULL OR (typeof(updated_at_ms)='integer' AND updated_at_ms>=0));")?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn persistent(&self) -> bool {
        self.2
    }
    pub(crate) fn connection(&self) -> &Connection {
        &self.0
    }
    pub(crate) fn memory() -> Result<Self, String> {
        let mut s = Self(
            Connection::open_in_memory().map_err(|e| e.to_string())?,
            None,
            false,
        );
        s.migrate_with_timeout(Duration::from_millis(250))
            .map_err(|e| e.to_string())?;
        Ok(s)
    }
    pub(crate) fn intelligence_write<T>(
        &mut self,
        write: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: Option<i64> = tx
            .query_row("SELECT revision FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()?;
        if revision != self.1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let next = revision
            .ok_or(rusqlite::Error::InvalidQuery)?
            .checked_add(1)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        let result = write(&tx)?;
        tx.execute("UPDATE settings SET revision=? WHERE id=1", [next])?;
        tx.commit()?;
        self.1 = Some(next);
        Ok(result)
    }
    /// Hold BEGIN IMMEDIATE while the caller re-reads authoritative
    /// intelligence state and performs a bounded exclusive export, so
    /// a concurrent writer cannot race between check and file create.
    /// No persistent change: settings revision is verified against
    /// this State (same fence as intelligence_write) but not
    /// advanced, and the transaction is rolled back.
    pub(crate) fn intelligence_export_locked<T>(
        &mut self,
        export: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let revision: Option<i64> = tx
            .query_row("SELECT revision FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        if revision != self.1 {
            return Err("stale state revision".into());
        }
        let result = export(&tx);
        let _ = tx.rollback();
        result
    }
    pub fn library(&self, bot: i64) -> rusqlite::Result<Vec<crate::library::Entry>> {
        crate::library::list(&self.0, bot)
    }
    pub fn original_document(
        &self,
        bot: i64,
        id: i64,
    ) -> rusqlite::Result<Option<(crate::library::OriginalInfo, Vec<u8>)>> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        crate::library::original(&self.0, bot, id)
    }
    pub fn import_library(
        &mut self,
        bot: i64,
        item: crate::library::Import,
    ) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::library::insert(&tx, bot, item)?;
        tx.commit()
    }
    pub fn rename_library(
        &mut self,
        bot: i64,
        id: i64,
        old: &str,
        new: &str,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::library::rename(tx, bot, id, old, new))
    }
    #[cfg(test)]
    pub fn remove_library(&mut self, bot: i64, id: i64) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::library::remove(&tx, bot, id)?;
        tx.commit()
    }
    pub fn runs_checked(&self) -> rusqlite::Result<crate::runs::RunList> {
        crate::runs::list_checked(&self.0)
    }
    pub fn operation_policies(
        &self,
        bot: i64,
    ) -> rusqlite::Result<Vec<crate::connector_policy::OperationPolicy>> {
        crate::connector_policy::operation_policies(&self.0, bot)
    }
    pub fn toggle_operation_policy(
        &mut self,
        bot: i64,
        chat: i64,
        expected: crate::connector_policy::OperationPolicy,
    ) -> rusqlite::Result<usize> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::connector_policy::toggle_operation(tx, bot, chat, expected)
        })
    }
    pub fn local_mcp_policy(&self, bot: i64) -> rusqlite::Result<crate::connector_policy::Policy> {
        crate::connector_policy::get(&self.0, bot)
    }
    pub fn toggle_local_mcp(
        &mut self,
        bot: i64,
        chat: i64,
        expected: crate::connector_policy::Policy,
    ) -> rusqlite::Result<usize> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::connector_policy::toggle(tx, bot, chat, expected))
    }
    pub fn deadline_inbox(&self, bot: i64) -> rusqlite::Result<Vec<crate::deadline_inbox::Item>> {
        crate::deadline_inbox::list(&self.0, bot)
    }
    pub fn scan_deadlines(&mut self, bot: i64, chat: i64, now: i64) -> rusqlite::Result<usize> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if !crate::deadline_inbox::has_due(&self.0, bot, now)? {
            return Ok(0);
        }
        self.intelligence_write(|tx| crate::deadline_inbox::scan(tx, bot, chat, now))
    }
    #[cfg(test)]
    pub fn change_deadline(
        &mut self,
        bot: i64,
        item: &crate::deadline_inbox::Item,
        dismiss: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::deadline_inbox::change(tx, bot, item, dismiss))
    }
    pub fn project_links(&self, bot: i64) -> rusqlite::Result<Vec<crate::project_links::Edge>> {
        crate::project_links::list(&self.0, bot)
    }
    pub fn change_project_link(
        &mut self,
        bot: i64,
        chat: i64,
        expected: &[crate::project_links::Edge],
        dependent: &crate::project_record::ProjectRecord,
        prerequisite: &crate::project_record::ProjectRecord,
        add: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::project_links::change(tx, bot, chat, expected, dependent, prerequisite, add)
        })
    }
    pub fn projects(&self, bot: i64) -> rusqlite::Result<Vec<crate::project_store::Project>> {
        crate::project_store::list(&self.0, bot)
    }
    pub fn project_events(&self, bot: i64) -> rusqlite::Result<Vec<crate::project_store::Event>> {
        crate::project_store::events(&self.0, bot)
    }
    pub fn save_project(
        &mut self,
        bot: i64,
        chat: i64,
        old: Option<&crate::project_record::ProjectRecord>,
        edit: crate::project_record::ProjectEdit<'_>,
        now: i64,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::project_store::save(tx, bot, chat, old, edit, now))
    }
    pub fn add_project_item(
        &mut self,
        bot: i64,
        chat: i64,
        p: &crate::project_record::ProjectRecord,
        kind: crate::goal_tracking::ItemKind,
        title: &str,
        due: Option<i64>,
        now: i64,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::project_store::add_item(tx, bot, chat, p, kind, title, due, now)
        })
    }
    pub fn change_project_milestone(
        &mut self,
        bot: i64,
        m: &crate::milestone_record::MilestoneRecord,
        action: crate::milestone_record::MilestoneAction,
        now: i64,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::project_store::change_milestone(tx, bot, m, action, now)
        })
    }
    pub fn change_project_commitment(
        &mut self,
        bot: i64,
        project: i64,
        m: &crate::commitment_record::CommitmentRecord,
        action: crate::commitment_record::CommitmentAction,
        now: i64,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::project_store::change_commitment(tx, bot, project, m, action, now)
        })
    }
    pub fn goal_tracking(&self) -> rusqlite::Result<Vec<crate::goal_tracking::Item>> {
        crate::goal_tracking::list(&self.0)
    }
    pub fn create_tracking(
        &mut self,
        goal: &crate::personal::Record,
        kind: crate::goal_tracking::ItemKind,
        body: &str,
        due: Option<i64>,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::goal_tracking::create(tx, goal, kind, body, due))
    }
    pub fn change_tracking(
        &mut self,
        item: &crate::goal_tracking::Item,
        remove: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::goal_tracking::change(tx, item, remove)?;
            if !remove && !item.done {
                crate::local_event_trigger::on_completion(tx, item, crate::runs::unix_now())?;
            }
            Ok(())
        })
    }
    pub fn personal(&self) -> rusqlite::Result<Vec<crate::personal::Record>> {
        crate::personal::list(&self.0)
    }
    #[cfg(test)]
    pub fn personal_context(&self, bot: i64) -> rusqlite::Result<String> {
        let tx = self.0.unchecked_transaction()?;
        let data = crate::personal::context(&tx, bot)?;
        tx.commit()?;
        Ok(data)
    }
    pub fn create_personal(
        &mut self,
        kind: crate::context_access::Kind,
        category: &str,
        body: &str,
    ) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::personal::create(&tx, kind, category, body)?;
        tx.commit()
    }
    pub fn change_personal(
        &mut self,
        record: &crate::personal::Record,
        change: crate::personal::Change<'_>,
    ) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::personal::change(&tx, record, change)?;
        tx.commit()
    }

    pub fn team_assists(&self, bot: i64) -> rusqlite::Result<Vec<crate::team_ai::Request>> {
        crate::team_ai::list(&self.0, bot)
    }
    pub fn request_team_assist(
        &mut self,
        bot: i64,
        chat: i64,
        input: &crate::team_ai::Input,
    ) -> rusqlite::Result<crate::runs::Run> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_ai::request(tx, bot, chat, input))
    }
    pub fn team_agent_template(
        &self,
        bot: i64,
        chat: i64,
        r: &crate::runs::Run,
    ) -> rusqlite::Result<crate::agent_builder::Draft> {
        let tx = self.0.unchecked_transaction()?;
        let draft = crate::team_ai::agent_template_draft(&tx, bot, chat, r)?;
        tx.commit()?;
        Ok(draft)
    }
    pub fn team_selection(
        &self,
        bot: i64,
        r: &crate::runs::Run,
    ) -> rusqlite::Result<Option<(i64, i64, String)>> {
        let tx = self.0.unchecked_transaction()?;
        let result = crate::team_ai::selection(&tx, bot, r)?;
        tx.commit()?;
        Ok(result)
    }
    pub fn team_plan_draft(&self, bot: i64, r: &crate::runs::Run) -> rusqlite::Result<String> {
        let tx = self.0.unchecked_transaction()?;
        let v = crate::team_ai::plan_draft(&tx, bot, r)?;
        tx.commit()?;
        Ok(v)
    }
    pub fn accept_team_plan(
        &mut self,
        bot: i64,
        r: &crate::runs::Run,
        edited: &str,
    ) -> rusqlite::Result<i64> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_ai::accept_plan(tx, bot, r, edited))
    }
    pub fn team_skill_draft(
        &self,
        bot: i64,
        r: &crate::runs::Run,
    ) -> rusqlite::Result<(String, String)> {
        let tx = self.0.unchecked_transaction()?;
        let result = crate::team_ai::skill_draft(&tx, bot, r)?;
        tx.commit()?;
        Ok(result)
    }
    pub fn set_team_auto(
        &mut self,
        bot: i64,
        b: &crate::team_batches::Batch,
        enabled: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_batches::set_auto(tx, bot, b, enabled))
    }
    pub fn dispatch_pause(&self) -> rusqlite::Result<crate::dispatch_pause::Pause> {
        crate::dispatch_pause::get(&self.0)
    }
    #[cfg(test)]
    pub fn set_dispatch_pause(
        &mut self,
        expected: crate::dispatch_pause::Pause,
        paused: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::dispatch_pause::set(tx, expected, paused))
    }
    pub fn tick_team_auto(&mut self) -> rusqlite::Result<usize> {
        if !self.2 {
            return Ok(0);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if crate::dispatch_pause::get(&tx)?.paused {
            tx.commit()?;
            return Ok(0);
        }
        let n = crate::team_batches::tick_auto(&tx)?;
        tx.commit()?;
        Ok(n)
    }
    pub fn team_batches(&self, bot: i64) -> rusqlite::Result<Vec<crate::team_batches::Batch>> {
        crate::team_batches::list(&self.0, bot)
    }
    pub fn create_team_batch(&mut self, bot: i64, chat: i64, raw: &str) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_batches::create(tx, bot, chat, raw))
    }
    pub fn propose_ready_tasks(
        &mut self,
        bot: i64,
        b: &crate::team_batches::Batch,
    ) -> rusqlite::Result<usize> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_batches::propose_ready(tx, bot, b))
    }
    pub fn skill_selections(
        &self,
        bot: i64,
    ) -> rusqlite::Result<std::collections::HashMap<String, crate::skill_selection::Selection>>
    {
        crate::skill_selection::current(&self.0, bot)
    }
    pub fn skill_evidence(
        &self,
        bot: i64,
    ) -> rusqlite::Result<std::collections::HashMap<i64, crate::skill_selection::Evidence>> {
        crate::skill_selection::evidence(&self.0, bot)
    }
    pub fn promoted_skills(&self, bot: i64) -> rusqlite::Result<Vec<i64>> {
        crate::skill_selection::promoted(&self.0, bot)
    }
    pub fn change_skill_selection(
        &mut self,
        bot: i64,
        p: &crate::team_registry::Procedure,
        expected: Option<&crate::skill_selection::Selection>,
        action: crate::skill_selection::Action,
        review: Option<(
            &crate::skill_selection::Evidence,
            &crate::skill_selection::Policy,
        )>,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::skill_selection::change(tx, bot, p, expected, action, review)
        })
    }
    pub fn skill_evaluations(
        &self,
        bot: i64,
    ) -> rusqlite::Result<std::collections::HashMap<i64, String>> {
        crate::team_registry::evaluation_labels(&self.0, bot)
    }
    pub fn save_skill_evaluation(
        &mut self,
        bot: i64,
        proc: &crate::team_registry::Procedure,
        raw: &str,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_registry::save_evaluation(tx, bot, proc, raw))
    }
    pub fn procedures(&self, bot: i64) -> rusqlite::Result<Vec<crate::team_registry::Procedure>> {
        crate::team_registry::list(&self.0, bot)
    }
    pub fn shared_results(&self, bot: i64) -> rusqlite::Result<Vec<crate::team_registry::Shared>> {
        crate::team_registry::shares(&self.0, bot)
    }
    pub fn save_workflow(&mut self, bot: i64, p: &crate::plans::Plan) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_registry::save_workflow(tx, bot, p))
    }
    pub fn save_skill(
        &mut self,
        bot: i64,
        r: &crate::runs::Run,
        name: &str,
        body: &str,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_registry::save_skill(tx, bot, r, name, body))
    }
    pub fn share_handoff(
        &mut self,
        bot: i64,
        r: &crate::runs::Run,
        body: &str,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::team_registry::share(tx, bot, r, body))
    }
    pub fn coordinator_handoffs(&self) -> rusqlite::Result<Vec<crate::coordinator::Handoff>> {
        crate::coordinator::handoffs(&self.0)
    }
    pub fn coordinator_requests(&self) -> rusqlite::Result<Vec<crate::coordinator::Request>> {
        crate::coordinator::pending(&self.0)
    }
    pub fn request_plan(
        &mut self,
        bot: i64,
        chat: i64,
        goal: &crate::personal::Record,
        predecessor: Option<i64>,
    ) -> rusqlite::Result<crate::runs::Run> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::coordinator::request(tx, bot, chat, goal, predecessor))
    }
    pub fn accept_plan(
        &mut self,
        bot: i64,
        run: &crate::runs::Run,
        edited: &str,
    ) -> rusqlite::Result<i64> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::coordinator::accept(tx, bot, run, edited))
    }
    pub fn dismiss_plan(&mut self, bot: i64, run: &crate::runs::Run) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::coordinator::dismiss(tx, bot, run))
    }
    pub fn plans(&self) -> rusqlite::Result<Vec<crate::plans::Plan>> {
        crate::plans::list(&self.0)
    }
    pub fn create_plan(
        &mut self,
        goal: &crate::personal::Record,
        bot: i64,
        chat: i64,
        text: &str,
    ) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::plans::create(&tx, goal, bot, chat, text)?;
        tx.commit()
    }
    pub fn cancel_plan(&mut self, plan: &crate::plans::Plan, bot: i64) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::plans::cancel(&tx, plan, bot)?;
        tx.commit()
    }
    #[cfg(test)]
    pub fn runs(&self) -> rusqlite::Result<Vec<crate::runs::Run>> {
        crate::runs::list(&self.0)
    }
    pub fn source_records(&self, bot: i64) -> rusqlite::Result<Vec<crate::records::Record>> {
        crate::records::list(&self.0, bot)
    }
    pub fn structured_artifacts(
        &self,
        bot: i64,
    ) -> rusqlite::Result<Vec<crate::structured_store::Record>> {
        crate::structured_store::list(&self.0, bot)
    }
    pub fn save_structured(
        &mut self,
        bot: i64,
        chat: i64,
        old: Option<&crate::structured_store::Record>,
        content: &crate::structured_store::Content,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::structured_store::save(tx, bot, chat, old, content))
    }
    pub fn documents(&self, bot: i64) -> rusqlite::Result<Vec<crate::document_store::Document>> {
        crate::document_store::list(&self.0, bot)
    }
    pub fn save_document(
        &mut self,
        bot: i64,
        chat: i64,
        old: Option<&crate::document_store::Document>,
        kind: crate::document_store::Kind,
        title: &str,
        body: &str,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::document_store::save(tx, bot, chat, old, kind, title, body)
        })
    }
    pub fn remove_document(
        &mut self,
        bot: i64,
        chat: i64,
        d: &crate::document_store::Document,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::document_store::remove(tx, bot, chat, d))
    }
    pub fn dashboard_layout(
        &self,
        bot: i64,
        widgets: &[crate::dashboard_store::Widget],
    ) -> rusqlite::Result<crate::dashboard_layout_store::Layout> {
        crate::dashboard_layout_store::get(&self.0, bot, widgets)
    }
    pub fn edit_dashboard_layout(
        &mut self,
        bot: i64,
        chat: i64,
        expected: &crate::dashboard_layout_store::Layout,
        old: crate::dashboard_grid_layout::WidgetRect,
        new: crate::dashboard_grid_layout::WidgetRect,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::dashboard_layout_store::edit(tx, bot, chat, expected, old, new)
        })
    }
    pub fn dashboard_events(
        &self,
        bot: i64,
    ) -> rusqlite::Result<Vec<crate::dashboard_history::Event>> {
        crate::dashboard_history::events(&self.0, bot)
    }
    pub fn move_dashboard_card(
        &mut self,
        bot: i64,
        chat: i64,
        expected: &[crate::dashboard_store::Widget],
        w: &crate::dashboard_store::Widget,
        earlier: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::dashboard_history::move_card(tx, bot, chat, expected, w, earlier)
        })
    }
    pub fn dashboard_refresh_policies(
        &self,
        bot: i64,
    ) -> rusqlite::Result<Vec<crate::dashboard_refresh::Policy>> {
        crate::dashboard_refresh::list(&self.0, bot)
    }
    pub fn tick_dashboard_refresh(&mut self, bot: i64, now: i64) -> rusqlite::Result<bool> {
        if !self.2 || !crate::dashboard_refresh::has_due(&self.0, bot, now)? {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = crate::dashboard_refresh::tick(&tx, bot, now)?;
        tx.commit()?;
        Ok(changed)
    }
    pub fn dashboard_widgets(
        &self,
        bot: i64,
    ) -> rusqlite::Result<Vec<crate::dashboard_store::Widget>> {
        crate::dashboard_store::list(&self.0, bot)
    }
    pub fn save_dashboard_widget(
        &mut self,
        bot: i64,
        chat: i64,
        old: Option<&crate::dashboard_store::Widget>,
        source: &crate::table_store::Table,
        config: &crate::dashboard_store::Config,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::dashboard_store::save(tx, bot, chat, old, source, config)
        })
    }
    pub fn duplicate_dashboard_widget(
        &mut self,
        bot: i64,
        chat: i64,
        w: &crate::dashboard_store::Widget,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::dashboard_store::duplicate(tx, bot, chat, w))
    }
    pub fn remove_dashboard_widget(
        &mut self,
        bot: i64,
        chat: i64,
        w: &crate::dashboard_store::Widget,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::dashboard_store::remove(tx, bot, chat, w))
    }
    pub fn tables(&self, bot: i64) -> rusqlite::Result<Vec<crate::table_store::Table>> {
        crate::table_store::list(&self.0, bot)
    }
    pub fn save_table(
        &mut self,
        bot: i64,
        chat: i64,
        expected: Option<&crate::table_store::Table>,
        title: &str,
        data: &crate::artifact_table::ArtifactTable,
        formulas: Option<&str>,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::table_store::save_with_formulas(tx, bot, chat, expected, title, data, formulas)
        })
    }
    pub fn job_visibility(
        &self,
        bot: i64,
    ) -> rusqlite::Result<std::collections::HashMap<i64, crate::job_saved::Visibility>> {
        crate::job_saved::list(&self.0, bot)
    }
    pub fn job_snapshot(&self, bot: i64) -> rusqlite::Result<crate::job_store::Snapshot> {
        crate::job_store::snapshot(&self.0, bot)
    }
    pub fn save_candidate(
        &mut self,
        base: Option<i64>,
        facts: [String; crate::job_store::LABELS.len()],
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::job_store::save_candidate(tx, base, facts))
    }
    pub fn resume_suggestions(
        &self,
        bot: i64,
        run: &crate::runs::Run,
    ) -> rusqlite::Result<[String; crate::job_store::LABELS.len()]> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self.0.unchecked_transaction()?;
        let fields = crate::resume_review::review(&tx, bot, run)?;
        tx.commit()?;
        Ok(fields)
    }
    pub fn save_reviewed_resume_profile(
        &mut self,
        bot: i64,
        run: &crate::runs::Run,
        base: Option<i64>,
        facts: [String; crate::job_store::LABELS.len()],
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::resume_review::review(tx, bot, run)?;
            crate::job_store::save_candidate(tx, base, facts)?;
            let version=crate::job_store::candidate(tx)?.ok_or(rusqlite::Error::InvalidQuery)?.id;
            if Some(version)!=base {
                let resume=crate::job_store::resume_row(tx,bot)?.ok_or(rusqlite::Error::InvalidQuery)?.id;
                tx.execute("INSERT INTO job_candidate_extractions(candidate_version,run_id,resume_version) VALUES(?,?,?)",params![version,run.id,resume])?;
            }
            Ok(())
        })
    }
    pub fn select_job_resume(&mut self, bot: i64, id: i64) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::job_store::select_resume(tx, bot, id))
    }
    pub fn prepare_job(
        &mut self,
        bot: i64,
        record: &crate::records::Record,
        candidate: i64,
        resume: i64,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            if !crate::job_saved::visible(tx, bot, record.id)? {
                return Err(rusqlite::Error::InvalidQuery);
            }
            crate::job_store::prepare(tx, bot, record, candidate, resume)
        })
    }
    pub fn change_job_fields(
        &mut self,
        bot: i64,
        draft: &crate::job_store::Draft,
        action: crate::job_store::FieldAction,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::job_store::change_fields(tx, bot, draft, action))
    }
    #[cfg(test)]
    pub fn cancel_job(
        &mut self,
        bot: i64,
        draft: &crate::job_store::Draft,
    ) -> rusqlite::Result<()> {
        if !self.2 || draft.bot != bot {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let chat:i64=self.0.query_row("SELECT id FROM chats WHERE bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id) ORDER BY id LIMIT 1",[bot],|r|r.get(0))?;
        let r = crate::job_store::cancellation::preview(&self.0, bot, chat, draft)?;
        self.intelligence_write(|tx| {
            crate::job_store::cancellation::confirm(tx, bot, chat, &r, r.nonce()).map(|_| ())
        })
    }
    pub fn saved_sources(&self, bot: i64) -> rusqlite::Result<Vec<i64>> {
        crate::records::saved(&self.0, bot)
    }
    pub fn save_source(&mut self, bot: i64, run: &crate::runs::Run) -> rusqlite::Result<usize> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::records::save(tx, bot, run))
    }
    pub fn save_calendar(
        &mut self,
        p: &crate::calendar_plan::Preview,
        now: i64,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::calendar_plan::save(tx, p, now))
    }
    pub fn calendar_labels(&self, bot: i64) -> rusqlite::Result<Vec<(i64, String)>> {
        crate::calendar_plan::occurrence_labels(&self.0, bot)
    }
    pub fn recurring_briefings(
        &self,
        bot: i64,
    ) -> rusqlite::Result<Vec<crate::calendar_plan::RecurringBriefing>> {
        crate::calendar_plan::recurring_list(&self.0, bot)
    }
    pub fn cancel_recurring_briefing(
        &mut self,
        bot: i64,
        b: &crate::calendar_plan::RecurringBriefing,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::calendar_plan::cancel_recurring(tx, bot, b))
    }
    pub fn briefings(&self, bot: i64) -> rusqlite::Result<Vec<crate::calendar_plan::Briefing>> {
        crate::calendar_plan::list(&self.0, bot)
    }
    pub fn tick_briefing(&mut self, bot: i64, now: i64) -> rusqlite::Result<bool> {
        if !self.2 || !crate::calendar_plan::has_due(&self.0, bot, now)? {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = crate::calendar_plan::tick(&tx, bot, now)?;
        tx.commit()?;
        Ok(changed)
    }
    pub fn cancel_briefing(
        &mut self,
        bot: i64,
        b: &crate::calendar_plan::Briefing,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| crate::calendar_plan::cancel(tx, bot, b))
    }
    pub fn schedules(&self) -> rusqlite::Result<crate::schedule::ScheduleList> {
        crate::schedule::list(&self.0)
    }
    pub fn schedule_proposal(
        &mut self,
        bot: i64,
        chat: i64,
        raw: &str,
        command: &str,
        recurring: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            let draft: String = tx.query_row(
                "SELECT draft FROM chats WHERE id=? AND bot_id=?",
                params![chat, bot],
                |r| r.get(0),
            )?;
            if draft.trim() != command {
                return Err(rusqlite::Error::InvalidQuery);
            }
            crate::schedule::create(tx, bot, chat, raw, crate::runs::unix_now(), recurring)?;
            tx.execute(
                "UPDATE chats SET draft='' WHERE id=? AND bot_id=?",
                params![chat, bot],
            )?;
            Ok(())
        })
    }
    pub fn schedule_cron(
        &mut self,
        bot: i64,
        chat: i64,
        raw: &str,
        command: &str,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            let draft: String = tx.query_row(
                "SELECT draft FROM chats WHERE id=? AND bot_id=?",
                params![chat, bot],
                |r| r.get(0),
            )?;
            if draft.trim() != command {
                return Err(rusqlite::Error::InvalidQuery);
            }
            crate::schedule::create_cron(tx, bot, chat, raw, crate::runs::unix_now())?;
            tx.execute(
                "UPDATE chats SET draft='' WHERE id=? AND bot_id=?",
                params![chat, bot],
            )?;
            Ok(())
        })
    }
    pub fn schedule_cron_labels(&self, bot: i64) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut q = self.0.prepare(
            "SELECT r.schedule_id,r.rule FROM schedule_cron_rules r JOIN scheduled_proposals s ON s.id=r.schedule_id WHERE s.bot_id=? ORDER BY r.schedule_id",
        )?;
        q.query_map([bot], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }
    pub fn confirm_cron_edit(
        &mut self,
        bot: i64,
        chat: i64,
        r: &crate::schedule::CronEditReview,
        raw: &str,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::schedule::confirm_cron_edit(tx, bot, chat, r, raw, crate::runs::unix_now())
        })
    }
    pub fn edit_schedule(
        &mut self,
        bot: i64,
        expected: &crate::schedule::Schedule,
        raw: &str,
        recurring: bool,
    ) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::schedule::edit(tx, bot, expected, raw, crate::runs::unix_now(), recurring)
        })
    }
    pub fn cancel_schedule(&mut self, bot: i64, id: i64) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::schedule::cancel(&tx, bot, id)?;
        tx.commit()
    }
    pub fn pause_schedule(&mut self, bot: i64, id: i64, pause: bool) -> rusqlite::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::schedule::pause(&tx, bot, id, pause, crate::runs::unix_now())?;
        tx.commit()
    }
    pub fn scheduler_presence(
        &self,
    ) -> rusqlite::Result<Option<crate::scheduler_presence::Presence>> {
        crate::scheduler_presence::get(&self.0)
    }
    pub fn scheduler_heartbeat(&mut self) -> rusqlite::Result<()> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::scheduler_presence::record(&tx, crate::runs::unix_now() as i64, std::process::id())?;
        tx.commit()
    }
    pub fn scheduler_desktop_alert(&mut self) -> rusqlite::Result<bool> {
        if !self.2 {
            return Ok(false);
        }
        crate::desktop_deadline_alert::tick(&mut self.0, crate::runs::unix_now() as i64)
    }
    pub fn scheduler_maintenance(&mut self) -> rusqlite::Result<bool> {
        if !self.2 {
            return Ok(false);
        }
        let now = crate::runs::unix_now() as i64;
        let due:bool=self.0.query_row("SELECT EXISTS(SELECT 1 FROM agent_runs WHERE status='running' AND lease_until<=?) OR EXISTS(SELECT 1 FROM backend_worker_leases WHERE status='cancel_requested' OR (status='running' AND lease_until<=?)) OR EXISTS(SELECT 1 FROM local_scheduled_briefings WHERE status='pending' AND due<=?) OR EXISTS(SELECT 1 FROM local_dashboard_refresh WHERE active=1 AND next_due<=?) OR EXISTS(SELECT 1 FROM recurring_local_briefings WHERE status='active' AND next_due<=?) OR EXISTS(SELECT 1 FROM deadline_monitor_policies WHERE enabled=1 AND next_due<=?)",rusqlite::params![now,now,now,now,now,now],|r|r.get(0))?;
        let mut changed = false;
        if due {
            let tx = self
                .0
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            changed |= !crate::runs::recover_expired_in(&tx, now as u64)?.is_empty();
            if !crate::dispatch_pause::get(&tx)?.paused {
                changed |= crate::deadline_inbox::tick_monitor(&tx, now)?;
                let bot:Option<i64>=tx.query_row("SELECT bot_id FROM (SELECT bot_id,due AS due_at FROM local_scheduled_briefings WHERE status='pending' UNION ALL SELECT bot_id,next_due AS due_at FROM recurring_local_briefings WHERE status='active') WHERE due_at<=? ORDER BY due_at,bot_id LIMIT 1",[now],|r|r.get(0)).optional()?;
                if let Some(bot) = bot {
                    changed |= crate::calendar_plan::tick(&tx, bot, now)?;
                }
                let bot:Option<i64>=tx.query_row("SELECT bot_id FROM local_dashboard_refresh WHERE active=1 AND next_due<=? ORDER BY next_due,widget_id LIMIT 1",[now],|r|r.get(0)).optional()?;
                if let Some(bot) = bot {
                    changed |= crate::dashboard_refresh::tick(&tx, bot, now)?;
                }
            }
            tx.commit()?;
        }
        let batch_due: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM coordinator_worker_policies) OR EXISTS(SELECT 1 FROM local_output_routines WHERE status='active')",
            [],
            |r| r.get(0),
        )?;
        if batch_due {
            let tx = self
                .0
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            changed |= crate::team_batches::tick_worker(&tx, now)?;
            changed |= crate::local_routine::tick(&tx, now as u64)?;
            tx.commit()?;
        }
        changed |= self.tick_schedule()?;
        Ok(changed)
    }
    pub fn tick_schedule(&mut self) -> rusqlite::Result<bool> {
        if !self.2 {
            return Ok(false);
        }
        crate::schedule::tick(&mut self.0, crate::runs::unix_now())
    }
    pub fn propose_run(
        &mut self,
        bot: i64,
        chat: i64,
        operation: crate::runs::Operation,
        payload: &str,
        command: &str,
    ) -> rusqlite::Result<crate::runs::Run> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: Option<i64> = tx
            .query_row("SELECT revision FROM settings WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if revision != self.1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let revision = revision.ok_or(rusqlite::Error::InvalidQuery)?;
        let draft: String = tx.query_row(
            "SELECT draft FROM chats WHERE id=? AND bot_id=?",
            params![chat, bot],
            |row| row.get(0),
        )?;
        if draft.trim() != command {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let suggested = crate::suggestions::is_command(command);
        let generated;
        let payload = if command.starts_with("/resume-extract ") {
            if !self.2 || operation != crate::runs::Operation::Reason {
                return Err(rusqlite::Error::InvalidQuery);
            }
            generated = crate::resume_review::prepare(&tx, bot, command)?;
            generated.as_str()
        } else if suggested {
            if !self.2 || operation != crate::runs::Operation::Reason {
                return Err(rusqlite::Error::InvalidQuery);
            }
            generated = crate::suggestions::prepare(&tx, bot, chat, command)?;
            generated.as_str()
        } else {
            payload
        };
        let run = crate::runs::insert_proposal(&tx, bot, chat, operation, payload, Some(revision))?;
        if suggested {
            crate::suggestions::record(&tx, run.id, command)?;
        }
        tx.execute(
            "UPDATE chats SET draft='' WHERE id=? AND bot_id=?",
            params![chat, bot],
        )?;
        let next_revision = revision
            .checked_add(1)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        tx.execute("UPDATE settings SET revision=? WHERE id=1", [next_revision])?;
        tx.commit()?;
        self.1 = Some(next_revision);
        Ok(run)
    }
    pub fn pending_suggestions(&self) -> rusqlite::Result<Vec<i64>> {
        crate::suggestions::pending(&self.0)
    }
    pub fn expand_suggestions(
        &mut self,
        bot: i64,
        parent: &crate::runs::Run,
    ) -> rusqlite::Result<Vec<i64>> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let children = crate::suggestions::expand(&tx, bot, parent)?;
        tx.commit()?;
        Ok(children)
    }
    pub fn propose_composio_offline_read(
        &mut self,
        bot: i64,
        chat: i64,
    ) -> rusqlite::Result<crate::runs::Run> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let c = crate::composio_adapter::fixture_catalog()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        crate::composio_adapter::propose(
            &mut self.0,
            bot,
            chat,
            &c,
            crate::composio_adapter::OFFLINE_FIXTURE_TOOL,
            &serde_json::json!({}),
            crate::composio_adapter::OFFLINE_FIXTURE_ENDPOINT,
        )
    }
    pub fn propose_composio_rest_read(
        &mut self,
        bot: i64,
        chat: i64,
    ) -> rusqlite::Result<crate::runs::Run> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let c = crate::composio_adapter::fixture_catalog()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        crate::composio_adapter::propose(
            &mut self.0,
            bot,
            chat,
            &c,
            crate::composio_adapter::REST_READ_TOOL,
            &serde_json::json!({}),
            crate::composio_adapter::REST_ENDPOINT,
        )
    }
    pub fn decide_run(
        &mut self,
        bot: i64,
        run: &crate::runs::Run,
        decision: crate::runs::Decision,
    ) -> rusqlite::Result<()> {
        if matches!(decision, crate::runs::Decision::Approve)
            && (crate::composio_adapter::offline_endpoint(run.operation, &run.payload)
                || crate::composio_adapter::rest_endpoint(run.operation, &run.payload))
        {
            let c = crate::composio_adapter::fixture_catalog()
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            crate::composio_adapter::approve(
                &mut self.0,
                bot,
                run,
                &c,
                crate::composio_adapter::Access::Read,
            )?;
            return Ok(());
        }
        crate::runs::decide(&mut self.0, bot, run, decision)
    }
    pub fn execute_parallel_run(&mut self) -> rusqlite::Result<crate::runs::Execution> {
        crate::runs::execute_with_capacity(
            &mut self.0,
            crate::runs::unix_now(),
            self.2,
            if self.2 { 2 } else { 1 },
        )
    }
    #[cfg(test)]
    pub fn execute_run(&mut self) -> rusqlite::Result<crate::runs::Execution> {
        crate::runs::execute_one_scoped(&mut self.0, crate::runs::unix_now(), self.2)
    }
    pub fn ats_reviews(&self, bot: i64) -> rusqlite::Result<Vec<crate::ats_backend::ReviewRecord>> {
        crate::ats_backend::list(&self.0, bot)
    }
    pub fn prepare_ats_manifest(
        &mut self,
        bot: i64,
        draft: &crate::job_store::Draft,
        detection: i64,
        answers: Vec<crate::ats_backend::Answer>,
    ) -> rusqlite::Result<crate::ats_backend::Manifest> {
        let tx = self.0.transaction()?;
        crate::ats_backend::prepare(&tx, bot, draft, detection, answers)
    }
    pub fn propose_ats_manifest(
        &mut self,
        bot: i64,
        m: &crate::ats_backend::Manifest,
    ) -> rusqlite::Result<i64> {
        self.intelligence_write(|tx| crate::ats_backend::propose(tx, bot, m))
    }
    pub fn approve_ats_manifest(
        &mut self,
        bot: i64,
        id: i64,
        m: &crate::ats_backend::Manifest,
    ) -> rusqlite::Result<()> {
        self.intelligence_write(|tx| crate::ats_backend::approve(tx, bot, id, m))
    }
    pub fn validate_ats_fixture(
        &mut self,
        bot: i64,
        id: i64,
        m: &crate::ats_backend::Manifest,
    ) -> rusqlite::Result<crate::ats_backend::Receipt> {
        self.intelligence_write(|tx| crate::ats_backend::validate_fixture(tx, bot, id, m))
    }
    pub fn ats_receipt(
        &mut self,
        bot: i64,
        id: i64,
    ) -> rusqlite::Result<crate::ats_backend::Receipt> {
        let tx = self.0.transaction()?;
        crate::ats_backend::receipt(&tx, bot, id)
    }
    pub fn controlled_benchmarks(
        &self,
        bot: i64,
    ) -> rusqlite::Result<Vec<crate::benchmark_store::Record>> {
        crate::benchmark_store::list(&self.0, bot)
    }
    pub fn create_reviewed_benchmark(
        &mut self,
        bot: i64,
        chat: i64,
        skill: &crate::team_registry::Procedure,
        cases: Vec<crate::skill_benchmark::Case>,
        rubric: String,
    ) -> rusqlite::Result<i64> {
        if !self.2 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.intelligence_write(|tx| {
            crate::benchmark_store::create_reviewed(tx, bot, chat, skill, cases, rubric)
        })
    }
    pub fn create_benchmark(
        &mut self,
        bot: i64,
        chat: i64,
        skill: &crate::team_registry::Procedure,
        cases: Vec<crate::skill_benchmark::Case>,
        rubric: String,
    ) -> rusqlite::Result<i64> {
        self.intelligence_write(|tx| {
            crate::benchmark_store::create(tx, bot, chat, skill, cases, rubric)
        })
    }
    pub fn benchmark_summary(
        &mut self,
        bot: i64,
        id: i64,
    ) -> rusqlite::Result<crate::skill_benchmark::Summary> {
        let tx = self.0.transaction()?;
        crate::benchmark_store::summary(&tx, bot, id)
    }
    pub fn score_benchmark(
        &mut self,
        bot: i64,
        id: i64,
        review: crate::skill_benchmark::Review,
    ) -> rusqlite::Result<()> {
        self.intelligence_write(|tx| crate::benchmark_store::score(tx, bot, id, review))
    }
    pub fn worker_quarantines(
        &self,
        owner: i64,
    ) -> rusqlite::Result<Vec<crate::backend_worker::Quarantine>> {
        crate::backend_worker::quarantines(&self.0, owner)
    }
    pub fn reconcile_worker(
        &mut self,
        owner: i64,
        expected: &crate::backend_worker::Quarantine,
        confirmed_stopped: bool,
        evidence: &str,
    ) -> rusqlite::Result<()> {
        self.intelligence_write(|tx| {
            crate::backend_worker::reconcile(tx, owner, expected, confirmed_stopped, evidence)
        })
    }
    pub fn cancel_worker(&mut self, owner: i64, id: i64) -> rusqlite::Result<bool> {
        crate::backend_worker::request_cancel(
            &mut self.0,
            id,
            owner,
            crate::runs::unix_now() as i64,
        )
    }
    pub fn heartbeat_run(&mut self, id: i64, claim: &str) -> rusqlite::Result<bool> {
        crate::backend_worker::pulse(&mut self.0, id, claim, crate::runs::unix_now())
    }
    pub fn finish_run(
        &mut self,
        id: i64,
        claim: &str,
        outcome: &Result<String, String>,
        uncertain: bool,
    ) -> rusqlite::Result<bool> {
        crate::runs::finish_reason(
            &mut self.0,
            id,
            claim,
            outcome,
            crate::runs::unix_now(),
            uncertain,
        )
    }

    pub fn finish_run_observed(
        &mut self,
        id: i64,
        claim: &str,
        outcome: &Result<String, String>,
        uncertain: bool,
        observation: Option<&crate::benchmark_store::Observation>,
    ) -> rusqlite::Result<bool> {
        crate::runs::finish_reason_observed(
            &mut self.0,
            id,
            claim,
            outcome,
            crate::runs::unix_now(),
            uncertain,
            observation,
        )
    }
    pub fn load(&mut self) -> rusqlite::Result<Option<Saved>> {
        let settings = self
            .0
            .query_row(
                "SELECT active, appearance, live, base_url, model, revision, chatgpt_client FROM settings WHERE id=1",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        ProviderConfig {
                            live: row.get(2)?,
                            base_url: row.get(3)?,
                            model: row.get(4)?,
                            chatgpt_client: row.get(6)?,
                        },
                        row.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((active, appearance, provider, revision)) = settings else {
            return Ok(None);
        };
        self.1 = Some(revision);
        let mut query = self
            .0
            .prepare("SELECT id, title, draft, named, reply_to, bot_id, EXISTS(SELECT 1 FROM archived_conversations a WHERE a.chat_id=chats.id), parent_chat, updated_at_ms FROM chats ORDER BY id")?;
        let mut messages = self.0.prepare(
            "SELECT role, body, reacted, reply_to FROM messages WHERE chat_id=? ORDER BY position",
        )?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, bool>(6)?,
                row.get::<_, Option<i64>>(7)?,
                row.get::<_, Option<i64>>(8)?,
            ))
        })?;
        let mut chats = Vec::new();
        for row in rows {
            let (id, title, draft, named, reply_to, bot_id, archived, parent_chat, updated_at_ms) =
                row?;
            let history = messages
                .query_map([id], |row| {
                    let role = if row.get::<_, String>(0)? == "user" {
                        Role::User
                    } else {
                        Role::Assistant
                    };
                    let mut entry = Message::new(role, row.get::<_, String>(1)?);
                    entry.reacted = row.get(2)?;
                    entry.reply_to = row
                        .get::<_, Option<i64>>(3)?
                        .and_then(|v| usize::try_from(v).ok());
                    Ok(entry)
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut chat = Conversation::new(id, title, history);
            chat.named = named;
            chat.bot_id = bot_id;
            chat.archived = archived;
            chat.parent_chat = parent_chat;
            chat.updated_at_ms = updated_at_ms.filter(|ms| *ms >= 0);
            chat.reply_to = reply_to
                .and_then(|v| usize::try_from(v).ok())
                .filter(|i| *i < chat.messages.len());
            chat.draft.replace_text(draft);
            chats.push(chat);
        }
        // Corrupt or legacy links are quarantined as standalone chats; keep
        // their transcript accessible. Strictly older parents prevent cycles.
        let owners: std::collections::HashMap<_, _> =
            chats.iter().map(|c| (c.id, c.bot_id)).collect();
        for chat in &mut chats {
            if chat.parent_chat.is_some_and(|parent| {
                parent >= chat.id || owners.get(&parent) != Some(&chat.bot_id)
            }) {
                chat.parent_chat = None;
            }
        }
        let mut workspace = self
            .0
            .prepare("SELECT id,section,body,done,bot_id FROM workspace_items ORDER BY id")?;
        let items = workspace
            .query_map([], |row| {
                let section = Section::from_key(&row.get::<_, String>(1)?)
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                Ok(Item {
                    id: row.get(0)?,
                    bot: row.get(4)?,
                    section,
                    body: row.get(2)?,
                    done: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let profile = self
            .0
            .query_row("SELECT name,avatar FROM profile WHERE id=1", [], |row| {
                Ok(crate::profile::Profile::from_parts(
                    row.get(0)?,
                    row.get(1)?,
                ))
            })
            .optional()?
            .unwrap_or_default();
        let mut bot_query = self.0.prepare(
            "SELECT id,name,avatar,instructions,notifications,routine,hidden FROM bots ORDER BY id",
        )?;
        let mut bots = bot_query
            .query_map([], |row| {
                Ok(crate::profile::Bot {
                    id: row.get(0)?,
                    profile: crate::profile::Profile::from_parts(row.get(1)?, row.get(2)?),
                    instructions: row.get(3)?,
                    notifications: row.get(4)?,
                    routine: row.get(5)?,
                    hidden: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for bot in &mut bots {
            let selected = self
                .0
                .query_row(
                    "SELECT avatar_id,color FROM avatar_selections WHERE bot_id=?",
                    [bot.id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?)),
                )
                .optional()?;
            if let Some((id, color)) = selected
                && let Some(selection) = crate::avatar3d::Selection::from_id(&id, color)
            {
                bot.profile.character = Some(selection);
            }
        }
        let (feed_prompt,feed_liked,feed_generation)=self.0.query_row("SELECT prompt,liked,generation FROM feed_preferences WHERE id=1",[],|r| {
            let raw:String=r.get(1)?;
            Ok((r.get(0)?,serde_json::from_str::<Vec<usize>>(&raw).unwrap_or_default(),r.get(2)?))
        }).optional()?.unwrap_or_else(||("Make me a feed about my interests. Keep the tone clear and direct, ensure it is quick to skim, and avoid clickbait.".into(),Vec::new(),0));
        let presentation=self.0.query_row("SELECT palette,avatar_scale,avatar_backdrop FROM presentation_preferences WHERE id=1",[],|r|Ok(crate::theme::Presentation{
            palette:crate::theme::ChatPalette::from_label(&r.get::<_,String>(0)?),
            avatar_scale:crate::theme::AvatarScale::from_label(&r.get::<_,String>(1)?),
            avatar_backdrop:crate::theme::AvatarBackdrop::from_label(&r.get::<_,String>(2)?),
        })).optional()?.unwrap_or_default();
        Ok(Some(Saved {
            presentation,
            feed_prompt,
            feed_liked,
            feed_generation,
            bots,
            profile,
            items,
            chats,
            active,
            appearance: Appearance::from_label(&appearance),
            provider,
        }))
    }

    // All values are saved atomically in one transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &mut self,
        chats: &[Conversation],
        active: i64,
        appearance: Appearance,
        presentation: crate::theme::Presentation,
        provider: &ProviderConfig,
        items: &[Item],
        bots: &[crate::profile::Bot],
        feed_prompt: &str,
        feed_liked: &[usize],
        feed_generation: u32,
    ) -> Result<(), SaveError> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let revision: Option<i64> = tx
            .query_row("SELECT revision FROM settings WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if revision != self.1 {
            return Err(SaveError::Conflict);
        }
        let next_revision = revision.map_or(0, |revision| revision + 1);
        let mut item_ids = std::collections::HashSet::new();
        if items.iter().any(|i| {
            i.id <= 0 || i.bot < 0 || !bots.iter().any(|b| b.id == i.bot) || !item_ids.insert(i.id)
        }) {
            return Err(SaveError::Other);
        }

        let owners: std::collections::HashMap<_, _> =
            chats.iter().map(|c| (c.id, c.bot_id)).collect();
        if chats.iter().any(|chat| {
            chat.parent_chat.is_some_and(|parent| {
                parent >= chat.id || owners.get(&parent) != Some(&chat.bot_id)
            })
        }) {
            return Err(SaveError::Other);
        }
        tx.execute("DELETE FROM archived_conversations", [])?;
        tx.execute("DELETE FROM chats", [])?;
        {
            let mut chat = tx.prepare(
                "INSERT INTO chats(id,title,draft,named,reply_to,bot_id,parent_chat,updated_at_ms) VALUES (?,?,?,?,?,?,?,?)",
            )?;
            let mut message = tx.prepare(
                "INSERT INTO messages(chat_id,position,role,body,reacted,reply_to) VALUES (?,?,?,?,?,?)",
            )?;
            for item in chats {
                if item.archived {
                    tx.execute(
                        "INSERT INTO archived_conversations(chat_id) VALUES(?)",
                        [item.id],
                    )?;
                }
                chat.execute(params![
                    item.id,
                    item.title,
                    item.draft.text,
                    item.named,
                    item.reply_to.map(|v| v as i64),
                    item.bot_id,
                    item.parent_chat,
                    item.updated_at_ms
                ])?;
                for (position, entry) in item.messages.iter().enumerate() {
                    let role = match entry.role {
                        Role::User => "user",
                        Role::Assistant => "assistant",
                    };
                    message.execute(params![
                        item.id,
                        position,
                        role,
                        entry.body,
                        entry.reacted,
                        entry.reply_to.map(|v| v as i64)
                    ])?;
                }
            }
        }
        tx.execute("DELETE FROM workspace_items", [])?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO workspace_items(id,section,body,done,bot_id) VALUES (?,?,?,?,?)",
            )?;
            for item in items {
                insert.execute(params![
                    item.id,
                    item.section.key(),
                    item.body,
                    item.done,
                    item.bot
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO settings(id,active,appearance,live,base_url,model,revision,chatgpt_client) VALUES (1,?,?,?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET active=excluded.active, appearance=excluded.appearance,
               live=excluded.live, base_url=excluded.base_url, model=excluded.model, revision=excluded.revision, chatgpt_client=excluded.chatgpt_client",
            params![
                active,
                appearance.label(),
                provider.live,
                provider.base_url,
                provider.model,
                next_revision,
                provider.chatgpt_client,
            ],
        )?;
        tx.execute("INSERT INTO feed_preferences(id,prompt,liked,generation) VALUES(1,?,?,?) ON CONFLICT(id) DO UPDATE SET prompt=excluded.prompt,liked=excluded.liked,generation=excluded.generation",params![feed_prompt,serde_json::to_string(feed_liked).unwrap_or_else(|_|"[]".into()),feed_generation])?;
        tx.execute("INSERT INTO presentation_preferences VALUES(1,?,?,?) ON CONFLICT(id) DO UPDATE SET palette=excluded.palette,avatar_scale=excluded.avatar_scale,avatar_backdrop=excluded.avatar_backdrop",params![presentation.palette.label(),presentation.avatar_scale.label(),presentation.avatar_backdrop.label()])?;
        tx.execute("DELETE FROM avatar_selections", [])?;
        tx.execute("DELETE FROM bots", [])?;
        for bot in bots {
            tx.execute("INSERT INTO bots(id,name,avatar,instructions,notifications,routine,hidden) VALUES(?,?,?,?,?,?,?)",params![bot.id,bot.profile.name,bot.profile.bytes,bot.instructions,bot.notifications,bot.routine,bot.hidden])?;
            if let Some(selection) = bot.profile.character {
                tx.execute(
                    "INSERT INTO avatar_selections(bot_id,avatar_id,color) VALUES(?,?,?)",
                    params![bot.id, selection.id(), selection.color],
                )?;
            }
            if bot.id == 0 {
                tx.execute("INSERT INTO profile(id,name,avatar) VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name, avatar=excluded.avatar",params![bot.profile.name,bot.profile.bytes])?;
            }
        }
        crate::runs::cancel_orphans(&tx)?;
        crate::domain_revision_store::purge_orphans(&tx)?;
        crate::native_calendar_event::purge_orphans(&tx)?;
        crate::schedule::cancel_orphans(&tx)?;
        crate::intelligence::sync_souls(&tx, bots)?;
        crate::plans::reconcile(&tx)?;
        tx.commit()?;
        self.1 = Some(next_revision);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::State;

    #[test]
    fn chats_drafts_and_nonsecret_settings_survive_restart() {
        let directory = std::env::temp_dir().join(format!(
            "stillroom-sqlite-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let path = directory.join("workspace.sqlite3");
        let deleted;
        let chat;
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            deleted = state.current().id;
            state.request_delete();
            state.confirm_delete();
            state.new_conversation();
            chat = state.current().id;
            state.start_rename();
            state.rename.replace_text("A working draft");
            state.commit_rename();
            assert!(state.send("Plan a garden article"));
            state.toggle_message_reaction(1);
            state
                .draft_for(chat)
                .replace_text("Keep this draft between launches");
            state.cycle_theme();
            state.provider.model = "sample-model".into();
            state.profile.name = "My companion".into();
            state
                .profile
                .set_avatar(vec![127; crate::profile::AVATAR_BYTES]);
            state.save_workspace_item(Section::Tasks, "Water the plants".into());
            state.toggle_workspace_item(1);
            state.mark_dirty();
            state.checkpoint();
            assert!(state.storage_error.is_none());
        }
        let reopened = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(reopened.current().id, chat);
        assert_eq!(reopened.current().title, "A working draft");
        assert_eq!(
            reopened.current().draft.text,
            "Keep this draft between launches"
        );
        assert_eq!(reopened.current().messages.len(), 2);
        assert!(reopened.current().messages[1].reacted);
        assert_eq!(reopened.current().messages[0].role, Role::User);
        assert_eq!(reopened.appearance, Appearance::Dark);
        assert_eq!(reopened.provider.model, "sample-model");
        assert_eq!(reopened.profile.name, "My companion");
        assert_eq!(reopened.profile.bytes.len(), crate::profile::AVATAR_BYTES);
        assert_eq!(reopened.workspace_items.len(), 1);
        assert_eq!(reopened.workspace_items[0].body, "Water the plants");
        assert!(reopened.workspace_items[0].done);
        assert!(!reopened.provider.live);
        assert!(!reopened.conversations.iter().any(|item| item.id == deleted));
        drop(reopened);
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn provider_settings_save_model_and_reject_invalid_configuration() {
        let path = std::env::temp_dir().join(format!(
            "tara-provider-settings-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.open_settings();
            s.settings.model.replace_text("  fixture-model  ");
            s.settings
                .base_url
                .replace_text("https://example.invalid/v1");
            s.settings.live = false;
            s.save_settings();
            assert_eq!(s.provider.model, "fixture-model");
            assert_eq!(s.provider.base_url, "https://example.invalid/v1");
            s.open_settings();
            s.settings.live = true;
            s.settings.model.replace_text("");
            s.save_settings();
            assert!(s.settings_error.is_some());
            assert_eq!(s.provider.model, "fixture-model");
            assert!(!s.provider.live);
            s.checkpoint();
        }
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.provider.model, "fixture-model");
        assert!(!s.provider.live);
        s.open_settings();
        s.settings.model.replace_text("");
        s.save_settings();
        assert!(s.provider.model.is_empty());
        s.checkpoint();
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(s.provider.model.is_empty());
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn message_reply_and_pending_reply_survive_restart() {
        let path =
            std::env::temp_dir().join(format!("stillroom-reply-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            assert!(state.send("First fixture"));
            assert!(state.send("Second fixture"));
            state.reply_to_message(3);
            state.draft_for(state.current().id).replace_text("Thanks!");
            assert!(state.send_draft());
            state.reply_to_message(1);
            state.checkpoint();
        }
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.current().messages[4].reply_to, Some(3));
        assert_eq!(state.current().reply_to, Some(1));
        drop(state);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn multiple_bots_profiles_and_chat_ownership_survive_restart() {
        let path =
            std::env::temp_dir().join(format!("stillroom-bots-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.profile.name = "Primary".into();
            s.bot_name.replace_text("Research bot");
            s.bot_instructions.replace_text("Collect notes");
            s.create_bot();
            s.profile.name = "My research bot".into();
            s.bot_notifications();
            s.bot_routine.replace_text("Read news");
            s.save_bot_routine();
            assert!(s.send("Find a topic"));
            s.checkpoint();
        }
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.bots.len(), 2);
        assert_eq!(s.active_bot_id(), 1);
        assert_eq!(s.profile.name, "My research bot");
        assert!(s.bots[1].notifications);
        assert_eq!(s.bots[1].routine, "Read news");
        assert_eq!(s.bots[1].instructions, "Collect notes");
        assert_eq!(s.current().messages[0].body, "Find a topic");
        s.choose_bot(0);
        assert_eq!(s.profile.name, "Primary");
        assert_eq!(s.current().bot_id, 0);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn feed_preferences_persist() {
        let path =
            std::env::temp_dir().join(format!("stillroom-feed-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.feed_draft.replace_text("A useful reading feed");
            s.save_feed_prompt();
            s.toggle_feed_like(2);
            s.feed_generation = 3;
            s.mark_dirty();
            s.checkpoint();
        }
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.feed_prompt.text, "A useful reading feed");
        assert_eq!(s.feed_liked, vec![2]);
        assert_eq!(s.feed_generation, 3);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn imported_agent_preserves_provenance_and_independent_edits() {
        let path =
            std::env::temp_dir().join(format!("stillroom-catalog-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let original = crate::catalog::catalog().templates[0].imported_instructions();
        {
            let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
            s.open_bots();
            s.open_marketplace();
            s.review_template(0);
            s.import_template(0);
            assert_eq!(s.bots[1].instructions, original.trim());
            assert!(!s.bots[1].notifications);
            assert!(s.bots[1].routine.is_empty());
            s.edit_bot();
            s.bot_instructions.replace_text("My customized specialist");
            s.save_bot_edit();
            s.checkpoint();
        }
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.bots.len(), 2);
        assert_eq!(s.bots[1].instructions, "My customized specialist");
        assert_eq!(
            crate::catalog::catalog().templates[0].imported_instructions(),
            original
        );
        s.open_marketplace();
        s.review_template(0);
        s.import_template(0);
        assert_eq!(s.bots.len(), 3);
        assert_eq!(s.bots[2].instructions, original.trim());
        assert_eq!(s.bots[1].instructions, "My customized specialist");
        assert_ne!(s.bots[1].id, s.bots[2].id);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn fresh_workspace_is_empty_and_demo_remains_synthetic() {
        let path = std::env::temp_dir().join(format!("tara-fresh-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.conversations.len(), 1);
        assert!(state.current().messages.is_empty());
        assert!(!state.is_demo());
        assert!(State::default().is_demo());
        assert!(State::default().conversations.len() > 1);
        state.send("actual user content");
        state.checkpoint();
        drop(state);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.conversations.len(), 1);
        assert_eq!(state.current().messages[0].body, "actual user content");
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn command_submission_and_draft_clear_are_atomic_across_restart() {
        use crate::runs::{Decision, Status};
        let path =
            std::env::temp_dir().join(format!("tara-command-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id;
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            let chat = state.current().id;
            state
                .draft_for(chat)
                .replace_text("/checklist first; second");
            assert!(state.send_draft());
            assert!(state.current().draft.text.is_empty());
            assert!(!state.send_draft());
            assert_eq!(state.runs.len(), 1);
            id = state.runs[0].id;
            assert_eq!(state.runs[0].status, Status::AwaitingApproval);
        }
        {
            let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
            assert!(state.current().draft.text.is_empty());
            assert!(!state.send_draft());
            let proposal = state.runs[0].clone();
            assert_eq!(proposal.id, id);
            state.decide_run(&proposal, Decision::Approve);
            assert_eq!(state.runs[0].status, Status::Approved);
        }
        let mut store = Store::open(&path).unwrap();
        assert!(matches!(
            store.execute_run().unwrap(),
            crate::runs::Execution::Changed
        ));
        assert!(matches!(
            store.execute_run().unwrap(),
            crate::runs::Execution::Idle
        ));
        let runs = store.runs().unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, Status::Completed);
        assert!(runs[0].result.as_ref().unwrap().contains("first"));
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn unreadable_run_does_not_hide_saved_chats() {
        let path = std::env::temp_dir().join(format!(
            "tara-unreadable-run-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(state.send("Keep this fixture transcript"));
        state.checkpoint();
        let chat = state.current().id;
        state
            .draft_for(chat)
            .replace_text("/reason malformed fixture");
        assert!(state.send_draft());
        let run = state.runs[0].clone();
        drop(state);
        let db = Connection::open(&path).unwrap();
        db.execute(
            "UPDATE agent_runs SET context='not json' WHERE id=?",
            [run.id],
        )
        .unwrap();
        drop(db);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.unreadable_runs, 1);
        assert!(state.runs.is_empty());
        assert_eq!(
            state.current().messages[0].body,
            "Keep this fixture transcript"
        );
        assert!(state.live_allowed());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn presentation_preferences_survive_restart_and_reset() {
        use crate::theme::{AvatarBackdrop, AvatarScale, ChatPalette, Presentation};
        let path =
            std::env::temp_dir().join(format!("tara-presentation-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.presentation, Presentation::default());
        state.presentation = Presentation {
            palette: ChatPalette::Violet,
            avatar_scale: AvatarScale::Large,
            avatar_backdrop: AvatarBackdrop::Warm,
        };
        state.mark_dirty();
        state.checkpoint();
        drop(state);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.presentation.palette, ChatPalette::Violet);
        assert_eq!(state.presentation.avatar_scale, AvatarScale::Large);
        assert_eq!(state.presentation.avatar_backdrop, AvatarBackdrop::Warm);
        state.reset_presentation();
        state.checkpoint();
        drop(state);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.presentation, Presentation::default());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn archive_retains_transcript_owner_and_draft_after_restart() {
        let path =
            std::env::temp_dir().join(format!("tara-archive-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let id = s.current().id;
        assert!(s.send("Preserved synthetic conversation"));
        s.draft_for(id).replace_text("unsent fixture");
        s.archive_current();
        assert_ne!(s.current().id, id);
        assert_eq!(s.conversations.iter().filter(|c| c.archived).count(), 1);
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert!(!s.current().archived);
        let index = s.conversations.iter().position(|c| c.id == id).unwrap();
        s.open_conversation(index);
        assert_ne!(s.current().id, id);
        s.open_archived_chats();
        s.restore_archived(id);
        assert_eq!(s.current().id, id);
        assert_eq!(s.current().bot_id, 0);
        assert_eq!(
            s.current().messages[0].body,
            "Preserved synthetic conversation"
        );
        assert_eq!(s.current().draft.text, "unsent fixture");
        assert!(!s.current().archived);
        s.checkpoint();
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, id);
        assert!(!s.current().archived);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn library_import_attach_remove_and_restart_are_local_and_scoped() {
        let root = std::env::temp_dir().join(format!("tara-library-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let path = root.join("state.sqlite3");
        let file = root.join("example.txt");
        std::fs::write(&file, "Synthetic library attachment").unwrap();
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        s.open_library();
        s.import_library(0, &file, false);
        assert_eq!(s.library_entries.len(), 1);
        let id = s.library_entries[0].id;
        s.attach_library(id);
        assert!(
            s.current()
                .draft
                .text
                .contains("Synthetic library attachment")
        );
        assert!(s.current().messages.is_empty());
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, chat);
        assert!(
            s.current()
                .draft
                .text
                .contains("Synthetic library attachment")
        );
        s.open_library();
        assert_eq!(s.library_entries.len(), 1);
        s.confirm_library_removal(id, "stale");
        assert_eq!(s.library_entries.len(), 1);
        s.library_selected = Some(id);
        s.review_library_removal(s.active_bot_id(), s.current().id, id);
        let nonce = s.library_remove_confirm.as_ref().unwrap().nonce.clone();
        s.confirm_library_removal(id, &nonce);
        assert!(s.library_entries.is_empty());
        assert!(
            s.current()
                .draft
                .text
                .contains("Synthetic library attachment")
        );
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn current_schema_opens_during_a_short_writer_lock_and_deleted_chat_cancels_pending() {
        use crate::runs::{Decision, Execution, Status};
        let path =
            std::env::temp_dir().join(format!("tara-core-lock-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = s.current().id;
        s.draft_for(chat).replace_text("/note fixture");
        assert!(s.send_draft());
        let run = s.runs[0].clone();
        s.decide_run(&run, Decision::Approve);
        drop(s);
        let lock = Connection::open(&path).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE;").unwrap();
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.current().id, chat);
        assert!(s.live_allowed());
        lock.execute_batch("ROLLBACK").unwrap();
        s.request_delete();
        s.confirm_delete();
        s.checkpoint();
        assert_ne!(s.current().id, chat);
        assert_eq!(s.runs[0].status, Status::Cancelled);
        drop(s);
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        drop(store);
        drop(lock);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn personal_permissions_and_ordered_plan_survive_restart() {
        use crate::{
            context_access::Kind,
            personal::Change,
            runs::{Decision, Execution, Status},
        };
        let path = std::env::temp_dir().join(format!("tara-plan-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        state.begin_goal("Career");
        state
            .workspace_input
            .replace_text("Build a fixture portfolio");
        state.finish_goal();
        let goal = state.personal[0].clone();
        assert!(goal.shared.is_empty());
        state.open_section(crate::workspace::Section::Goals);
        state.change_personal(&goal, Change::Share(0, true));
        state.confirm_personal_grant();
        state.begin_preference();
        state.personal_input.replace_text("Short and actionable");
        state.save_personal();
        let pref = state
            .personal
            .iter()
            .find(|p| p.kind == Kind::Preference)
            .unwrap()
            .clone();
        state.open_section(crate::workspace::Section::Goals);
        state.change_personal(&pref, Change::Share(0, true));
        state.confirm_personal_grant();
        let goal = state
            .personal
            .iter()
            .find(|p| p.kind == Kind::Goal)
            .unwrap()
            .clone();
        state.begin_plan(&goal);
        state.personal_input.replace_text(
            "note: gather sources | checklist: draft; review | reason: summarize progress",
        );
        state.save_plan();
        assert_eq!(state.plans.len(), 1);
        assert_eq!(state.runs.len(), 1);
        assert_eq!(state.runs[0].status, Status::AwaitingApproval);
        assert_eq!(state.runs[0].chat, chat);
        assert!(state.plans[0].steps[1].run.is_none());
        let first = state.runs[0].clone();
        state.decide_run(&first, Decision::Approve);
        drop(state);
        let mut store = Store::open(&path).unwrap();
        assert!(
            store
                .personal_context(0)
                .unwrap()
                .contains("Short and actionable")
        );
        assert_eq!(store.personal_context(99).unwrap(), "");
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        let plan = store.plans().unwrap().pop().unwrap();
        assert!(plan.steps[1].run.is_some());
        assert!(plan.steps[2].run.is_none());
        let second = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| Some(r.id) == plan.steps[1].run)
            .unwrap();
        assert_eq!(second.status, Status::AwaitingApproval);
        store.decide_run(0, &second, Decision::Approve).unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let reason = store
            .runs()
            .unwrap()
            .into_iter()
            .find(|r| r.operation == crate::runs::Operation::Reason)
            .unwrap();
        assert!(reason.payload.contains("draft"));
        assert!(
            reason
                .context
                .as_ref()
                .unwrap()
                .personal_data
                .contains("Short and actionable")
        );
        store.decide_run(0, &reason, Decision::Approve).unwrap();
        let pref = store
            .personal()
            .unwrap()
            .into_iter()
            .find(|p| p.kind == Kind::Preference)
            .unwrap();
        store
            .change_personal(&pref, Change::Share(0, false))
            .unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        let runs = store.runs().unwrap();
        assert_eq!(
            runs.iter().find(|r| r.id == reason.id).unwrap().status,
            Status::Cancelled
        );
        assert_eq!(store.plans().unwrap()[0].status, "blocked");
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        drop(store);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.plans[0].steps.len(), 3);
        assert_eq!(state.plans[0].status, "blocked");
        assert_eq!(state.runs.len(), 3);
        assert!(
            !state
                .personal
                .iter()
                .find(|p| p.kind == Kind::Preference)
                .unwrap()
                .shared
                .contains(&0)
        );
        drop(state);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn revoking_goal_cancels_queued_plan_and_no_stale_approval() {
        use crate::{
            context_access::Kind,
            personal::Change,
            runs::{Decision, Execution, Status},
        };
        let path =
            std::env::temp_dir().join(format!("tara-plan-revoke-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        let mut store = Store::open(&path).unwrap();
        store
            .create_personal(Kind::Goal, "Career", "Fixture goal")
            .unwrap();
        let goal = store.personal().unwrap().pop().unwrap();
        assert!(
            store
                .create_plan(&goal, 0, chat, "note: a | reason: b")
                .is_err()
        );
        store
            .change_personal(&goal, Change::Share(0, true))
            .unwrap();
        let goal = store.personal().unwrap().pop().unwrap();
        assert!(store.create_plan(&goal, 0, chat, "shell: unsafe").is_err());
        store
            .create_plan(&goal, 0, chat, "note: a | reason: b")
            .unwrap();
        let run = store.runs().unwrap().pop().unwrap();
        store.decide_run(0, &run, Decision::Approve).unwrap();
        store
            .change_personal(&goal, Change::Share(0, false))
            .unwrap();
        assert!(store.decide_run(0, &run, Decision::Approve).is_err());
        assert!(matches!(store.execute_run().unwrap(), Execution::Idle));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        assert_eq!(store.plans().unwrap()[0].status, "blocked");
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn revoke_then_regrant_never_revives_approved_context() {
        use crate::{
            context_access::Kind,
            personal::Change,
            runs::{Decision, Execution, Status},
        };
        let path =
            std::env::temp_dir().join(format!("tara-regrant-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        state.begin_preference();
        state.personal_input.replace_text("Synthetic preference");
        state.save_personal();
        let pref = state.personal[0].clone();
        assert_eq!(pref.kind, Kind::Preference);
        state.open_section(crate::workspace::Section::Goals);
        state.change_personal(&pref, Change::Share(0, true));
        state.confirm_personal_grant();
        let chat = state.current().id;
        state.draft_for(chat).replace_text("/reason verify context");
        assert!(state.send_draft());
        let run = state.runs[0].clone();
        state.decide_run(&run, Decision::Approve);
        drop(state);
        let mut store = Store::open(&path).unwrap();
        let before = store.personal_context(0).unwrap();
        let pref = store.personal().unwrap().pop().unwrap();
        store
            .change_personal(&pref, Change::Share(0, false))
            .unwrap();
        let pref = store.personal().unwrap().pop().unwrap();
        store
            .change_personal(&pref, Change::Share(0, true))
            .unwrap();
        assert_ne!(before, store.personal_context(0).unwrap());
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn memory_grant_policy_survives_restart_without_cross_agent_leak() {
        use crate::context_access::{self, Kind, Owner, Resource};
        let path =
            std::env::temp_dir().join(format!("tara-memory-policy-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        // Synthetic authoritative descriptors exercise the shared policy, not
        // the separate memory service's CRUD or retrieval implementation.
        let user = Resource {
            kind: Kind::Memory,
            id: 1,
            revision: 1,
            owner: Owner::User,
        };
        let private = Resource {
            kind: Kind::Memory,
            id: 2,
            revision: 1,
            owner: Owner::Agent(1),
        };
        let grant;
        {
            let mut db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE bots(id INTEGER PRIMARY KEY); INSERT INTO bots VALUES(0),(1),(2);",
            )
            .unwrap();
            let tx = db.transaction().unwrap();
            context_access::migrate(&tx).unwrap();
            assert!(!context_access::permits(&tx, &user, 0).unwrap());
            assert!(context_access::permits(&tx, &private, 1).unwrap());
            assert!(!context_access::permits(&tx, &private, 0).unwrap());
            context_access::set_grant(&tx, &user, 0, true).unwrap();
            grant = context_access::grant_id(&tx, &user, 0).unwrap().unwrap();
            tx.commit().unwrap();
        }
        {
            let mut db = Connection::open(&path).unwrap();
            let tx = db.transaction().unwrap();
            assert_eq!(
                context_access::grant_id(&tx, &user, 0).unwrap(),
                Some(grant)
            );
            assert!(!context_access::permits(&tx, &user, 1).unwrap());
            assert!(!context_access::permits(&tx, &user, 2).unwrap());
            assert!(context_access::permits(&tx, &private, 1).unwrap());
            assert!(!context_access::permits(&tx, &private, 0).unwrap());
            assert!(
                !context_access::permits(
                    &tx,
                    &Resource {
                        kind: Kind::Preference,
                        ..user
                    },
                    0
                )
                .unwrap()
            );
            context_access::set_grant(&tx, &user, 0, false).unwrap();
            tx.commit().unwrap();
        }
        let db = Connection::open(&path).unwrap();
        assert!(!context_access::permits(&db, &user, 0).unwrap());
        assert!(
            !context_access::permits(
                &db,
                &Resource {
                    revision: 2,
                    ..user
                },
                0
            )
            .unwrap()
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod intelligence_tests {
    use super::*;
    use crate::{app::State, context_access::Owner, intelligence};
    fn path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tara-memory-{label}-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    #[test]
    fn headless_worker_fixture_never_executes_approved_operations() {
        let path = path("headless-maintenance");
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let mut store = state.store.unwrap();
        let now = crate::runs::unix_now();
        store
            .intelligence_write(|tx| {
                crate::schedule::create(
                    tx,
                    0,
                    chat,
                    "1 note: Synthetic supervisor test",
                    now - 2,
                    false,
                )
            })
            .unwrap();
        store
            .save_project(
                0,
                chat,
                None,
                crate::project_record::ProjectEdit {
                    title: "Synthetic monitored deadline",
                    objective: "Supervisor acceptance",
                    state: crate::project_record::ProjectState::Active,
                    due: Some(now as i64 - 1),
                },
                now as i64 - 2,
            )
            .unwrap();
        store
            .intelligence_write(|tx| {
                crate::deadline_inbox::set_monitor(tx, 0, chat, None, true, now as i64 - 1)
            })
            .unwrap();
        drop(store);
        let mut conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        let tx = conn.transaction().unwrap();
        let approved = crate::runs::insert_proposal(
            &tx,
            0,
            chat,
            crate::runs::Operation::DraftNote,
            "Already approved synthetic",
            None,
        )
        .unwrap();
        tx.commit().unwrap();
        crate::runs::decide(&mut conn, 0, &approved, crate::runs::Decision::Approve).unwrap();
        drop(conn);
        if let Some(dest) = std::env::var_os("TARA_SUPERVISOR_FIXTURE_DB") {
            std::fs::copy(&path, dest).unwrap();
            std::fs::remove_file(path).unwrap();
            return;
        }
        let mut worker = Store::open_scheduler(&path).unwrap();
        assert!(worker.scheduler_maintenance().unwrap());
        let runs = worker.runs().unwrap();
        assert_eq!(runs.len(), 2);
        assert!(
            runs.iter()
                .any(|r| r.id == approved.id && r.status == crate::runs::Status::Approved)
        );
        assert!(
            runs.iter()
                .any(|r| r.id != approved.id && r.status == crate::runs::Status::AwaitingApproval)
        );
        assert_eq!(worker.deadline_inbox(0).unwrap().len(), 1);
        assert!(!worker.scheduler_maintenance().unwrap());
        assert_eq!(worker.deadline_inbox(0).unwrap().len(), 1);
        drop(worker);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn original_nine_column_v10_runs_upgrade_and_cancel_unreceipted_approval() {
        let path = path("legacy-v10-local-runs");
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        drop(state);
        // Construct a genuine legacy run schema from a synthetic workspace.
        // All downstream v11 components are removed before recreating the old table.
        let c = Connection::open(&path).unwrap();
        c.pragma_update(None, "foreign_keys", "OFF").unwrap();
        let keep = [
            "settings",
            "chats",
            "messages",
            "bots",
            "profile",
            "feed_preferences",
            "workspace_items",
            "sqlite_sequence",
        ];
        let mut q = c
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap();
        let tables = q
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        drop(q);
        for name in tables {
            if !keep.contains(&name.as_str()) {
                c.execute_batch(&format!("DROP TABLE \"{name}\";")).unwrap();
            }
        }
        c.execute_batch("CREATE TABLE agent_runs(id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,operation TEXT NOT NULL CHECK(operation IN ('draft_checklist','draft_note')),target TEXT NOT NULL,payload TEXT NOT NULL,status TEXT NOT NULL CHECK(status IN ('awaiting','approved','denied','revoked','completed','cancelled')),result TEXT,submission_revision INTEGER,UNIQUE(chat_id,submission_revision),CHECK((status='completed')=(result IS NOT NULL)));CREATE TABLE agent_run_events(seq INTEGER PRIMARY KEY AUTOINCREMENT,run_id INTEGER NOT NULL REFERENCES agent_runs(id),event TEXT NOT NULL,recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);PRAGMA user_version=10;").unwrap();
        c.execute("INSERT INTO agent_runs(bot_id,chat_id,operation,target,payload,status,result) VALUES(0,?,'draft_note','local note artifact','synthetic completed','completed','synthetic result')",[chat]).unwrap();
        c.execute("INSERT INTO agent_runs(bot_id,chat_id,operation,target,payload,status) VALUES(0,?,'draft_note','local note artifact','synthetic approval','approved')",[chat]).unwrap();
        c.execute(
            "INSERT INTO agent_run_events(run_id,event) VALUES(1,'completed'),(2,'approved')",
            [],
        )
        .unwrap();
        drop(c);
        Store::migrate_selected(&path).unwrap();
        let s = Store::open_scheduler(&path).unwrap();
        assert_eq!(
            s.connection()
                .query_row("SELECT status FROM agent_runs WHERE id=1", [], |r| r
                    .get::<_, String>(0))
                .unwrap(),
            "completed"
        );
        assert_eq!(
            s.connection()
                .query_row("SELECT status FROM agent_runs WHERE id=2", [], |r| r
                    .get::<_, String>(0))
                .unwrap(),
            "cancelled"
        );
        assert_eq!(
            s.connection()
                .query_row(
                    "SELECT count(*) FROM agent_run_events WHERE run_id=2 AND event='cancelled'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn backend_upgrade_preserves_latest_v11_workspace_and_refresh_catalog() {
        let path = path("backend-upgrade");
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        state.send("existing synthetic transcript");
        state.checkpoint();
        drop(state);
        let db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=OFF; DROP TRIGGER specialist_claim_no_replace; DROP TABLE specialist_execution_receipts;DROP TABLE specialist_execution_claims;DROP TABLE local_output_occurrences;DROP TABLE local_output_routines;DROP TABLE coordinator_failed_attempts;DROP TABLE coordinator_worker_policies;DROP TABLE memory_skill_runs;DROP TABLE memory_skill_sources;DROP TABLE project_status_grants;DROP TABLE benchmark_execution_observations;DROP TABLE deadline_monitor_policies;DROP TABLE backend_worker_reconciliations;DROP TABLE backend_worker_events;DROP TABLE backend_worker_leases;DROP TABLE controlled_benchmark_reviews;DROP TABLE controlled_benchmark_pairs;DROP TABLE controlled_benchmarks;DROP TABLE ats_reviewed_manifests;DROP TABLE connector_read_reviews;DROP TABLE connector_sessions;DROP TABLE agent_project_dependencies;DROP TABLE local_ats_actions;DROP TABLE local_ats_transfers;DROP TABLE zoned_schedule_rules;ALTER TABLE calendar_occurrence_metadata DROP COLUMN named_label;ALTER TABLE local_scheduled_briefings DROP COLUMN named_label;").unwrap();
        drop(db);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(
            s.current().messages[0].body,
            "existing synthetic transcript"
        );
        let store = s.store.as_ref().unwrap();
        assert!(store.worker_quarantines(0).unwrap().is_empty());
        assert!(store.ats_reviews(0).unwrap().is_empty());
        assert!(store.controlled_benchmarks(0).unwrap().is_empty());
        assert!(store.project_links(0).unwrap().is_empty());
        assert!(store.dashboard_refresh_policies(0).unwrap().is_empty());
        drop(s);
        let s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(
            s.current().messages[0].body,
            "existing synthetic transcript"
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn component_upgrade_restart_preserves_user_data_soul_memory_and_grants() {
        let path = path("upgrade");
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        state.send("existing user transcript");
        state.checkpoint();
        drop(state);
        // Simulate a v10 workspace with the other component's permission table already installed.
        let db = Connection::open(&path).unwrap();
        db.execute_batch("DROP TABLE intelligence_migrations;DROP TABLE agent_souls;DROP TABLE soul_versions;DROP TABLE memories;DROP TABLE memory_versions;DROP TABLE memory_fingerprints;DROP TABLE memory_sources;DROP TABLE memory_suppressed_sources; CREATE TABLE IF NOT EXISTS personal_context_migrations(version INTEGER PRIMARY KEY);INSERT OR IGNORE INTO personal_context_migrations VALUES(1); PRAGMA user_version=11;").unwrap();
        drop(db);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(state.current().messages[0].body, "existing user transcript");
        state.open_soul();
        state.intelligence.fields[3].replace_text("Calm and analytical");
        state.save_soul_draft();
        let store = state.store.as_mut().unwrap();
        let id = store
            .intelligence_write(|tx| {
                let id =
                    intelligence::create(tx, Owner::User, "garden", "Personal garden basil", None)?;
                intelligence::set_share(tx, id, 1, 0, true)?;
                Ok(id)
            })
            .unwrap();
        drop(state);
        let state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let db = state.store.as_ref().unwrap().connection();
        assert_eq!(
            intelligence::soul(db, 0).unwrap().personality,
            "Calm and analytical"
        );
        assert_eq!(intelligence::get(db, id).unwrap().revision, 1);
        assert!(
            intelligence::retrieve(db, 0, "garden", 2048)
                .unwrap()
                .0
                .contains("Personal garden basil")
        );
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            11
        );
        drop(state);
        let mut store = Store::open(&path).unwrap();
        store.load().unwrap();
        store
            .intelligence_write(|tx| intelligence::forget(tx, id, 1))
            .unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert!(
            intelligence::retrieve(store.connection(), 0, "garden", 2048)
                .unwrap()
                .0
                .is_empty()
        );
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn migration_seeds_original_identity_before_legacy_first_edit() {
        let path = path("soul-history");
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.edit_bot();
        s.bot_instructions
            .replace_text("Original legacy instructions");
        s.save_bot_edit();
        s.checkpoint();
        drop(s);
        let c = Connection::open(&path).unwrap();
        c.execute_batch("DROP TABLE agent_souls;DROP TABLE soul_versions;")
            .unwrap();
        drop(c);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.edit_bot();
        s.bot_instructions.replace_text("First post-upgrade edit");
        s.save_bot_edit();
        s.checkpoint();
        let c = s.store.as_ref().unwrap().connection();
        let original: String = c
            .query_row(
                "SELECT snapshot FROM soul_versions WHERE bot=0 AND revision=0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(original.contains("Original legacy instructions"));
        assert!(!original.contains("First post-upgrade edit"));
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn combined_context_binds_memory_and_personal_grants_to_same_approval() {
        use crate::{
            context_access::Kind,
            personal::Change,
            runs::{Decision, Execution, Operation, Status},
        };
        let path = path("combined-context");
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let chat = state.current().id;
        let store = state.store.as_mut().unwrap();
        let id = store
            .intelligence_write(|tx| {
                let id =
                    intelligence::create(tx, Owner::User, "garden", "Garden memory fixture", None)?;
                intelligence::set_share(tx, id, 1, 0, true)?;
                Ok(id)
            })
            .unwrap();
        store
            .create_personal(Kind::Goal, "Home", "Garden goal fixture")
            .unwrap();
        let goal = store.personal().unwrap().pop().unwrap();
        store
            .change_personal(&goal, Change::Share(0, true))
            .unwrap();
        let context =
            intelligence::assemble_combined(store.connection(), 0, "garden", 2048).unwrap();
        assert!(context.data.contains("Garden memory fixture"));
        assert!(context.personal_data.contains("Garden goal fixture"));
        assert!(
            context
                .trace
                .iter()
                .any(|row| row["personal_kind"] == "goal")
        );
        state.draft_for(chat).replace_text("/reason garden plan");
        assert!(state.send_draft());
        let run = state.runs[0].clone();
        assert_eq!(run.operation, Operation::Reason);
        let snapshot = run.context.as_ref().unwrap();
        assert!(
            snapshot.memory_data.contains("Garden memory fixture")
                && snapshot.personal_data.contains("Garden goal fixture")
        );
        state.decide_run(&run, Decision::Approve);
        let store = state.store.as_mut().unwrap();
        store
            .intelligence_write(|tx| intelligence::set_share(tx, id, 1, 0, false))
            .unwrap();
        assert!(matches!(store.execute_run().unwrap(), Execution::Changed));
        assert_eq!(store.runs().unwrap()[0].status, Status::Cancelled);
        drop(state);
        let store = Store::open(&path).unwrap();
        let context =
            intelligence::assemble_combined(store.connection(), 0, "garden", 2048).unwrap();
        assert!(context.data.is_empty());
        assert!(context.personal_data.contains("Garden goal fixture"));
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn future_component_schema_is_rejected_without_downgrading_it() {
        let path = path("future");
        let store = Store::open(&path).unwrap();
        store
            .connection()
            .execute("INSERT INTO intelligence_migrations VALUES(2)", [])
            .unwrap();
        drop(store);
        assert!(Store::open(&path).is_err());
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT max(version) FROM intelligence_migrations",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn primary_star_upgrades_to_maya_without_changing_side_agent_star() {
        use crate::avatar3d::Selection;
        let path = std::env::temp_dir().join(format!(
            "tara-primary-maya-{}.sqlite3", std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let star = Selection { shape: 3, color: 2 };
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.profile.character, Some(Selection::maya()));
        s.open_avatar_studio();
        s.avatar_studio.select_character(star);
        s.save_avatar_studio();
        s.start_bot();
        s.bot_name.replace_text("Side fixture");
        s.create_bot();
        let side = s.active_bot_id();
        s.open_avatar_studio();
        s.avatar_studio.select_character(star);
        s.save_avatar_studio();
        s.choose_bot(0);
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.choose_bot(0);
        assert_eq!(s.profile.character, Some(Selection::maya()));
        s.choose_bot(side);
        assert_eq!(s.profile.character, Some(star));
        s.choose_bot(0);
        s.checkpoint();
        drop(s);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn avatar_ids_colors_and_legacy_images_are_agent_scoped_on_restart() {
        use crate::avatar3d::Selection;
        let path =
            std::env::temp_dir().join(format!("tara-avatar-3d-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let selected = Selection { shape: 7, color: 4 };
        s.open_avatar_studio();
        s.avatar_studio.select_character(selected);
        s.save_avatar_studio();
        s.start_bot();
        s.bot_name.replace_text("Second fixture");
        s.create_bot();
        let bot = s.active_bot_id();
        assert_ne!(bot, 0);
        let second = Selection { shape: 8, color: 2 };
        s.open_avatar_studio();
        s.avatar_studio.select_character(second);
        s.save_avatar_studio();
        s.choose_bot(0);
        assert_eq!(s.profile.character, Some(selected));
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.profile.avatar_id(), selected.id());
        assert_eq!(s.profile.character, Some(selected));
        s.choose_bot(bot);
        assert_eq!(s.profile.avatar_id(), second.id());
        assert_eq!(s.profile.character, Some(second));
        let custom = vec![123; crate::profile::AVATAR_BYTES];
        s.open_avatar_studio();
        s.avatar_studio.set_image(custom.clone());
        s.save_avatar_studio();
        assert_eq!(s.profile.render_type(), "2d_sprite");
        let id = s.profile.avatar_id();
        s.checkpoint();
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.profile.avatar_id(), id);
        assert_eq!(s.profile.bytes, custom);
        assert!(s.profile.character.is_none());
        s.choose_bot(0);
        assert_eq!(s.profile.character, Some(selected));
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod p0_workspace_upgrade_tests {
    use super::*;
    #[test]
    fn complete_v11_workspace_receives_owner_column_and_keeps_legacy_items() {
        let path = std::env::temp_dir().join(format!(
            "tara-p0-g1-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let state = crate::app::State::from_store(Store::open(&path).unwrap()).unwrap();
        drop(state);
        let c = Connection::open(&path).unwrap();
        c.execute("INSERT INTO workspace_items(id,section,body,done,bot_id) VALUES(1,'notes','Synthetic legacy note',0,0)",[]).unwrap();
        c.execute_batch("ALTER TABLE workspace_items DROP COLUMN bot_id;")
            .unwrap();
        drop(c);
        let s = crate::app::State::from_store(Store::open(&path).unwrap()).unwrap();
        assert_eq!(s.workspace_items.len(), 1);
        assert_eq!(s.workspace_items[0].bot, 0);
        assert_eq!(s.workspace_items[0].body, "Synthetic legacy note");
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .connection()
                .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                    .get::<_, i64>(
                    0
                ))
                .unwrap(),
            0
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
