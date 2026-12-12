# Dot Batch 10 — P0/P1 acceptance boundaries

Worktree: /run/media/gypsy/frr/tara-build/dot-batch-10
Branch: feat/dot-batch-10
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch-10

Read AGENTS.md, docs/Home.md, Master Spec, Requirements, Napkin, Development Process, P0 P1 Integration and SDK Acceptance, Codex Recovery and Native Acceptance. Check existing modules before writing. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Work in order. Do not duplicate existing authoritative logic; skip and report overlap/blocker. Only own the ten named new files. No shared app/UI/storage/lib.rs/Cargo edits, dependencies, credentials, live mail/browser/file transfer, real employers, system changes, or network. Pure supplied evidence/metadata, no fabricated authority. Run rustfmt and isolated rustc --edition=2024 --test on SSD, using existing sibling modules via harnesses if needed. Stage/commit locally, one consolidated handoff: tasks, tests, integration API, limitations. No full app build, push or merge. Lead handles integration. Never report your own implementation as independent release certification.

DOT-82 — src/profile_storage_generation.rs
Bind reviewed persistent profile identity, owner, origin, exact opaque storage generation and revocation epoch. Reject stale or foreign generation; no cookies, paths or profile I/O.

DOT-83 — src/browser_boundary_evidence.rs
Classify supplied isolation evidence for DNS/IP pinning, redirects, subresources, service workers and WebSockets. All required observed checks must be present before reporting boundary acceptance. No network or allow decisions.

DOT-84 — src/download_quarantine_receipt.rs
Compare approved destination policy, original/downloaded digest, size and quarantined artifact receipt. Distinguish saved, quarantined, unknown; no filesystem.

DOT-85 — src/browser_cleanup_evidence.rs
Tie close/expiry evidence to exact session generation and outstanding operations. Unknown external effects stay unknown; never imply cleanup or safe reconnect from missing evidence.

DOT-86 — src/gmail_metadata_request_contract.rs
Validate the fixed five-header inbox plan, exact metadata-only projection and bounded message IDs. Reject q, bodies, attachments, writes, excess pagination. Reuse existing scope/read projection helpers; no HTTP.

DOT-87 — src/gmail_grant_adoption_review.rs
Pure explicit standalone-to-owned grant transfer review with exact opaque binding, target owner, source revision and single consumed transfer observation. No tokens or credential paths; do not actually copy.

DOT-88 — src/workspace_upgrade_evidence.rs
Compare selected workspace identity, version, backup digest and supplied pre/post row counts/integrity observations; distinguish rehearsal from applied migration. No SQLite/filesystem.

DOT-89 — src/mcp_wire_projection_diff.rs
Compare reviewed raw definition digest and typed SDK projection digest with explicit lost-field evidence. Reject stale or ambiguous server revision; do not infer equivalence from typed projection.

DOT-90 — src/benchmark_independence_evidence.rs
Validate recorded evaluator/executor identity distinction, fixed rubric/run/output IDs and explicit scoring provenance. No scores invented and no scientific-independence claim.

DOT-91 — src/local_ats_intent_review.rs
Bind exact immutable synthetic intent to candidate/resume versions and separate upload/submit approval revisions; check known receipt vs unknown. Reuse application_review_snapshot and receipt helpers, no dispatch.
