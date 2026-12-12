# Dot Batch 09 — open-source integration contracts
Base 3e6bf45; worktree /run/media/gypsy/frr/tara-build/dot-batch-09
Branch feat/dot-batch-09; evidence /run/media/gypsy/frr/tara-build/evidence/dot-batch-09
Read AGENTS.md, Master Spec, Requirements, Owner-Readiness-Update and related existing modules. Reuse existing contracts first; skip and document overlap. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Only new assigned files. No shared UI/runtime/storage/lib.rs/Cargo edits, dependency installation, credentials, network, real browser/mail actions or infrastructure changes. rustfmt and standalone rustc --edition=2024 --test on SSD. Stage or commit locally, one consolidated report. No full build, push or merge.

DOT-72 — src/mcp_schema_revision.rs
Validate exact tool name/schema digest and server identity for discovery-to-review binding.

DOT-73 — src/mcp_response_envelope.rs
Bounded typed tool response metadata, distinguish application errors, transport unknown and verified result.

DOT-74 — src/oauth_callback_review.rs
Pure state/expiry/loopback callback binding checks; no actual tokens, secrets, listener or network.

DOT-75 — src/oauth_scope_transition.rs
Exact old/requested/granted scope sets; flag missing or excess grants and require fresh review.

DOT-76 — src/gmail_read_projection.rs
Validate supplied message IDs, bounded sender/subject/snippet metadata and exact source receipt; no mail access.

DOT-77 — src/routine_occurrence_identity.rs
Bind recurrence revision, named zone, original local date and UTC instant; reject duplicates.

DOT-78 — src/worker_supervisor_status.rs
Pure supervisor state and lease evidence classification; distinguish stopped, unknown and running.

DOT-79 — src/fixture_action_manifest.rs
Exact synthetic fixture origin, action sequence, field IDs and approval revision; no execution.

DOT-80 — src/attachment_observation_check.rs
Compare expected and observed synthetic attachment byte length and digest; no filesystem.

DOT-81 — src/external_dependency_review.rs
Record pinned dependency version/license/source and required capabilities; reject absent evidence and mandatory paid dependency flag.
