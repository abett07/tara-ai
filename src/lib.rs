#![forbid(unsafe_code)]

mod app;
#[allow(dead_code)]
mod ats_backend;
#[allow(dead_code)]
mod backend_worker;
#[allow(dead_code)]
mod benchmark_store;
#[allow(dead_code)]
mod browser_transfer_card;
#[allow(dead_code)]
mod browser_transfer_meta;
mod catalog;
#[allow(dead_code)]
mod connector_backend;
mod foreground_worker;
#[allow(dead_code)]
mod local_ats;
mod local_ats_native;
#[allow(dead_code)]
mod timezone_schedule;

#[allow(dead_code)]
mod connector_oauth;
mod gmail_native;
#[allow(dead_code)]
mod gmail_oauth;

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
mod job_store;
pub mod jobs;
mod library;
mod native_session_auth;
mod personal;
mod plans;
mod profile;
mod records;
mod responsibility_summary;
mod resume;
mod resume_review;
mod runs;
mod schedule;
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
                "Gmail operation incomplete or rejected. No connection claimed; check consent, private grant and configuration."
            );
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--foreground-worker") {
        let seconds = if let Some(i) = args.iter().position(|v| v == "--seconds") {
            match args.get(i + 1).and_then(|v| v.parse::<u64>().ok()) {
                Some(v) => v,
                None => {
                    eprintln!("Invalid foreground supervisor duration.");
                    std::process::exit(2);
                }
            }
        } else {
            60
        };
        let result = std::env::var_os("STILLROOM_DB_PATH")
            .ok_or(())
            .and_then(|p| {
                foreground_worker::run(
                    std::path::Path::new(&p),
                    seconds,
                    args.iter().any(|v| v == "--once"),
                    args.iter().any(|v| v == "--execute-approved"),
                )
            });
        if result.is_err() {
            eprintln!(
                "Foreground supervisor failed. Use an existing absolute workspace path and a 1–3600 second budget."
            );
            std::process::exit(1);
        }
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
        loop {
            if let Err(error) = store.tick_schedule() {
                let category = if storage::SaveError::from(error) == storage::SaveError::Busy {
                    "database busy/locked"
                } else {
                    "storage operation failed"
                };
                eprintln!("Schedule storage unavailable ({category}); no execution dispatched.");
                if once {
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
mod dashboard_card_duplicate;
mod domain_tables;
mod expense_tracker_template;
mod fitness_tracker_template;
mod habit_tracker_template;
mod inventory_tracker_template;
mod meal_planner_template;
mod study_tracker_template;
mod travel_planner_template;
// Template builders share these existing bounds and status types; standalone analytics are not wired yet.
#[allow(dead_code)]
mod content_calendar;
#[allow(dead_code)]
mod fitness_summary;
#[allow(dead_code)]
mod study_progress;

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

mod calendar_plan;
mod local_time_offset;
mod schedule_calendar_review;

mod github_public;

mod office_export;

mod dashboard_refresh;

mod project_links;
