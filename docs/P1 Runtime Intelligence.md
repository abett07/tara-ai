# P1 A–G runtime intelligence — first integrated slice

Base bb9aad6, branch feat/p1-runtime-intelligence. User requested start
P1 A through G. Preserve installed c334bcc active proposal worker,
existing workspace and default-deny browser boundary. No live provider
evaluation, Google Calendar API enablement or external account action.

## A — official MCP SDK model integration

Pinned rmcp 3.13.0, default features disabled, Cargo.lock updated
offline. Production tools.rs now validates raw definitions and tool
results with official typed models, constructs CallToolRequestParams
and compares the serialized params with exact approved name/arguments.
Keep raw wire schema and result for existing review and receipts; typed
roundtrip may lose unknown extension fields. Retain original bounded
trusted IPv4 loopback transport, pagination, redirect/proxy refusal,
request ID and session checks, single dispatch, no automatic reinit,
retry or follow-up. Not a full SDK transport replacement. SDK
compatibility validation may reject previously tolerated invalid data.
Existing actual mock-server definition/argument tests and new typed
projection test passed in full regression. No new service dependency.
Sources: https://github.com/modelcontextprotocol/rust-sdk
https://github.com/modelcontextprotocol/rust-sdk/releases

## B — persistent local deadline monitoring

New deadline_monitor_policies table, explicit per-agent native Inbox
toggle, exact expected monitor snapshot, owned chat, revision, next
due and last scan. Existing proposal worker maintenance handles one
due monitor per poll, interval 60s, deduplicated local project,
milestone and responsibility snapshots, workspace pause respected,
no transcript optimistic revision write. Capacity 200 records per
agent (existing retention); bounded insertion then disable monitor
at capacity, no deletion. Missing owner/chat stops monitor. No
automatic OS push/email/provider action or remote execution.
Foreground refreshes selected inbox periodically when app runs; worker
must be running to process persistent monitor. Existing recurrence,
briefings, schedules, approvals and recovery retained.
Actual transient systemd --user --wait --collect --once test with
disposable seeded DB: 84ms runtime, 33.2M observed peak, exactly one
local overdue item, one awaiting scheduled proposal, existing approved
operation preserved; test service exited. Not a production rollout.

## C — controlled SkillLens execution evidence

New benchmark_execution_observations table, actual client-selected
ProviderConfig digest, live flag, streamed flag, elapsed ms and output
digest saved transactionally with completed paired Reason run. UI
shows recorded live/offline and config match, missing evidence explicit.
Controlled benchmark activation now requires every case arm observed
live streamed completion matching reviewed provider config, in addition
to existing identical paired context, exact payload, output hash,
explicit scores, >=3 pairs, >=5-point mean improvement, zero losses.
Legacy/synthetic scores without observed live execution cannot activate.
Existing explicit selection rollback remains. This is client-side
configured provider/model evidence, not provider-returned model or
account identity, token usage, independent evaluator or scientific
equivalence proof. No live inference run or invented measured scores.
Earlier synthetic activation test now asserts missing live proof
blocks activation; test-only mock observed outputs marked offline.

## D — reviewed learning from completed runs

Activity Reason completion offers exact excerpt learning review in
existing Memories dialog. User supplies topic and literal output
excerpt; current owned completed run, original approval, exact
source and chat checked transactionally. Bounded non-secret-like
source, pending inference with source fingerprints, separate accept
or reject. Rejection suppresses related source; pending acceptance
checks suppression again. Correcting pending suggestion retains
source provenance; accepted correction suppresses previous sources.
Native memory review/forget/share handlers verify selected owner.
No automatic learning, no source fabrication, no live model extraction
in this slice. Existing memory retrieval and review controls retained.

## E — cross-agent status sharing

New project_status_grants, exact source project revision and explicit
different existing recipient. Native Goals status share preview lists
title/state/due only; no objective, commitments, chat or private
memory. No persisted duplicate of private project contents, no automatic
context injection, delegation or external delivery. Read through current
matching revision and existing owners; edit or revoke removes displayed
data; stale history metadata retained. Limit 200 records per involved
agent, UI displays up to 30, refresh on Goals and periodic foreground
poll. Explicit local approval/revoke. Scoped synthetic test passed.

## F — Calendar read preparation, not connected

New native Connectors read-window preview, exact selected agent,
UTC start/end exclusive (max 14 days), 5-minute expiry and pause
revision. Fixed GET primary events endpoint, separate
calendar.events.readonly scope, first 20 events, no pagination or
writes, explicit projected id/status/summary/start/end/timezone,
no attendee/description/location. Test-only bounded 64KiB response
projection validates unique IDs, field types, timed overlap and
all-day dates (not converted to actual UTC instants). No API enabled,
credentials moved, OAuth scope widened, network request or real event
retrieval. Separate Calendar authorization and actual grant-bound
adapter remain open.
Reference https://developers.google.com/workspace/calendar/api/v3/reference/events/list

## G — verification and handoff

SSD evidence/p1-runtime-intelligence: final-check.log clean,
final-full.log 569/569 passed (6 opt-in excluded), node-tests.log
24/24 passed, build.log executable built, supervisor-seed.log and
systemd-monitor.log actual transient local monitor test passed.
First overlapping compile attempts failed due to runs::find accepting
Transaction rather than Connection; read-only signature generalized,
final compilation and full regression passed. Additive migration
readiness catalog 77, upgrade fixture explicitly drops three new
tables and preserves transcript. No independent security reviewer,
native visual/performance acceptance or live provider comparisons.
Batch 12 remains separately assigned; no contributor code imported
in this slice. New executable on SSD evidence directory, not installed
on actual workspace; existing c334bcc service active/enabled.
Remaining P1: full SDK transport acceptance, recurring autonomous
reviewed local effects, OS push, actual live paired evaluation and
usage evidence, broader reviewed learning/coordination, Calendar
consent/read adapter, native visual QA and deployment.
P0 external browser/ATS and native live Gmail gates still open.
Release HOLD. No push or merge.
