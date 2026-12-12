# DOT — Batch 03: ten small implementation tasks

Worktree: /run/media/gypsy/frr/tara-build/dot-batch-03
Branch: feat/dot-batch-03
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch-03

Base 09cc06c. Build-first, small-task batch. Read AGENTS.md, Master Spec, Team Coordination, Historical Partial Closure and relevant Requirements. Implement ten independent std-only Rust modules sequentially, ideally 40–150 lines each including 2–4 focused tests. Own ONLY the new named files. No lib.rs, UI, storage, schema, provider, dependency, network, service, browser session, credentials or other worktree edits. Helpers are inert data/validation and do not authorize execution. Check bounds before allocation/arithmetic; deterministic outputs and explicit invalid input handling. Run rustfmt and standalone rustc --edition=2024 --test for each module with binaries/logs in the evidence directory. No full Cargo build or broad QA. If a task is blocked, record reason and continue. Do not wait for a further prompt. Leave staged or local commits using existing configured identity only. No push/merge. Report task IDs, public APIs, focused test counts, files and assumptions once at end. Lead will integrate selectively; module completion is not full feature acceptance.

## DOT-12 — src/desktop_frame_meta.rs
Requirements: SR-044, SR-047.
Validate inert frame metadata width 1–1920, height 1–1080, RGBA byte length exactly width*height*4 via checked arithmetic, positive frame sequence; reject stale sequence relative to supplied previous value. No decoding or capture.

## DOT-13 — src/desktop_coordinates.rs
Requirements: SR-044, SR-047.
Map finite pointer position in an explicitly supplied fit/letterboxed viewport to bounded image pixel coordinates. Reject outside image, nonpositive dimensions and NaN. No input forwarding or clicks.

## DOT-14 — src/desktop_session_status.rs
Requirements: SR-044, SR-052, SR-241.
Validate pure transitions for Disconnected, Connecting, ReadOnly, TakeoverRequested, HumanControl, Closed, Unknown. Require explicit owner-granted flag for takeover; unknown/closed cannot silently resume; no network or actual authorization.

## DOT-15 — src/specialist_match.rs
Requirements: SR-022, SR-206.
Return deterministic exact-token matches for task and up to 50 supplied specialist descriptors. Limit task/profile text and token count, report matched terms and score, tie-break by ID; reject duplicate IDs. Zero overlap is not a recommendation. No automatic routing.

## DOT-16 — src/handoff_excerpt.rs
Requirements: SR-019, SR-027.
Validate a user-selected byte range in a <=2 MiB result: valid UTF-8 boundaries, nonempty trimmed excerpt <=2000 bytes; return exact substring without rewriting. No sharing action, no result retrieval.

## DOT-17 — src/skill_revision_compare.rs
Requirements: SR-007, SR-070, SR-071.
Given explicit old/new bounded instruction line arrays, report unchanged/added/removed lines by exact equality and deterministic order; reject duplicates and invalid controls. No promotion or automatic learning.

## DOT-18 — src/workflow_title.rs
Requirements: SR-070, SR-072.
Validate and normalize explicit procedure names to trimmed nonempty <=80 UTF-8 bytes, reject controls and ambiguous dot/path forms. Provide case-insensitive collision check for at most 100 supplied titles. No DB writes.

## DOT-19 — src/artifact_export_name.rs
Requirements: SR-091, SR-134, SR-143.
Build safe suggested filename from user title and explicit allowlisted extension csv/txt/json/md. Bound UTF-8, replace unsafe path separators/control characters, reject traversal and empty stem; no file access or overwrite.

## DOT-20 — src/run_state_summary.rs
Requirements: SR-087, SR-188, SR-249.
Group up to 200 explicit run states into awaiting, approved, running, completed, failed, denied, cancelled, unknown; return counts and total; never count unknown as completed. Reject duplicate positive IDs.

## DOT-21 — src/session_lease_preview.rs
Requirements: SR-052, SR-235, SR-241.
Pure classification using explicit now/lease deadline and known closed flag: Active, ExpiringWithin30s, Expired, Closed, Unknown for missing deadline. No renewal, retry or session launch.

## Delivery
One consolidated report after the batch; continue past blocked tasks. No independent release verdict.
