# DOT — Batch 04: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/dot-batch-04
Branch: feat/dot-batch-04
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch-04

Base 3527119. Build-first small-task batch. Read AGENTS.md, Master Spec, Live Fixture Viewer and Native Tables, Historical Partial Closure and relevant Requirements. Implement ten independent std-only Rust modules sequentially, ideally 40–150 lines each including 2–4 focused tests. Own ONLY the new files named below. No lib.rs, existing modules, UI, storage, schemas, dependencies, provider, network, service, browser infrastructure, credentials, or other worktree changes. Pure helpers are not authorization or execution. Bound inputs before allocations/arithmetic; deterministic output; explicit errors; no fake records or inferred success. Run rustfmt and standalone rustc --edition=2024 --test for each module. Put binaries/logs only in assigned secondary-drive evidence directory. No full Cargo build or broad QA. If a task is blocked, report it and continue. Leave staged or commit locally using configured identity only; no push/merge. Return one consolidated report with task IDs, files, public APIs, focused test counts and limitations. Lead integrates; module completion does not close the source requirement.

## DOT-22 — src/browser_input_event.rs
Requirements: SR-045, SR-049, SR-052.
Validate inert mouse click/scroll/key descriptors against explicit viewport bounds. Allow only left click, bounded signed scroll delta, and allowlisted navigation keys (Tab, Enter, Escape, arrows, Backspace); no arbitrary keyboard strings, passwords, dispatch or authorization. Reject nonfinite/outside coordinates.

## DOT-23 — src/browser_destination.rs
Requirements: SR-044, SR-054, SR-234.
Validate a structured destination containing separate ASCII DNS hostname, HTTPS port 443, and absolute path. Reject IP literals, localhost, credentials, query/fragment, controls, dot traversal and encoded delimiters; bounded strings. Return canonical display origin/path only. Not a URL parser, DNS safety check or egress grant; no network.

## DOT-24 — src/browser_transfer_meta.rs
Requirements: SR-047, SR-053.
Validate inert file-transfer descriptor with positive source ID, upload/download enum, basename <=120 bytes, byte size 1..=8 MiB, allowlisted extension and lowercase 64-hex SHA-256. Reject separators/traversal/control characters. No file reads, paths, uploads or downloads.

## DOT-25 — src/browser_receipt_state.rs
Requirements: SR-044, SR-047, SR-087.
Classify explicit observed action outcomes: NotDispatched, DispatchedUnknown, VerifiedSuccess, VerifiedFailure. Verified outcomes require a supplied nonempty bounded receipt ID and expected action ID match. No inference from HTTP status or timeout; unknown never eligible for automatic replay.

## DOT-26 — src/worker_lease_summary.rs
Requirements: SR-001, SR-003, SR-241.
Summarize up to 100 supplied distinct positive worker claim IDs with deadline and explicit state. Categorize pending, active, expired, completed, unknown. Expired live claims become unknown candidates, never ready/retry. No clocks except explicit now, process or storage operations.

## DOT-27 — src/milestone_progress.rs
Requirements: SR-008, SR-017, SR-082.
Summarize up to 50 milestones with unique positive IDs, explicit completion flag and optional due timestamp. Return complete/total, rounded percent, and overdue incomplete IDs sorted by deadline then ID. No inferred completion or reminder dispatch.

## DOT-28 — src/team_plan_review.rs
Requirements: SR-018, SR-022, SR-028.
Validate an inert proposed task list of 1–12 tasks with unique positive IDs, nonnegative eligible agent ID, positive eligible chat ID, bounded task text and dependencies. Check recipient pair is in supplied allowlist, no duplicates/self/missing edges or cycles. Return validation only; no delegation or approval.

## DOT-29 — src/commitment_attention.rs
Requirements: SR-016, SR-080, SR-081.
Rank up to 100 supplied commitments using explicit unresolved state, due timestamp, now and next-seven-day window. Overdue first then imminent sorted by deadline and ID; omit resolved/undated; reject duplicate IDs and invalid window arithmetic. No personal-data retrieval or notification.

## DOT-30 — src/skill_promotion_check.rs
Requirements: SR-007, SR-070, SR-071.
Evaluate a supplied paired evaluation summary against explicit owner-defined minimum complete pairs, minimum mean improvement, and maximum loss count. Validate finite consistent scores/counts and return evidence eligibility/reasons only; no automatic promotion or claims of statistical significance.

## DOT-31 — src/connector_capability_meta.rs
Requirements: SR-072, SR-074, SR-075, SR-239.
Validate inert connector capability metadata: stable ID, display name, read/write classification, <=16 unique scope names, bounded description. Reject controls/duplicate scopes/empty or overlong fields. No credentials, network, authorization, installation or grants.

## Delivery
One consolidated report after the batch. Do not wait between tasks. No independent release verdict.
