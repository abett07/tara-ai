#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ]; then
    echo "Usage: $0 NEW_DIRECTORY" >&2
    exit 2
fi
source_dir="$(cd "$(dirname "$0")/.." && pwd)"
destination="$1"
mkdir -p -- "$(dirname -- "$destination")"
mkdir -- "$destination"
files=(
    .env.example .gitignore DESIGN.md QA.md scripts/qa-frontend.sh scripts/qa-frontend.py scripts/qa-execution.py scripts/qa-release-hold.py scripts/qa-tools.py scripts/qa-records.py scripts/qa-job-preparation.py scripts/qa-resume-onboarding.py scripts/qa-integrity.py scripts/qa-schedule-gui.py scripts/qa-suggestions.py scripts/qa-browser-isolation.sh scripts/qa-public-web.py scripts/qa-workflow-starter.py "docs/Authorized Tools and Scheduling.md" "docs/Reviewed Model Actions.md" "docs/Schedule and MCP Integrity.md" "docs/Independent Audit Reconciliation.md" "docs/Public Source Records.md" "docs/Job Preparation.md" "docs/Job Field Review.md" "docs/Six Product References.md" "docs/Local Infrastructure.md" "docs/Shared Search and Browser.md" "docs/Intelligent Resume.md" "docs/Shared Tools Acceptance Repairs.md" "docs/Smart Job Discovery.md" "docs/Saved Job Controls.md" "docs/Build Phase and Research Tools.md" "docs/Historical Partial Closure.md" "docs/Native Table Artifacts.md" "docs/Adaptive Coordinator.md" "docs/Team Coordination.md" "docs/Reviewed Team Assistance.md" "docs/Reviewed Team Plans.md" "docs/Skill Selection and Local Dashboards.md" "docs/Workflow Integration.md" "docs/Domain Workflows and Native Grid.md" "docs/Agent Projects and Responsibilities.md" "docs/Native Text Artifacts and Local Controls.md" "docs/Reviewed Formula Batches.md" "docs/Structured Artifacts and Calendar Workflows.md" "docs/Office Exports and Scheduled Dashboard Refresh.md" "docs/Ashby Public Adapter.md" "docs/Upstream Job Extraction Assessment.md" "docs/Live Fixture Viewer and Native Tables.md" docs/assignments/Dot-01.md docs/assignments/Muse-01.md "docs/Automated Review.md"
    examples/theme_gallery.rs
    src/application_receipt_record.rs src/application_review_snapshot.rs src/ats_field_descriptor.rs src/cancel_request_receipt.rs src/connector_action_review.rs src/connector_connection_status.rs src/connector_grant_record.rs src/local_time_offset.rs src/notification_inbox_record.rs src/schedule_calendar_review.rs src/chart_series_model.rs src/dashboard_usage_event.rs src/document_block_edit.rs src/document_block_model.rs src/document_plain_export.rs src/formula_dependency_check.rs src/formula_expression_model.rs src/presentation_slide_edit.rs src/presentation_slide_model.rs src/report_section_model.rs src/table_formula.rs
    src/agent_template_draft.rs src/briefing_sections.rs src/commitment_record.rs src/connector_scope_review.rs src/milestone_record.rs src/project_activity_rows.rs src/project_record.rs src/project_store.rs src/document_store.rs src/structured_store.rs src/artifact_pdf.rs src/presentation_export.rs src/office_export.rs src/connector_policy.rs src/deadline_inbox.rs src/dashboard_history.rs src/dashboard_layout_store.rs src/dashboard_refresh.rs src/calendar_plan.rs src/github_public.rs src/public_research_evidence.rs src/reminder_delivery_state.rs src/routine_preview_rows.rs src/content_calendar_template.rs src/dashboard_card_duplicate.rs src/dashboard_layout_edit.rs src/expense_tracker_template.rs src/fitness_tracker_template.rs src/habit_tracker_template.rs src/inventory_tracker_template.rs src/meal_planner_template.rs src/study_tracker_template.rs src/travel_planner_template.rs src/domain_tables.rs
    src/browser_destination.rs src/browser_input_event.rs src/browser_receipt_state.rs src/browser_transfer_meta.rs src/commitment_attention.rs src/connector_capability_meta.rs src/milestone_progress.rs src/goal_tracking.rs src/dispatch_pause.rs src/skill_promotion_check.rs src/team_plan_review.rs src/worker_lease_summary.rs src/budget_variance.rs src/dashboard_grid_layout.rs src/dashboard_widget_meta.rs src/grid_cell_reference.rs src/grid_paste_preview.rs src/grid_range_summary.rs src/grid_selection.rs src/numeric_operation.rs src/tracker_completion.rs src/widget_refresh_state.rs src/skill_selection.rs src/table_range.rs src/dashboard_store.rs
    src/artifact_export_name.rs src/desktop_coordinates.rs src/desktop_frame_meta.rs src/desktop_session_status.rs src/handoff_excerpt.rs src/run_state_summary.rs src/session_lease_preview.rs src/skill_revision_compare.rs src/specialist_match.rs src/workflow_title.rs src/csv_table_import.rs src/skill_evaluation_summary.rs src/table_cell_edit.rs src/table_chart_series.rs src/table_column_edit.rs src/table_filter.rs src/table_pagination.rs src/table_projection.rs src/table_row_edit.rs src/table_sort.rs src/desktop_live.rs tools/browser/sessions.mjs tools/browser/sessions.test.mjs
    src/deadline_attention.rs src/notification_preview.rs src/review_outcome.rs src/source_identity.rs src/task_progress.rs src/template_metadata.rs src/text_change_summary.rs src/timeline_order.rs src/budget_summary.rs src/chart_data.rs src/content_calendar.rs src/expense_summary.rs src/fitness_summary.rs src/habit_summary.rs src/meal_grocery.rs src/study_progress.rs src/table_clean.rs src/table_summary.rs
    src/app.rs src/coordinator.rs src/team_registry.rs src/team_batches.rs src/team_ai.rs src/team_dependencies.rs src/skill_metadata.rs src/responsibility_summary.rs src/artifact_table.rs src/table_store.rs src/resume_review.rs src/job_match.rs src/job_saved.rs src/resume.rs assets/tools/resume-fixture.pdf assets/tools/resume-fixture.docx src/desktop.rs src/search.rs assets/tools/search-definition.json assets/tools/browser-fixture-definition.json assets/tools/browser-preview-definition.json tools/browser/package.json tools/browser/package-lock.json tools/browser/server.mjs tools/browser/.gitignore scripts/search-mcp.py scripts/qa-shared-tools.py scripts/qa-session-bridge.py src/catalog.rs src/library.rs src/tools.rs src/suggestions.rs src/schedule.rs src/workflows.rs src/jobs.rs src/job_store.rs src/records.rs src/runs.rs assets/agency/catalog.json assets/agency/LICENSE src/lib.rs src/main.rs src/services.rs src/services/provider.rs src/services/chatgpt.rs src/services/chatgpt/identity.rs src/services/chatgpt/identity-fixtures.json src/services/chatgpt/runtime.rs src/storage.rs
    "docs/Persistent Intelligence Contract.md" "docs/Persistent Intelligence Verification.md" examples/intelligence_native.rs scripts/qa-intelligence.py src/context_access.rs src/intelligence.rs src/intelligence_app.rs src/ui/intelligence.rs
    scripts/qa-personal.py src/personal.rs src/plans.rs "docs/Memory Access Contract.md" "docs/Personal Goals and Planning.md"
    src/theme.rs src/view.rs src/widgets.rs src/workspace.rs src/profile.rs
    src/ui/activity.rs src/ui/chat.rs src/ui/components.rs src/ui/dialogs.rs src/ui/mod.rs src/ui/sidebar.rs src/ui/workspace.rs src/ui/product.rs src/ui/bots.rs src/ui/catalog.rs src/ui/library.rs
)
for file in "${files[@]}"; do
    mkdir -p -- "$destination/$(dirname "$file")"
    cp -- "$source_dir/$file" "$destination/$file"
done
sed 's/^name = "muse-inspired"$/name = "stillroom-starter"/' \
    "$source_dir/Cargo.toml" > "$destination/Cargo.toml"
printf '\n[lib]\nname = "muse_inspired"\n' >> "$destination/Cargo.toml"
sed 's/^name = "muse-inspired"$/name = "stillroom-starter"/' \
    "$source_dir/Cargo.lock" > "$destination/Cargo.lock"
sed 's/^bin = "muse-inspired"$/bin = "stillroom-starter"/' \
    "$source_dir/rune.toml" > "$destination/rune.toml"
cp -- "$source_dir/starter/README.md" "$destination/README.md"
printf 'Exported Stillroom starter to %s\n' "$destination"
