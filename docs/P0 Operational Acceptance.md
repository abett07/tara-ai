# P0 operational acceptance — 2026-12-12

Base 6460b63, feat/p0-operational-acceptance. User requested completed
Batch 10 retention, Batch 11 assignments and P0 operational completion.
No mandatory paid service or new production dependencies. Release HOLD:
real external browser and employer acceptance and native Gmail reads remain
gated. Keep existing local-only proposal worker (no remote dispatch).

## Actual workspace migration and worker activation

Selected previously identified default ~/.local/share/stillroom/stillroom.sqlite3
for requested P0 activation. Verified owner-only regular file, v10,
quick_check and no open file/sidecar handles. SQLite online backup saved
outside Git under SSD evidence/p0-operational-acceptance/private-backup
(0700 directory, 0600 database, SHA-256 evidence). Applied previously
rehearsed migration using installed 6460b63. Exact original chat/message/
bot/profile/workspace item rows matched backup; v11 quick_check and
foreign_key_check passed. Unreceipted legacy approvals follow existing
cancel-not-replay migration. Configured explicit default workspace in
private proposal-worker.env, enabled and started existing systemd user unit.
ActiveState=active, UnitFileState=enabled; successful actual heartbeat.
No linger, external dispatch, provider execution or unconditional approval.
Normal stop: systemctl --user stop tara-proposal-worker.service.
Disable on login: systemctl --user disable --now tara-proposal-worker.service.
Backup contains private workspace data; do not share or commit.

## Batch 10

Dot source 1e9955c retained as 0bbd271, 22 standalone passes. Muse
source beb6a94 retained as 8384abf, 21 standalone passes. Ten files each.
All twenty compile in selected integrated regression; exact Gmail
metadata plan, temporary inbox projection, download quarantine and
download presentation contracts wired into production fixture paths.
Other modules remain test-only where actual authoritative evidence is
not yet available. Batch 11 twenty tasks 92–101 per contributor in
separate SSD worktrees; owner forwards prompts. No agents launched here.

## Gmail

Owner's existing standalone gmail.metadata grant verified again against
live Google profile API from new executable; no message retrieval and
no address/token printed. New native review/approve one-time local grant
move to selected agent. Stable private revision fingerprint (not displayed
or persisted), same standalone lock as CLI, exact owner and current
file checked before immediate DB transaction, workspace pause checked,
no scope widening. Normalize legacy binding and atomic no-replace rename
to agent-bound private filename, fsync directory. No duplicate token
copy. A filesystem/DB crash gap can leave an unbound private file;
fail closed, never automatically retry, manual reconciliation needed.
No actual grant move performed; synthetic wrong owner/stale/repeat
and successful one-time move tests passed. Separate native reviewed
profile or inbox read remains mandatory. Existing native inbox
uses Batch10 exact list and metadata GET parameter contract, at most
five messages, header/label/time only; temporary preview validated by
selected owner, no body or attachment. No real mailbox headers read.
Google docs: https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/list
https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/get

## Offline browser state and download

New fixed synthetic profile module and authenticated opt-in /profile-fixture
bridge endpoint (TARA_LOCAL_PROFILE_ENABLED=1 on both sides). Never a real
website or login. One current owner-local generation in SQLite; exact review,
single action claim, generation/revision/request binding, pause revision
fences, local revocation, unknown hold. Bridge new isolated offline context,
JS disabled, service workers blocked, all requests aborted and WebSockets
closed, accepts downloads only for fixed fixture action. Synthetic cookie
marker created from opaque generation; persisted generation reconstructs
only that fixed marker in a fresh context. No real cookie jar/credentials
stored. Verify actual Playwright storageState, then close context before
receipt. Unknown context creation/cleanup poisons executor; no auto replay.
Fixed known PDF via offline data URL downloaded using actual browser event
and bounded stream, exact name/601 bytes/SHA verified, remote download
deleted and context closed. Store bytes in owner-only SQLite quarantine;
no auto open or arbitrary host file path. Native user can separately choose
PDF export path, revalidate owner/bytes/hash and create new file (0600),
never overwrite. Quarantine retained. Max 32 downloads/256 actions per
owner. Native Computer panel explicit review, approval, revoke and export.
Actual browser test passed with DB reopen between create/restore/download,
exact exported file bytes, foreign-owner export refusal and overwrite
refusal. Temporary dedicated test bridge stopped. No live user profile
created or downloaded from personal sites. Existing ATS native local
upload and dual approval receipt retained. External DNS/IP/redirect/
subresource isolation, real persistent website logins and general file
transfers/real employer submissions still need scoped acceptance.
Do not use local marker proof to claim authenticated website profile.

## Evidence

SSD evidence/p0-operational-acceptance: workspace-migration.log,
private-backup, gmail-live-profile.log, hardened-check.log,
final-tests.log 64/64 (464 skipped, 528 discovered),
final-node-tests.log 23/23, final-profile-actual.log 1/1,
final-build.log. Earlier 17/17 Gmail and 9/9 profile selections overlap.
No full regression, real external navigation or native live mailbox read.
No push or merge. Batch 11 assignments in docs/assignments.
