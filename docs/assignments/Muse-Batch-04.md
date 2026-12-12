# MUSE — Batch 04: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/muse-batch-04
Branch: feat/muse-batch-04
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch-04

Base 3527119. Build-first small-task batch. Read AGENTS.md, Master Spec, Live Fixture Viewer and Native Tables, Historical Partial Closure and relevant Requirements. Implement ten independent std-only Rust modules sequentially, ideally 40–150 lines each including 2–4 focused tests. Own ONLY the new files named below. No lib.rs, existing modules, UI, storage, schemas, dependencies, provider, network, service, browser infrastructure, credentials, or other worktree changes. Pure helpers are not authorization or execution. Bound inputs before allocations/arithmetic; deterministic output; explicit errors; no fake records or inferred success. Run rustfmt and standalone rustc --edition=2024 --test for each module. Put binaries/logs only in assigned secondary-drive evidence directory. No full Cargo build or broad QA. If a task is blocked, report it and continue. Leave staged or commit locally using configured identity only; no push/merge. Return one consolidated report with task IDs, files, public APIs, focused test counts and limitations. Lead integrates; module completion does not close the source requirement.

## MUSE-22 — src/grid_cell_reference.rs
Requirements: SR-136, SR-143.
Convert canonical A1..P200 references to zero-based row/column and back. Strict ASCII, no leading zero, range or formula syntax. Bounds and round-trip tests. No table mutation.

## MUSE-23 — src/grid_selection.rs
Requirements: SR-136, SR-143.
Validate rectangular inclusive selection endpoints within a supplied <=200x16 grid; normalize reversed endpoints, return row/column ranges and checked cell count. Reject empty grid/outside bounds. No clipboard or UI.

## MUSE-24 — src/grid_range_summary.rs
Requirements: SR-136, SR-139, SR-151.
Summarize supplied rectangular selected text cells as count, missing, finite numeric count, sum, mean, min, max. Blank is missing; nonnumeric text is separate count, not zero. Reject ragged/oversized input and overflow. No formula evaluation.

## MUSE-25 — src/numeric_operation.rs
Requirements: SR-136, SR-137, SR-151.
Pure explicit enum Add/Subtract/Multiply/Divide operation on two finite numbers with checked finite result, division-by-zero error. No text expression parser, arbitrary execution or spreadsheet formula activation.

## MUSE-26 — src/grid_paste_preview.rs
Requirements: SR-136, SR-143.
Parse bounded tab-separated pasted text (<=64 KiB), LF/CRLF, rectangular <=200x16, <=1024 bytes/cell; preserve blanks, reject invalid controls and malformed shapes. Validate it fits a supplied destination rectangle; return inert values only, no writes or formula execution.

## MUSE-27 — src/dashboard_widget_meta.rs
Requirements: SR-141, SR-143, SR-144.
Validate inert widget metadata: positive ID, bounded title, explicit kind (table, metric, bar, tracker), S/M/L enum, optional positive data-source ID and revision pair. Reject inconsistent source/revision and invalid fields. No data retrieval or UI.

## MUSE-28 — src/dashboard_grid_layout.rs
Requirements: SR-141, SR-144.
Validate up to 24 explicit widget rectangles on a 12-column, <=60-row grid. Positive unique IDs, nonzero width/height, checked bounds, no overlaps. Return deterministic row/column ordering. No rendering or auto placement.

## MUSE-29 — src/widget_refresh_state.rs
Requirements: SR-141, SR-142, SR-144.
Pure classify supplied current time, optional last success, refresh interval 60..=86400 seconds, and paused/in-flight/unknown flag as fresh, due, paused, busy or unknown. Invalid future timestamps reject. Unknown not retried automatically; no schedule/network.

## MUSE-30 — src/tracker_completion.rs
Requirements: SR-143, SR-145, SR-188.
Summarize up to 200 supplied tracker entries with positive unique ID and explicit todo/in-progress/done/blocked states. Count per state and rounded done percent, empty result explicitly no progress. No inferred completion or writes.

## MUSE-31 — src/budget_variance.rs
Requirements: SR-137, SR-146, SR-183.
Compare up to 100 unique bounded categories with explicitly provided nonnegative planned/actual integer cents, checked totals and signed variance (actual minus plan), missing actual preserved. Reject mixed/implicit currency by accepting one explicit ISO-style 3-letter currency code for all entries. No bank connection, forecasts or financial advice.

## Delivery
One consolidated report after the batch. Do not wait between tasks. No independent release verdict.
