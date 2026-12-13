# Build-first queue — STATE rev41 reconciliation

Baseline integration/build-first 3835dea, Rust 677/677 (seven opt-in skipped). Reopened Master Spec, Requirements, earlier queues, Progress and existing native/runtime modules. Slices 1–20 are local increments, not requirement closure. Continue in the Master Spec order, connector hub before artifact/domain packs. Preserve all 262 source IDs and overlapping JB01–34 and the prior Muse C22/P125/M108/D7 ledger; independent updated per-ID ledger not available locally.

| # | Slice | Acceptance boundary |
|---|---|---|
| 21 | Connector hub grant inventory and local read restriction (SR-020/073–077/119/124/164/234–235/239/241) | Replace misleading generic connected view with owned registered grant history, scope and read outcome counts; exact reviewed local block/restore, revision fence, queued cancellation and dispatched unknown outcome. No OAuth scope change, token deletion or provider call. |
| 22 | Drive/Sheets fixture projection and reviewed local adoption (SR-075–077/127/136/217–218) | Strict bounded synthetic document/table projection with explicit fixture provenance and separate local import review. Reuse structured document/table stores. No actual Google connection, remote read/write or credentials. |
| 23 | Data quality and reviewed cleaning (SR-136/139–143) | Extend existing Spaces table editor with exact saved/draft snapshot, trim/empty-row diff and separately reviewed derived copy; preserve formulas/source or refuse unsupported transformations. No inferred values. |
| 24 | Budget variance and local financial reporting (SR-137/146/183–187) | Existing expense tracker and integer-cent budget helpers; explicit single currency, known/missing actuals, exact arithmetic and reviewed local report/table. No financial account connection, transactions or investment advice. |
| 25 | Local prospect and outreach preparation (SR-177–181/187) | Explicit owned supplied research/lead records, bounded CRM planning statuses, selected source/draft revision linkage and reviewed outreach text; no harvesting, sending, external CRM or personal-data lookup. |

## Retained gaps

Connector inventory is not live connectivity. Broader authorized adapters, external subscriptions, actual provider consent/recovery and communications remain incomplete. Continue subsequent passes on remaining permissions, team coordination, Jobs, scoped context, computer/browser, scheduling, and domain packs; retain optional hosted/mobile/hardware/voice/enterprise requirements without implying implementation or product parity. Actual P0 enforcing browser and credential/takeover boundary remains gated. No bypass, live permissions or deployment. Independent native accessibility/visual, security, performance, migration and installed matched app/worker acceptance remain required. Release HOLD.
