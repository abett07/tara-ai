# DOT — batch 02: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/dot-small-batch
Branch: feat/dot-small-batch
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch

Base fc4bc79. Build phase, not independent acceptance. Read AGENTS.md, Master Spec, relevant Requirements, Napkin and Development Process. Complete tasks sequentially in the same assigned worktree; each is an independent pure Rust module, ideally 40–150 lines including 2–4 focused tests, not a whole system. Own ONLY the new named files. No lib.rs, storage, UI, schema, provider, dependency, network, service, other worktree or credential changes. Use std only, bounded input, checked arithmetic, explicit invalid-input handling, deterministic outputs, no hidden side effects. Never invent facts or give a helper authorization to execute external actions. Prefer simple implementations over abstractions. Run rustfmt and rustc --edition=2024 --test on each standalone module; put binaries/logs in your assigned evidence directory on secondary SSD. No full Cargo build. If a task is blocked, record reason and continue others. No push or merge. One final summary with per-task done/blocked, filenames, public APIs, focused test counts and any assumptions; leave patches staged or local commits (use existing identity only). Lead will integrate modules, wire UI/runtime and run compilation. These tasks advance the listed requirements, not close entire requirements.

## DOT-02 — src/deadline_attention.rs
Requirements: SR-016, SR-080, SR-081.
Pure deadline classification from explicit now/due seconds and completed flag. Return enum Completed, Overdue, DueNow, DueWithin24h, Later, Unscheduled; use checked/saturating time math. Test boundaries and missing due; no system clock.

## DOT-03 — src/task_progress.rs
Requirements: SR-017, SR-082, SR-188.
Count explicit Pending, Active, Done, Blocked states for at most 200 tasks; return counts and rounded completion percent or None for empty. Do not infer progress or count blocked as done.

## DOT-04 — src/timeline_order.rs
Requirements: SR-087, SR-249.
Sort bounded supplied event records (positive sequence ID, timestamp, short label) by sequence; reject duplicate IDs, invalid labels and >500 rows. Return newest-first window up to 50 with cursor, no DB or clock.

## DOT-05 — src/notification_preview.rs
Requirements: SR-079, SR-086.
Build bounded plain-text title/body from supplied task name and status enum. No HTML, provider, dispatch or OS notification; reject controls and empty names, preserve Unicode without byte splitting. Test overlong inputs.

## DOT-06 — src/source_identity.rs
Requirements: SR-083, SR-127, SR-129.
Deduplicate up to 200 supplied (source namespace, stable external ID) pairs exactly, retain first index in stable order, reject empty/oversized/control values. Distinct source IDs stay distinct; no URL canonicalization, cross-source fuzzy merging or external fetch.

## DOT-07 — src/template_metadata.rs
Requirements: SR-031, SR-070, SR-072.
Validate inert template metadata name, description, tags and version (positive integer). Bound name 80 bytes, description 1024, at most 12 tags each 40 bytes; reject controls and duplicate tags ignoring case. No executable imports or tool grants.

## DOT-08 — src/text_change_summary.rs
Requirements: SR-134, SR-155, SR-160.
Pure text comparison of two <=64 KiB strings: common leading and trailing line counts without overlap, removed/added middle line counts; unchanged flag. No patch apply, no arbitrary filesystem, test empty/Unicode and identical inputs.

## DOT-09 — src/skill_metadata.rs
Requirements: SR-007, SR-070, SR-071.
Validate inert procedural skill name, revision, up to 12 short instructions, up to 8 constraints and source IDs. Positive revision/source IDs, bounded 8 KiB total, reject missing/duplicate sources and controls. No automatic execution or promotion.

## DOT-10 — src/review_outcome.rs
Requirements: SR-069, SR-235, SR-241.
Pure display classification of explicit recorded outcomes (Pending, Denied, Completed, Failed, Unknown, Cancelled), with label and requires_reconciliation true for Unknown. Never output retry authorization. Test every state.

## DOT-11 — src/responsibility_summary.rs
Requirements: SR-019, SR-022, SR-206.
Group up to 200 supplied task records by explicit agent ID; return counts of assigned/open/done/blocked in stable ID order, reject negative agent ID or duplicate task IDs. No agent selection, dispatch or permissions.

## Delivery
Report all ten task statuses, focused test evidence and blockers once the batch is done. Do not wait for individual next-task prompts; skip a blocked task and continue.
