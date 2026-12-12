# Gmail, named recurrence and background supervision

Base f3829fe, branch feat/gmail-recurring-worker. Ported committed
Codex f239907 (local ATS + foreground Gmail) without replacing lead
Pango/Cairo PDF or Jiff implementation. Codex continues on its separate
worktree; later PDF changes and uncommitted work not imported. No new
dependencies or paid services in this slice.

## Gmail

Official desktop OAuth PKCE/S256 and random loopback callback, exact
gmail.metadata scope; only users/me/profile emailAddress projection
implemented. No message list/body/send or agent grants. Client and
token bytes never logged, tokens in zeroizing types, fixed Google HTTPS
destinations with no proxy/redirect. Private 0600 token file under
~/.config/tara/connector-secrets (0700), atomic save; local process lock
serializes consent/verify/refresh/revoke. Owner-only plaintext file,
not OS keyring or encrypted vault; broader vault integration remains.
Refresh permits omitted scope only with previously exact metadata
grant, rejects widening. Callback read deadline bounds slow requests.
No automatic refresh or widening, no model visibility.
Native Connectors displays foreground command instructions, not a fake
connected status; interactive native connection and per-agent read
permissions remain open.

Executable on SSD:
 /run/media/gypsy/frr/tara-build/target-integration/debug/muse-inspired
Commands --gmail-profile-check-config, --gmail-profile-consent,
--gmail-profile-status, --gmail-profile-verify, --gmail-profile-refresh,
--gmail-profile-revoke. Explicit verify/refresh/revoke may contact
Google; status is local grant presence/expiry only. Provider revocation
must succeed before local grant removal. Testing refresh tokens may
expire in seven days; require user re-consent.

Actual config validation passed without printing credentials. Actual
consent launched in user's normal browser, bounded by 45s acceptance
wrapper; no callback completed and exit 124. No saved Gmail grant,
no profile data/messages retrieved, no connected status claimed.
Owner may run the consent command interactively, complete Google's
consent and then run verify. Never ask for secret or authorization code.
The expired callback tab should be closed before retry.
Sources: https://developers.google.com/identity/protocols/oauth2/native-app
https://developers.google.com/identity/protocols/oauth2
https://developers.google.com/workspace/gmail/api/guides/configure-mcp-server

## Named recurrence

Calendar task mode now supports first local YYYY-MM-DD HH:MM and
second line daily forever or weekly forever; zone specification
America/Chicago;earlier;skip or later;skip. Explicit gap skip and fold
choice required; finite batch still supports reject. Persistent
zoned_schedule_rules stores reviewed anchor, zone and day cadence,
one schedule row, no up-front expansion. Jiff resolves next occurrence
in wall-clock time, jumps over elapsed days after downtime and bounds
search, supports through year 2100. Revalidate exact reviewed first
occurrence; if timezone data changes current occurrence, pause rather
than silently reinterpret. Coalesce missed occurrences, no duplicate
pending review; unknown previous run pauses until reconciliation.
Pause/resume/cancel work; interval edit rejected for named rule
(cancel/recreate to change). One fresh approval per due task; no
automatic tool execution. Finite briefings remain supported; indefinite
local briefing-specific policy not implemented. Routine history retained;
existing workspace quotas and supported time range still apply.

Fix migration early-return readiness: new local ATS tables, named
calendar columns and rule table checked before skipping migration.
Synthetic v11 upgrade drops those components and reopens preserving
existing transcript and local data registries.

## Supervision

Existing --scheduler-worker [--once] extends local proposal processing
with one due local briefing and one dashboard refresh per poll, expiry
and cancellation reconciliation without claiming approved actions.
Shared runs::recover_expired_in preserves existing unknown and plan
transitions. Workspace pause respected; recovery continues while paused.
Idle read check before maintenance write, immediate transactions for
due processing. No headless provider/tool execution; no unattended
external dispatch. Stop on non-busy storage errors so supervisor can
restart; busy continues bounded retries per poll.

packaging/systemd/tara-proposal-worker.service is an opt-in user unit
template. Expects owner-selected existing absolute DB path in
~/.config/tara/proposal-worker.env (STILLROOM_DB_PATH), executable
installed explicitly as ~/.local/bin/tara. Restart on failure (5s),
bounded restart bursts, no-new-privileges, private temp, umask 0077,
AF_UNIX restriction where systemd supports it. Not installed/enabled
against actual personal DB. No linger, daemon reload or permission change
performed. Actual transient systemd-run --user --wait --collect tests
on disposable synthetic databases passed, 59ms each, observed peak
30M and 12.6M; latter retained an approved operation untouched and
created exactly one awaiting review. Both units ended and collected.
No long-running restart/crash acceptance or external execution claim.

## Stagehand and official Rust MCP SDK evaluation

Reviewed primary upstream docs 2026-12-12. Stagehand v4 local Chrome
can reuse browser infrastructure, natural-language observe/extract/act
need a configured model. Its extension and browser ownership behavior
must be evaluated inside current restricted context; no use of
autonomous act/run as approval bypass. Keep Playwright for deterministic
ATS actions. Optional read-only observation/extraction prototype only,
synthetic fields, compare correctness/latency/model calls; no measured
benefit yet, no model calls/installation performed.
https://www.stagehand.dev/blog/what-is-stagehand
https://www.stagehand.dev/blog/changelog-stagehand-4-4

Official Rust rmcp current upstream v3 supports 2025-11-25 and
2026-07-28 Streamable HTTP revisions, typed client/server and OAuth.
Candidate for future interoperability, absent in current cache.
Keep current bounded pagination and exact review for working loopback
tools; evaluate separately using explicit version pin, no-proxy,
no-redirect custom transport, bounded body/SSE, session and replay tests,
no automatic retry/dispatch after reconnect. No SDK build/install or
measured speed claim in this slice. No cloud subscription necessary,
model inference remains separate.
https://github.com/modelcontextprotocol/rust-sdk
https://github.com/modelcontextprotocol/rust-sdk/releases

## Local ATS port

Committed Codex local-only reviewed transfer/submission runtime ported,
default disabled. Its actual fixture acceptance evidence documented in
[[Owner Ready Backend Acceptance]]: original-byte upload, verified
synthetic receipts, withheld completion/unknown reconciliation, no
duplicate claims. Lead reran 21 Node tests and Rust claim fence tests,
not actual browser submission again. Initial Codex receipt-length
verification error retained in its evidence, not retried.
Native Job Buddy still uses older manifest cards; connect reviewed
local ATS commands before ordinary use. Real employers disabled.

## Evidence

SSD evidence/gmail-recurring-worker: final-check.log clean, final-tests.log
36/36 passed, 356 skipped (392 discovered), node-tests.log 21/21,
build.log executable built, gmail-config-check.log, gmail-live-consent.log
(timeout), systemd-smoke.log and systemd-approved-smoke.log.
Initial test-only compile mistakes (wrong Awaiting enum and private
test helper) fixed, final focused selection passed. No full regression,
native visual review, live Gmail profile completion, indefinite
briefing policy or installed production daemon. Release HOLD.
