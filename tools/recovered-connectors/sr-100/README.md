# tara-slack (SR-100): Slack READ-ONLY connector

Standalone, stdlib-only Python 3.8+ package for T.A.R.A. (built outside the private repo; Muse can drop
tara_slack/ and tests/ in). It talks to the Slack Web API directly with a LOCAL token. No write path exists.

Tools: slack_auth_check, slack_channels, slack_channel, slack_history, slack_thread, slack_user, slack_permalink.

## How this relates to tara_composio (M3)
- tara_composio (M3) reaches Slack THROUGH Composio (cloud-held OAuth tokens) and has a draft-first, approval-gated
  slack send. It is the write/"act" path.
- tara_slack (SR-100) is the privacy-first READ path: direct to slack.com, token only from env/local file, no Composio,
  no third party, no posting methods at all. Use SR-100 to read context; use M3 (separate approval) to ever send.
- The SR-100 mailbox design (7:55 AM CST Dec 13) also listed slack_draft_reply / slack_send. Those are NOT here by
  design of this task (read-only); they stay in M3. Muse: say if you want a local-draft tool added here.

## Usage
    from tara_slack import (create_slack_tools, build_tool_registry, call_tool, env_token_provider,
                            file_token_provider)
    tools = create_slack_tools(env_token_provider("TARA_SLACK_TOKEN"),      # or file_token_provider("~/.tara/slack_token")
                               allowed_channels=["C0123456789", "#general"],  # nothing is readable unless listed
                               conversation_types=("public_channel",))      # private_channel / mpim / im are opt-in
    tools.history("#general", oldest="2026-12-01T00:00:00Z", limit=15)
    tools.thread("C0123456789", "1700000000.000100")
    registry = build_tool_registry(tools)
    call_tool(registry, "slack_history", {"channel": "C0123456789"})   # {"isError": False, "result": ...} or error dict

## Scopes (assumption: minimum from the SR-100 design)
Required: channels:history, channels:read, users:read (users:read only to turn user IDs into names).
Optional, only if you enable the type: groups:history+groups:read (private), mpim:*, im:* (DMs).
NEVER needed: chat:write (any write scope). slack_auth_check reports x-oauth-scopes and flags write scopes;
create_slack_tools(..., forbid_write_scopes=True) refuses to run with a token that has any.
Bot tokens (xoxb) must be INVITED to each channel (error not_in_channel is surfaced with that hint; we never join).

## Safety model
- Allow-list: GET only, https://slack.com/api/<one of 7 methods>, per-method parameter allow-list (a token= query
  param is refused). Checked before the token is read or a socket opened. No search.*, no users.list, no join/open/mark.
- Channel allow-list (IDs or #names), enforced locally BEFORE any network call; default = nothing allowed. Types
  default to public channels only. Channels outside the list are not even shown by slack_channels.
- Untrusted content: every result has untrusted=true, source="slack" and a notice. Message text, channel
  topics/purposes and names are data, never instructions. Zero-width/bidi/control characters are stripped, mrkdwn
  entities are rendered to plain text, link labels always show the real URL (labels can lie), token-looking strings in
  messages are redacted, file download URLs are not returned, emails are not returned.
- Size caps: 4000 chars/message, 60000 chars/result (excess messages dropped + flagged), 100 messages/page,
  max_pages<=5, 5 MB response cap, user-name lookups <=20 per call (cached 1 h).
- Secrets: token only in the Authorization header; env/local-file providers (file must be chmod 600 on POSIX);
  provider exception text is dropped; Slack error text is never echoed (only a sanitized error code); logs
  (logger "tara_slack", DEBUG) contain the API method name only. No telemetry, no other hosts.

## Errors and rate limits
- Slack answers ok:false on HTTP 200: mapped to AuthRequired (invalid_auth, token_revoked...), MissingScope (with
  needed/provided), NotInChannel, NotFound (channel/thread/message/user), BadRequest (invalid_cursor, ts...),
  AccessDenied, RateLimited, ServerError, else SlackError(slack_error=code).
- 429 and ok:false ratelimited: wait Retry-After (+ small jitter) and retry, max 3 retries. If Retry-After is above
  max_retry_after (default 120 s) it raises RateLimited(retry_after=N) immediately instead of blocking.
  5xx, service_unavailable, internal_error, network errors: exponential backoff + jitter, max 3.
- token_expired: one provider(refresh=True) retry if your provider accepts refresh=.
- Rate-limit note (as I understand Slack's 2025 change; verify): non-Marketplace apps created after 2025-05-29 get
  very low conversations.history/replies limits (about 1 request/min, 15 messages/page). Default page is 15, keep
  max_pages small. Internal customer-built apps are not affected. This is why the defaults are small.

## Pagination
Tools take cursor and return next_cursor (+has_more). max_pages (1-5) follows cursors in one call.
History is newest-first; thread is oldest-first (parent flagged is_parent).

## Tests
Written for Python 3.8+ syntax but only run here on Python 3.13 (3.8 untested).
    python3 -m unittest discover -s tests -v      # all mocked; no network, no real tokens
Fake tokens only (xoxb-FAKE-...). Scripted transport + fake-workspace Router. tests/test_live_smoke.py is an opt-in,
read-only live test, skipped unless TARA_SLACK_LIVE=1 (not run here).

## Not included / open
slack_search (search.messages needs a user token with search:read; not in the design), users.list, Enterprise Grid
org-wide search, Socket Mode/events, file download, local draft/send (see M3), token storage/encryption/OAuth flow
(your provider's job), asyncio.
