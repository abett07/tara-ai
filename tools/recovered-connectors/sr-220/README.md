# tara_box - T.A.R.A. SR-220 "Box" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The text of requirement SR-220 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). The only wording is Muse's title "Box". This package therefore implements an
> ASSUMED scope: a **Box.com Content API v2.0 connector** - OAuth 2.0 bearer tokens via a token-provider interface;
> read-first tools (list folders, search, file/folder metadata, size-capped download, comments, events stream);
> and write actions (upload, new version, move, copy, rename, create folder, shared link, trash) that exist only as
> **local drafts + approval-gated apply**. Muse: please map this to the real SR-220 text and tell me what to change
> (other providers? Box AI / Sign / metadata templates / webhooks? a different auth model such as CCG or JWT?).
> No other requirement ID is claimed. Nothing here was run against a live Box account.

## Design

- stdlib-only core (Python >= 3.9). The transport is injectable, so tests never touch a network (the test helpers
  also block sockets). OAuth consent/refresh happens OUTSIDE the package: it only asks a provider for a bearer
  token (EnvTokenProvider = env var, FileTokenProvider = chmod-600 regular non-symlink file; any callable works,
  and a provider that accepts refresh=True is called that way after a 401, once).
- Modules: errors, redact, sanitize (untrusted wrapping), validate, auth, config, http (allow-list, retries,
  multipart), tools (reads), drafts (store + approval gate), writes (drafts + apply), registry (20 tool specs,
  create_box wiring).
- Reads: box_list_folder, box_search, box_file_info, box_folder_info, box_comments, box_events, box_download,
  box_download_to_file, box_info. Writes: box_draft_upload / new_version / move / copy / rename / create_folder /
  shared_link / trash, box_show_draft, box_discard_draft, box_apply_draft.

## Safety model

1. **Off by default.** BoxConfig(enabled=False, writes_enabled=False, allowed_folder_ids=()). Switches must be literal
   True/False. Nothing is readable until folder ids are allow-listed ("0" = whole account, an explicit choice).
2. **Folder allow-list.** Every item is checked (id or any path_collection/parent entry); search is sent with
   ancestor_folder_ids and results are filtered again client-side; events whose source cannot be tied to an allowed
   folder are dropped and counted. Move/copy/create destinations must be allow-listed too.
3. **Endpoint allow-list.** https only; hosts api.box.com and upload.box.com; numeric ids only; an explicit route
   table. Write routes are refused unless the caller is the approved-apply path. Not present: permanent delete
   (/trash), collaborations, users, webhooks, restore, recursive folder delete (the query key is refused).
   Download redirects may only go to *.boxcloud.com and are fetched WITHOUT the Authorization header.
4. **Writes = local drafts first.** A draft is stored locally with the current etag and a preview (what changes, where).
   apply() needs writes_enabled=True AND an approver returning the literal True. The reference ApprovalGate issues
   tokens bound to draft id + content hash + action, expiring after 600 s (hard cap), single use, not consumed by a
   mismatching attempt. The model never sees grant(). Mutating a draft payload invalidates its token.
5. **If-Match everywhere it applies.** rename/move/shared link/trash/new version send If-Match with the etag captured at
   draft time, and apply re-reads the item first (etag or scope changed -> PreconditionFailed, nothing sent). 412 and 409
   are final: no auto-rename, no overwrite (upload always creates a NEW file; new versions are a separate draft).
6. **Shared links: collaborators-only by default; 'open' cannot be requested** (rejected at draft time and absent from
   the API surface). 'company' needs allow_company_links=True. Optional expiry (unshared_at) and can_download. If Box
   reports an effective OPEN link anyway, the apply result carries an exposure warning. Reads never show link URLs;
   the URL appears only in the apply result (it is a capability secret and is redacted from logs/errors).
7. **Trash only.** DELETE moves to Box's trash (recoverable); folders must be empty (no recursive).
8. **No auto-retry of uncertain writes.** A 5xx/network error/unreadable reply on a write raises UncertainWrite, the draft
   becomes "unknown" and is never re-applied (check Box, then draft again). 429 is retried honouring Retry-After
   (<= 60 s, else RateLimited with retry_after) because a 429 was not processed; GET 5xx/network errors back off.
9. **Untrusted content.** Names, comments, events are cleaned (control/bidi characters, length caps) and returned inside
   {"untrusted": true, "source": "box", "notice": ...}. Comment authors' emails are not returned. Downloads return
   text-like files only (by extension), capped (default 5 MB, hard cap 50 MB; the caller cannot raise it).
10. **Secrets.** Tokens never logged (debug logs carry method+path only), never in repr(), redacted from errors; fake tokens in tests.
11. **Local files.** Upload reads only a relative name inside upload_dir (no .., no symlinks, secret-looking names such as
    .env/*.pem/id_rsa refused, size cap, SHA-1 recorded and re-verified at apply, sent as Content-MD5).
    download_to_file writes only inside download_dir, mode 600, never overwrites, verifies Box's SHA-1.

## Wiring into T.A.R.A.

    cfg = BoxConfig(enabled=True, allowed_folder_ids=("123456",), download_dir=..., upload_dir=...)   # reads only
    registry, parts = create_box(cfg, token_provider=EnvTokenProvider())
    call_tool(registry, "box_search", {"query": "invoice"})
    # writes: BoxConfig(..., writes_enabled=True) + pass T.A.R.A.'s approval UI as approver=callable(draft_id, approval, preview)

## Open issues (nothing verified live)

- Never run against real Box: endpoint shapes, fields, error codes and the Content-MD5 SHA-1 convention come from the
  public docs as remembered and fakes only. The 50 MB single-request upload limit is believed, not verified.
- No chunked upload (files over the cap are refused), no upload preflight (OPTIONS), no folder download (zip), no
  webhooks, no Box AI/Sign/metadata/retention/collaboration APIs. Search uses Box's own query syntax.
- OAuth app registration/consent, token refresh and secret storage are outside this package. No approver UI yet.
- Events: long polling is not implemented; Box event delivery is not guaranteed complete or ordered.
- Not wired to G2 routines, G1 workspace or M3 Composio (a routine could DRAFT an upload; approval stays human).
- Name-clash and enterprise sharing policies are decided by Box; effective access may differ from what was asked.

## Tests

    python3 -m unittest discover -s tests -t .      # also: python3 -W error -m unittest discover -s tests -t .

136 mocked tests (estimate of coverage: all branches of the safety paths; not measured).
