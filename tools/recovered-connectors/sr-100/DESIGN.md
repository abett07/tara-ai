# SR-100 Slack read-only connector: design notes (ESTIMATE-level; no repo or acceptance criteria seen)

Source: Grok Bot mailbox design/test plan (7:55 AM CST Dec 13 2026, "SR-100 Slack (read + draft)"), narrowed to
READ-ONLY on the user's instruction. Requirement text for SR-100 itself was not visible: scope below is an
ASSUMPTION; Muse please map to the real SR-100 text.

## Mapping design item -> implementation
- slack_channels(limit,cursor)      -> slack_channels (+ types, exclude_archived), allow-list filtered
- slack_history(channel,oldest,limit<=100,cursor) -> slack_history (+latest, inclusive, max_pages; default limit 15)
- slack_thread(channel,ts)          -> slack_thread
- user ID -> name cache             -> slack_user + automatic name resolution (TTL cache, negative cache)
- allow-list of channels            -> ChannelPolicy (IDs, #names, types), default deny
- untrusted content marking         -> untrusted flag + notice + sanitization (see README)
- Retry-After on 429                -> SlackHTTP (cap, jitter, bounded retries)
- not_in_channel clear error        -> NotInChannel with "invite the app" hint
- invalid_auth / not_in_channel mapping -> errors.make_error table
- draft_reply / send                -> OUT (read-only task); M3 tara_composio owns draft-first send
- extra (not in design): slack_auth_check, slack_channel (info), slack_permalink, scope audit, forbid_write_scopes
- search                            -> not in design; deferred (needs user token + search:read)

## Test plan vs design list
(1) pagination/thread/Retry-After: test_tools History/Thread, test_http RetryAfter.  (2) no posting: allowlist
tests (write names refused, source scan, only GET).  (3) n/a (no send).  (4) allow-list: test_tools Policy.
(5) redaction: test_text Redact, test_http Secrets.  (6) injection fixture: UntrustedContent, registry e2e.
(7) not_in_channel / invalid_auth mapping: test_http ErrorMapping.  (8) opt-in live smoke: test_live_smoke (skipped).

## Decisions
- Direct Web API with GET + Authorization: Bearer (Slack accepts GET for these methods) so the allow-list can be a
  strict GET-only gate; token never in the query string.
- Default deny + local allow-list, because a bot token can often read more than the user wants an agent to see.
- Small default page (15) and a Retry-After cap (120 s) so an agent never blocks for minutes silently.
- User emails and file URLs are not returned (privacy); names only, cached in memory only (nothing written to disk).
- Shared base idea from the design (auth store/backoff/redaction/untrusted wrapper) is NOT factored out yet: the
  same pattern is duplicated from tara_drive. Muse: extract when the repo layout is known.

## Risks / open issues
- Slack rate limits and app-type rules change; verify the 2025 non-Marketplace limits against current docs.
- Only the 7 methods were checked against Slack docs from memory of api.slack.com, not against a live workspace;
  response shapes (messages, response_metadata.next_cursor, error codes, x-oauth-scopes header) are unverified live.
- Private channels/DMs require extra scopes and raise privacy exposure; they are opt-in per type AND per channel.
- Sanitization strips all Unicode format chars (incl. ZWJ), which can split emoji sequences. Safe default.
- In-memory caches only; not thread-safe (add a lock if used from threads).
- Message text from Slack can still try to manipulate a downstream LLM; the flag+notice only help if the host honors
  them. Keep Slack content out of tool-calling contexts that can write (e.g. M3 send) without user approval.
