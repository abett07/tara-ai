# Muse Batch 12 — MCP, routines and personal intelligence
Worktree: /run/media/gypsy/frr/tara-build/muse-batch-12
Branch: feat/muse-batch-12
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch-12
Read AGENTS.md, docs/Home.md, Master Spec, Requirements, Development Process, Napkin, P0 External Readiness and Batch 12 Integration Plan. Inspect existing authoritative modules before writing. Ten independently bounded standard-library-only Rust files, target 40–150 lines and 2–4 focused tests each. Reuse actual sibling source through a standalone harness when possible; skip and report overlap or blocker rather than duplicate logic. Only own the named new files. No app/UI/storage/lib.rs/Cargo edits, dependencies, network, model calls, live account access, credentials, system changes or production dispatch. Sequential work; rustfmt and rustc --edition=2024 --test on SSD, then one local commit with assigned files and consolidated handoff including tests, API, integration boundaries and blockers. No full app build, push, merge or independent certification of your authored work. Runtime implementation and integration remain lead-owned.

MUSE-102 — src/mcp_transport_receipt_card.rs
Present supplied exact reviewed tool identity, observed attempt count, session and completion/unknown status. Distinguish transport success from verified tool result; no secrets or raw untrusted body rendering.

MUSE-103 — src/mcp_negotiation_status_card.rs
Display observed protocol and capability negotiation with explicit unsupported/missing states; never claim permission or server trust from capability advertisement.

MUSE-104 — src/routine_deployment_preview.rs
Render exact routine revision, cadence, owner, proposed operation and review/expiry/paused state. Dry-run is not deployment; no controls that imply execution.

MUSE-105 — src/routine_occurrence_attempt_history.rs
Render bounded ordered occurrence observations, pending/approved/consumed/unknown outcomes and no-replay state. Reuse routine_run_history; never invent executions.

MUSE-106 — src/notification_delivery_history.rs
Present supplied source-linked occurrence, queued/delivered/acknowledged/unknown state and duplicate suppression evidence. No new notification or delivery claim.

MUSE-107 — src/project_context_share_card.rs
Show exact reviewed project facts, source and recipient, revision, scope and revoked/expired status; no hidden sharing or access grant.

MUSE-108 — src/learning_candidate_provenance_card.rs
Present source-linked proposed memory/skill candidate, current evidence and review or suppression state. Keep unreviewed suggestions distinct from active memory.

MUSE-109 — src/benchmark_run_equivalence_card.rs
Display actual recorded baseline/assisted provider/model/context/config evidence side by side; explicitly mark mismatches and missing observations. No fabricated scientific independence.

MUSE-110 — src/benchmark_usage_comparison_card.rs
Show supplied observed durations/usage and bounded budget, with unknown measurements and meaningful deltas only when comparable. No estimated cost unless supplied.

MUSE-111 — src/calendar_read_preview_card.rs
Show exact reviewed read-only calendar window, selected owner/scope and expiration; present only supplied event metadata, no event creation or live access.
