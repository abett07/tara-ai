# DOT Batch 07 — bounded runtime contracts
Base ac6f6a2; worktree /run/media/gypsy/frr/tara-build/dot-batch-07
Branch feat/dot-batch-07; evidence /run/media/gypsy/frr/tara-build/evidence/dot-batch-07
Read AGENTS.md, Master Spec, Requirements, Structured Artifacts and Calendar Workflows.
Ten independent std-only Rust files, 40–150 lines each, 2–4 focused tests.
Do not edit existing files, shared runtime/UI, Cargo, storage, lib.rs, services,
credentials, another worktree or external infrastructure. No actual network calls.

DOT-52 src/zoned_occurrence_policy.rs — given local occurrence and supplied
zero/one/two UTC candidate instants, classify gap/unique/fold; explicit skip
gap or select earlier/later fold; reject unordered/duplicate candidates.
No timezone database or DST invention.
DOT-53 src/recurrence_window.rs — bounded supplied sorted unique occurrence
timestamps, now, max count; identify latest due, next future and missed count;
coalesce without executing; reject stale malformed input.
DOT-54 src/worker_reconciliation_review.rs — exact run/lease/agent identifiers,
unknown outcome, owner-confirmed stop and evidence reference; reject stale
or unconfirmed review; never reinterpret unknown as successful or retry.
DOT-55 src/connector_consent_receipt.rs — validate one-use consent snapshot
provider/config revision/owner/action/expiry; no token or secret fields.
DOT-56 src/connector_response_provenance.rs — bounded exact provider,
operation, account identifier, request ID and receipt timestamp; unknown
or missing receipt distinct from verified success; no inferred scopes.
DOT-57 src/native_input_review.rs — bounded session ID, sequence and explicit
human control state; validate exact pointer/key input metadata only; no actual
input dispatch; deny stale or read-only session.
DOT-58 src/skill_case_pair_review.rs — exact case ID, baseline/skill run IDs,
same case digest, skill revision, scoring evidence identifiers; reject same
run, mismatched case or unreviewed result; no score fabrication.
DOT-59 src/briefing_delivery_policy.rs — supplied schedule/owner/occurrence
and channel local inbox only; explicit delivered/unknown/cancelled state;
deduplicate already delivered occurrence, no automatic retry of unknown.
DOT-60 src/dashboard_refresh_policy.rs — pinned agent/widget/source ID,
config revision, interval bounds 60–86400s, approved local-only eligibility;
due/paused/stale/disabled classification without clock or I/O.
DOT-61 src/local_file_transfer_review.rs — exact source and destination
identifiers, byte length bounded 8MiB, SHA256 digest syntax, explicit
direction, session and owner; no path access or actual transfer.

Run rustfmt, rustc --edition=2024 --test per file with outputs in evidence
directory on SSD. Report exact file APIs, tests, limitations and blockers
in one consolidated report. Commit locally or stage all ten files.
No full cargo build, no push/merge. Skip blocked task and continue.
