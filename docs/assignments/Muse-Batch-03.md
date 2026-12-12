# MUSE — Batch 03: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/muse-batch-03
Branch: feat/muse-batch-03
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch-03

Base 09cc06c. Build-first, small-task batch. Read AGENTS.md, Master Spec, Team Coordination, Historical Partial Closure and relevant Requirements. Implement ten independent std-only Rust modules sequentially, ideally 40–150 lines each including 2–4 focused tests. Own ONLY the new named files. No lib.rs, UI, storage, schema, provider, dependency, network, service, browser session, credentials or other worktree edits. Helpers are inert data/validation and do not authorize execution. Check bounds before allocation/arithmetic; deterministic outputs and explicit invalid input handling. Run rustfmt and standalone rustc --edition=2024 --test for each module with binaries/logs in the evidence directory. No full Cargo build or broad QA. If a task is blocked, record reason and continue. Do not wait for a further prompt. Leave staged or local commits using existing configured identity only. No push/merge. Report task IDs, public APIs, focused test counts, files and assumptions once at end. Lead will integrate selectively; module completion is not full feature acceptance.

## MUSE-12 — src/csv_table_import.rs
Requirements: SR-136, SR-139, SR-143.
Parse a bounded UTF-8 CSV string (<=128 KiB) into headers and rows using quoted fields, doubled quotes, comma and CRLF/LF; reject malformed quoting, ragged rows, >16 columns, >200 data rows, >1024 bytes per cell or >64 KiB text. No filesystem, formula execution or dependencies.

## MUSE-13 — src/table_sort.rs
Requirements: SR-139, SR-143.
Stable sort supplied rectangular text rows by explicit column, ascending/descending lexicographic or finite numeric mode. Missing/empty numeric values last, invalid numeric text errors, <=200x16. Preserve source rows, no inferred values.

## MUSE-14 — src/table_filter.rs
Requirements: SR-139, SR-143.
Return matching row indices for explicit column + exact/contains case-insensitive text query, <=200x16 and bounded cells. Empty query returns all. No mutation.

## MUSE-15 — src/table_cell_edit.rs
Requirements: SR-136, SR-143.
Pure copy-on-write edit of one cell given row/column, exact expected current value and replacement. Reject stale indices, ragged table and limits (16x200, 1024 bytes, 64 KiB). No persistent mutation.

## MUSE-16 — src/table_column_edit.rs
Requirements: SR-136, SR-143.
Pure rename of one existing header with expected old name; reject duplicate trimmed case-insensitive headers, invalid controls, empty/overlong values and invalid index. Preserve rows; no schema mutation.

## MUSE-17 — src/table_row_edit.rs
Requirements: SR-136, SR-143.
Pure append or remove specified row from bounded rectangular text rows; append must match column count, removal must match exact expected row. Enforce 200x16, 1024 bytes/cell, 64 KiB. No storage.

## MUSE-18 — src/table_pagination.rs
Requirements: SR-139, SR-143.
Compute stable row window from explicit total<=200, offset, page size 1–25; return start/end and previous/next optional offsets. Handle empty tables and reject invalid bounds.

## MUSE-19 — src/table_projection.rs
Requirements: SR-139, SR-143.
Project explicit unique column indices in supplied bounded headers/rows, preserve requested order, reject out-of-bounds, ragged data and duplicate selections; no automatic data removal.

## MUSE-20 — src/table_chart_series.rs
Requirements: SR-140, SR-181.
Convert explicit label/value column selections in <=50 rectangular rows to label + Option<f64> series; reject invalid finite numbers and duplicate/empty labels; empty numeric cells are missing, not zero. No rendering or forecasts.

## MUSE-21 — src/skill_evaluation_summary.rs
Requirements: SR-007, SR-071.
Compare <=50 paired explicit baseline/skill evaluation cases with positive unique case IDs and finite scores 0–100. Report win/tie/loss, mean paired difference and missing pair count. No invented cases, statistical significance or automatic promotion.

## Delivery
One consolidated report after the batch; continue past blocked tasks. No independent release verdict.
