# Muse Batch 10 — P0/P1 native presentation models

Worktree: /run/media/gypsy/frr/tara-build/muse-batch-10
Branch: feat/muse-batch-10
Evidence: /run/media/gypsy/frr/tara-build/evidence/muse-batch-10

Read AGENTS.md, docs/Home.md, Master Spec, Requirements, Napkin, Development Process, P0 P1 Integration and SDK Acceptance, Codex Recovery and Native Acceptance. Check existing modules first. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Work in order. Reuse existing authoritative contracts, skip/report overlaps or blockers. Only own the ten named new files. No shared UI/runtime/storage/lib.rs/Cargo edits, dependencies, network, credentials, real mail/browser actions, personal resumes or infrastructure changes. Inert native presentation models, no HTML, permissions or execution. rustfmt and standalone rustc --edition=2024 --test on SSD; use existing sibling sources in harnesses. Stage/commit locally, one consolidated handoff with tests, integration API and limits. No full app build, push, merge or self-certification.

MUSE-82 — src/persistent_profile_selector.rs
Display supplied profile name, scoped origin, storage generation, last observed status and revoked/unknown state; no profile reads, launch or login.

MUSE-83 — src/browser_boundary_status_card.rs
Present supplied per-boundary observation rows with explicitly missing/unverified fields and local fixture vs external scope; never infer acceptance.

MUSE-84 — src/download_review_card.rs
Display exact approved basename, size/digest, destination class and quarantine/unknown state without opening paths.

MUSE-85 — src/ats_candidate_source_rows.rs
Render proposed first/last token or exact email copy with candidate version and explicit user selection, editable until review. No inference of sensitive fields.

MUSE-86 — src/ats_dual_approval_timeline.rs
Render separate transfer, review-page observation, final submission and authoritative receipt status. Unknown remains unknown; no repeat submission affordance.

MUSE-87 — src/gmail_inbox_batch_preview.rs
Render at most five supplied message-preview metadata rows, missing/unknown values, more-not-fetched and temporary-only status. Reuse gmail_message_preview; no message bodies or mailbox access.

MUSE-88 — src/gmail_grant_adoption_card.rs
Present exact existing standalone grant availability, chosen owner and explicit transfer review, no token fields, no fake connection status.

MUSE-89 — src/workspace_migration_review_card.rs
Show selected workspace version, backup and integrity evidence, rehearsal vs applied state, worker activation gate; do not include private contents.

MUSE-90 — src/recurring_briefing_snapshot_card.rs
Show current next due, latest generated time, delivery count, latest-only retention and cancellation/paused state; no fabricated history.

MUSE-91 — src/controlled_skill_comparison_card.rs
Display exact case pairs, missing/failed/unknown observations, rubric/scorer evidence, threshold eligibility and explicit activation review; no generated scores or automatic promotion.
