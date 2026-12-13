# tara_whatsapp - T.A.R.A. SR-104 WhatsApp connector (ASSUMED SCOPE)

!! ASSUMPTION !! The exact text of SR-104 is NOT known to me (repo unreadable; no mailbox message defined it).
I only have the ranking entry "104 WhatsApp", flagged "business verification, ToS". I ASSUMED this scope: a connector
for the OFFICIAL WhatsApp Business Cloud API only (Meta Graph API, phone-number-id, system-user token from env).
Muse: please map this to the real SR-104 text and tell me what to change. I claim no other requirement IDs.

## Why only the official API
Unofficial web-client libraries (WhatsApp Web automation, reverse-engineered clients) violate WhatsApp's Terms of
Service and risk a permanent ban of the number. This package contains none and cannot read personal WhatsApp chats.
It only works for a WhatsApp *Business* number registered with Meta's Cloud API.

## What it does (stdlib only, Python >= 3.9)
- Receive: stdlib http.server handler. GET = verify-token challenge; POST = events with X-Hub-Signature-256
  (HMAC-SHA256 of the raw body, app secret, constant-time compare, checked BEFORE parsing; no secret = reject all).
- Store: inbound/outbound messages in local SQLite (dedup by wamid, caps, retention). Locations and contact cards
  are NOT stored (placeholder only).
- Read: list conversations, read a conversation, local search, 24 h window status, opt-out list, template list.
- Send: text or template replies ONLY as a local draft + approval-gated apply. Text only while the 24-hour
  customer-service window is open (checked at draft time AND again at send time); outside it only an approved,
  allow-listed template.
- Opt-out: exact keyword match (STOP, UNSUBSCRIBE, CANCEL, END, QUIT, ...) records an opt-out, honoured even for
  numbers not on the allow-list; opted-out numbers cannot be drafted to or sent to. Only an inbound START from
  that same number clears it (no tool lets the model clear it). Delivery error 131050 also records one (unverified).
- Media download: OFF by default (separate switch + directory + type/size allow-list + checksum).
- Rate limits: outbound per minute / per recipient per day / per day; inbound webhook per minute.

## Safety model
- Off by default: enabled, writes_enabled, media_download_enabled must each be literal True.
- allowed_numbers (fail closed: empty = nobody), allowed_templates, allow-listed Graph endpoints only (no
  template create/delete, no phone-number/registration/WABA admin), only graph.facebook.com, no redirects.
- Approval: approver(draft_id, approval, preview) must return literal True. Reference ApprovalGate: tokens bound to
  draft id + content hash + action, expire after 600 s, single-use, not consumed by a mismatch. The model never sees grant().
- Uncertain writes (5xx, network error, missing message id) mark the draft "unknown" and are NEVER auto-retried.
  429 is retried (request was not processed).
- All inbound content is wrapped {"untrusted": true, ...}; invisible characters stripped; sizes capped.
- Secrets only from env or chmod-600 file providers; never logged; errors redact tokens, signatures, phone numbers.
- No telemetry, no analytics, no outbound call except Meta Graph (and Meta's media CDN when media is enabled).
- Webhook binds 127.0.0.1 by default and never logs request lines (they contain the verify token).

## FLAGS you must know
1. PRIVACY TRADE-OFF: every message passes through Meta's cloud and WhatsApp servers; Meta also sees metadata.
   Local storage here is clear text (no encryption at rest); the end-to-end encryption of normal WhatsApp does not
   apply to the Cloud API. Use only for conversations you accept that for.
2. BUSINESS VERIFICATION: a Meta Business account and WhatsApp Business Account are needed; display name approval
   and business verification may be required for higher limits/features. Requirements UNVERIFIED by me.
3. PRICING: per-conversation / per-message pricing may apply, depending on category and country. UNVERIFIED.
4. EXPOSURE: Meta needs a public HTTPS URL for the webhook. This package does no TLS: use a reverse proxy or tunnel
   you control. That exposes an endpoint; the HMAC check is the only gate, so keep the app secret safe.
5. All endpoint paths, payload shapes, error codes (131047, 131050, 130429, 80007, ...), the media host list, and
   the 24 h window rule are from memory of Meta's docs and are UNVERIFIED against a live account (no live calls made).

## Wiring into T.A.R.A.
```python
from tara_whatsapp import *
cfg = WhatsAppConfig.from_env(allowed_numbers=["+15551230001"], allowed_templates=["order_update"],
                              db_path="/path/wa.sqlite", approver=my_ui_approver)   # TARA_WHATSAPP_ENABLED=1
store = MessageStore(cfg.db_path, max_messages=cfg.max_messages_stored, retention_days=cfg.retention_days)
tools = WhatsAppTools(cfg, store)
registry = build_tool_registry(tools)            # dict of tool specs; call_tool(registry, name, args)
proc = WebhookProcessor(cfg, store)
srv = serve(proc, "127.0.0.1", 8080); srv.serve_forever()   # behind your HTTPS proxy
```
Env: TARA_WHATSAPP_ENABLED, _WRITES, _MEDIA (=1), _PHONE_NUMBER_ID, _WABA_ID, and secrets _TOKEN, _APP_SECRET,
_VERIFY_TOKEN (or file_provider(path) with chmod 600). Tests: python3 -W error -m unittest discover -s tests -t .

## Open issues
- Real SR-104 text; which number/account; allow-list management UI; approver UI (ApprovalGate is a reference only).
- Not wired to G2 routines (e.g. notify on new message) or G1/M3 packages; no integration tests against a live account.
- No encryption at rest; no delivery of interactive/list/button messages; no group chats; no inbound media auto-fetch.
- Template body text is not previewed or checked against the parameters; template approval status is not enforced at draft time (only at Meta).
- Draft/approval/rate-limit state is in memory (lost on restart); apply holds a lock while the approver runs.
- Meta limits (per-user pacing, tier limits) are not modelled beyond the local caps.
