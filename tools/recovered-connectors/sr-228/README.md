# tara_granola - T.A.R.A. SR-228 "Granola" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-228 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). Muse's only wording was the title "SR-228 Granola" (the Granola AI meeting-notes app).
> This package therefore implements an ASSUMED scope: a **read-only import of the user's own Granola meeting notes**
> into T.A.R.A., behind one source interface with three adapters, plus list / get notes and transcript / search /
> action-item extraction, consent + retention flags like SR-114, and **approval-gated hand-off drafts** of action items to
> other T.A.R.A. modules. **Muse: please map this to the real SR-228 text and tell me what to change.** No other
> requirement IDs are claimed. Anything labelled "estimate" is an estimate, not a measurement.

Standard library only (Python >= 3.9). No network code at all, no telemetry, no accounts, no cloud processing.
Tests are mocked/local only and need nothing installed.

## Sources (one interface, three adapters, all READ-ONLY)
1. **ExportImporter** - Markdown (.md/.markdown/.txt) or JSON files the user exports from Granola into configured
   `import_dirs`. Layout is an assumption (front matter, `# Title`, `## Action items`, `## Transcript` with
   `[hh:mm:ss] Speaker: text`; JSON with tolerant key aliases). Symlinks are never followed; oversize/unparseable files are skipped.
2. **CacheReader** - the Granola desktop cache file at an explicit `cache_path`. The format is **UNVERIFIED**: a best-effort
   guess (JSON with `documents`/`transcripts`). Only whitelisted fields (title, date, notes, people, transcript text) are copied
   out; auth tokens and every other field are never read on. SQLite or unknown layouts raise AdapterError. The file is only opened
   for reading, never modified. Verify against a COPY of your own file before trusting it. Every meeting from it carries the
   warning `cache-format-unverified`.
3. **RemoteApiAdapter** - STUB. Raises `FeatureDisabled` on every call until a real, documented Granola API is confirmed. It holds no URL,
   no token handling and no network code.
All adapters report `verified = False`.

## Pipeline
source -> normalise (sanitise, redact secrets, cap sizes, flag instruction-like text) -> `granola_import` (needs user consent)
-> in-memory store with retention -> get / search / action items -> optional SR-114 payload or hand-off DRAFT.
Nothing is written to disk by this package (memory only); after a restart the user imports again.

## Safety model
* **Off by default**: `enabled=False`, `writes_enabled=False`, empty `import_dirs`, `cache_path`, `handoff_targets`; source `api` is a stub.
* **Consent**: `granola_import` and the SR-114 payload need `consent={'granted': True, 'by': <who>}` (the literal True, from the user,
  never from the notes). Hand-offs additionally need `allow_handoff: True` in the consent given at import.
* **Retention**: default 30 days, max 365, never "forever". Expired meetings are invisible at once and dropped on the next call;
  `store_transcript=False` keeps notes only. Drafts expire after `draft_ttl` (default 3600 s); applying a draft re-checks the meeting is still retained.
* **Untrusted content**: notes and transcripts are attacker-influenced. Control/bidi/zero-width characters are removed, secrets
  (tokens, `appr_` approval tokens, passwords) redacted BEFORE storage, instruction-like text only produces a warning
  (`injection:*`). Results come back as `{'untrusted': true, 'notice': ..., 'content': ...}`. Nothing in a note is executed or approved.
* **Hand-off (the only write)**: `granola_handoff_draft` builds a local draft (target must be in `handoff_targets`; PII redacted by default).
  `granola_handoff_apply` needs `writes_enabled`, an injected `sender(target, handoff)` (none is bundled) and an approval whose approver
  returns the **literal True** (1, "yes", None, exceptions all refuse). The reference ApprovalGate token is bound to draft id + content
  hash + action, single use, <= 600 s, and a mismatching attempt does not consume it. One attempt per draft: a sender error or refusal leaves
  state "unknown" and is never retried. Receiver modules (their names) are the caller's allow-list; this package names no requirement IDs.
* **Files**: opened read-only without following symlinks, size-capped, `ref` values are lookup keys and never used as paths.
* **Privacy**: no network imports (a test checks), logs hold nothing; PII (email, phone, SSN-like, card-like) is redacted in drafts and optionally in the SR-114 payload.

## SR-114 compatibility
`granola_sr114_payload` returns (builds only, sends nothing) `{'tool': 'meetings_ingest_text', 'arguments': {text, format: 'plain', title, consent, retention_days, store_transcript}}`
with transcript lines as `[hh:mm:ss] Speaker: text` (notes lines when no transcript, with a warning). The consent is validated and passed through, never invented;
retention is the REMAINING days, so it is never extended. Checked once by hand against tara_meetings (not part of the tests, nothing modified).

## Tools (14)
granola_status, granola_list_source, granola_import, granola_list, granola_get, granola_search, granola_action_items, granola_delete (confirm=true),
granola_purge_expired, granola_sr114_payload, granola_handoff_draft, granola_handoff_show, granola_handoff_discard, granola_handoff_apply
(omit with `include_apply=False`). Deliberately absent: consent-granting, approval-granting, file-writing, raw-path, fetch-from-service tools.

## Quick start
```python
from tara_granola import create_granola, GranolaConfig, call_tool
g = create_granola(GranolaConfig(enabled=True, import_dirs=("/home/me/granola-exports",), handoff_targets=("tasks",)),
                   sender=my_sender)                      # sender(target, handoff_dict): your own function
consent = {"granted": True, "by": "Abett", "participants_informed": True, "allow_handoff": True}   # from the user
refs = call_tool(g.registry, "granola_list_source")
call_tool(g.registry, "granola_import", {"ref": "d0/weekly.md", "consent": consent})
```
Human UI only: `g.gate.grant(draft_id, payload_sha256, 'handoff')` after showing the exact draft.

## Wiring into T.A.R.A.
SR-114 (tara_meetings): pass the sr114 payload to its meetings_ingest_text. A G2 routine could DRAFT a hand-off; approval stays human. Not wired here.

## Open issues
* SR-228 text unknown (see top). The Granola export layouts, the desktop cache layout and any public API are all UNVERIFIED (general knowledge only);
  nothing was run against real Granola data. The cache may hold other people's data and auth tokens: the user must point it at a copy.
* Action items are deterministic guesses (explicit vs heuristic); English only. No persistence, no encryption at rest (memory only).
* No approver UI, no real sender, no G2 wiring. Speaker labels from Granola ("Me"/"Them") are an assumption.
