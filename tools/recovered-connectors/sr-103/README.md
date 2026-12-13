# tara_rcs - T.A.R.A. SR-103 RCS connector (ASSUMED SCOPE)

!! ASSUMPTION !! The exact text of SR-103 is NOT known to me (repo unreadable; the only wording I have is the title
"SR-103 RCS"). I ASSUMED the scope below. Muse: please map it to the real SR-103 text and tell me what to change.
I claim no other requirement IDs.

## Up-front constraint: there is no "send RCS as me from my own phone" API
No public, supported API lets a personal app send (or read) RCS as the user from their own phone number. Google
Messages exposes none to third-party apps, and the user's phone (Samsung Galaxy S23 Ultra, Android) is no exception.
The only sanctioned route is **Google RCS Business Messaging (RBM)**: a *brand agent* sends messages to people. That
needs:
1. a registered brand and agent in Google's RBM console,
2. the agent **launched**, which includes carrier approval (per carrier, can take days or weeks; ESTIMATE),
3. each recipient's **opt-in** (and honouring opt-out).
Until launch, only invited **testers** can receive from the agent (this is how a developer tries it on their own phone).
Driving the Messages app by accessibility automation or a reverse-engineered client would break Terms of Service and
hand a bot control of real conversations, so it is NOT built. `tara_rcs.AndroidCompanion` is an interface stub whose
methods raise `FeatureDisabled` with that reason.

## Assumed scope (what it does; stdlib only, Python >= 3.9)
- **RBM adapter** (rbm.py): fixed endpoint table (GET capability, POST agentMessages, POST testers), https only,
  no redirects, 429 + Retry-After honoured, 5xx/network on writes = outcome UNKNOWN and never auto-retried.
- **Service-account token provider** (auth.py): OAuth2 JWT-bearer flow. The package never reads a private key: RS256
  signing is an injected callable (you wire in your own signer). Or pass any callable that returns an access token
  (env var / chmod-600 file providers included).
- **Content** (content.py): text, suggested replies, open-URL and dial actions, standalone rich card. Limits validated
  locally. URLs (media and link actions) must be https on an allow-listed host (empty list = no URLs at all).
- **Capability check** (tools.py): is this number reachable via RCS for the agent? Cached; local rate limit.
- **Tester invites**: draft + approval; Google sends the person an invitation to accept on their phone.
- **Inbound webhook** (webhook.py, server.py): signature verification (ASSUMPTION, see below), the verification
  handshake, dedupe by messageId in local SQLite, delivery/read events update outbound status, opt-out keywords.
- **Consent**: opt-in record with evidence text and expiry (default 365 days), opt-out honoured for ANY number
  (even not allow-listed), only an inbound START from that same number clears an opt-out.
- **SMS fallback**: OFF by default; needs its own switch, an injected provider (none shipped), is chosen per draft,
  shown in the approval preview, and only used after a *definite* "not reachable via RCS" answer (never after an
  uncertain failure, so no double sends).
- **Android companion**: typed refusal only (see above).

## Safety model (same pattern as SR-104/SR-120)
- Off by default: enabled, writes_enabled, sms_fallback_enabled must each be literal True.
- allowed_numbers is fail-closed (empty = nobody). allowed_url_hosts starts empty.
- Every send / invite / opt-in record is a **local draft** with a SHA-256 content hash (the hash covers the exact
  recipient, agent id, message id and content). It applies only if the approver returns literal True. The reference
  ApprovalGate tokens are bound to draft id + hash + action, expire after 600 s, are single-use and are not consumed
  by a mismatching attempt. Recording an opt-in also needs approval so consent cannot be invented by the model.
- A send needs: switches on, number allow-listed, current opt-in on record, no opt-out, approval, and rate limits
  (per minute, per recipient per day, per day; separate caps for capability checks and tester invites).
- Consent and allow-list are checked at draft time AND again at apply time.
- Uncertain write outcomes (5xx, network error, reply without a message name) mark the draft "unknown": never
  auto-retried, apply refused until a human checks. Only 429 (request not processed) is retried.
- Inbound content is wrapped {"untrusted": true, ...}, invisible/bidi characters stripped, sizes capped; files are
  never downloaded; locations are not stored.
- Tokens, signatures, keys, e-mails and phone numbers are redacted from logs and error text; logs mask numbers.
- Webhook server binds 127.0.0.1, never logs request lines, caps body size, rate-limits, fails closed with no secret.
- No telemetry, no analytics.

## Privacy: where data leaves the device
- Phone numbers and message content go to **Google (RBM)** and the carriers; capability checks send the number to
  Google. Messages are **not** end-to-end encrypted in RBM.
- The inbound webhook must be reachable from Google over public HTTPS (no TLS here: use a proxy or tunnel you
  control). That exposes an endpoint.
- Local SQLite is clear text (no encryption at rest). Default retention 90 days.
- If you wire in an SMS provider, text and number also go to it.

## Webhook assumptions to confirm (unverified live)
- Signature: header X-Goog-Signature = base64(HMAC-SHA512(secret, payload)); payload = raw body (signature_mode
  "body", default) or the message.data string ("data"). **Confirm the exact scheme in Google's RBM webhook docs.**
- Envelope: Pub/Sub-style {"message": {"data": <base64 JSON>}} or a bare event object.
- Handshake: POST {"clientToken", "secret"} is answered with {"secret"}.
- Paths, query parameters (messageId, agentId, requestId), the testers body, 404 = not reachable, limits (text 3072,
  card title 200, description 2000, suggestion 25 chars, 11 suggestions per message, 4 per card) are from memory.

## Wiring into T.A.R.A.
```
import tara_rcs as r
cfg = r.RcsConfig(enabled=True, writes_enabled=False, agent_id="<your agent id>",
                  token_provider=my_token_provider,            # e.g. ServiceAccountTokenProvider(email, my_rs256_signer)
                  webhook_secret_provider=r.env_provider(name="TARA_RCS_WEBHOOK_SECRET"),
                  client_token_provider=r.env_provider(name="TARA_RCS_CLIENT_TOKEN"),
                  allowed_numbers=["+1555..."], approver=my_approver_ui)
store = r.MessageStore("rcs.db")
tools = r.RcsTools(cfg, store)
registry = r.build_tool_registry(tools)                        # 15 tools, all rcs_*
srv = r.serve(r.WebhookProcessor(cfg, store), "127.0.0.1", 8081)
```
Tests: `python3 -m unittest discover -s tests -t .` (also under `python3 -W error`). All mocked; one test class uses a
loopback-only HTTP server; a socket-blocking test proves the tools never open a socket.

## Open issues
- Real SR-103 text (see assumption). Which agent / brand / carriers, and who approves sends?
- Approver UI (ApprovalGate is a reference); G2 routines / G1 / M3 wiring.
- Webhook signature scheme and handshake unverified live; no live verification of any endpoint.
- RS256 signer is yours to inject (no crypto library in the stdlib core).
- No encryption at rest; drafts and rate limits are in memory (lost on restart).
- Overlap: M3 (Composio) and a future messaging hub may also route messages; Muse to decide ownership.
- No group chats, no agent-initiated read receipts / typing events, no calendar or location suggestions.
