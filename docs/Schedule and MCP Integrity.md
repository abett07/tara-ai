# Schedule and MCP integrity repair — 2026-12-11

Branch fix/schedule-and-mcp-integrity, based on c765f08; addresses independent findings AT-01, AT-02, AT-03 on 79778b4. Release HOLD pending independent retest. See [[Independent Audit Reconciliation]].

## AT-01: isolate unreadable schedules

- Schedule row decoding checks SQLite types, positive supported timestamp, bounded recurring interval, typed operation, valid payload, status and run ID. Scan reports bad rows independently; a row decoding error is not a workspace-open failure. Non-row storage errors still propagate.
- The additive v11 schedule_quarantine table records ID, reason and timestamp; original rows are preserved. Active malformed records are quarantined in the immediate worker transaction and excluded from subsequent scans/dispatch and schedule controls. Healthy due work proceeds in that same transaction. No silent timestamp repair or approval grant. A quarantined schedule must not be reused by an old binary which predates this component.
- GUI loads valid schedules and shows an alert count for unreadable records. Worker emits nonsecret warnings and continues healthy work. Chat high-water remains accounted for even when a schedule payload is unreadable.
- Headless worker has a 10-second SQLite busy timeout, independently of GUI 250 ms. It reports busy/locked versus other storage failures without exposing payloads. A failed or locked transaction does not claim completion.
- Fault fixtures include negative due and wrong SQLite type, a corrupt paused interval, four competing workers, and a held writer lock. Native GUI-only startup preserves the existing chat and creates a valid due review without headless assistance. Corrupt records remain auditable; occurrence and approval invariants are unchanged.

## AT-02: validate result integrity

Pinned MCP 2025-11-25 CallToolResult shape requires content array and optional boolean isError; structuredContent and _meta must be objects when present. Each content block validates its recognized type and required fields (text, image/audio base64+MIME, embedded resource or resource link), plus supported optional metadata types. Unknown/malformed content, nonboolean error indicators and explicit tool errors fail closed. Media and links remain inert data, not rendered, fetched or saved as files. This is structural validation, not verification of truth, actual binary media format, full tool-specific outputSchema or remote server identity.

The existing external-claim finalizer preserves unknown outcome after dispatch, records no successful result, and blocks ordered-plan progression. No automatic replay. Compatible valid omitted/false indicators remain supported. See https://modelcontextprotocol.io/specification/2025-11-25/schema.

## AT-03: honest schedule state and keyboard controls

Only pending schedules show a future due label. Paused/cancelled/failed/proposed states explain no future occurrence until applicable resume; latest review ID remains displayed. Native cards have stable IDs and 44-point pause/cancel buttons. Explicit Rune press_on_return(true) on these controls enables Enter as well as the existing Space behavior; no approval button activation change.

## Verification and scope

Final source regression suite: 138/138 runnable tests, 2 owner-attended live tests skipped; strict Clippy, formatting, Rune pins, locked offline native build passed. No dependency changes. No live credentials/account actions or personal workspace migration. Native tests use disposable databases and loopback server fixtures, not external integrations.

Final binary digest: 7083b8152e2433cb019ac700d829922ab9a525ba0a14c165fd27947a707b53aa. Evidence directory target/integrity-qa (ignored). The earlier developer test binary reproduced a worker contention failure (one worker exited nonzero while a single valid review and quarantines persisted); longer bounded worker timeout was then added. A first keyboard harness mistakenly looked at accessibility tree rather than Inspector elements focus; corrected focus inspection demonstrated Enter did not activate styled buttons with Rune's default setting, so the scoped opt-in was added. Final GUI retest passed both widths. On the exact final binary, scripts/qa-integrity.py passed four workers under held writer lock, two quarantined malformed rows, exactly one healthy review, retained data and chat, cancelled labels at 390/1440, no post-cancel proposal, six malformed and four valid JSON/SSE MCP cases, blocked plan and restart/no replay. scripts/qa-schedule-gui.py passed GUI-only quarantine and Tab/Enter cancellation at 390/1440. Both scripts passed integrity/FK checks. Logs: tests-keyboard.log, clippy-keyboard.log, native-build-keyboard.log, native-keyboard.log, gui-keyboard.log, keyboard-binary.sha256.

Outstanding: independent commit-pinned acceptance, original populated v10 migration/concurrent opening/rollback audit, MCP interrupted-process lease recovery, full contrast and OS assistive technology, coverage and mutation rerun, and runtime browser isolation. Rune debug traces show occasional long main-thread I/O and unkeyed sibling warnings outside the repaired keyed schedule cards; performance not qualified. No claim that all 262 requirements are complete. No main merge or push.

## Follow-up AT-04

The independent 66e0772 build passed; runtime evidence was interrupted. Its source finding AT-04 identified quarantined rows consuming active-schedule capacity. The developer repair counts only decoded, non-quarantined, owned pending/paused rows under the same creation transaction. Existing records remain retained; no execution authority changes. Regression passes including all-quarantined capacity recovery and separate agent quotas. Native/independent capacity acceptance remains open. See [[Automated Review]].
