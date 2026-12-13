# Build-first queue — STATE rev26 reconciliation

Baseline integration/build-first a39fdda, Rust 653/653 (seven opt-in skipped). Master Spec delivery order: permissions, catalog/teams, jobs, memory, computer/browser, scheduling, connector hub, artifacts/domain, optional hosted. See [[Build-first Queue rev19]] for the complete 262-ID primary routing appendix and [[Requirements]] for original wording; JB01–34 overlap. Slices 1–5 are integrated developer-tested implementation increments, not full closure. The prior Muse C22/P125/M108/D7 remains historical, no individual reclassification or source checkbox changes. The independent per-ID ledger is not available locally.

## Next five slices

| # | Slice | Acceptance boundary |
|---|---|---|
| 6 | Local event-triggered automation (SR-065/069/081) | Native Goals review of exact shared goal/milestone completion trigger; one local checklist proposal only, durable atomically with event, grant/revision/pause/expiry/stop fences. Synthetic tests and restart. No automatic execution or worker deployment. |
| 7 | Reviewed external event ingestion and webhook boundary (SR-066–068/075) | Build strict versioned event envelope, explicit source binding, authenticated synthetic fixture ingestion, replay/dedup, size/rate/expiry bounds and review-only proposal routing; no public listener or Slack/GitHub live webhook subscription until separately approved and validated. |
| 8 | Connector lifecycle, refresh and revocation (SR-073–077/119/124) | Existing Connectors/Gmail/Calendar lifecycle, exact grant/scope/credential binding, reviewed refresh/revoke, expiry/restart, nonempty synthetic projection, local denial and receipt tests. Real provider revocation/refresh and new scopes require separate owner review. Broader Drive/Sheets/GitHub/Slack adapters remain separate sub-slices as needed. |
| 9 | Interactive dashboard filters and layout controls (SR-140–144/153) | Extend existing Spaces dashboard: selected source revision/filter and exact edit/resize controls, stable arrangement and persistence, explicit missing values, local refresh fences. No duplicate dashboard. |
| 10 | Grounded research reports and domain workflows (SR-126–139/154–168) | Extend existing source ingestion and structured native artifact/editor/export; exact selected evidence, source attribution, revision-aware report creation and reusable local domain workflows. No invented sources or automatic publication; split into bounded implementation increments. |

## Evidence and gates

- Scheduling already has one-time/recurring proposals, named-zone DST policy, finite local deterministic outputs, supervised batch progression, deadline monitor and optional desktop alerts. Actual installed proposal-worker baseline and transient routine acceptance are not broad unattended action authority. Event ingestion is the next missing runtime contract.
- Connector hub has existing reviewed public GitHub metadata, local MCP exact definition checks, live native Gmail metadata-only and Calendar readonly empty-window evidence under separate scopes. No automatic monitoring, write, broad identity or new scope claim. No new provider calls in build phase.
- Existing artifact work includes structured docs, Office/PDF export, formula tables, domain tracker templates, rectangle layout and selected signed metrics. Rich editor, interactive filters/resize, source-grounded reporting and additional domain breadth remain partial.
- Computer/browser precedes scheduling in the Master Spec. Actual enforcing AppArmor attach and public egress/TLS/DNS, credential vault/takeover, adversarial acceptance remain blocked. No external navigation. This dependency is intentionally held while independent local scheduling/connector fixture/artifact work proceeds.
- Keep all other workstreams and optional hosted requirements in rev19 routing; no hosted paywall or unrestricted autonomous provider calls. Separate release review, actual native/visual/security/performance acceptance and matched app/worker migration before production. Release HOLD.
