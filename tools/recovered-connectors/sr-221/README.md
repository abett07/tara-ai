# tara-notion (T.A.R.A. SR-221, ASSUMED scope)

> ASSUMPTION - READ FIRST. The exact text of SR-221 was NOT available (the private repo is unreadable).
> It was only known as "SR-221 Notion", ranked right after "SR-217 Drive". This package therefore
> implements an ASSUMED scope: a Notion connector that is READ-FIRST (search pages/databases, read page
> blocks as text, query a database, optional user list); any write (create page / append blocks / update
> properties) exists only as a LOCAL DRAFT plus an approval-gated apply that is DISABLED by default.
> Muse: please map this to the real SR-221 wording and tell us what to add/remove. No other requirement
> IDs are claimed anywhere in this package.

Python stdlib only (urllib), Notion API v1 (https://api.notion.com/v1, Notion-Version header, default
2022-06-28 = assumption, configurable). No telemetry, no analytics. Token comes from a callable you supply
(env helper provided); it is never logged, never in repr, redacted from errors. Tests are mocked: no
network, no Notion account was contacted.

## Tools (registry names)
Reads: notion_search, notion_get_page, notion_read_page, notion_get_database, notion_query_database,
notion_list_users (off unless enable_users=True; names only, never e-mails).
Drafts (local, no network): notion_draft_create_page, notion_draft_append_blocks,
notion_draft_update_properties, notion_show_draft, notion_discard_draft.
Write: notion_apply_draft (needs enabled + writes_enabled + write allow-list + approval).

## Design
- http.py: allow-list of (method, path) only: GET users/pages/databases/blocks-children, POST search and
  databases/query (POST but read-only), and 3 writes (POST pages, PATCH pages/{id}, PATCH blocks/{id}/children).
  No DELETE, no comments, no database create/update, no file upload. Ids are validated (32 hex) and normalized.
  Redirects disabled. Injectable transport(method, url, headers, body, timeout, max_bytes).
- Errors: 400 BadRequest, 401 AuthRequired, 403 AccessDenied, 404 NotFound, 429 RateLimited, 5xx ServerError.
  Reads retry 429/409/500/502/503/504 and network errors with backoff, honoring Retry-After (cap 60 s).
  Writes retry ONLY 429 (not processed). A 5xx/network error on a write marks the draft state "unknown":
  never auto-retried.
- Pagination: paginate() follows next_cursor; search/query return next_cursor to the caller; read_page walks
  block children (page_size 100) up to max_blocks (500) and max_depth (3), skipping child pages/databases.
- content.py: rich text (links kept as "text (url)"), blocks -> text (paragraph, headings, bullets, numbered,
  to-do, toggle, quote, callout, code, equation, divider, tables, columns, bookmark/embed, child page/db,
  link_to_page; others -> "[unsupported block: type]"), property extraction (title, rich_text, number,
  select, status, multi_select, date, people, checkbox, url, email, phone, relation, files (names only),
  formula, rollup, unique_id, created/edited by/time).

## Safety model
1. Off by default: enabled=False. Writes need a second switch writes_enabled=True (exactly True).
2. Reads: optional read_allowed_ids. Writes: write_allowed_ids is REQUIRED (empty = no writes), checked at
   draft time and again at apply, before any approval token is consumed.
3. Draft first: draft_* never touch the network; the draft shows the exact JSON and its sha256.
4. Approval: approver(draft_id, approval, preview) must return the literal True (1, "yes" etc. refused).
   ApprovalGate reference: tokens bound to draft id + content hash + action, expire after 600 s,
   single use, not consumed by a mismatching attempt. The model never sees grant().
5. State machine per (draft, action): sending -> done | failed (needs NEW approval) | unknown (never retried).
6. Untrusted content: every tool result with Notion content is wrapped {untrusted, source, notice}.
   File/image signed URLs are never output (names/captions only).
7. Redaction: Bearer tokens, secret_/ntn_ tokens, appr_ tokens, e-mails masked in errors/logs.
8. Privacy: results stay in memory; nothing is written to disk by this package.

## Wiring into T.A.R.A.
    from tara_notion import (NotionConfig, NotionTools, ApprovalGate, build_tool_registry, call_tool,
                             env_token_provider)
    cfg = NotionConfig.from_env(token_provider=env_token_provider(), approver=my_ui_approver,
                                write_allowed_ids=[...])
    reg = build_tool_registry(NotionTools(cfg), include_writes=False)   # read-only for the model
    call_tool(reg, "notion_search", {"query": "roadmap"})
Env: TARA_NOTION_ENABLED=1, TARA_NOTION_WRITES=1, TARA_NOTION_TOKEN (read only by env_token_provider).
Calls are synchronous; wrap them in a thread/async executor if T.A.R.A.'s loop is async.

## Open issues (honest list)
- SR-221 real text unknown (see top). Notion-Version and the shape of some payloads are from API knowledge,
  NOT verified live; first live run should be done by the user against a test workspace.
- The Notion integration only sees pages explicitly shared with it; allow-lists are an extra layer.
- No OAuth flow (internal integration token only). No block deletion/move, comments, file upload, or
  database schema edits (deliberately out of scope). Rollup/formula edge cases return best-effort values.
- Notion search is title-based; no full-text search of page bodies.
- Approver/UI wiring and G2 (routines) approval integration are not done; unsure how T.A.R.A. will hold
  approvals. No encryption at rest needed (nothing stored), but the host may log tool results.
- Tests: 87 mocked unit tests (python3 -m unittest discover -s tests -t .).
