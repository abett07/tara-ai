#![forbid(unsafe_code)]

mod agent_stop;
mod app;
#[allow(dead_code)]
mod ats_backend;
mod avatar3d;
mod avatar_web;
#[allow(dead_code)]
mod avatar_frame_budget;
mod backend_worker;
#[allow(dead_code)]
mod benchmark_store;
mod catalog;
#[allow(dead_code)]
mod composio_adapter;
#[allow(dead_code)]
mod composio_rest;
#[allow(dead_code)]
mod connector_backend;
#[allow(dead_code)]
mod i2_free_receipt;
#[allow(dead_code)]
mod local_ats;
#[allow(dead_code)]
mod notion_fixture;
mod provider_reply_receipts;

#[allow(dead_code)]
mod connector_oauth;
#[allow(dead_code)]
mod gmail_oauth;

#[allow(dead_code)]
mod browser_action_receipt;
mod browser_agent;
#[allow(dead_code)]
mod browser_destination;
#[allow(dead_code)]
mod browser_input_event;
#[allow(dead_code)]
mod browser_reviewed_actions;
mod context_access;
mod coordinator;
mod desktop;
mod desktop_frame_meta;
mod desktop_live;
mod desktop_session_status;
mod intelligence;
mod intelligence_app;
mod job_match;
mod job_saved;
mod job_shortlist;
mod job_store;
pub mod jobs;
mod library;
mod native_browser_action;
mod native_session_auth;
mod personal;
mod plans;
mod profile;
mod records;
mod responsibility_summary;
mod resume;
mod resume_review;
mod reviewed_file_export;
mod runs;
mod schedule;
mod schedule_cron;
mod search;
mod services;
#[allow(dead_code)]
mod skill_benchmark;
mod skill_metadata;
mod storage;
mod suggestions;
mod team_ai;
mod team_batches;
mod team_dependencies;
mod team_registry;
pub mod theme;
mod tools;
mod ui;
mod view;
pub mod widgets;
mod workflows;
mod workspace;

use app::State;
use rune::AppSpec;

pub fn run() {
    let args: Vec<_> = std::env::args().collect();
    if let Some(pair) = args
        .windows(2)
        .find(|a| a[0] == "--setup-native-viewer-auth")
    {
        if native_session_auth::setup(std::path::Path::new(&pair[1])).is_err() {
            eprintln!("Could not create the private native viewer credential.");
            std::process::exit(1);
        }
        println!(
            "Created dedicated native viewer credential. Configure TARA_NATIVE_AUTH_FILE for app and bridge."
        );
        return;
    }
    if let Some(action) = args.iter().find(|a| a.starts_with("--gmail-profile-")) {
        if args.len() != 2 || gmail_oauth::profile_command(action).is_err() {
            eprintln!(
                "Gmail operation incomplete or rejected. No connected status claimed; check consent, local grant and configuration."
            );
            std::process::exit(1);
        }
        return;
    }
    if args.len() == 2 && args[1] == "--migrate-selected-workspace" {
        let result = std::env::var_os("STILLROOM_DB_PATH")
            .ok_or(())
            .and_then(|p| storage::Store::migrate_selected(std::path::Path::new(&p)));
        if result.is_err() {
            eprintln!(
                "Selected workspace migration rejected or verification failed. Preserve your backup; no worker started."
            );
            std::process::exit(1);
        }
        println!("Selected workspace schema and SQLite integrity verified; no worker started.");
        return;
    }
    if args.iter().any(|a| a == "--scheduler-worker") {
        let Some(path) = std::env::var_os("STILLROOM_DB_PATH") else {
            eprintln!("Set STILLROOM_DB_PATH explicitly for the proposal worker.");
            std::process::exit(2);
        };
        let mut store = match storage::Store::open_scheduler(std::path::Path::new(&path)) {
            Ok(s) => s,
            Err(_) => {
                eprintln!("Could not open the selected workspace.");
                std::process::exit(1);
            }
        };
        let once = args.iter().any(|a| a == "--once");
        let mut next_heartbeat = std::time::Instant::now();
        loop {
            let result = store.scheduler_maintenance().and_then(|_| {
                store.scheduler_desktop_alert()?;
                if !once && std::time::Instant::now() >= next_heartbeat {
                    store.scheduler_heartbeat()?;
                    next_heartbeat = std::time::Instant::now() + std::time::Duration::from_secs(10);
                }
                Ok(())
            });
            if let Err(error) = result {
                let busy = storage::SaveError::from(error) == storage::SaveError::Busy;
                let category = if busy {
                    "database busy/locked"
                } else {
                    "storage operation failed"
                };
                eprintln!("Schedule storage unavailable ({category}); no execution dispatched.");
                if once || !busy {
                    std::process::exit(1);
                }
            }
            if let Ok(report) = store.schedules()
                && !report.unreadable.is_empty()
            {
                eprintln!(
                    "{} unreadable schedule record(s) isolated; healthy schedules remain eligible. Records retained for inspection.",
                    report.unreadable.len()
                );
            }
            if once {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    }

    rune::run(AppSpec {
        setup: Some(State::setup),
        poll: Some(State::poll),
        on_key: Some(State::on_key),
        min_size: Some(theme::MIN_WINDOW_SIZE),
        scenes: &[
            ("empty", |state: &mut State| state.new_conversation()),
            ("feed", |s: &mut State| {
                s.open_section(workspace::Section::Feed)
            }),
            ("ideas", |s: &mut State| {
                s.open_section(workspace::Section::Ideas)
            }),
            ("goals", |s: &mut State| {
                s.open_section(workspace::Section::Goals)
            }),
            ("spaces", |s: &mut State| {
                s.open_section(workspace::Section::Spaces)
            }),
            ("artifact", |s: &mut State| {
                s.open_section(workspace::Section::Artifact)
            }),
            ("profile", |s: &mut State| {
                s.mobile_pane = app::MobilePane::Activity;
                s.show_activity = true;
            }),
            ("soul", |s: &mut State| s.open_soul()),
            ("memory", |s: &mut State| s.open_memories()),
            ("memory-demo", |s: &mut State| {
                s.remember_from_chat("garden: I grow basil on the balcony");
            }),
            ("context-trace", |s: &mut State| s.preview_context()),
            ("bots", |s: &mut State| s.open_bots()),
            ("marketplace", |s: &mut State| s.open_marketplace()),
            ("template-review", |s: &mut State| {
                s.open_marketplace();
                s.review_template(0);
            }),
            ("bot-details", |s: &mut State| s.bot_details()),
            ("bot-computer", |s: &mut State| {
                s.dialog = app::Dialog::BotComputer
            }),
            ("avatar-menu", |s: &mut State| s.open_profile()),
            ("avatar-studio", |s: &mut State| s.open_avatar_studio()),
            ("settings", |s: &mut State| s.open_settings()),
            ("library", |s: &mut State| s.open_library()),
            ("library-split", |s: &mut State| { s.open_library(); s.library_split = true; }),
            ("mic", |s: &mut State| s.dialog = app::Dialog::VoicePreview),
            ("channel", |s: &mut State| s.open_named_chat("Garden club")),
            ("goal-create", |s: &mut State| s.begin_goal("Health")),
            ("connectors", |s: &mut State| s.open_connectors()),
            ("appearance-settings", |s: &mut State| {
                s.open_appearance_settings()
            }),
            ("data-controls", |s: &mut State| s.open_data_controls()),
            ("shortcuts", |s: &mut State| s.open_shortcuts()),
            ("edit-name", |s: &mut State| {
                s.open_profile();
                s.edit_profile();
            }),
            ("reply", |s: &mut State| s.reply_to_message(3)),
            ("message-menu", |s: &mut State| s.open_message_actions(3)),
            ("inbox", |s: &mut State| {
                s.mobile_pane = app::MobilePane::Activity;
                s.activity_tab = 3;
            }),
            ("search", |s: &mut State| {
                s.open_section(workspace::Section::Search)
            }),
            ("create-bot", |s: &mut State| s.start_bot()),
            ("routine", |s: &mut State| s.start_bot_routine()),
            ("app-menu", |s: &mut State| s.dialog = app::Dialog::AppMenu),
            ("notes", |s: &mut State| {
                s.open_section(workspace::Section::Notes)
            }),
            ("collections", |s: &mut State| {
                s.open_section(workspace::Section::Collections)
            }),
            ("tasks", |s: &mut State| {
                s.open_section(workspace::Section::Tasks)
            }),
            ("approvals", |s: &mut State| {
                s.activity_tab = 1;
                s.mobile_pane = app::MobilePane::Activity;
            }),
            ("identity", |s: &mut State| {
                s.activity_tab = 2;
                s.mobile_pane = app::MobilePane::Activity;
            }),
            ("history", |s: &mut State| {
                s.mobile_pane = app::MobilePane::History;
            }),
            ("side-chats", |s: &mut State| {
                let owner = s.active_bot_id();
                let parent = s.current().id;
                s.start_side_chat(owner, parent);
                let first = s.current().id;
                s.open_thread_parent(owner, first, parent);
                s.start_side_chat(owner, parent);
                let second = s.current().id;
                s.open_thread_parent(owner, second, parent);
                // Handheld renders show the grouped history, not chat pane.
                s.mobile_pane = app::MobilePane::History;
            }),
            ("streaming", |s: &mut State| s.preview_streaming()),
        ],
        ..AppSpec::new("T.A.R.A", theme::WINDOW_SIZE, State::start, view::view)
    });
}

mod artifact_table;
mod table_store;

mod csv_table_import;
mod skill_evaluation_summary;
mod table_cell_edit;
mod table_chart_series;
mod table_column_edit;
mod table_filter;
mod table_pagination;
mod table_row_edit;
mod table_sort;
mod table_summary;

mod artifact_export_name;
mod handoff_excerpt;
mod specialist_match;

mod skill_promotion_check;
mod skill_selection;

mod grid_cell_reference;
mod grid_paste_preview;
mod grid_range_summary;
mod grid_selection;
mod table_range;

mod dashboard_store;
mod dashboard_widget_meta;
mod tracker_completion;

mod commitment_attention;
mod goal_tracking;
mod milestone_progress;
mod numeric_operation;

mod dispatch_pause;

mod briefing_sections;
mod budget_variance;
mod content_calendar_template;
mod content_plan;
mod custom_safety_rule_store;
mod custom_safety_rules;
mod dashboard_card_duplicate;
mod domain_revision_store;
mod domain_tables;
mod drive_sheet_fixture;
mod expense_tracker_template;
mod fitness_tracker_template;
mod habit_summary;
mod habit_tracker_template;
mod inventory_tracker_template;
mod living_report;
mod meal_grocery;
mod meal_planner_template;
mod native_calendar_event;
mod native_custom_safety;
mod native_dashboard_arrangement;
mod native_dashboard_report;
mod native_fitness_goal;
mod native_grocery_cart;
mod native_independent_review;
mod native_installed_skills;
mod native_inventory_dashboard;
mod native_itinerary;
mod native_learning_plan;
mod native_living_report;
mod native_recipe_plan;
mod native_travel_research;
mod prospect_plan;
mod reviewed_budget;
mod reviewed_cleaning;
mod reviewed_local_report;
mod study_tracker_template;
mod table_clean;
mod travel_planner_template;
mod travel_research;
// Template builders share these existing bounds and status types; standalone analytics are not wired yet.
#[allow(dead_code)]
mod content_calendar;
#[allow(dead_code)]
mod fitness_summary;
#[allow(dead_code)]
mod study_progress;

mod commitment_followup;
mod commitment_record;
mod milestone_record;
mod project_activity_rows;
mod project_record;
mod project_store;

mod document_store;

mod dashboard_grid_layout;
mod dashboard_history;

mod deadline_inbox;

mod connector_capability_meta;
mod connector_policy;
mod connector_scope_review;

mod formula_dependency_check;
mod formula_expression_model;
mod table_formula;

mod artifact_pdf;
mod document_block_edit;
mod document_block_model;
mod document_plain_export;
mod presentation_export;
mod presentation_slide_edit;
mod presentation_slide_model;
mod structured_store;

mod dashboard_layout_edit;
mod dashboard_layout_store;
mod dashboard_pixel_rect;

mod calendar_plan;
mod local_time_offset;
mod schedule_calendar_review;

mod github_public;

mod office_export;

mod dashboard_refresh;

mod project_links;

mod local_pdf;

mod zoned_calendar;

mod scheduler_presence;

#[allow(dead_code)]
mod zoned_occurrence_policy;

#[allow(dead_code)]
mod routine_occurrence_identity;

// Contributor contracts compile together in regression tests. Only the
// named occurrence identity is wired into the production runtime here.
#[cfg(test)]
#[allow(dead_code)]
mod ats_answer_provenance;
#[cfg(test)]
#[allow(dead_code)]
mod ats_attachment_preview;
#[cfg(test)]
#[allow(dead_code)]
mod ats_field_descriptor;
#[cfg(test)]
#[allow(dead_code)]
mod attachment_observation_check;
#[cfg(test)]
#[allow(dead_code)]
mod browser_observation_card;
#[allow(dead_code)]
mod browser_observation_revision;
#[allow(dead_code)]
mod browser_profile_identity;
#[cfg(test)]
#[allow(dead_code)]
mod connector_connection_status;
#[cfg(test)]
#[allow(dead_code)]
mod connector_permission_card;
#[allow(dead_code)]
mod connector_response_provenance;
#[cfg(test)]
#[allow(dead_code)]
mod document_style_controls;
#[cfg(test)]
#[allow(dead_code)]
mod external_dependency_review;
#[cfg(test)]
#[allow(dead_code)]
mod fixture_action_manifest;
mod gmail_message_preview;
#[allow(dead_code)]
mod gmail_read_projection;
#[cfg(test)]
#[allow(dead_code)]
mod mcp_response_envelope;
#[cfg(test)]
#[allow(dead_code)]
mod mcp_schema_revision;
#[cfg(test)]
#[allow(dead_code)]
mod oauth_callback_review;
#[cfg(test)]
#[allow(dead_code)]
mod oauth_scope_transition;
#[cfg(test)]
#[allow(dead_code)]
mod office_acceptance_record;
#[cfg(test)]
#[allow(dead_code)]
mod pdf_export_preview;
#[cfg(test)]
#[allow(dead_code)]
mod pdf_table_page_model;
#[cfg(test)]
#[allow(dead_code)]
mod report_page_rows;
#[cfg(test)]
#[allow(dead_code)]
mod resume_attachment_receipt;
#[cfg(test)]
#[allow(dead_code)]
mod routine_calendar_preview;
#[cfg(test)]
#[allow(dead_code)]
mod routine_run_history;
#[cfg(test)]
#[allow(dead_code)]
mod worker_reconciliation_review;
#[cfg(test)]
#[allow(dead_code)]
mod worker_supervisor_status;

#[allow(dead_code)]
mod gmail_native;

#[allow(dead_code)]
mod local_ats_native;

#[allow(dead_code)]
mod browser_transfer_card;

#[allow(dead_code)]
mod browser_transfer_meta;

// Batch 10: retain/test independent evidence contracts; runtime use only where authoritative.
#[cfg(test)]
#[allow(dead_code)]
mod application_receipt_record;
#[cfg(test)]
#[allow(dead_code)]
mod application_review_snapshot;
#[cfg(test)]
#[allow(dead_code)]
mod ats_candidate_source_rows;
#[cfg(test)]
#[allow(dead_code)]
mod ats_dual_approval_timeline;
#[cfg(test)]
#[allow(dead_code)]
mod benchmark_independence_evidence;
#[cfg(test)]
#[allow(dead_code)]
mod browser_boundary_evidence;
#[cfg(test)]
#[allow(dead_code)]
mod browser_boundary_status_card;
#[cfg(test)]
#[allow(dead_code)]
mod browser_cleanup_evidence;
#[allow(dead_code)]
mod browser_receipt_state;
#[cfg(test)]
#[allow(dead_code)]
mod controlled_skill_comparison_card;
#[allow(dead_code)]
mod download_quarantine_receipt;
#[allow(dead_code)]
mod download_review_card;
#[cfg(test)]
#[allow(dead_code)]
mod gmail_grant_adoption_card;
#[cfg(test)]
#[allow(dead_code)]
mod gmail_grant_adoption_review;
#[allow(dead_code)]
mod gmail_inbox_batch_preview;
#[allow(dead_code)]
mod gmail_metadata_request_contract;
#[cfg(test)]
#[allow(dead_code)]
mod local_ats_intent_review;
#[cfg(test)]
#[allow(dead_code)]
mod mcp_wire_projection_diff;
#[cfg(test)]
#[allow(dead_code)]
mod persistent_profile_selector;
#[allow(dead_code)]
mod profile_storage_generation;
#[cfg(test)]
#[allow(dead_code)]
mod recurring_briefing_snapshot_card;
#[cfg(test)]
#[allow(dead_code)]
mod workspace_migration_review_card;
#[cfg(test)]
#[allow(dead_code)]
mod workspace_upgrade_evidence;

mod profile_fixture;

mod external_job_review;

// Batch 11 evidence contracts: integrated regression only until trusted runtime inputs exist.
#[cfg(test)]
#[allow(dead_code)]
mod active_worker_status_card;
#[cfg(test)]
#[allow(dead_code)]
mod browser_origin_allowlist_review;
#[cfg(test)]
#[allow(dead_code)]
mod browser_redirect_hop_evidence;
#[cfg(test)]
#[allow(dead_code)]
mod browser_subresource_evidence;
#[cfg(test)]
#[allow(dead_code)]
mod emergency_stop_scope;
#[cfg(test)]
#[allow(dead_code)]
mod emergency_stop_summary_card;
#[cfg(test)]
#[allow(dead_code)]
mod external_application_consent;
#[cfg(test)]
#[allow(dead_code)]
mod external_application_review_card;
#[cfg(test)]
#[allow(dead_code)]
mod fixture_profile_history;
#[cfg(test)]
#[allow(dead_code)]
mod gmail_grant_move_card;
#[cfg(test)]
#[allow(dead_code)]
mod gmail_grant_move_outcome;
#[cfg(test)]
#[allow(dead_code)]
mod gmail_header_receipt_card;
#[cfg(test)]
#[allow(dead_code)]
mod gmail_metadata_review_expiry;
#[allow(dead_code)]
mod profile_pause_generation_fence;
#[cfg(test)]
#[allow(dead_code)]
mod quarantine_export_card;
#[cfg(test)]
#[allow(dead_code)]
mod quarantine_export_review;
#[cfg(test)]
#[allow(dead_code)]
mod redirect_observation_timeline;
#[cfg(test)]
#[allow(dead_code)]
mod reviewed_navigation_card;
#[cfg(test)]
#[allow(dead_code)]
mod subresource_boundary_summary;
#[cfg(test)]
#[allow(dead_code)]
mod worker_activation_evidence;

mod project_status_sharing;

mod calendar_read_plan;

#[cfg(test)]
#[allow(dead_code)]
mod benchmark_execution_equivalence;

#[cfg(test)]
#[allow(dead_code)]
mod benchmark_resource_budget;

#[cfg(test)]
#[allow(dead_code)]
mod benchmark_run_equivalence_card;

#[cfg(test)]
#[allow(dead_code)]
mod benchmark_usage_comparison_card;

#[cfg(test)]
#[allow(dead_code)]
mod calendar_read_preview_card;

#[cfg(test)]
#[allow(dead_code)]
mod calendar_read_window_review;

#[cfg(test)]
#[allow(dead_code)]
mod learning_candidate_provenance_card;

#[cfg(test)]
#[allow(dead_code)]
mod learning_candidate_source_fence;

#[cfg(test)]
#[allow(dead_code)]
mod learning_evidence_review;

#[cfg(test)]
#[allow(dead_code)]
mod learning_review_card;

#[cfg(test)]
#[allow(dead_code)]
mod mcp_capability_negotiation_review;

#[cfg(test)]
#[allow(dead_code)]
mod mcp_negotiation_status_card;

#[cfg(test)]
#[allow(dead_code)]
mod mcp_transport_attempt_evidence;

#[cfg(test)]
#[allow(dead_code)]
mod mcp_transport_receipt_card;

#[cfg(test)]
#[allow(dead_code)]
mod notification_delivery_history;

#[cfg(test)]
#[allow(dead_code)]
mod notification_inbox_record;

#[cfg(test)]
#[allow(dead_code)]
mod notification_occurrence_dedup;

#[cfg(test)]
#[allow(dead_code)]
mod project_context_share_card;

#[cfg(test)]
#[allow(dead_code)]
mod project_context_share_review;

#[cfg(test)]
#[allow(dead_code)]
mod return_refund_eligibility;

#[cfg(test)]
#[allow(dead_code)]
mod reminder_delivery_state;

#[cfg(test)]
#[allow(dead_code)]
mod routine_deployment_preview;

#[allow(dead_code)]
mod routine_deployment_review;

#[allow(dead_code)]
mod routine_dispatch_attempt_fence;

#[allow(dead_code)]
mod routine_sealed_slot;

#[cfg(test)]
#[allow(dead_code)]
mod routine_occurrence_attempt_history;

mod calendar_connector;

mod desktop_deadline_alert;

mod memory_skill;

mod local_routine;

#[cfg(test)]
mod skilllens_live_acceptance;

mod agent_builder;
mod agent_orbit;
mod agent_template_draft;
mod agent_template_library;
mod grounded_report;
mod group_discussion;
mod local_event_trigger;
mod scoped_proactive;
mod security_preflight;
mod synthetic_event_ingress;

#[cfg(test)]
#[allow(dead_code)]
mod price_watch_alert;

#[cfg(test)]
#[allow(dead_code)]
mod restock_alert;

#[cfg(test)]
#[allow(dead_code)]
mod product_comparison;

pub mod browser_custody_ledger;
pub mod browser_dispatch;
pub mod browser_manifest;
pub mod browser_worker;

#[allow(dead_code)]
mod publisher_manifest_verify;

pub mod i1_trust_root;
