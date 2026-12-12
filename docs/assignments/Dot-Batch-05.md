# DOT — Batch 05: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/dot-batch-05
Branch: feat/dot-batch-05
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch-05

Base a0f02f3. Read AGENTS.md, Master Spec, Requirements, Development Process, Napkin, Historical Partial Closure, Skill Selection and Local Dashboards and the named existing modules. Build-first, ten independent small tasks, one new named Rust file per task, std only, ideally 40–150 lines plus 2–4 focused tests. Produce integration-ready domain data or transitions, not another duplicate generic helper. No edits to lib.rs, existing files, UI, SQLite migrations, provider, dependencies, network, browser worker, credentials or other worktrees. No fabricated live records or execution authority. Validate bounded inputs and stable IDs before allocation/arithmetic, fail closed on malformed input. Include a short module-level contract for the lead describing how the existing app can call it. Run rustfmt and standalone rustc --edition=2024 --test per file; evidence and test binaries in assigned secondary-drive evidence directory. No full Cargo build or broad QA. Continue past blockers; one consolidated report listing IDs, files, APIs, tests and limitations. Stage or commit locally using configured identity only; no push/merge.

## DOT-32 — src/project_record.rs
Requirements: SR-008, SR-017, SR-188.
Implement bounded project record and reviewed edit contract: stable positive ID, nonnegative owner agent, revision, title, objective, Active/Paused/Completed state, optional due timestamp. Exact expected revision and owner required for change; increment checked; no inferred completion. Read milestone_progress and personal.rs for compatibility. No storage.

## DOT-33 — src/milestone_record.rs
Requirements: SR-008, SR-017, SR-082.
Implement project-scoped milestone record, explicit complete/reopen transition with expected owner/project/ID/revision and timestamp; bounded title, optional due time, preserve stable ID. Provide adapter output fields matching milestone_progress.rs. No database or notifications.

## DOT-34 — src/commitment_record.rs
Requirements: SR-016, SR-080, SR-081.
Implement commitment record with stable ID, agent, source chat, revision, short statement, optional due time and Open/Resolved/Cancelled. Explicit reviewed resolve/cancel/reopen transition, no implicit task completion. Align with commitment_attention.rs; no retrieval or notifications.

## DOT-35 — src/project_activity_rows.rs
Requirements: SR-082, SR-087, SR-188.
Convert up to 100 explicit project/milestone/commitment events into bounded display rows sorted by event sequence descending, including stable source IDs, action, recorded time and status. Reject duplicate sequences or unknown state. No inference or database.

## DOT-36 — src/reminder_delivery_state.rs
Requirements: SR-079, SR-086, SR-087.
Define pure reminder notification states Queued/Displayed/Acknowledged/Dismissed/Unknown; expected-state transition validation. Delivery evidence required to mark Displayed, unknown cannot be replayed. No OS notifications or scheduling.

## DOT-37 — src/briefing_sections.rs
Requirements: SR-078, SR-085, SR-087.
Assemble deterministic bounded daily briefing draft from explicit upcoming tasks, overdue commitments and completed-run summaries. Deduplicate stable source IDs within kind; preserve provenance and missing categories; no invented results, provider or send. Return plain text <=8 KiB.

## DOT-38 — src/routine_preview_rows.rs
Requirements: SR-061, SR-062, SR-069, SR-088.
Given up to 50 explicit already-computed schedule occurrence timestamps, owner and schedule ID, generate chronological dry-run display rows with pause/active state. Reject duplicates, invalid order or out-of-range values. No actual date/timezone recurrence calculation, schedule edits or dispatch.

## DOT-39 — src/agent_template_draft.rs
Requirements: SR-023, SR-031, SR-072.
Validate an inert user/model-proposed agent template with name, objective, instructions, optional schedule description and <=16 exact proposed tool IDs drawn from supplied allowlist. Bound data, reject unknown/duplicate tool IDs and reserved controls. Return review-only data; never grant tools or instantiate agents.

## DOT-40 — src/connector_scope_review.rs
Requirements: SR-074, SR-076, SR-239.
Given explicit old/new sets of <=16 scope descriptors, show added/removed/unchanged scopes and read/write classifications. Reject duplicates, changed classification under same ID and unknown requested scopes. Output review-only diff; no credentials, grants or connection.

## DOT-41 — src/public_research_evidence.rs
Requirements: SR-126, SR-127, SR-129, SR-177.
Build a bounded source-evidence report draft from explicit source IDs, HTTPS display URLs, timestamps, titles, excerpts and user-written claim IDs. Reject missing/duplicate references and invalid bounds; list unsupported claims explicitly. No URL fetch, truth certification, social scraping or invented sources.

## Delivery
One consolidated implementation report. Do not wait between tasks. No independent release verdict.
