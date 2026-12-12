# Dot Batch 12 — MCP, routines and personal intelligence
Worktree: /run/media/gypsy/frr/tara-build/dot-batch-12
Branch: feat/dot-batch-12
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch-12
Read AGENTS.md, docs/Home.md, Master Spec, Requirements, Development Process, Napkin, P0 External Readiness and Batch 12 Integration Plan. Inspect existing authoritative modules before writing. Ten independently bounded standard-library-only Rust files, target 40–150 lines and 2–4 focused tests each. Reuse actual sibling source through a standalone harness when possible; skip and report overlap or blocker rather than duplicate logic. Only own the named new files. No app/UI/storage/lib.rs/Cargo edits, dependencies, network, model calls, live account access, credentials, system changes or production dispatch. Sequential work; rustfmt and rustc --edition=2024 --test on SSD, then one local commit with assigned files and consolidated handoff including tests, API, integration boundaries and blockers. No full app build, push, merge or independent certification of your authored work. Runtime implementation and integration remain lead-owned.

DOT-102 — src/mcp_transport_attempt_evidence.rs
Validate supplied request identity, exact raw reviewed tool digest, session generation and observed transport attempt counts. Reject implicit reinitialization, retries, redirects and mismatched response IDs. Reuse mcp_wire_projection_diff and mcp_response_envelope where applicable; no HTTP or SDK dependency.

DOT-103 — src/mcp_capability_negotiation_review.rs
Compare requested protocol/capabilities with actual bounded initialization observation. Separate supported tools from unsupported sampling, elicitation and other ungranted capabilities. Reject incompatible versions; never grant tool calls from negotiation alone.

DOT-104 — src/routine_deployment_review.rs
Bind a user-reviewed routine definition revision, exact permitted operation, cadence, owner, expiry and pause revision to a supplied deployment decision. Separate dry-run success from deployment permission; reuse routine_occurrence_identity. No scheduling or execution.

DOT-105 — src/routine_dispatch_attempt_fence.rs
Check one exact occurrence and reviewed deployment revision against consumed/unknown attempt evidence. Reject duplicate dispatch, revoked authority or pause/resume mismatch. No worker or DB.

DOT-106 — src/notification_occurrence_dedup.rs
Validate deterministic notification identity from owner, source revision and occurrence. Distinguish new, already delivered, unknown and stale observations. Reuse notification_inbox_record and reminder_delivery_state; no OS notification or storage.

DOT-107 — src/project_context_share_review.rs
Bind exact source and recipient agent, project/version, selected facts and explicit sharing review. Reject self/foreign/stale or revoked grant; no implicit cross-agent memory reads. Reuse context_access or existing share contract when standalone compatible.

DOT-108 — src/learning_candidate_source_fence.rs
Compose existing learning_evidence_review with exact source revision, current memory suppression/revocation evidence and explicit promotion review. Reject removed/stale sources or unreviewed candidates. No model call or memory write.

DOT-109 — src/benchmark_execution_equivalence.rs
Compare supplied baseline/assisted run observations of provider, model, case, context and execution configuration. Permit only the reviewed skill difference; missing evidence means unverified, never equivalent. Reuse benchmark_independence_evidence.

DOT-110 — src/benchmark_resource_budget.rs
Validate actual supplied paired evaluation usage and duration against a reviewed bounded budget; missing measurements unknown, do not invent token cost or savings. No provider call.

DOT-111 — src/calendar_read_window_review.rs
Validate exact owner/grant, reviewed bounded date range and read-only event projection with expiry and pause revision. No calendar account, event mutation or live data. Skip if authoritative equivalent already exists.
