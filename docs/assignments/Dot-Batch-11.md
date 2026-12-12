# Dot Batch 11 — external acceptance and operational safeguards
Worktree: /run/media/gypsy/frr/tara-build/dot-batch-11
Branch: feat/dot-batch-11
Evidence: /run/media/gypsy/frr/tara-build/evidence/dot-batch-11
Read AGENTS.md, Master Spec, Requirements, Development Process, Napkin, Codex Recovery and Native Acceptance and P0 Operational Acceptance. Check existing authoritative contracts first; skip/report genuine overlap. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Only named new files. No shared app/UI/storage/lib.rs/Cargo changes, dependencies, credentials, network, live browser/mail, real applicants, system modifications or background processes. Work sequentially. rustfmt and standalone rustc --edition=2024 --test with existing sibling harnesses if needed; put tests/evidence on SSD. Commit only assigned files. One consolidated report: tasks, test results, API and blockers. No full app build, push, merge or self-certification.

DOT-92 — src/browser_origin_allowlist_review.rs
Validate a reviewed exact HTTPS origin, canonical host/port, expiry and owner; distinguish public read-only navigation from form/action grants. No DNS/network.

DOT-93 — src/browser_redirect_hop_evidence.rs
Bind each supplied redirect observation to a navigation revision and separately allowed destination. Reject private/unknown, missing evidence, loops and excessive hops. No DNS or HTTP.

DOT-94 — src/browser_subresource_evidence.rs
Bound supplied subresource origin/type/method observations and policy decisions; explicit blocked/unknown status. No browser execution.

DOT-95 — src/profile_pause_generation_fence.rs
Compare claim, profile generation, pause revision and revocation evidence; reject late completion after pause/resume even if unpaused. Reuse existing generation policy.

DOT-96 — src/quarantine_export_review.rs
Exact owner, artifact ID, bytes/hash and chosen destination basename with create-new policy; separate quarantine and export evidence. No filesystem.

DOT-97 — src/gmail_grant_move_outcome.rs
Classify supplied local source/destination/DB evidence after one-time move; missing or conflicting evidence is unknown, no replay. No credential reads or paths.

DOT-98 — src/gmail_metadata_review_expiry.rs
Check exact grant revision, bounded read review, expiry and workspace pause revision before claim; no network.

DOT-99 — src/worker_activation_evidence.rs
Bind selected workspace revision, verified backup/migration and service main PID/heartbeat; distinguish enabled/active/unknown. No process or DB I/O.

DOT-100 — src/emergency_stop_scope.rs
Classify per-capability stop evidence (local pending, remote dispatched unknown, verified closure); never claim universal cancellation.

DOT-101 — src/external_application_consent.rs
Bind an explicitly selected employer/job/origin, applicant version, resume hash and separate final approval to a receipt; no real application, no inferred sensitive answers.
