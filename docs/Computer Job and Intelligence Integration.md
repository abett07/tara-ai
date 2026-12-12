# Computer, Job Buddy and intelligence integration

Base c5f15f6, branch feat/computer-job-intelligence. Research and selected
architecture in [[Computer Job and Intelligence Research]].

## Contributor reconciliation
Batch 08 assignments at 0619975; Dot/Muse worktrees from c5f15f6.
Batch 07 all 20 files received, Dot own ee3f7ab integrated cadd3b8,
Muse own d83e946 integrated ead2840. Each contributor reports ten
modules/20 focused standalone test passes. Retained, not all wired.
Codex cumulative integration fd53af7 (54d843a,65c3847,123474c,bfcd82a,
e4e9744 and handoff) ported via cumulative patch from ac6f6a2; only
storage readiness catalog conflicted. Kept current 67 core components,
added separate 10-table backend readiness fence (one overlap local MCP),
preserved dashboard refresh and all newer artifact features. New
project dependency table makes 68 core components. Backend migration
test removes only new component tables in a synthetic v11 DB, reopens
and verifies transcript and dashboard refresh registry survive.

## Computer
Authenticated native viewer and Node transport now actually integrated:
dedicated owner-only credential, exact request/action/agent receipt,
session separation, one controller, bounded PNG, one-shot request ledger,
unknown failure invalidation, exclusive takeover. No provider token reuse.
Updated scripts/qa-session-bridge.py to exercise actual authenticated
Playwright using the already listening documented loopback worker.
Temporary bridge launched and stopped; missing/wrong credential rejected,
exact start replay and changed request binding rejected, two separate
contexts, cross-agent/capacity rejection, ordered frames, human takeover,
fixed human click, release, owned cleanup verified. No secrets/handles
printed, no actual website visited. Evidence authenticated-browser-smoke.log
and authenticated-bridge.log. This is actual synthetic acceptance,
not native GUI click acceptance or independent sandbox/egress proof.
Normal Docker socket access remains unavailable (current process lacks
docker group); no permission or infrastructure change. Real-site
navigation, dedicated persistent website profiles, real transfers and
real-site takeover acceptance remain disabled/pending.

## Job Buddy
Integrated Codex ATS backend in actual Store and Library workflow.
Completed approved bundled fixture detection, exact pinned candidate,
resume version/source/destination/field revision, original resume bytes
digest/length, explicit grounded fixture name and literal supported
experience option, user-confirmed fixture review. Native preview ->
save manifest -> separate approval -> consume once for local validation.
Durable list shows exact saved answers and proof plus local receipt.
No actual browser entry of candidate facts, no file upload or employer
submission. Fixture receipt explicitly external_submission=false.
Cross-owner/stale/duplicate/changed original tests pass. Real ATS
field detection, grounded live fill, reviewed file transfer and verified
employer receipt remain open; do not label fixture validated as submitted.

## Personal intelligence
Persistent same-agent project prerequisites, existing bounded acyclic
graph validator (up to 12 involved projects, not all 32 registry slots),
exact project and edge snapshots, explicit add/remove, unresolved
readiness displayed in Goals. Completion is explicit and advisory,
no automatic dispatch or cross-agent data transfer.
Codex paired benchmark store connected to Goals: 1–6 reviewed cases
per native create, durable rubric text and digest, exact skill version
and paired context, individually approved baseline and assisted runs.
Owner reviews actual completed output, supplies 0–10000 basis point
score and rationale; backend binds result digest and rubric, no automatic
promotion. Legacy hash-only rubric visible but not scorable through UI.
No live model evaluation, no independent improvement demonstrated;
actual provider/model match still needs acceptance. Existing memory
and preferred skill controls unchanged; no new silent memory injection.

## Worker and connector integration
Codex durable worker leases, cancellation, unknown quarantine and
reconciliation ported. Native Activity now lets owner review unknown
run, enter stop evidence and explicitly confirm capacity release;
cannot reconcile locally active stream, unknown historical result stays
unknown, fresh review required for further work. Heartbeat writes
throttled per active pending stream to every 2s (previously on each
poll); final transaction still checks authority. No background daemon.
Read-only OAuth connector backend ported; native registered provider
configuration/consent flow and live account acceptance remain pending.
No live OAuth or external service calls; provider settings unchanged.

## Evidence
All-target locked offline compile clean; combined focused 42/42 pass,
341 not selected, 383 discovered (not full suite). Earlier 24/24 port,
18/18 ATS selection, 41/41 final before migration/reconciliation overlap.
Initial new project link restart test used Store::open without restoring
persistent application state; corrected to State::from_store and reran.
17/17 Node auth/transport/session tests and actual authenticated synthetic
Playwright smoke passed. Evidence SSD /run/media/gypsy/frr/tara-build/
evidence/computer-job-intelligence, reconciled-check.log,
reconciled-tests.log, node-tests.log, authenticated-browser-smoke.log.
Full regression, native visual acceptance, live provider, external ATS,
persistent profiles and independent release review outstanding.
Root ~4.4GiB available (99% used); builds on secondary SSD. No push/merge.
Release HOLD.
