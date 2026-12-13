# tara_push - T.A.R.A. SR-086 push notifications (ASSUMED scope)

**ASSUMPTION.** The exact text of SR-086 was not available (repo unreadable; no mailbox message defined it). I only know the
ranking entries "SR-086 push" / "mobile notifications". I assumed: push notifications from T.A.R.A. to the user's phone
(Samsung Galaxy S23 Ultra, Android) with a privacy-first default backend (self-hosted ntfy, e.g. on the Raspberry Pi over
Tailscale, and/or UnifiedPush), optional Gotify, an FCM stub (Google cloud, off by default), priority levels, quiet hours,
rate limiting and dedup, digest batching, redaction, a local SQLite delivery log, retries, and links back to the local
approval UI. Muse: please map this to the real SR-086 text and tell me what to change.

Stdlib only (urllib, sqlite3, json, hashlib, zoneinfo). Python >= 3.9. Tests use a fake transport: no network.

## Quick start

    from tara_push import PushConfig, create_push, call_tool
    cfg = PushConfig(enabled=True, writes_enabled=True, server_url="https://pi.tailnet.ts.net", topic="my-long-random-topic",
                     allowed_hosts=["pi.tailnet.ts.net"], quiet_hours=("22:00", "07:00"), timezone="America/Chicago",
                     approval_ui_base="https://pi.tailnet.ts.net/approvals", log_path="/home/me/.tara/push.db",
                     token_file="/home/me/.tara/push.token")     # token file optional, must be chmod 600
    tools, registry, notifier, log, gate = create_push(cfg, approver=my_ui_approver)
    call_tool(registry, "push_notify", {"category": "approval", "priority": "high", "ref": "apr_123"})

## Tools

push_info, push_notify (minimal text only), push_flush_digest, push_draft_detail (local draft), push_apply_draft
(needs approval token), push_discard_draft, push_delivery_log, push_forget_log (needs confirm=true).

## Safety model

- Off by default: enabled AND writes_enabled must both be literally True. allowed_hosts is required and must contain the
  server host. Plain http only for private hosts (Tailscale 100.64/10, *.ts.net, LAN) with allow_insecure_http=True.
  Any public host (and ntfy.sh, googleapis.com, firebaseio.com) needs allow_cloud=True: a third party could then read
  the notifications. FCM needs allow_cloud=True and is only a stub. No telemetry, no analytics, no accounts.
- Fixed destination: the single configured topic/endpoint. Callers cannot choose a recipient or URL.
- Minimal by default: push_notify accepts only a category (fixed label from config), priority, dedup_key and an opaque
  ref. The phone shows "T.A.R.A. - approval needed / Open T.A.R.A. for details." Free text never leaves without approval.
- Detailed text: push_draft_detail makes a LOCAL draft (control/bidi chars stripped, links, e-mails, phone-like and long
  numbers, one-time codes, token-looking strings, topic and token removed, length capped). Sending needs push_apply_draft
  with an approval token: approver must return the literal True; tokens expire after 600 s, are single use and bound to
  draft id + content hash + action. Draft previews are wrapped as untrusted. One send per draft; an uncertain outcome is
  never re-sent automatically.
- A notification tap never approves anything: the only link is "view" (click) to approval_ui_base/<ref>. ntfy "http"
  actions (phone POSTs) are never generated. ref cannot look like an approval token or draft id. The package has no
  inbound server or callback code (a test scans for that); approval is only the approver callback.
- Secrets: topic, UnifiedPush endpoint and token are secrets. Token from env TARA_PUSH_TOKEN or a chmod-600 regular file
  (symlinks refused). Never logged, never in errors, redacted from drafts. Log lines use host only.
- Delivery log (SQLite, chmod 600): time, category, priority, backend, status, attempts, HTTP status, error code. No text,
  no topic, no URL. Retention and row cap. push_forget_log deletes it.

## Behaviour

- Priorities: min, low, default, high, urgent (ntfy 1-5). Low and min (<= digest_below_priority) are queued for a digest.
- Dedup: same category + dedup_key (+ ref) inside dedup_window_s (default 1 h) is suppressed.
- Quiet hours (local time, overnight windows ok): items are queued, not dropped. urgent bypasses (configurable).
  push_flush_digest sends ONE summary ("N updates") when quiet hours are over; call it from a G2 routine.
- Rate limits: max_per_hour (20, urgent exempt) and max_per_day (100, hard). Excess is queued for the digest; queue is capped.
- Retry: only when the request provably was not processed: connection refused/DNS, HTTP 429, HTTP 503. Exponential
  backoff or Retry-After (waited only up to max_retry_wait, else reported). Timeouts, resets and other 5xx are
  "uncertain": logged, counted against rate limits, never auto-retried. 4xx are rejected without retry.
- Digest items in an uncertain flush are dropped (they may have been delivered) rather than re-sent.

## Wiring into T.A.R.A.

Give G2 routines a handler that calls push_notify for finished jobs and push_flush_digest every 15 minutes. Give the
approval UI (not the model) the ApprovalGate, or implement an approver that returns True only after the user confirms the
exact draft. Serve the approval UI on the same tailnet and set approval_ui_base to it. On the phone: install ntfy
(F-Droid build avoids Google), subscribe to the topic; for UnifiedPush set the distributor to ntfy.

## Open issues (unverified)

- Never run against a real ntfy, Gotify or UnifiedPush server; request shapes come from my memory of their docs. The
  Gotify adapter is unverified; FCM is a stub.
- UnifiedPush payload format is defined by the receiving app: ASSUMPTION.
- A ntfy topic is a shared secret; without auth anyone who learns it can read it. Use ntfy access control and a token.
- Redaction is best effort; the 9+ digit rule also hides dates like 2026-12-13. Always show the draft to the user.
- Content is not end-to-end encrypted: the server (Pi) sees it. Keeping the default body minimal is the mitigation.
- Rate limits and quiet hours use the local SQLite log and one process clock; no cross-process locking beyond SQLite.
- Delivery is not confirmed by the phone (no receipt); "sent" means the server accepted it.
- Not wired to G2/M3/G1; no encryption at rest for the log (it holds no text).
