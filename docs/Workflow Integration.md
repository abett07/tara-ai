# Workflow integration

Base f8ea8d5, feat/workflow-integration. Owner requests completion of all
ten major product areas; this checkpoint advances actual integrated
workflows rather than claiming full specification closure.

## Job Buddy
Codex f6a4943 integrated as 1b5e212 (Ashby public board and canonical
handoff). Help updated; no external search bridge/cache contract change.
Additive source_job_descriptions binds optional plain-text description
to exact saved observation (record_id,run_id). Ashby/Lever descriptionPlain
only, max 4096 UTF-8 bytes, excerpt flag, no HTML conversion; absent,
empty or invalid text stays unknown. Older observations remain intact;
latest record never inherits stale description. Candidate skills overlap
with separate title/description token sequences, exact phrase matching,
deduplicated explicit terms, not inferred eligibility or hiring odds.
Location substring filter unchanged. No provider disclosure, new live
fetch, ATS field detection, upload or submission.

## Personal intelligence
Private user-owned goal milestones/commitments in additive
personal_goal_tracking, bounded 500 total, 50 milestones per goal, 100
commitments globally. Creation checks current exact existing open goal.
Explicit relative deadline 1–8760 hours or none; UTC epoch internally,
not timezone recurrence. Toggle/reopen/remove compare full snapshot.
Removed goals leave explicitly detached items visible for separate removal.
Progress and seven-day attention use Dot's retained helpers.
No automatic model context injection, external notifications, project
activity event history or background briefing. Projects still represented
by existing goals, distinct project model pending Dot integration.

## Native arithmetic
Muse finite arithmetic helper applies explicitly selected operation to
two existing A1 data-cell values and writes text result to explicit
destination in unsaved local draft. Reject invalid indices, nonfinite
inputs/result, division by zero and pending edits; no formula engine
or automatic recalculation. Existing table save remains authoritative.

## Workspace execution pause
Additive singleton revisioned workspace_dispatch_pause. Revision-checked
owner toggle in Activity; approved durable claims fenced inside existing
IMMEDIATE transaction after expiry reconciliation, schedule and automatic
team proposals fenced transactionally. Existing approvals remain for
explicit resume. Local running streams stopped cooperatively on pause
and state change; outcome uncertainty retained. Normal app retry and
synthetic viewer start/control read the current pause fence. Local-only
pause, not guaranteed remote cancellation, OS-level revocation, external
service stop, or enterprise policy. Existing already-dispatched work may
continue, and direct chat has no atomic cross-process dispatch claim.

## Evidence
Ashby focused 4/4 including matching (261 not selected).
Tracking/arithmetic 8/8 (265 not selected).
Description/source/visibility/goal tracking 19/19 (256 not selected).
Pause/run/schedule/team 18/18 (258 not selected), including stale pause
snapshot and existing approval persistence. First test compilation
needed transaction/list API correction; rerun passed. All-target offline
compile passed, formatting/diff checks. No broad regression/native
visual/live provider/real ATS acceptance. Test selections overlap.

Codex c3d8b41 handoff reports final browser backend cfb27e7 (17 Node tests),
worker 363de49 (5 focused + 9 schedule), benchmark a2e26f9 (3 focused),
all separate. Ashby integrated; others remain separate. Prior safety-blocked
authentication integration is not bypassed; no real-site egress,
credentials or daemon/service changes. No push/merge. Release HOLD.
