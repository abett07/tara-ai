# P0 external readiness and regression — 2026-12-12

Base 31c6ca8; feat/p0-external-readiness. Owner requests actual external
navigation, authenticated profiles/transfers, authorized employer applications,
live native Gmail and independent acceptance. Implemented additional review and
safety fences, ran broad regression and all local browser integration tests.
No external browser networking changes, live credential move, mailbox retrieval,
employer application, new dependency or paid service. Release HOLD.

## External browser security

Existing infrastructure ./smoke --desktop passed: authenticated Postgres,
Redis, SearXNG, noVNC, actual Chromium fixture interaction, PID/network
namespace sandbox, seccomp. Read-only Docker metadata audit passed:
nonroot, nonprivileged, no-new-privileges, AppArmor tara-browser,
cap-drop ALL with SYS_CHROOT only, secret mounts, single internal Docker
network. No external egress is enabled. This is not independent reviewer
certification, nor proof of safe general Internet access. Playwright
documents first-URL-only route handling for redirects and service-worker
interception caveats. Do not open real navigation based on routing alone.
A separate independently reviewed network boundary is required for external
origins, redirects, DNS/IP pinning, subresources, WebSockets, workers,
metadata/private addresses and credential isolation. Preserve current default
deny. Do not route around the existing browser restrictions.

Reference: https://playwright.dev/docs/api/class-page
https://playwright.dev/docs/api/class-browsercontext
https://playwright.dev/docs/service-workers

## Local ATS cleanup

Previously, close removed the session before the actual context close
succeeded. Now retain the session until verified closure, poison the
executor on unknown creation/close, and never retry an uncertain close.
Existing exact request receipts and separate upload/submit approvals remain.
One new mocked regression covers both unknown creation and failed closure.
Test-only port override allows a disposable localhost bridge without
touching another existing listener on 18767. Existing listener left alone.

## Real employer review preparation

New native Library draft panel records explicitly owner-asserted employer
name (not inferred from ATS board slug), exact saved source observation,
listing, candidate/resume versions, field review revision and exact confirmed
manual answers, original file name/size/SHA-256. Requires current owned queued
draft and reviewed fields, original retained document, HTTPS destination,
valid pause revision and five-minute preview. Separate Save local review
action rechecks snapshot transactionally, records only employer, digest,
draft/owner and time, refuses duplicate or stale review, retains at most
ten reviews per draft. No browser dispatch or actual transfer/submission
authority; prior records are history only. Native panel integrated; focused
synthetic source/draft/original resume test passed. Explicit owner employer
and target listing, permitted live browser boundary, final transfer and
submission approvals and actual receipt are still required. No employer or
job was chosen on the user's behalf.

## Gmail review safety

Add pause_revision to connector_read_reviews with readiness column check.
Existing proposed/approved rows without this fence cancelled; running
legacy claims unknown. History preserved. Proposal/approval requires unpaused
workspace and five-minute review deadline; claim requires same pause revision
and unexpired review, sets 30-second running deadline. Completion validates
stored exact review/grant/owner/claim and matching pause revision; a
pause/resume cycle while in flight yields unknown, no replay. Focused
synthetic test covers expiration, wrong receipt capability and pause/resume.
Native existing standalone grant adoption still needs explicit selected agent
and approval. Existing standalone profile was live-verified in 31c6ca8.
No live native grant move or inbox access in this slice. Gmail metadata-only
plan still uses separate exact approval, no bodies, attachments or search.
Reference: https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/list
https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/get

## Verification

SSD evidence/p0-external-readiness:
- Baseline full ordinary Rust suite 522/522. After connector and ATS fixes
  523/523. Final full ordinary Rust suite 524/524 (six opt-in excluded).
- All four local opt-in tests passed separately: actual authenticated viewer,
  native ATS dual approval, offline profile/actual download/export, local ATS
  exact original bytes and unknown receipt-only reconciliation. Latest local
  fixture receipt ATS-TEST-20261212224109-3D9FAC. Synthetic only.
- Two remaining ignored tests require separate live ChatGPT acceptance;
  not run because not part of current task.
- Final Node browser tests 24/24, all-target locked offline check clean.
- Native ATS debug main-thread warning 17–26ms remains; no speed claim.
- Full native visual/performance QA and independent reviewer signoff open.
Temporary owned test bridges stopped. No push/merge. Batch11 worktrees still
at prior base at first inspection; not claimed delivered.
