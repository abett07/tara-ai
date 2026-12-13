# tara_canva - T.A.R.A. SR-223 "Canva" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-223 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). The only wording is Muse's "SR-223 Canva". This package therefore implements an ASSUMED
> scope: a **read-first Canva Connect REST API connector** (OAuth 2.0 authorization-code flow with PKCE, supplied through
> a token provider) that can **list/search designs, get design metadata, list folders and brand templates, and run export
> jobs (PDF/PNG/JPG) with polling into a local directory with size caps**; plus **approval-gated local drafts** to create a
> design (preset, custom size or from an asset), autofill a brand template, upload an image asset, create a folder and move
> an item. Muse: please map this to the real SR-223 text and tell us what to change. No other requirement IDs are claimed.

Stdlib-only core (Python >= 3.9). **No telemetry. No live call to Canva or any other service was ever made**: all tests use
fake transports, temp dirs and mocks (a test patches sockets to prove a full read/export/upload cycle opens none).

## Where the real API is uncertain (stated assumptions - verify before relying on them)

* Endpoint paths, bodies and scope names follow the public Canva Connect docs, partly re-read by the author on Dec 13 2026
  (exports, folder move, asset upload, autofill pages) and partly recalled from memory (base `https://api.canva.com/rest/v1`). They were not exercised live. Re-check every one against current docs.
* **Brand templates and autofill** are plan-dependent. Canva has described them as needing a paid plan (Pro/Teams/Enterprise,
  earlier wording: Enterprise). If the account lacks the plan or scope the API answers 403; this package then adds a hint.
  Treat "works on my plan" as UNVERIFIED.
* Canva has no "list all folders" call; folders are listed as items of a parent (`root` = top level) with an item-type filter.
* Export/asset/autofill calls are **asynchronous jobs** (create, then poll). Export download URLs are pre-signed and short
  lived; the allowed download host suffix (default `.canva.com`) is an ASSUMPTION and configurable.
* Refresh tokens are assumed single-use (rotation): the rotated token file is written before the new access token is used.
* Token requests are assumed to use HTTP Basic client authentication; a public PKCE-only client may differ.
* Custom design size limits (40..8000 px), autofill text length (5000), upload size cap (25 MB), export caps (50 MB per file,
  200 MB per call, 50 files, 20 exports per session), poll timeout (60 s) are ESTIMATES/defaults chosen by the author, not
  verified Canva limits. All are configurable (and clamped).
* Canva rate limits exist (the author recalls per-user limits in the tens per minute; exports are tighter). 429 is honoured via Retry-After.

## What it does

| Area | Tools | Kind |
|------|-------|------|
| Designs | list/search (`query`, ownership, sort), get one | read |
| Folders | get, list sub-folders, list items (designs/folders/images) | read |
| Brand templates | list, get autofill dataset (field names/types) | read |
| Jobs | check an export / autofill / asset-upload job by id | read |
| Export | pdf/png/jpg to a local dir, poll with timeout, size caps, magic-byte check | read-class (see below) |
| Drafts | create design, autofill brand template, upload asset, create folder, move item | local only |
| Apply | the single write path: needs writes_enabled + allow-lists + approval | write |

**Export is read-class on purpose**: it changes nothing in the Canva account and never overwrites a local file, but it does
spend Canva export quota and writes a local file. So it needs `export_dir` to be set (default: exports disabled), a format
on `allowed_export_formats` (default pdf+png), and a per-session budget. If you want approval for exports too, wrap it in your approver UI (open issue).

## OAuth 2.0 + PKCE (oauth.py)

`new_pkce()` -> (verifier, S256 challenge, checked against the RFC 7636 test vector); `build_authorize_url()` requests
**read scopes only** unless `include_write_scopes=True`; redirect must be https or loopback http; `parse_callback()` checks
`state` in constant time; `OAuthClient` exchanges/refreshes through an injected transport; `FileTokenProvider` reads a
chmod-600 JSON file you own (symlinks/loose permissions refused), refreshes shortly before expiry and rewrites the file
atomically with mode 600. `env_token_provider()` reads `TARA_CANVA_TOKEN`. Tokens are never logged, never in errors, never in
the config repr, and never sent to download URLs.

## Safety model

| Rule | Where |
|------|-------|
| Off by default: `enabled=True` (literal True); writes need a 2nd switch `writes_enabled=True` | config.py, tools.py |
| Writes are LOCAL DRAFTS first; the only write path is `apply_draft`, which needs: writes_enabled, allow-listed target, and an approver that returns the literal `True` (anything else, or an exception, refuses) | tools.py |
| Reference approval gate: tokens bound to draft id + content hash + action, expire after 600 s, single use, NOT consumed by a mismatching attempt | drafts.py |
| Targets: folders must be on `write_allowed_folder_ids` (`root` only if listed); autofill only with `allowed_brand_template_ids`; uploads only from `upload_dir`; allow-lists and local file hash are re-checked at apply time BEFORE an approval is consumed | tools.py |
| Per-(draft, action) state: sending -> done / failed (retry needs NEW approval) / unknown (a write may have happened: never auto-retried, even with a fresh approval; job id is shown so you can check it) | tools.py |
| 429 is retried (request not processed); 5xx/transport errors are never retried for writes or export-job creation | http.py |
| Endpoint allow-list (16 paths, 3 kinds); kind must match; no DELETE/PATCH/PUT; host pinned to api.canva.com; redirects disabled; query only via params | http.py |
| Everything from Canva is untrusted: summaries only (no raw JSON), control/bidi/zero-width chars stripped, URLs kept only if https canva.com, results carry `untrusted: true` + notice; pre-signed download URLs are never echoed | content.py |
| Downloads: https + host-suffix allow-list, no credentials, size cap per file and total, magic bytes must match pdf/png/jpg, new file only (O_EXCL, mode 600, no symlinks), earlier files of a failed call are removed | http.py, jobs.py |
| Uploads: relative path under `upload_dir`, no symlinks/'..', regular image files only (png/jpg/gif/webp/svg), secret-looking names refused, size cap, file content never shown in a preview (only name, size, sha256) | jobs.py |
| Redaction of bearer/basic/JWT/token/code/verifier/approval tokens, signed URL signatures and e-mails in logs and errors; debug logs carry method + path only | redact.py |
| Async polling: injectable clock/sleep, back-off x1.5 up to a cap, never spins, `JobTimeout` carries the job id | jobs.py |

## Wiring into T.A.R.A.

```python
from tara_canva import (CanvaConfig, CanvaTools, ApprovalGate, FileTokenProvider, build_tool_registry, call_tool)
cfg = CanvaConfig(enabled=True, token_provider=FileTokenProvider("/home/u/.tara/canva-token.json"),
                  export_dir="/home/u/tara/canva-exports")          # reads + exports only
tools = CanvaTools(cfg)
registry = build_tool_registry(tools, include_writes=False)         # hand THIS to the model by default
result = call_tool(registry, "canva_list_designs", {"query": "poster"})
```
For writes set `writes_enabled=True`, the allow-lists, and an `approver` your UI controls (the reference `ApprovalGate` is
for tests and simple UIs; the model must never see `grant()`). Keep `include_writes=True` registries away from unattended routines.

## Layout

`tara_canva/`: errors, redact, config, oauth, http, content, drafts, jobs (polling/export files/upload read), tools,
registry. `tests/`: helpers + oauth, http, content, jobs, tools_read, export, tools_write, registry_safety.
Run: `python3 -m unittest discover -s tests -t .` (also clean under `python3 -W error`).

## Open issues

* Nothing was verified against live Canva (spec-from-memory + fakes only); endpoint/field names, scopes, plan limits, the
  export download host and the refresh-token behaviour are assumptions to confirm.
* No approver UI and no wiring to G2 routines / G1 workspace / M3 yet (a routine could DRAFT, approval stays human).
* Export has no approval step (read-class by design); it can still burn Canva export quota (session budget only).
* Only text and image autofill fields (charts/sheets refused); no video assets; no design edit/delete/share/comments.
* Item moves cannot check the item exists or that it lives in one folder (Canva refuses multi-folder items itself).
* No background job tracker: an "unknown" job must be checked by hand with canva_get_job.
* Canva's Connect API treats data as processed in Canva's cloud: exports/uploads are cloud-bound by nature (flagged, privacy-first users should know).
