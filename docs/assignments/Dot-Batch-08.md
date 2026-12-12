# Dot Batch 08 — Computer, Job Buddy and intelligence
Base c5f15f6; worktree /run/media/gypsy/frr/tara-build/dot-batch-08
Branch feat/dot-batch-08; evidence /run/media/gypsy/frr/tara-build/evidence/dot-batch-08
Read AGENTS.md, Master Spec, Requirements, JOB_BUDDY_PARITY, Persistent Intelligence Contract and existing related modules. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Only new assigned files. No UI/runtime/storage/lib.rs/Cargo edits, credentials, browser access, actual transfer, external action or infrastructure changes. No duplicate existing helper contracts. If overlap exists, document and skip. Standalone rustc --edition=2024 --test; outputs and logs on SSD. Stage or local commit, one consolidated report. No full build, push or merge.

DOT-62 — src/browser_profile_identity.rs
Stable agent/profile/origin identity, positive revision, explicit persistent vs ephemeral mode and exclusive lease; reject cross-owner reuse. No cookie handling or filesystem.

DOT-63 — src/navigation_review.rs
Exact proposed HTTPS origin and URL, profile/session revision, allowed origin list, explicit user approval; reject unsafe URL forms, unknown state. No DNS/egress claim.

DOT-64 — src/browser_observation_revision.rs
Bind opaque page identity, navigation sequence, observation digest and session owner; invalidate old action references after page changes. No DOM access.

DOT-65 — src/browser_action_receipt.rs
One action ID, exact observation and owner, verified success/failure/unknown; no inference or replay.

DOT-66 — src/ats_answer_provenance.rs
Bind exact field ID, candidate fact or explicit user answer revision, confirmation and value digest; disallow guessing sensitive answers.

DOT-67 — src/ats_form_change_review.rs
Compare bounded old/new field descriptors and detect required/options/identity changes, invalidate stale review.

DOT-68 — src/resume_attachment_receipt.rs
Bind approved original byte digest, length, filename, field ID, origin and session; distinguish selected/observed attached/unknown. No upload.

DOT-69 — src/submission_reconciliation.rs
Exact application/action identity, verified confirmation reference or unknown; duplicate prevention classification, never retry unknown.

DOT-70 — src/project_dependency_edge.rs
Explicit project IDs and owner scope; bounded graph, reject missing/self/cycle, deterministic ready order. No scheduling.

DOT-71 — src/learning_evidence_review.rs
Exact approved completed run and candidate memory/skill revision; explicit reviewer decision, source lineage and rejection reason; never auto-promote.
