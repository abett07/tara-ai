# Muse Batch 11 — external acceptance and operational safeguards
Worktree: /run/media/gypsy/frr/tara-build/muse-batch-11
Branch: feat/muse-batch-11
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch-11
Read AGENTS.md, Master Spec, Requirements, Development Process, Napkin, Codex Recovery and Native Acceptance and P0 Operational Acceptance. Check existing authoritative contracts first; skip/report genuine overlap. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Only named new files. No shared app/UI/storage/lib.rs/Cargo changes, dependencies, credentials, network, live browser/mail, real applicants, system modifications or background processes. Work sequentially. rustfmt and standalone rustc --edition=2024 --test with existing sibling harnesses if needed; put tests/evidence on SSD. Commit only assigned files. One consolidated report: tasks, test results, API and blockers. No full app build, push, merge or self-certification.

MUSE-92 — src/reviewed_navigation_card.rs
Display exact reviewed canonical destination, owner, scope, expiry and proposed/approved/blocked/unknown state; no network.

MUSE-93 — src/redirect_observation_timeline.rs
Display bounded exact redirect hop evidence, destination and blocked/unknown reason without implying permission.

MUSE-94 — src/subresource_boundary_summary.rs
Display observed allow/deny/unknown resource classes, counts and assessment scope; do not imply full external isolation.

MUSE-95 — src/fixture_profile_history.rs
Present persistent synthetic generation and observed create/restore/revoke history distinct from real authenticated profile status.

MUSE-96 — src/quarantine_export_card.rs
Present exact filename, length/hash, quarantine retention and explicit new-file export result, no paths opened.

MUSE-97 — src/gmail_grant_move_card.rs
Show proposed local grant move, selected owner, standalone removal and ambiguous outcome distinctly; no credentials.

MUSE-98 — src/gmail_header_receipt_card.rs
Render exact count, digest and more-not-fetched receipt separate from temporary header preview; no messages invented.

MUSE-99 — src/active_worker_status_card.rs
Display configured/installed/enabled/active status and heartbeat age/identity evidence; stale is unknown.

MUSE-100 — src/emergency_stop_summary_card.rs
Show stopped/pending/unknown outcomes by capability; never equate local pause with provider cancellation.

MUSE-101 — src/external_application_review_card.rs
Display exact reviewed employer/job and field-source/attachment/submission approval evidence; never invent real receipt.
