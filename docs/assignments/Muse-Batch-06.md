# MUSE — Batch 06
Worktree: /run/media/gypsy/frr/tara-build/muse-batch-06
Branch: feat/muse-batch-06
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch-06

Base 37237bd. Read AGENTS.md, Master Spec, Requirements, Development Process, Napkin, Domain Workflows and Native Grid and named related modules. Ten small independent std-only Rust tasks; own only the new named files. Aim for 40–150 lines and 2–4 focused tests per module. Return typed inert data or validation, no actual external execution. No existing module/UI/storage/schema/dependency/provider/service/credential/other-worktree changes. Bound strings, counts and arithmetic; preserve missing data; no fabricated results. Run rustfmt and standalone rustc --edition=2024 --test (use a temporary harness in evidence for sibling module imports if needed). Binaries/logs on assigned secondary SSD only. No full Cargo build, broad QA, push/merge. Report blocked task and continue. Stage or commit locally using existing identity. One final report with task IDs, files, API, tests and integration notes. No duplicate generic helpers; read existing related code first.

## MUSE-42 — src/document_block_model.rs
Requirements: SR-133, SR-134.
Bounded editable document model with title and ordered typed heading/paragraph/bullet blocks, stable unique block IDs, max 100 blocks/64 KiB text. Validation only, no markup execution.

## MUSE-43 — src/document_block_edit.rs
Requirements: SR-134.
Copy-on-write replace one document block with exact expected old block, stable ID, bounded text. Use document_block_model contract; standalone harness permitted. No persistence.

## MUSE-44 — src/document_plain_export.rs
Requirements: SR-134, SR-135.
Render validated document blocks to deterministic plain text with headings and bullets; bounded output, preserve order/Unicode, no file writes, PDF or DOCX claims.

## MUSE-45 — src/report_section_model.rs
Requirements: SR-135, SR-140.
Bounded report sections with heading, text, optional explicit table source ID/revision and caption. Reject inconsistent source metadata; no generated facts, PDF output or retrieval.

## MUSE-46 — src/presentation_slide_model.rs
Requirements: SR-134, SR-140.
Bounded slide deck with title, 1–30 stable unique slide IDs, title/body bullets, optional speaker notes. Validate text and slide limits; no PPTX generation or rendering.

## MUSE-47 — src/presentation_slide_edit.rs
Requirements: SR-134, SR-140.
Copy-on-write reorder or replace slide given exact expected ID/index/content; use presentation_slide_model, preserve IDs, reject stale state. No UI/file writes.

## MUSE-48 — src/formula_expression_model.rs
Requirements: SR-136, SR-137.
Pure bounded parser for explicit arithmetic expression grammar: finite literals, A1–P200 references, + - * / and parentheses, max 128 tokens/depth 16; reject other syntax, external references, functions and invalid numbers. Return inert typed expression; no evaluation.

## MUSE-49 — src/formula_dependency_check.rs
Requirements: SR-136.
Given explicit formula cell references and edges, validate bounds, uniqueness and acyclic graph, produce deterministic evaluation order; max 200 formula cells. No formula execution, file writes or automatic recalc.

## MUSE-50 — src/chart_series_model.rs
Requirements: SR-140, SR-181.
Bounded typed line/bar chart input with labels and optional finite values, max 100 points, explicit units/title, preserve missing values and order. Reject invalid numbers and duplicate stable point IDs. No plotting or invented data.

## MUSE-51 — src/dashboard_usage_event.rs
Requirements: SR-141, SR-144.
Validate immutable local widget usage event with widget ID/revision, action Viewed/Edited/Refreshed/Duplicated, timestamp and stable event sequence. Summarize supplied events by action, bounded 90-day window with explicit now; no telemetry or database.
