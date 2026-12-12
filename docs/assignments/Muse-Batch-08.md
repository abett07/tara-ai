# Muse Batch 08 — Computer, Job Buddy and intelligence
Base c5f15f6; worktree /run/media/gypsy/frr/tara-build/muse-batch-08
Branch feat/muse-batch-08; evidence /run/media/gypsy/frr/tara-build/evidence/muse-batch-08
Read AGENTS.md, Master Spec, Requirements, JOB_BUDDY_PARITY, Persistent Intelligence Contract and existing related modules. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Only new assigned files. No UI/runtime/storage/lib.rs/Cargo edits, credentials, browser access, actual transfer, external action or infrastructure changes. No duplicate existing helper contracts. If overlap exists, document and skip. Standalone rustc --edition=2024 --test; outputs and logs on SSD. Stage or local commit, one consolidated report. No full build, push or merge.

MUSE-62 — src/browser_session_card.rs
Pure bounded display model for active/paused/unknown/closed session, actor and origin, no secrets or browser execution.

MUSE-63 — src/browser_transfer_card.rs
Pure preview for reviewed transfer basename, bytes, SHA digest, direction and status, no file read.

MUSE-64 — src/ats_form_preview.rs
Render bounded structured field descriptors as inert text rows, distinguish missing, optional, required, sensitive.

MUSE-65 — src/ats_answer_diff.rs
Compare reviewed field-value snapshots, deterministic changed rows, no values invented or inferred.

MUSE-66 — src/application_timeline.rs
Ordered explicit lifecycle events with stable source sequence and receipt status, preserve unknown outcomes.

MUSE-67 — src/job_match_evidence_rows.rs
Display supplied exact skill matches with title/description source and missing evidence, no invented fit score.

MUSE-68 — src/project_portfolio_summary.rs
Aggregate supplied owned project state, milestone counts and overdue counts; preserve missing data and reject invalid totals.

MUSE-69 — src/project_dependency_preview.rs
Display supplied dependencies and status; identify blocked/ready only from explicit completion, no dispatch.

MUSE-70 — src/learning_review_card.rs
Inert source-linked memory/skill candidate review, before/after text and explicit reviewer outcome, bounded fields.

MUSE-71 — src/proactive_briefing_sections.rs
Summarize explicit project attention rows by owner and date with omission count and no external context or invented activity.
