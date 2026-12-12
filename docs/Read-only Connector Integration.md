# Read-only connector backend integration

Official GitHub device OAuth is the first narrow connector. Foreground caller
must obtain explicit owner consent for a registered client ID before Device::begin.
The caller presents the fixed GitHub verification URL/user code to the user;
no credentials are requested by TARA. Poll is one bounded call at a time, observes
interval/slow-down/expiry, supports cancellation, and closes on uncertain network
outcome. No automatic authorization restart, paid provider or credential reuse.

Only a no-scope OAuth token is accepted; broader existing grants are refused.
The only executable capability is fixed GET https://api.github.com/user, API
version 2026-03-10, returning a projection of ID/login. Actual X-OAuth-Scopes is
checked on every response. No supplied endpoint, private repository, write, upload
or pagination. TLS-only fixed official hosts, no redirects or environment proxy,
15-second requests and 64-KiB response bounds. Tokens/device secrets are private
non-Debug/non-Serialize transient types, zeroized, never written to SQLite/files.
Refresh is deliberately absent: expired sessions require explicit new OAuth.

Store methods register/list grants, preview/propose/approve/execute reads, retrieve
results, recover expiry and revoke. Exact owner/grant revision/session binding,
capability, disclosure and endpoint are checked transactionally. Claim is consumed
before I/O; a second worker cannot execute it. Deadline expiry, network uncertainty,
pause or revocation races become unknown without replay. A crash leaves a durable
consumed claim; explicit expiry recovery quarantines it. Foreground execution only;
no service, daemon or account request was started during development.

Revocation is LOCAL and durable, invalidating queued reviews and future reads.
It is not proof of provider-side token revocation. For remote revocation the owner
uses GitHub's normal https://github.com/settings/applications page. No client
secret is collected for revocation APIs. After restart, grant metadata alone
cannot execute: the matching transient Session is required. Reauthorization makes
a new binding; a revoked binding cannot be registered again.

Dot coordination boundary: read Batch 06 grant/status/action review and existing
capability/scope validators without editing the contributor checkout. Reused the
existing capability metadata validator. New connector_backend.rs/connector_oauth.rs
own backend tables and transport; no Dot filenames overlap. Dot's generic grant
validator requires a nonempty scope list, whereas this minimal GitHub OAuth grant
has no scopes. Do not invent a provider scope to fit that helper. Native integration
must display the explicit no-scope capability, and coordinate a no-scope grant
representation with Dot before using that generic validator. No agreement with
Dot or completed native connector UI integration is claimed.

Verification: focused tests cover no/broader scopes, fixed device URL, ownership,
exact action review, pause, binding, single use, known synthetic completion,
revocation race, expiry/no replay, restart and existing-v11 additive migration.
No live OAuth authorization, account lookup or provider-side revoke was tested.
Native consent/review UI and independently reviewed live acceptance remain gaps.
Existing official ChatGPT authentication implementation is unchanged.

Current sources verified 2026-12-12:
- https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps
- https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/scopes-for-oauth-apps
- https://docs.github.com/en/rest/users/users#get-the-authenticated-user

Stabilization also fixes the existing-v11 migration fast path to require all new
backend tables. Without this fix, earlier integration commits alone can skip
additive migrations on an already complete v11 workspace. Apply the cumulative
series. A run marked uncertain can no longer save an apparent successful result.

## Latest committed runtime policy
During implementation the lead advanced to 90636714741577789b09ed570c3b813bb77a1d5d.
Its only committed changes to runs/dispatch/provider runtime since 37237bd were
local MCP policy checks. Ported connector_policy.rs unchanged from that checkpoint
and its proposal/approval/dispatch checks and regression test, plus registered the
already existing scope validator. No lead project/document/dashboard code copied.
The fast path now checks nine new backend tables plus the ported policy independently of the existing core
component catalog, so the lead can preserve its expanded catalog when integrating.
Keep the lead's existing policy module declaration; do not register it twice.
