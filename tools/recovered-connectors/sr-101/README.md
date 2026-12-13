# tara_teams - T.A.R.A. SR-101 Microsoft Teams connector (ASSUMED scope)

> **ASSUMPTION (read first).** The exact text of SR-101 is NOT known: the T.A.R.A. mailbox had no Muse message
> defining it, and the private repo is unreadable. An earlier ranking only listed "SR-101 Teams" after SR-100 Slack.
> This package therefore implements an ASSUMED scope: a **read-first Microsoft Teams connector over Microsoft Graph
> v1.0** (joined teams, channels, channel messages and replies, chats, chat messages), where sending is only a
> LOCAL draft plus an approval-gated POST that is DISABLED by default. Muse: please map this to the real SR-101 text
> and tell us what differs. No other requirement IDs are claimed.

Stdlib only (Python >= 3.9). Mocked tests only: nothing in this package was run against Microsoft or any account.

## Tools (11)

Read (all results wrapped as untrusted data, bodies converted from HTML to text):
teams_list_joined, teams_list_channels, teams_read_channel_messages, teams_read_channel_message,
teams_read_replies, teams_list_chats, teams_read_chat_messages (optional since = RFC3339 UTC).
Local only (no network): teams_draft_channel_message (optionally a reply), teams_draft_chat_message, teams_discard_draft.
Write (the only one): teams_send_draft(draft_id, approval).

## Quick start

    from tara_teams import (TeamsConfig, ApprovalGate, create_teams, call_tool, file_token_provider)
    gate = ApprovalGate()                       # your UI calls gate.grant(draft_id) AFTER showing the user the draft
    cfg = TeamsConfig(enabled=True, token_provider=file_token_provider("/path/to/token"),   # 0600 file
                      granted_scopes=["Team.ReadBasic.All", "Channel.ReadBasic.All", "ChannelMessage.Read.All", "Chat.Read"])
    teams = create_teams(cfg)
    call_tool(teams.registry, "teams_list_joined")

Sending additionally needs writes_enabled=True, a send scope (ChannelMessage.Send / ChatMessage.Send), an approver,
and allowed_send_targets=["chat:<chat id>", "channel:<team id>/<channel id>"].
Env switches (TeamsConfig.from_env): TARA_TEAMS_ENABLED=1, TARA_TEAMS_WRITES=1, TARA_TEAMS_SCOPES, TARA_TEAMS_ALLOWED_TEAMS,
TARA_TEAMS_ALLOWED_CHATS, TARA_TEAMS_SEND_TARGETS. A token comes only from the provider you pass: env_token_provider
(TARA_TEAMS_ACCESS_TOKEN) or file_token_provider (refuses group/other-readable files). Obtaining a delegated token
(Entra app registration, MSAL / device-code sign-in) is OUT of scope.

## Safety model

* Off by default; enabled and writes_enabled must be exactly True (1 or "yes" do not count).
* Allow-list of requests: https://graph.microsoft.com/v1.0 only, fixed method + path shapes + query-parameter names.
  No redirects. @odata.nextLink (and page_token) is followed only for the SAME endpoint and the SAME ids.
* Delegated-permission pre-check per endpoint (any-of), before a token is even requested.
* Sending: local draft -> user approval -> POST. Approval token is bound to draft id + content hash + action "send",
  expires after 600 s, is single-use, is not consumed by a mismatch, and only a literal True from the approver counts.
  The send target must be on allowed_send_targets at draft time AND at send time. Text is posted as contentType
  "text" (never HTML). 429 is retried (not executed); any other uncertain write failure marks the draft
  outcome-unknown and is never auto-retried. No mentions, attachments or HTML.
* Privacy: token never logged, never in error text (redacted, JWT-shaped strings and e-mail addresses masked), no telemetry,
  no storage. Debug logs hold endpoint names only. Attachment contentUrl, webUrl and channel e-mail are not returned.
* Message text is untrusted: hidden HTML (display:none, hidden, aria-hidden, font-size:0, script/style) is dropped;
  every result carries untrusted=true and a do-not-follow notice. Size caps: response 4 MiB, 200 items, 5 pages, 20000 chars.

## Graph caveats

VERIFIED against the Microsoft Learn Graph v1.0 reference pages read on 2026-12-13:
* Delegated permissions (least privileged): joinedTeams Team.ReadBasic.All; list channels Channel.ReadBasic.All;
  channel messages and replies ChannelMessage.Read.All; list chats Chat.ReadBasic; chat messages Chat.Read;
  post channel message/reply ChannelMessage.Send; post chat message ChatMessage.Send. Personal Microsoft accounts: not supported.
* $top max 50 (channel messages default 20); chat messages $orderby only descending, $filter on lastModifiedDateTime
  (gt/lt) only works together with the same-property $orderby; joinedTeams supports no OData query options.
UNVERIFIED (could not confirm from the pages read; check before relying on them):
* ChannelMessage.Read.All delegated likely needs TENANT ADMIN CONSENT; Chat.Read probably user-consentable.
* Teams "protected API" / metered-API licensing and per-app, per-tenant throttle numbers for these read endpoints.
* Exact shape of @odata.nextLink for joinedTeams/channels (the allow-list accepts $skiptoken/$top only: a different
  shape would be refused, not followed).
* Continuous Access Evaluation claims challenges on 401 (handled as plain auth_required after one refresh).
* Sovereign clouds (graph.microsoft.us etc.) are deliberately not allow-listed.
* POST has no documented idempotency key, so an uncertain send is never retried.

## Tests and layout

    python3 -m unittest discover -s tests        # 139 tests, mocked transport, fake tokens only

tara_teams/: errors, redact, content, scopes, config, drafts, http, core, tools, registry, __init__ (create_teams).

## Open issues / limits

* Not wired to G2 routines approvals or a real UI approver; register_with_routines is duck-typed and untested against tara_routines.
* No token acquisition/refresh flow; no caching; no delta queries or change notifications (webhooks) yet.
* Reads return the signed-in user's own view; app-only (application permission) access is not modelled.
* Message bodies may contain mentions, adaptive cards and hosted images: text only is extracted.
