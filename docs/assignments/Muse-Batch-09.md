# Muse Batch 09 — open-source integration contracts
Base 3e6bf45; worktree /run/media/gypsy/frr/tara-build/muse-batch-09
Branch feat/muse-batch-09; evidence /run/media/gypsy/frr/tara-build/evidence/muse-batch-09
Read AGENTS.md, Master Spec, Requirements, Owner-Readiness-Update and related existing modules. Reuse existing contracts first; skip and document overlap. Ten independent std-only Rust files, 40–150 lines, 2–4 focused tests each. Only new assigned files. No shared UI/runtime/storage/lib.rs/Cargo edits, dependency installation, credentials, network, real browser/mail actions or infrastructure changes. rustfmt and standalone rustc --edition=2024 --test on SSD. Stage or commit locally, one consolidated report. No full build, push or merge.

MUSE-72 — src/pdf_export_preview.rs
Pure page count, format, font coverage and report export status model, explicit missing glyph state.

MUSE-73 — src/pdf_table_page_model.rs
Bounded page header/row ranges with repeated headers; reject overlap or missing rows.

MUSE-74 — src/document_style_controls.rs
Map approved style names to inert presentation metadata, bounded font sizes and spacing.

MUSE-75 — src/office_acceptance_record.rs
Record file type and structural/render validation evidence separately; never infer visual acceptance.

MUSE-76 — src/gmail_message_preview.rs
Inert bounded sender, subject, received timestamp, snippet and unread display; no HTML rendering.

MUSE-77 — src/connector_permission_card.rs
Display requested/granted/missing scopes and connection status without secrets.

MUSE-78 — src/routine_calendar_preview.rs
Show supplied local dates, UTC instants, named zone and gap/fold resolution; no timezone math.

MUSE-79 — src/browser_observation_card.rs
Inert bounded page title, origin, field labels and observation sequence with stale indicator.

MUSE-80 — src/ats_attachment_preview.rs
Display approved original metadata and separately observed receipt status, no path access.

MUSE-81 — src/routine_run_history.rs
Bounded chronological scheduled/approved/completed/unknown event rows; no fabricated status.
