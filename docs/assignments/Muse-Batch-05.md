# MUSE — Batch 05: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/muse-batch-05
Branch: feat/muse-batch-05
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch-05

Base a0f02f3. Read AGENTS.md, Master Spec, Requirements, Development Process, Napkin, Historical Partial Closure, Skill Selection and Local Dashboards and the named existing modules. Build-first, ten independent small tasks, one new named Rust file per task, std only, ideally 40–150 lines plus 2–4 focused tests. Produce integration-ready domain data or transitions, not another duplicate generic helper. No edits to lib.rs, existing files, UI, SQLite migrations, provider, dependencies, network, browser worker, credentials or other worktrees. No fabricated live records or execution authority. Validate bounded inputs and stable IDs before allocation/arithmetic, fail closed on malformed input. Include a short module-level contract for the lead describing how the existing app can call it. Run rustfmt and standalone rustc --edition=2024 --test per file; evidence and test binaries in assigned secondary-drive evidence directory. No full Cargo build or broad QA. Continue past blockers; one consolidated report listing IDs, files, APIs, tests and limitations. Stage or commit locally using configured identity only; no push/merge.

## MUSE-32 — src/habit_tracker_template.rs
Requirements: SR-143, SR-145.
Produce a ready-to-import rectangular text table draft for user-supplied habit names and ISO-style date labels. Headers and rows fit artifact_table.rs limits; explicit planned/blank status, no fabricated completed habits. Reuse existing habit_summary concept, do not duplicate analytics.

## MUSE-33 — src/expense_tracker_template.rs
Requirements: SR-137, SR-146, SR-183.
Produce bounded editable expense/budget table from explicit currency and supplied categories, planned integer cents and optional actuals. Missing actual blank, no fictitious spending. Format amounts unambiguously; preserve source values. Align with budget_variance.rs, no bank access.

## MUSE-34 — src/fitness_tracker_template.rs
Requirements: SR-143, SR-147, SR-207.
Produce bounded table draft from supplied exercise/session labels, planned date and optional recorded duration/repetitions. Blank missing; no invented activity, calories, health conclusions. Align fitness_summary.rs, validate dimensions and text.

## MUSE-35 — src/meal_planner_template.rs
Requirements: SR-143, SR-148, SR-204.
Produce bounded weekly meal-plan table from explicit day/meal labels and supplied dish names/servings; blanks for unplanned slots, no inferred nutrition. Include exact user-supplied grocery reference if present. Align meal_grocery.rs.

## MUSE-36 — src/study_tracker_template.rs
Requirements: SR-143, SR-152, SR-216.
Produce editable subject/topic/session goal and planned/recorded minutes table from explicit inputs; unknown actual blank. No invented completion or scores. Align study_progress.rs.

## MUSE-37 — src/travel_planner_template.rs
Requirements: SR-143, SR-149, SR-210.
Build bounded itinerary table from user-supplied dates, destination labels, activity and optional cost/currency fields. Keep unconfirmed status explicit; no booking, actual route/availability, inferred times or prices.

## MUSE-38 — src/content_calendar_template.rs
Requirements: SR-143, SR-165, SR-167.
Build editable content calendar table from supplied title/channel/date/status and optional draft reference. Preserve missing values; no publication or implied campaign performance. Align content_calendar.rs.

## MUSE-39 — src/inventory_tracker_template.rs
Requirements: SR-143, SR-153, SR-187.
Build a bounded inventory table from explicit unique SKU, title, optional recorded quantity and reorder threshold. Missing values blank; no inferred stock, purchase or reorder. Reject negative counts/duplicates.

## MUSE-40 — src/dashboard_layout_edit.rs
Requirements: SR-141, SR-144.
Pure copy-on-write move/resize of one exact expected widget rectangle in supplied layout (12 columns, <=60 rows, <=24 cards). Reject stale rectangle, bounds, overlap, duplicate IDs. Return new layout or error; use existing dashboard_grid_layout contract, no UI or storage.

## MUSE-41 — src/dashboard_card_duplicate.rs
Requirements: SR-141, SR-144.
Create inert proposed duplicate from explicit existing widget metadata and new positive unused ID/title. Preserve kind, size and exact source ID/revision; reject invalid metadata, duplicate IDs and capacity. No refresh or data copy; align dashboard_widget_meta.rs.

## Delivery
One consolidated implementation report. Do not wait between tasks. No independent release verdict.
