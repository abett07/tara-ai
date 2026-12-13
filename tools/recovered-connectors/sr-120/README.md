# tara_outlook - T.A.R.A. SR-120 "Outlook" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-120 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). The only wording is Muse's candidate list entry "SR-120 Outlook". This package therefore
> implements an ASSUMED scope: **Outlook mail and calendar for the signed-in user through Microsoft Graph v1.0, using
> delegated OAuth supplied by a token provider.** Read-first: list/search/read mail (HTML converted to text then
> sanitized), threads, attachment metadata and size-capped download, calendar events, free/busy, delta sync. Writes are
> local drafts applied only after approval: create a message in Outlook Drafts (default), and - as SEPARATE approval-gated
> actions - send, reply, forward, create/update/RSVP events. Nobody is e-mailed or invited unless a separate
> "notify" action is approved. Muse: please map this to the real SR-120 text and tell us what to change (for example:
> shared mailboxes, rules, categories, Teams meeting links, personal vs work accounts, which approval UI). No other
> requirement IDs are claimed.

Stdlib-only core (Python >= 3.9). **No telemetry. No live call to Microsoft or any service was ever made**: every test
uses a fake transport, temp dirs and fake tokens (a test even patches sockets to prove the flows open none).

## Safety model (what is enforced in code, and tested)

* **Three switches, all off.** `enabled` (reads, local drafts), `writes_enabled` (approved writes that notify nobody), `sending_enabled`
  (approved actions that e-mail or notify OTHER people). Each must be the literal True.
* **Every write is a local draft first.** `mail_draft_*` / `calendar_draft_*` create an in-memory draft with the exact payload
  (recipients, subject, body, times) and its SHA-256; they never send. The only code that changes Outlook is
  `outlook_apply_draft` (module apply.py); a test scans the source to prove no other module can POST/PATCH.
* **One draft = one action.** create_outlook_draft, send_mail, send_reply, send_forward, create_event, create_event_notify,
  update_event, update_event_notify, rsvp, rsvp_notify. An approval for one cannot apply another.
* **Approver must return the literal True** (anything truthy is refused). Reference `ApprovalGate`: tokens are bound to draft id +
  content hash + action, expire after 600 s, are single use, and a mismatching attempt does not consume them. The draft payload is
  deep-copied and re-hashed before apply, so a changed draft is refused.
* **Check order before anything is sent:** enabled -> writes_enabled -> sending_enabled (if others are notified) -> granted scope ->
  recipient allow-list (again; it may have changed) -> for event updates the event is re-read and must still match ->
  approver -> one request. Refusals before the approver do not consume the token.
* **Nobody is told by accident.** Graph's accept/decline default is sendResponse=true: we always send it explicitly (false by
  default). An event with attendees is only drafted with notify_attendees=true; updating an event that has attendees is
  update_event_notify. Reply recipients are resolved at draft time and stored, so the approver sees exact addresses.
* **Recipient allow-list (optional):** exact addresses or "@domain" entries, enforced at draft time and again at apply for every
  action that transmits. Empty list = nothing may be sent.
* **No auto-retry of uncertain writes.** Writes retry only on 429 (Graph did not run them). Any other uncertain failure marks the
  draft outcome "unknown": it is never retried automatically and needs the user to check Outlook.
* **Untrusted content.** Mail and calendar text can contain prompt injection. Bodies go HTML -> text (script/style/hidden elements,
  comments dropped; link targets removed, only host names kept) -> sanitize (control, zero-width, bidi and Unicode-tag characters
  removed) -> truncated, and every result is wrapped `{untrusted: true, notice: ...}`. Heuristic `injection_hints` flag suspicious phrases.
  This reduces risk; it is not a guarantee. The real control is that reading mail can never write: tools that read are GET-only.
* **Allow-listed HTTP.** https://graph.microsoft.com/v1.0 only, fixed endpoint table, query parameter names checked, no redirects,
  nextLink/deltaLink only followed for the same endpoint, Prefer header limited to three validated values, response size caps.
* **Secrets.** Tokens only via env var, 0600 file, callable or an injected MSAL-like app; never logged, never in errors (redacted),
  config repr hides the provider. Approval tokens, e-mail addresses and delta/skip tokens are redacted from errors and logs.
* **Attachments** are saved only into a configured directory (default: refused), after a metadata size check, with a response cap,
  strict base64, size match, sanitized filename, O_EXCL (never overwrites), mode 0600, never opened or executed. Item and
  reference attachments are refused.
* **Query builders.** `build_filter` accepts a fixed set of fields (OData quotes doubled, times validated);
  `build_search` keeps only word characters so text cannot close the quoted KQL or add operators. Callers never pass raw $filter/$search.
* **Time zones.** Default America/Chicago (configurable). Graph gets Windows zone names; DST gap/overlap local times are refused
  unless an explicit offset is given; all query times are sent as explicit UTC (Graph assumes UTC when no offset is given).

## Tools (24, via build_tool_registry; only outlook_apply_draft has write=True)

Read: outlook_info, mail_list_folders, mail_list_messages, mail_search_messages, mail_get_message, mail_get_thread,
mail_list_attachments, mail_delta, calendar_list_events, calendar_get_event, calendar_free_busy, calendar_delta.
Local: mail_download_attachment, mail_draft_create, mail_draft_send, mail_draft_reply, mail_draft_forward, calendar_draft_event,
calendar_draft_event_update, calendar_draft_rsvp, outlook_list_drafts, outlook_show_draft, outlook_discard_draft.
Write: outlook_apply_draft (needs the user's approval for that draft id and action).

## Wiring into T.A.R.A.

```python
from tara_outlook import OutlookConfig, create_outlook, ApprovalGate, msal_token_provider, call_tool
cfg = OutlookConfig(enabled=True, token_provider=my_provider,        # env_token_provider() / file_token_provider(path) / msal_token_provider(app, scopes)
                    granted_scopes=["Mail.Read", "Calendars.Read"],   # what the sign-in really granted
                    writes_enabled=False, sending_enabled=False,      # opt in separately
                    approver=my_ui_approver)                          # callable(draft_id, approval, preview) -> True
outlook = create_outlook(cfg)
call_tool(outlook.registry, "mail_list_messages", {"is_read": False})
```
Routines (G2): `register_with_routines(outlook.registry, routines_registry, permanent_error=tara_routines.PermanentError)`.
A routine may DRAFT; applying always needs a human approval. Delegated scopes by need: Mail.Read, Mail.ReadWrite (Drafts),
Mail.Send, Calendars.Read, Calendars.ReadWrite. Request the least you need; leave out Mail.Send to make sending impossible.
Env: TARA_OUTLOOK_ENABLED/WRITES/SENDING=1, TARA_OUTLOOK_SCOPES, TARA_OUTLOOK_ALLOWED_RECIPIENTS, TARA_OUTLOOK_TIMEZONE,
TARA_OUTLOOK_DOWNLOAD_DIR, TARA_OUTLOOK_ACCESS_TOKEN (token provider).

## What was verified from Microsoft's docs (read 2026-12-13) and what was not

Verified by reading the Graph v1.0 reference pages: endpoint paths, delegated permission names, request bodies for sendMail
(message + saveToSentItems), reply/forward (comment, message), accept/decline (comment, sendResponse default true), getSchedule,
calendarView (UTC assumed without offset), delta query parameters, the filter/orderby rule (orderby properties must lead the
filter), sendMail/reply/forward return 202.
NOT verified (never run live): exact KQL phrase handling in $search (we send plain words only), whether
message.toRecipients is honoured in reply, $select on attachments, plain-text comment escaping, throttling limits, consumer
(personal) account behaviour, Windows-zone names in every region, immutable-id behaviour when mail moves.

## Open issues

1. Never run against live Graph or a real tenant; all behaviour is from docs + fakes. Needs a supervised smoke test with a test mailbox.
2. No sign-in flow (device code / PKCE): the host provides tokens and refresh. msal_token_provider is tested only against a fake app.
3. Approval UI does not exist; ApprovalGate is a reference. Drafts are in memory (lost on restart, one process).
4. Only the signed-in user's own mailbox and default calendar (/me); no shared mailboxes, delegates, other calendars, rooms.
5. Not supported: outgoing attachments, HTML composition, reply-all, attendee changes on update, recurring series, cancel/delete,
   moving/flagging/categorizing mail, rules, Teams meeting links, all-day events. (Each would be another draft kind + approval.)
6. Search accepts words and addresses only (no phrases/wildcards); $search is never combined with $filter/$orderby.
7. Time-zone table is a curated 22 zones; naive local times need the OS tz database (zoneinfo), explicit-offset times do not.
8. Delta links hold state tokens: the host must store them privately; a 410 maps to DeltaResetRequired (full resync).
9. Prompt-injection filtering is heuristic; hints are advisory.
10. Overlap: M3 (Composio) and G1 (Gmail) may also reach mail; decide which owns Outlook before wiring both.
11. Not wired into G2 routines or M3 yet.

## Tests

`python3 -m unittest discover -s tests -t .` (also `python3 -W error -m unittest discover -s tests -t .`). Everything is mocked.
