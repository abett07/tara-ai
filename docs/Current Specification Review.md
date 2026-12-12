# Current specification review — 2026-12-12

Inspected integrated source checkpoint a0f02f3 (feat/skill-promotion-grid),
Master Spec, source register, historical closure ledger, Job Buddy parity,
six-product references, latest implementation/evidence notes, module registry
and separate contributor Git worktrees. This is a developer desk review,
not a fresh per-requirement runtime audit or independent certification.

## Metrics
262 unique SR IDs; one source checkbox (SR-032) checked. Historical
Muse audit at 79778b4/f6e7734: 13 completed, 108 partial, 134 missing,
7 deferred. These are historical, not current counts. 108-ID closure
ledger contains 27 revised notes and 81 original reconciliation placeholders;
zero formally closed in that ledger. By workstream revised/total:
agent intelligence 10/26, Computer/files 5/8, routines 5/10,
connectors/domain 1/29, artifacts 5/21, Job Buddy 1/1, security 0/13.
25% measures note updates only. Placeholder does not prove missing code.

Estimated full-scope implementation maturity about 30/100, using
subjective broad requirement-group scores (not per-ID acceptance):
SR001–037 55/100, 038–060 30, 061–088 35, 089–125 20,
126–153 40, 154–188 20, 189–216 15, 217–229 5,
230–255 30, 256–262 0. Weighted by group size (37,23,28,37,28,35,28,13,26,7)
gives 28.7/100, rounded to about 30. Scores are judgments of integrated
functionality, incomplete/untested and deferred features count low or zero.
Not a measured completion percentage, statistical estimate or release score.
No blanket claims that all rows in a group share the same status.

## Integrated strengths and gaps
- Native shell/catalog, 268 templates, static avatars, chats, Library,
  Goals, Feed/Ideas, Spaces, Activity and theme system: established;
  full reference UI, packaged cross-device/mobile/voice not done.
- Official subscription sign-in and actual text inference previously
  exercised, restart verified; renewal/revocation and new live workflows
  open, Gemini SDK integration not established.
- Local scoped memory, Soul, goals/preferences, exact review/context,
  ordered/replacement plans, team task graphs, two-slot reasoning,
  explicit result sharing/synthesis and preferred skill revision history.
  Live new inference/concurrency, project/milestone/commitment registry,
  iterative collaboration, controlled evaluation and autonomy open.
- Durable scheduler creates proposals, schedule editing, claims and
  quarantine; no installed autonomous worker, timezone/event triggers,
  push notifications, always-on execution.
- Browser actual synthetic two-context smoke passed, native frame
  decoding/control code exists; real sites, persistent authenticated
  contexts, arbitrary input/file transfers, actual native visual
  acceptance remain open. Current integrated transport trusts loopback.
- Job Buddy: reviewed SearXNG search, Greenhouse/Lever/Workable adapters,
  six-hour cache, reversible saves, title-skill/location filters, original
  PDF/DOCX storage, candidate profile/completeness, reviewed extraction,
  manual field review and queued/cancelled drafts. Wellfound adapter,
  live AI extraction, richer fit, actual ATS detection/autofill/upload/
  submission, confirmed receipts, lifecycle/recovery and deletion open.
  34-point parity register overlaps source register; hosted billing optional
  in personal local app, not silently removed from original scope.
- Native tables/CSV, range selection/paste, local card types and explicit
  refresh, simple trackers. Native spreadsheet grid/formulas/XLSX,
  documents/PDF/slides, layout editing/automatic refresh, domain templates,
  external data and usage history open.
- Shared approved public fetch/MCP/search, but live Gmail/Calendar/Drive/
  Slack/GitHub/social/commerce connectors and many research workflows
  absent or incomplete. Directory labels and pure helpers are not connections.
- Local exact approvals/receipt integrity/owner checks and scoped context
  established; encrypted general vault, connector revocation, global stop,
  deletion, multi-user/team/admin, cross-device cloud, compliance open.
  Hardware and real-time voice/animated avatars not delivered.

## Contributors and current acceptance
Batches 02–04: 60 source modules retained, 24 registered in lib.rs,
36 not registered (registration does not prove user-facing functionality).
Batch 04 all 20 committed; seven registered (Dot 1, Muse 6);
25 and 21 reported standalone tests respectively.
Current lead 22/22 focused Nextest passed, 240 other tests not selected;
last minor UI fixes check/fmt only. Older full 157-test result is historical,
not evidence that all current 262 discovered tests pass. Previous independent
HOLD has not been lifted. Native/live/full regression and independent
acceptance deferred by owner for build-first phase.
Codex browser-auth e70ce04 separate committed branch; its 15 Node tests
pass per log, no integrated Rust client or actual authenticated smoke.
Worker leases and Ashby worktrees contain uncommitted work at snapshot;
skill benchmark worktree no changes. User handles Codex directly.
No integration/approval of Codex changes claimed.

Root disk 98%, 6.0 GiB available (df displayed units); secondary 416 GiB
available. Avoid new root builds; no deletion/move performed. No push/merge.

## Next priority
Integrate retained helpers before multiplying scaffolding, close actual
user journeys: secure browser client/worker, real authorized ATS lifecycle,
goals/projects/commitments, native grid and domain artifacts, connector
registry, controlled skill benchmark, background execution. Batch 05
targets project records, attention/briefing, template and connector review,
source evidence, real draft tracker templates and dashboard edits.
Separate contributor worktrees; see [[assignments/Dot-Batch-05]] and
[[assignments/Muse-Batch-05]]. Assignments prepared, owner forwards them.
