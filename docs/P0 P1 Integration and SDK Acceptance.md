# P0/P1 integration and SDK acceptance

Base fd17643, branch feat/p0-p1-integration. User requests remaining
P0/P1 integration. Preserve native Rune, explicit approvals, local
storage and separate contributor ownership. No mandatory paid service.

## Gmail (P0)

Existing owner-authorized grant present, file mode 0600. Rebuilt lead
executable from current source and ran --gmail-profile-check-config,
--gmail-profile-status and --gmail-profile-verify. Actual Google
profile verification succeeded; no message access, no account identifier
or token printed. Consent gate for profile is now passed. Native
connector actions and reviewed inbox retrieval still need integration:
Codex owner-ready branch remains at 0940312 with uncommitted
gmail_native.rs, local_ats_native.rs, foreground_worker.rs and
related shared files at inspection. Do not port uncommitted work or
duplicate its active tasks. Current grant metadata scope and testing
expiry restrictions unchanged. No claim of complete Gmail client.

## Computer / Job Buddy (P0)

Existing local ATS runtime and Codex synthetic actual upload and
submission evidence remain retained. No new real-site or applicant-data
transfer performed. Native local ATS actions and review controls are
being edited in separate Codex worktree, not yet committed. Persistent
authenticated browser profiles, approved external navigation and
general file transfers still need verified isolation and implementation.
Do not turn an isolated fixture success into arbitrary website permission.

## Worker supervision (P0)

Additive scheduler_presence (71 component readiness catalog) stores
last successful continuous poll and process ID, heartbeat at most
once per 10s. Native Activity shows recent <=20s or stale/unknown
evidence, never claims process liveness from old row. Existing pause
and run approval fences unchanged. Headless open rejects missing,
non-absolute, non-regular, non-private, cross-owner, linked or legacy
workspace. No unattended v10 migration. Current foreground app may
upgrade explicitly. New recurring tables migrate with normal v11
component readiness checks.

Actual transient systemd restart acceptance: disposable synthetic v11
DB, continuous worker started, killed its main process, systemd
restarted once; new process heartbeat matched MainPID, prior approved
operation retained, exactly one awaiting review and one occurrence,
no task execution. Test unit stopped/collected. Unit template requires
explicit private proposal-worker.env and has bounded restart policy,
AF_UNIX restriction, no-new-privileges, private tmp. Configure script
validates an absolute owned private current v11 DB, creates env 0600
without overwriting. Tested create-only and legacy rejection.
Default existing ~/.local/share/stillroom/stillroom.sqlite3 is v10,
quick_check OK, no scheduled_proposals; do not silently migrate it
or choose it as the worker target. Install unit and pinned executable
only, keep disabled until owner selects a current v11 workspace.
Status/start/stop via systemctl --user, no unattended external actions.

## Proactive intelligence (P1)

Indefinite named daily/weekly local briefing policy now supported in
existing calendar mode. recurring_local_briefings stores exact owner,
chat, immutable rule, next due/offset/label, status, latest snapshot,
actual generated time, last due and delivery count. Explicit latest-only
policy shown before save: no indefinite accumulated snapshots. Max 32
policies per agent including cancelled; same exact rule unique.
Transaction validates owner/rule and reviewed UTC due, generates local
project summary, advances next wall-clock occurrence atomically,
coalesces missed dates. Pause on timezone mismatch or invalid next
date, cancel stale exact snapshot rejected; cancellation retains latest.
No external retrieval, model inference or execution. Existing finite
briefings unaffected. Briefings include unresolved same-agent project
prerequisites, bounded items and safe UTF-8 truncation. App refresh
notices headless-generated snapshots. Long-term automatic learning and
cross-agent coordination still need native acceptance; no invented
benchmark scores.

## Batch 09 (P1)

Retained Dot 27bd711 (source branch 0769470) and Muse 0d306a9
(source branch 077f6bf), 10 files each, 20 reported standalone passes
each. All 20 now compiled/tested together with actual sibling modules
in application regression; only routine_occurrence_identity and
zoned_occurrence_policy wired into production named schedule/briefing
validation. Other new contracts are test-only pending authoritative
runtime bindings; no fake identities or duplicate approval mechanisms.
No new batch assigned.

## Stagehand functional probe (P1)

Official @browserbasehq/stagehand 4.4.0, MIT, Node >=22.18;
downloaded pinned npm package and installed isolated SSD evaluation
with lifecycle scripts disabled, lockfile retained, import passed.
Dedicated disposable network-none container with existing Playwright
image, seccomp/AppArmor, no-new-privileges, nonroot user, cap drop,
no host profile/secrets, read-only root and synthetic data page.
Initial disposable home/crashpad issue corrected; /proc renderer
inspection unavailable; built-in chrome://sandbox actual status
confirmed PID/network namespace and seccomp Yes for Playwright.
Fixed whitespace in assertion. Playwright synthetic field test
passed on single runs 104 and 93 ms (not statistical benchmark).
Stagehand localBrowser.launch and Stagehand.create attached without
model; locator.text_content timed out at internal sandbox page.
No Stagehand sandbox/fixture acceptance or comparative speed claim.
No weakening, no external sites, no model call, no persistent container.
Decision: retain Playwright production; Stagehand optional only after
independent sandbox-aware observation acceptance. Reproducible source
and lockfile research/sdk-probes/stagehand.

## Official Rust MCP SDK (P1)

rmcp 3.13.0 Apache-2.0 retrieved from crates.io and compiled in separate
SSD Rust project; no production Cargo dependency changes. SDK source
review found default expired-session reinitialization/replay enabled,
default redirect behavior, typed Tool projection dropping unknown
wire fields, and higher-level follow-up flows. Prototype uses explicit
2025-11-25 initialize, supplied reqwest no_proxy/no_redirect client,
one ordinary request at a time, 256 KiB JSON/SSE limits, no error
diagnostic body, NeverRetry, reinit_on_expired_session(false),
call_tool_once. Four actual IPv4 loopback mock tests passed:
success, HTTP 404 expired, 307 redirect, oversized result; one call
each, one initialize, zero redirected requests. Demonstrated typed
roundtrip loses unknown wire extension; preserve raw exact reviewed
definition and durable receipt fences. No external tool action.
Production SDK adoption not yet done, separate probe source and
lockfile in research/sdk-probes/rmcp.
References checked 2026-12-12:
https://github.com/modelcontextprotocol/rust-sdk
https://github.com/modelcontextprotocol/rust-sdk/releases
https://github.com/browserbase/stagehand
https://github.com/browserbase/stagehand/blob/main/packages/docs/v4/configuration/browser.mdx

## Verification

SSD evidence/p0-p1-integration. All-target locked offline checks clean.
Final selected Batch09/calendar/worker regression 55/55, 402 skipped,
457 discovered. Earlier combined 30/30 (368 skipped) included Gmail,
ATS and MCP; not additive total. Actual Gmail profile verified,
rmcp 4/4 mock transport, actual supervised restart passed. Stagehand
not accepted. Initial prototype NeverRetry constructor compile issue
corrected; separate SDK build warning removed from retained source.
No full regression, native settled visual or independent certification,
real employer submission, no push/merge. Release HOLD.
