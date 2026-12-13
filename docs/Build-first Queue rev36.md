# Build-first queue — STATE rev36 reconciliation

Baseline integration/build-first 9b23658, Rust 671/671 (seven opt-in skipped). Master Spec delivery order remains permissions, teams, Jobs, memory, computer/browser, scheduling, connector hub, artifacts/domain, optional hosted. Slices 1–15 are local developer-tested increments. Resume the next implementable work in scheduling, connectors and artifacts while holding P0 external confinement. Retain all 262 source IDs, overlapping JB01–34 and the earlier Muse C22/P125/M108/D7 ledger without reclassification; independent updated per-ID ledger is unavailable locally.

| # | Slice | Acceptance boundary |
|---|---|---|
| 16 | Recurring local briefing lifecycle (SR-062–064/078/079/087/088) | Existing Inbox latest-only project briefing, exact reviewed pause/resume, no replay of paused dates, bounded metadata receipts, original legacy count preserved without inventing history. No notification or provider calls. |
| 17 | Connector credential recovery (SR-073–077/119/124/241) | Extend existing Gmail/Calendar lifecycle with durable exact refresh attempt/outcome state and fail-closed unknown quarantine. Synthetic response and crash/reopen tests; no actual refresh or revocation. |
| 18 | Calendar analysis and conflict review (SR-121–124) | Current permitted bounded Calendar read projection, explicitly selected event window, all-day/timezone/overlap analysis and inert local conflict notes. Synthetic nonempty data; no event mutation or new scope. |
| 19 | Multi-source grounded research (SR-126–130/134–135) | Extend existing evidence briefs with separately selected approved source excerpts and exact source/result provenance, bounded comparisons, user interpretation labeled unverified, edit/revision fencing. No live fetching or claim certification. |
| 20 | Marketing/content planning (SR-143/154–155/165/167–168) | Extend existing Spaces domain tables and structured artifacts with reviewed local content-plan workflow, exact dates/roles/channel/draft linkage, explicit status and bounded exports. No social posting, account access or automated publication. |

## Retained blockers and next passes

The actual P0 enforcing browser/credential and takeover boundary remains gated; no unconfined fallback. Revisit broader permission/teams/template/Jobs/memory/computer capability gaps after local increments; previous queue is not closed requirements. Independent security review, app/worker migration compatibility, full native accessibility and visual/performance review, live provider lifecycle acceptance, more connectors (Drive/Sheets/Slack etc.), communications, broader domain and optional hosted/mobile/voice/avatars still need separately bounded work or authorized evidence. Do not infer parity or release readiness. Production stays at its reviewed baseline. No new live permissions, external calls or deployment. Release HOLD.
