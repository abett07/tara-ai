# tara_sheets - T.A.R.A. SR-218 "Google Sheets" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-218 was NOT available to the author (the
> T.A.R.A. repo is private/unreadable; Muse's list only gave the title "Google Sheets"). This package therefore
> implements an ASSUMED scope: a **Google Sheets API v4 connector** that is read-first - read spreadsheets, tabs,
> ranges and values, find rows, export a range to CSV - plus **append / update / clear rows and create tabs**, but
> only as local **drafts with a diff preview**, applied only after an approver returns the literal `True`.
> Muse: please map this to the real SR-218 text and tell me what to add, drop or change. No other requirement id is
> claimed.

Stdlib-only core (Python >= 3.9), no optional extras needed. Authenticated by the user's OWN token provider (same idea
as SR-217 Drive). Off by default. Nothing here contacts Google in tests: every test uses an in-memory fake API.

## Tools (registry names)
Read-only: `sheets_status`, `sheets_info`, `sheets_get_values`, `sheets_batch_get`, `sheets_find_rows`, `sheets_export_csv`.
Local drafts (no network write): `sheets_draft_append`, `sheets_draft_update`, `sheets_draft_clear`, `sheets_draft_add_sheet`, `sheets_show_draft`, `sheets_discard_draft`.
Write: `sheets_apply_draft(draft_id, approval)` - needs writes_enabled AND a human approval bound to that draft.

## Safety model
- **Off by default.** `enabled` must be literal True; `writes_enabled` must be literal True to apply anything.
- **Allow-lists.** `readable_spreadsheets` / `writable_spreadsheets` (ids). Empty = nothing reachable. Writable must be a subset
  of readable. Checked before any network call and again at apply time.
- **Least-privilege tokens.** Separate read and write token providers (scopes `spreadsheets.readonly` / `spreadsheets`). With no
  write provider, writes are impossible. Tokens come only from an env var or a chmod-600, non-symlink, owner-only
  file (EnvTokenProvider / FileTokenProvider) or any host callable; never logged, never in errors (redact.py).
- **Request allow-list** (http.check_request): host sheets.googleapis.com only, no redirects; reads = 3 GET endpoints;
  writes = values.append, values.update, values.clear, spreadsheets.batchUpdate containing exactly ONE addSheet request.
  Always valueInputOption=RAW (never USER_ENTERED, so Sheets never evaluates a written string as a formula). No create/
  delete/copy/permissions/developer-metadata endpoints.
- **Drafts + approval.** Draft = local object with SHA-256 over its content. Apply asks `approver(draft_id, approval, preview)`;
  only the literal True counts. Reference ApprovalGate: tokens last 600 s, single use, bound to draft id + content hash +
  action, not consumed by a mismatching attempt. The model never sees grant(); a human-facing UI does.
- **Diff preview.** update/clear read the current range with valueRenderOption=FORMULA and show changed cells (before ->
  after), counting overwritten formulas. append shows the rows to add.
- **Stale-data check.** Before an approval is consumed, apply re-reads the range and refuses (ConflictError) if it no
  longer hashes to what the user saw. Residual race between that check and the write: Sheets has no precondition header.
- **No auto-retry of uncertain writes.** 5xx or network error during a write -> error with uncertain=True, draft state
  "unknown", never retried; check the sheet and make a new draft. 429/403-rate-limit on a write (request rejected) is
  retried with backoff. A certain failure leaves the draft retryable, but only with a NEW approval.
- **Formula injection guard** (sanitize.py) on every write AND on CSV export: text starting with = + - @ (also after
  whitespace/zero-width/tab/CR) gets a leading apostrophe (mode "escape") or is refused (mode "reject"). Plain numbers
  such as -5 or +3.2 pass. None -> "" (clears the cell). NaN/Inf, objects, NUL and cells over 50000 chars are refused.
- **A1 notation** parsed and re-formatted by a strict parser (a1.py): sheet names quoted/escaped, columns up to ZZZ, rows
  up to 10,000,000, reversed ranges normalised, control characters refused; the range is percent-encoded into ONE path
  segment so it cannot inject path/query text. Writes must name the sheet; clear needs a bounded range.
- **Quotas.** Client-side sliding window (50 calls / 60 s by default; Google documents 60/min/user per project quota -
  treat that figure as an assumption and tune), then exponential backoff + Retry-After (capped at 60 s) on 429/5xx.
- **Untrusted content.** Everything read from a sheet (values, titles) is wrapped `{untrusted: true, notice: ...}`,
  stripped of control/bidi/zero-width characters, capped (2000 chars per cell, cell/byte caps per call). Search is literal
  (no regex, no ReDoS). Prompts hidden in cells must not be followed.
- **Privacy.** No telemetry/analytics/accounts beyond the user's own Google token. Sheet data goes only to the caller.
  Sheets is a cloud service: using it sends the user's data to Google - that is inherent to this requirement.

## How to wire into T.A.R.A.
```
cfg = SheetsConfig(enabled=True, readable_spreadsheets=[ID], writable_spreadsheets=[ID],
                   writes_enabled=False,            # flip to True only when you want drafts to be appliable
                   approver=my_ui_approver)         # returns literal True after showing the user the draft + diff
tools = create_sheets_tools(cfg, FileTokenProvider("~/.config/tara/sheets_read.tok"),
                            write_token_provider=FileTokenProvider("~/.config/tara/sheets_write.tok"))
registry = build_tool_registry(tools)               # {name: {name, description, inputSchema, handler}}
call_tool(registry, "sheets_get_values", {"spreadsheet_id": ID, "range": "Data!A1:C20"})
```
Reusing SR-217 Drive: pass the same token callable (provider(refresh=False) -> str) if it carries the Sheets scope.

## Open issues
1. SR-218 text unknown (see assumption). Mapping to the real acceptance criteria is needed.
2. No live verification against Google: all tests use a fake; real error shapes/quotas/limits may differ.
3. No OAuth flow/refresh-token handling: the host supplies tokens. No approver UI. No G2 (routines) wiring.
4. Cannot write formulas (by design: RAW + guard). Cannot create a whole new spreadsheet, delete/rename/format tabs,
   or write named ranges; named ranges are not parsed as A1 (a bare word is treated as a tab name).
5. Append goes through values.append table detection on the server; the preview cannot show the exact landing row.
6. Stale-check TOCTOU window (see above); no revision history beyond the diff shown before approval.
7. Quota numbers are assumptions; CSV export is text only (no file written).

## Run tests
`python3 -m unittest discover -s tests -t .` (also clean under `python3 -W error`).
