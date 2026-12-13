# tara_tasks - T.A.R.A. SR-222 "Asana/Linear" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-222 was NOT available to the author (the
> T.A.R.A. repo is private/unreadable; no Muse message defined it). The only wording is Muse's title "Asana/Linear".
> This package therefore implements an ASSUMED scope: **one provider-neutral task model (task, project, status,
> assignee, due date, labels, comments) with two adapters**, Asana (REST API 1.0) and Linear (GraphQL).
> Muse: please map this to the real SR-222 text and tell me what to add, remove or change.
>
> ASSUMED features:
> - **Read:** my tasks, project tasks, search, task detail, comments, project list.
> - **Digest:** a "my tasks due today" helper (due today + overdue) across both providers.
> - **Writes (approval-gated local drafts only):** create task/issue, update status / assignee / due date, add
>   comment, close.
> - **Auth:** Asana PAT or OAuth access token, Linear personal API key or OAuth access token, both supplied by a
>   token-provider callable (this package never stores, refreshes or logs tokens).
> - **Rate limits:** handled for both providers (429 + Retry-After; Linear RATELIMITED errors + reset header).
>
> No other requirement ID is claimed. Anything marked "estimate" below is an estimate, not a measurement.

Stdlib-only core, Python >= 3.9. No telemetry, no analytics, no cloud processing beyond the two task APIs you
explicitly enable. **Everything is off by default.** All tests are mocked (a socket guard makes any real network
call fail the test run); no live call to Asana, Linear or any account was ever made.

## Layout

| file | purpose |
|---|---|
| config.py | TasksConfig (enabled, writes_enabled, providers, token providers, allow-lists, caps) |
| model.py | neutral task/comment dicts, status vocabulary, strict date validation |
| http.py | allow-listed HTTPS JSON layer: retries, 429 handling, uncertain-write rule |
| asana.py | Asana adapter (endpoint allow-list, reads, request builders, apply) |
| linear.py | Linear adapter (fixed GraphQL documents only, reads, builders, apply) |
| tools.py | TaskTools: reads, digest, drafts, the single approval-gated write path |
| drafts.py | DraftStore + reference ApprovalGate |
| digest.py | pure "due today / overdue" digest |
| registry.py | tool specs (name, description, JSON schema, handler) + call_tool |
| redact.py / sanitize.py / errors.py | redaction, untrusted-content cleaning/wrapping, typed errors |

## Neutral model

task = {provider, id, ref (e.g. ENG-12), title, status, status_name, notes, assignee{id,name}, due (YYYY-MM-DD),
labels[names], projects[{id,name}], url, created, updated, scope[ids]}. status is one of open, in_progress, done,
canceled, unknown. Asana only has completed true/false, so it reports open/done. Linear maps workflow state types:
backlog/unstarted/triage -> open, started -> in_progress, completed -> done, canceled -> canceled. "scope" holds the
ids used by allow-lists (Asana project gids; Linear team id and lower-case team key).

## Tools (registry names)

Read: tasks_info, tasks_my_tasks, tasks_project_tasks, tasks_search, tasks_get, tasks_comments, tasks_projects,
tasks_due_digest. Writes (only when include_writes=True): tasks_draft_create, tasks_draft_update,
tasks_draft_comment, tasks_draft_close, tasks_show_draft, tasks_discard_draft, tasks_apply_draft.

Provider notes (ASSUMPTIONS to verify against the live services):
- Asana "my tasks" = GET /tasks?assignee=me&workspace=...&completed_since=now (needs a workspace: set
  asana_workspace or have exactly one). Search uses the workspace task search endpoint, which Asana restricts to
  paid plans, and it has no paging. Asana status update means complete/uncomplete only (no section moves).
  Asana labels = tag gids.
- Linear search is a title match (containsIgnoreCase) on the issues filter, not full-text. Linear status update
  accepts open/in_progress/done/canceled (first matching workflow state of that type by position) or an exact
  workflow state name. Linear labels = label uuids; create needs a team uuid.

## Safety model

- **Opt-in:** enabled and writes_enabled must be the literal True; a provider also needs a token provider and be
  listed in providers. Read/write allow-lists (Asana project gids, Linear team ids or keys) are available for
  reads and **required for writes** (empty write allow-list = no writes).
- **Read-first:** drafting a change performs only GET/query requests (to read the target task, workflow states or
  the viewer). Request allow-lists: Asana = a fixed regex list of paths and methods (no DELETE, no projects/users
  writes); Linear = one POST /graphql endpoint and ONLY the fixed documents in linear.DOCS (3 mutations, the rest
  queries, kind enforced in code and tests). User text only ever travels as GraphQL variables / JSON bodies, never
  string-built into a document.
- **Drafts + approval:** every write is a local draft holding the exact request that would be sent, plus a
  before-snapshot. apply_draft needs writes_enabled, an unchanged draft (SHA-256 re-checked), the write allow-list
  (re-checked at apply time) and an approver that returns the literal True. The reference ApprovalGate issues
  tokens bound to draft id + content hash + action, valid 600 s, single use, not consumed by a mismatching attempt.
  A UI (not the model) calls gate.grant() after showing the user the draft. One draft = one API request.
- **No auto-retry of uncertain writes:** a network error or 5xx on a write marks the action "unknown" and it is
  never retried or re-applied; a definite failure needs a NEW approval. A 429 (request not processed) is retried.
- **Rate limits:** Retry-After (Asana) and Retry-After or X-RateLimit-Requests-Reset epoch-ms (Linear, which may
  answer HTTP 400/200 with a RATELIMITED GraphQL error) are honored with capped backoff; a wait over 60 s raises
  rate_limited with retry_after instead of sleeping. The digest reports a rate-limited provider as an error line and
  still returns the other provider.
- **Untrusted content:** all task titles, notes, comments and names are cleaned (control/bidi characters removed,
  size-capped) and every read result is wrapped {"untrusted": true, "notice": ...}. Only https://... URLs are kept.
  Outgoing text has invisible characters stripped and length limits enforced (not silently truncated).
- **Secrets:** tokens come from a callable at request time, only sent to the exact API host over HTTPS, redirects
  disabled, never written to logs or errors (redact() masks tokens, Authorization values, approval tokens and
  e-mail addresses; token-provider failures report only the exception type). Config repr hides tokens. No files are
  read or written. Test tokens are obviously fake.
- **Caps:** response size cap, page size <= 100, digest item/page caps, 20 labels, text length limits.

## Wiring into T.A.R.A.

    from tara_tasks import TasksConfig, TaskTools, ApprovalGate, build_tool_registry, env_token_provider
    gate = ApprovalGate()                      # only your approval UI should hold a reference to gate.grant
    cfg = TasksConfig(enabled=True, writes_enabled=False, approver=gate,
                      token_providers={"asana": env_token_provider("TARA_ASANA_TOKEN"),
                                       "linear": env_token_provider("TARA_LINEAR_KEY")},
                      asana_workspace="<gid>", write_allow_asana_projects=["<project gid>"],
                      write_allow_linear_teams=["<team uuid>"], utc_offset_minutes=-360)
    registry = build_tool_registry(TaskTools(cfg), include_writes=True)   # hand specs to the T.A.R.A. tool layer

A G2 routine can call tasks_due_digest each morning (read-only). Routines may draft but must never apply.

## Tests

    python3 -m unittest discover -s tests -t .          # also: python3 -W error -m unittest discover -s tests -t .

## Open issues

- Nothing was verified against live Asana or Linear: endpoints, field names, GraphQL documents and rate-limit
  signals follow my reading of the public docs. Needs a read-only live smoke test with a throwaway account.
- No approver UI; ApprovalGate is a reference. Not wired to G2 routines or G1/M3 yet.
- No OAuth flow or token refresh (caller supplies a valid access token). Asana webhooks and Linear webhooks are
  not implemented (polling only).
- Asana: no section/board moves, no subtasks, no custom fields, no search paging, premium-only search.
  Linear: title-only search, no cycles/priority/estimates, close picks the first completed state by position.
- Assignee by name/e-mail is not resolved (ids or "me" only). Labels are ids, not names.
- Timezone for the digest is a fixed UTC offset (or machine local time), not a named zone, so DST needs care.
- Asana/Linear rate limit numbers are not hard-coded; behavior is driven by response headers (estimate: normal
  personal use stays far below both limits).
