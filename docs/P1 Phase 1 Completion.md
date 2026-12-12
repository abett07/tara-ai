# P1 phase 1 delivery and remaining acceptance gates

Phase 1 implementation continuation, 2026-12-12, branch feat/p1-phase1-completion.
Base 320e068 deployed to the actual workspace after a verified private backup
and row-preservation check. Batch 12: Dot 091746b retained as ac8860a; Muse
b75e805 retained as 5d800bb. Twenty source modules registered for regression,
48 additional passing tests. Contributor contracts are not themselves proof
of runtime enforcement.

## Implementation
- A: rmcp 3.13.0 official client transport/lifecycle with a bounded reviewed
  HTTP backend. Exact raw definition and arguments remain authoritative,
  including unknown definition fields; SDK projections cannot grant permission.
  Single reviewed call, no proxy, redirects, retries, extra methods,
  remote recovery or automatic discovery replay. Socket regression exercises
  success, stale definition, pagination, duplicate definitions, 404, 307 and
  oversized result. SDK progress metadata compatibility corrected; unexpected
  metadata rejected.
- B: existing persistent deadline worker plus opt-in per-agent generic
  desktop alerts, one claim per new unread inbox item, one per minute, pause
  and policy revision fences. Unknown delivery never automatically replayed.
  Notification text contains no private project content. Accepted means local
  notify-send success, not proof of human receipt. Production alerts default
  disabled; worker does not execute approved operations. Broad autonomous
  routine execution is not accepted.
- C: previous controlled paired benchmark, actual client-config/run duration
  and output digest evidence retained. Live provider comparisons, returned
  model identity and usage/independent evaluation not verified. No fabricated
  scores or activation.
- D: prior reviewed learning from owned completed runs, source suppression,
  accept/reject memory flow and independently reviewed skill reuse retained.
  A direct accepted-memory-to-skill workflow remains open.
- E: exact revision project status shares and existing reviewed delegation
  retained; no automatic cross-agent context copying or unapproved actions.
  Wider coordinated multi-agent execution acceptance remains open.
- F: separate Calendar read-only OAuth scope and per-agent grant, private
  scope-specific token storage, fixed primary-events GET and exact reviewed
  window (14 days maximum; first 20 events); one-use request receipt stores
  count, more flag and digest. Temporary page; local revoke; provider
  revocation via Google Account. No event edits, automatic sync, Gmail token
  reuse, Google API enablement or live authorization in this slice.
- G: all-target offline locked check clean, 619/619 ordinary Rust tests,
  six opt-in tests skipped, 24/24 Node tests, build successful. Eight
  synthetic native screenshot/tree renders (Connectors, Inbox, Goals, Memory,
  390 and 1024 px). Render acceptance is not independent visual or performance
  signoff.

## Evidence
SSD evidence/p1-phase1-completion: final-check.log, final-full.log,
final-node.log, final-build.log, calendar-tests.log, alert-tests.log,
sdk-debug-2.log. Disposable supervised alert acceptance recorded one accepted
notification, one inbox item, one approved and one awaiting operation;
second invocation produced no duplicate receipt. Native renders under native/.
Prior failed SDK fixture attempt recorded; corrected progress metadata
handling and bounded fixture socket acceptance, then full regression passed.
Live SkillLens pairs and Google Calendar consent require owner action.
External P0 browser/ATS/Gmail acceptance and independent QA remain open.
Release HOLD; no claim of complete live Phase 1 acceptance.
