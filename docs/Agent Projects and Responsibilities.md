# Agent projects and responsibilities

Base 37237bd, branch feat/project-responsibilities. Batch 06 and Codex
integration packet prepared at 0ab9a4c. Owner dispatches contributors
directly. No new contributor coding process launched in this turn.

## Implementation

The existing Goals surface now has an agent-scoped project registry.
Dot Batch 05 project_record, milestone_record, commitment_record and
project_activity_rows are registered and used in the SQLite and native
UI integration. Personal goals, existing private goal milestones and
commitments, team batches and stored plans remain unchanged. Project
data is not automatically shared into model context or sent to agents.

Four additive tables store projects, project milestones, commitments
and append-only project events. Owner ID and current conversation are
checked at creation. Revisioned project edits, milestone transitions
and commitment transitions compare the authoritative exact snapshots
inside the existing workspace revision-checked write transaction.
Projects support Active, Paused and Completed explicitly, including
reopening. Completion is not inferred from milestone counts. Active
projects can add milestones and responsibilities; paused or completed
projects cannot add new items. Existing items can still be resolved,
cancelled or reopened explicitly. Project responsibility belongs to
the selected agent, with original source chat ID retained; this is
a local record, not delegation, task execution or permission grant.

Limits: 32 projects per agent, 50 milestones and 100 commitments per
project, 4000 project activity events per agent; a full event ledger
rejects further writes instead of dropping history. Titles and
objectives are bounded by Dot's validators. Deadlines are optional
relative hours from save time, not calendar/timezone recurrence.
Edit preserves existing deadline with blank input, clears on explicit
clear, replaces with reviewed hours. Goal screen displays milestone
progress, count of overdue/upcoming commitments and recent 20 of
latest 100 recorded activity events. History entries retain source
IDs, action, status and UTC epoch timestamp. No automatic completion,
new inference, notification delivery, cross-agent assignment, project
deletion/export, calendar synchronization or background monitoring.

## Verification

All-target locked offline cargo check passed without warnings.
14/14 focused Nextest tests passed (304 not selected, 318 discovered).
Evidence target/project-responsibility-check.log and
target/project-responsibility-tests.log. Includes explicit lifecycle,
wrong owner rejection, stale edit/item rejection, paused project,
milestone progress, commitment cancellation/reopen, event provenance,
restart and absence of new runs or implicit personal context. Initial
storage-only compile emitted unused-function warnings before native
UI integration; final check clean. Formatting and diff checks pass.
No full regression, native settled visual QA, live inference or
independent acceptance. No provider/browser/infrastructure changes.

## Remaining work

Secure native browser authentication integration remains blocked pending
authorized setup; Codex latest observed d0f2231 documents this blocker.
Worker lease, benchmark and authenticated browser backend branches
remain separate. Native documents, PDFs, slides and formula engine
await integration; Batch 06 produces supporting models only.
Dashboard layout/scheduling/history, automatic notifications, external
connectors, full ATS submission and deployment remain unfinished.
Release HOLD. No push/merge.

## SR-081 — reviewed local follow-up
The native open-responsibility card in the exact originating conversation supports an editable deterministic follow-up draft. Five-minute review binds the exact current active project and open commitment, including owner, source chat, revision, supplied due and text. Saving revalidates those values transactionally and creates an inert structured Spaces document with a historical source snapshot and draft digest. Duplicate current draft, foreign, stale and resolved responsibility deny. No sending, agent execution, automatic follow-up, identity inference or resolution. Private personal commitment follow-up and external delivery remain outside this slice; independent verdict pending.
