# Native fixture authentication and integration contract

Backend ownership is tools/browser/native-auth*, native-transport*, sessions.mjs and the
/session route in server.mjs on feat/browser-local-auth. Lead owns src/desktop_live.rs,
app/UI and storage. No native-client integration or infrastructure configuration is applied
by this checkpoint. The earlier safety-blocked lead command remains an unresolved
integration boundary. Review these changes before cherry-picking them.

## Transport

The existing 127.0.0.1:8767/session route now fails closed without an explicit
TARA_NATIVE_AUTH_FILE. This must point to a separate random 256-bit lowercase hex
credential file, exactly 64 bytes with an optional LF, owner-only 0600, one hard link,
inside an owner-only 0700 directory. The loader refuses symlinks at the named file
and directory, unexpected ownership, permissions, malformed content and changed identities.
It returns a bound timing-safe verifier. It does not generate or log credentials.
Native viewer authentication must never use provider, Playwright or website login material.
The server explicitly rejects a native credential equal to its Playwright transport secret,
including a copied value in a different private file.

The lead native client must supply POST /session, the exact Host 127.0.0.1:8767,
Content-Type application/json, Content-Length 1..8192, Connection close,
Authorization Bearer followed by the dedicated credential, and x-tara-request-id
containing 32 lowercase hex characters unique per deliberate action. An optional Accept
header is supported. Duplicate raw headers, browser Origin, forwarding, transfer encoding
and unknown headers/JSON fields are refused. Node body reading enforces declared length
and an 8192-byte ceiling. JSON is a plain object.

Body operations retain the existing exact fields:
- start has action and integer agent.
- capture adds handle and actor (agent or human).
- takeover, release, click and close have action, agent and handle.
- Handles are 64 lowercase hex capabilities bound to one agent. They are ephemeral.

A successful response includes receipt with random id, request ID, action, agent,
status completed and fixture_only true, plus the existing operation result.
A reserved request ID binds the full body. Repetition shares the original outcome;
changing its body is refused. Unknown outcomes remain consumed. The ledger is bounded
to 2048 requests for the bridge lifetime and refuses new requests at capacity. Completed
frame pixels are dropped; frame request IDs remain consumed and cannot replay. Receipts are
ephemeral, not durable evidence of an external action. Restart does not authorize replay.
Authentication happens before accessing the browser manager.

## Isolation and lifecycle

The session manager permits two fresh isolated contexts and one per agent. It disables
JavaScript, network, service workers and downloads and supplies empty browser storage.
All routed requests abort, and the fixed document has a restrictive CSP. No navigation,
keyboard entry, upload, download or arbitrary coordinates are accepted. Agent/human
ownership transitions reject overlapping operations; only human mode can perform the
transport's fixed inert click. Capture enforces PNG size and dimensions. Expiry and
shutdown close owned contexts, failures quarantine capacity, and unknown operations
invalidate the session. SIGINT/SIGTERM stop accepting new requests and close sessions.

## Focused evidence and remaining gates

Node behavioral tests cover credential permissions/links/malformed bytes, raw-header
and schema refusal, authentication ordering, receipt replay/binding, uncertain outcomes,
context isolation, takeover transitions, overlapping operations and cleanup. Evidence is
/run/media/gypsy/frr/tara-build/evidence/backend-20261212/browser-tests.log.
These tests use synthetic fake browsers. Server syntax was checked.

Real-site navigation remains disabled. OS network egress isolation, redirect and
subresource enforcement, actual remote-browser sandbox launch flags and independent
acceptance are unverified. Native credential provisioning, client receipt reconciliation
and actual authenticated bridge acceptance require lead integration. The backend does
not install a service, change infrastructure or create a login.

## Actual infrastructure verification blocker

A read-only check of the existing tara-local-infra definitions found Chromium
chromiumSandbox true, an internal desktop network, a separate loopback proxy, and
explicit seccomp/AppArmor settings. Source settings are not proof of runtime behavior.
docker compose ps --status running --services failed with permission denied connecting
to /var/run/docker.sock. No sudo, group/permission changes, service changes, credentials
inspection or container execution followed. Runtime sandbox and egress verification
therefore remain blocked. Public configuration hashes and the redacted result are at
tara-build/evidence/backend-20261212/browser-infra-boundary.json on the secondary SSD.
