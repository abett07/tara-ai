# DOT — Batch 06
Worktree: /run/media/gypsy/frr/tara-build/dot-batch-06
Branch: feat/dot-batch-06
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch-06

Base 37237bd. Read AGENTS.md, Master Spec, Requirements, Development Process, Napkin, Domain Workflows and Native Grid and named related modules. Ten small independent std-only Rust tasks; own only the new named files. Aim for 40–150 lines and 2–4 focused tests per module. Return typed inert data or validation, no actual external execution. No existing module/UI/storage/schema/dependency/provider/service/credential/other-worktree changes. Bound strings, counts and arithmetic; preserve missing data; no fabricated results. Run rustfmt and standalone rustc --edition=2024 --test (use a temporary harness in evidence for sibling module imports if needed). Binaries/logs on assigned secondary SSD only. No full Cargo build, broad QA, push/merge. Report blocked task and continue. Stage or commit locally using existing identity. One final report with task IDs, files, API, tests and integration notes. No duplicate generic helpers; read existing related code first.

## DOT-42 — src/connector_grant_record.rs
Requirements: SR-074, SR-075, SR-239.
Validate explicit connector grant snapshot, stable owner and scope IDs, revision, active/revoked state; reviewed revoke transition with exact expected snapshot. No token or service access. Use connector_scope_review and capability metadata concepts.

## DOT-43 — src/connector_connection_status.rs
Requirements: SR-073, SR-074, SR-239.
Pure status projection from explicit connection evidence: unconfigured, configured-unverified, verified, expired, revoked, unknown. Exact connector identity and timestamps; never infer connected from configuration or token presence.

## DOT-44 — src/notification_inbox_record.rs
Requirements: SR-079, SR-086, SR-087.
Bounded local inbox record with source kind/ID, title/body, recorded timestamp and revision; exact expected read/unread/dismiss transition. No OS or remote delivery. Align reminder_delivery_state.

## DOT-45 — src/local_time_offset.rs
Requirements: SR-061–064.
Convert explicit local calendar date/time plus supplied UTC offset minutes into epoch seconds and back; Gregorian leap years, bounded 1970–2100, reject invalid dates/offsets. Fixed offsets only; no DST/IANA guessing or actual schedule dispatch.

## DOT-46 — src/schedule_calendar_review.rs
Requirements: SR-061, SR-062, SR-069.
Validate explicit owner-authored list of 1–50 future epoch occurrences with zone display label and supplied offset; sorted unique, no past times; report first/last/count. No timezone recurrence engine or schedule writes.

## DOT-47 — src/cancel_request_receipt.rs
Requirements: SR-241, SR-087.
Classify cancellation request records by exact run/claim identity and observed outcome: requested, acknowledged-before-dispatch, stopped-local, unknown-external, completed-before-stop. No automatic replay, process stop or success inference.

## DOT-48 — src/ats_field_descriptor.rs
Requirements: SR-047, SR-214.
Validate bounded inert form-field descriptors: stable field ID, label, required flag, text/select/checkbox/file kind and explicit options. Reject duplicate IDs/options and invalid required shape. No DOM access, guessing or filling.

## DOT-49 — src/application_review_snapshot.rs
Requirements: SR-214.
Validate inert review manifest binding draft ID/revision, candidate version, resume version, source observation, exact destination and reviewed field IDs. Reject missing/duplicate bindings and unconfirmed required fields. No submit or credential access.

## DOT-50 — src/application_receipt_record.rs
Requirements: SR-214, SR-087.
Validate explicit observed submission outcome: not dispatched, unknown, verified success/failure with stable action ID and bounded source receipt reference. No inference from HTTP or page text alone, no retry.

## DOT-51 — src/connector_action_review.rs
Requirements: SR-072, SR-074, SR-239.
Validate inert action-review descriptor linking exact connector capability/scope, read/write class, explicit data disclosure and target; match supplied allowed scope list. Never authorize or execute. No secret values.
