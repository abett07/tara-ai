# MUSE — batch 02: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/muse-small-batch
Branch: feat/muse-small-batch
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch

Base fc4bc79. Build phase, not independent acceptance. Read AGENTS.md, Master Spec, relevant Requirements, Napkin and Development Process. Complete tasks sequentially in the same assigned worktree; each is an independent pure Rust module, ideally 40–150 lines including 2–4 focused tests, not a whole system. Own ONLY the new named files. No lib.rs, storage, UI, schema, provider, dependency, network, service, other worktree or credential changes. Use std only, bounded input, checked arithmetic, explicit invalid-input handling, deterministic outputs, no hidden side effects. Never invent facts or give a helper authorization to execute external actions. Prefer simple implementations over abstractions. Run rustfmt and rustc --edition=2024 --test on each standalone module; put binaries/logs in your assigned evidence directory on secondary SSD. No full Cargo build. If a task is blocked, record reason and continue others. No push or merge. One final summary with per-task done/blocked, filenames, public APIs, focused test counts and any assumptions; leave patches staged or local commits (use existing identity only). Lead will integrate modules, wire UI/runtime and run compilation. These tasks advance the listed requirements, not close entire requirements.

## MUSE-02 — src/table_summary.rs
Requirements: SR-139, SR-140.
Pure summarize numeric values already supplied as Option<f64>, <=200: count, missing, min/max/mean; reject NaN/infinity and overflow; no missing-to-zero.

## MUSE-03 — src/table_clean.rs
Requirements: SR-139.
Pure trim cells and remove completely empty rows from supplied Vec<Vec<String>>, max 200x16, 1024 bytes/cell and 64 KiB total; reject ragged data; return counts of changed cells/removed rows. No guess or fill.

## MUSE-04 — src/budget_summary.rs
Requirements: SR-137, SR-183, SR-186.
Compute planned and actual totals plus variance from <=200 nonnegative integer minor-unit pairs of one explicitly supplied currency. Checked sums, missing actual remains unknown, no FX or financial recommendation.

## MUSE-05 — src/habit_summary.rs
Requirements: SR-145.
Summarize explicit sorted day indices with done flag; return total completed, current streak ending on supplied as-of day, longest consecutive streak. Reject duplicate/future days; missing days break streak; <=366 entries. No date/timezone inference.

## MUSE-06 — src/expense_summary.rs
Requirements: SR-146, SR-183.
Group <=200 nonnegative integer minor-unit expenses by exact trimmed category in one explicit currency; deterministic sorted categories, checked totals. Reject empty/oversized/control labels; no inferred categories.

## MUSE-07 — src/fitness_summary.rs
Requirements: SR-147.
Aggregate <=200 user-supplied workout durations (seconds) and counts; optional distance meters kept separate, missing distance reported, checked sums. No inferred calorie burn, medical guidance or sensor access.

## MUSE-08 — src/meal_grocery.rs
Requirements: SR-148.
Combine <=200 explicitly supplied ingredient quantities using integer amounts and exact name/unit pairs. Reject empty/oversized/control labels and negative quantities; checked totals; never convert units or invent nutrition.

## MUSE-09 — src/study_progress.rs
Requirements: SR-152.
Summarize <=200 explicit unique lesson IDs with Completed/NotStarted/InProgress status, plus optional reviewed score 0–100. Completion and mean of supplied scores only; missing scores stay missing.

## MUSE-10 — src/content_calendar.rs
Requirements: SR-167, SR-168.
Validate and sort <=200 explicit drafts by supplied day index and stable ID; title/channel/status bounded, reject duplicate IDs. No publishing, scheduling authority or timezone inference; statuses Draft/Reviewed only.

## MUSE-11 — src/chart_data.rs
Requirements: SR-140, SR-181.
Validate bounded simple series (<=50 points, unique nonempty bounded labels, finite optional f64 values). Return range of present values and missing count; no fake zeros, no graph UI or analytics claims.

## Delivery
Report all ten task statuses, focused test evidence and blockers once the batch is done. Do not wait for individual next-task prompts; skip a blocked task and continue.
