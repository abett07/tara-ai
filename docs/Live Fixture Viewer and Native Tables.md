# Live fixture viewer, native tables and evaluated skill evidence

Base a6c2817; feat/coordinator-next. Advances the eight owner priorities
without claiming complete requirement closure. See [[Reviewed Team Assistance]].

## Parallel contributions and integration

- Codex: dispatched actual GPT-6.1-Sol implementation in isolated
  feat/isolated-browser-sessions, local c52d40c, integrated 236dc41.
  Session manager and fake browser tests were written before the bounded
  Codex process timed out. Lead independently ran Node syntax and 9/9
  targeted tests; no general code review.
- Dot Batch 03: ten staged modules committed in own checkout a1b8dea,
  integrated e19097d; 21 standalone tests recorded.
- Muse Batch 03: ten staged modules committed in own checkout 31c5e88,
  integrated 991020c; 24 standalone tests recorded.
- Dot-01 Library rename ea2f1ec integrated 12db3af and wired to native
  Library with ownership, stale-name and pinned-resume checks.
- Wired this slice: desktop_frame_meta, desktop_session_status,
  specialist_match, handoff_excerpt, artifact_export_name,
  csv_table_import, table_cell_edit, table_column_edit, table_row_edit,
  table_sort, table_filter, table_pagination, table_chart_series,
  skill_evaluation_summary and prior table_summary. Other delivered
  modules are retained for later integration, not completed features.

## Native Computer fixture session

The existing Computer dialog opens an explicitly selected agent's
temporary isolated synthetic browser context via a native local worker.
Up to two contexts, one per agent, 640x360 PNG bounded to 96 KiB, sequence
validation and bounded single-frame queue. Refresh about every 500 ms
plus capture duration; frames are decoded to native Rune Pixels. Local
viewer only, no WebView, host-screen capture, real URL, arbitrary input,
credential or persistent profile. No durable screenshot storage.
Session handle remains ephemeral inside worker; fixed loopback transport
uses no proxy, redirects, cross-origin requests or model/tool API. It
assumes trusted local processes as the existing bridge does; header
is not OS authentication. Explicit owner start/takeover/release/close;
human click only targets the inert synthetic test button. Agent capture
is blocked during human mode. Close, dialog change and agent change stop
the viewer and attempt owned-context closure; five-minute session lease
and worker expiry cleanup; uncertain outcomes fail closed without
automatic reconnect. Real authenticated desktop takeover, arbitrary
mouse/keyboard, persistent per-agent profiles, secure live egress and
native visual/runtime acceptance are still open. Existing external noVNC
manual handoff unchanged.

The new endpoint lives in the existing browser bridge. Owner can start
the updated worker from repository root using node tools/browser/server.mjs.
No permanent service change. A disposable actual bridge smoke test passed:
two Playwright contexts, frame sequence/size, cross-agent refusal, capacity,
human-only inert click, release and owned cleanup. Temporary bridge stopped.
Reproduction: scripts/qa-session-bridge.py against a separately started,
idle bridge. Evidence target/session-bridge-smoke.log and
target/session-bridge-smoke-worker.log. Codex Node tests:
 /run/media/gypsy/frr/tara-build/evidence/codex-browser-sessions-tests.log.
Native viewer decoder and transition tests passed; no native window test.

## Coordination and learning

Reviewed AI recommendation, synthesis and skill extraction from 0a78fe9
use ordinary exact reasoning approvals and durable request data.
Automatic dependency queueing is opt-in, bounded and pauses on failed/
denied/cancelled/unknown nodes. Exact excerpt sharing supports a human-
selected contiguous <=2000-byte fragment of longer recipient outputs.
Only that text enters the originating coordinator's shared result list.
Dot's bounded lexical matching displays matched terms; zero overlap
does not grant authorization. All assignments and inference still reviewed.
Skill extraction populates editable name/instructions after strict parsing
and ownership/source checks. Owner-scored paired baseline/skill scores
(0–100, <=50 cases, missing preserved) are persisted against exact
procedure ID/version; max ten evaluation records per procedure. UI
summarizes win/tie/loss and mean paired difference. Manual scores are
descriptive and not independent experimental results. No automatic skill
promotion, baseline/skill test orchestration or automatic skill activation.

## Native artifact editor

Existing Spaces table draft now supports pasted bounded CSV import,
individual cell edit, column rename, append/remove row, explicit
text/numeric sort, exact/contains filter, paginated row view, numeric
summary and magnitude-bar series preview. Draft is validated before
saving through existing agent-owned revision checks. Export uses guarded
CSV and safe filename suggestion, never overwrites. Text-cell interface
is not XLSX, formula engine, full spreadsheet grid, configurable widget
dashboard or automatic analytics. Existing plan/shared-result trackers
can use same editor. No live synchronization or auto-refresh data sources.

## Evidence

Final all-target offline check succeeded without warnings; 45/45 focused
Nextest tests passed, 197 not selected. Includes auto queue/restart/denial
pause, AI extraction scope and explicit save, skill evaluation persistence,
Library rename, Dot and Muse integrated validation, fixture frame decoding.
Actual bridge smoke and 9/9 Node tests passed. Development issues fixed:
a stale Frame event reference after splitting the bounded frame queue,
and a source patch anchor mismatch while adding evaluation UI.
No full Rust regression suite, native settled screenshots, actual live
model requests, live provider concurrency, real sites or independent
release verdict in this build slice. No provider source or dependency
changes, no PostgreSQL/Redis/Docker infrastructure modification, no push/
merge. Release HOLD. Historical 108 partial IDs remain tracked and no
requirement is declared completely closed on this evidence.
