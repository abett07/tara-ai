# tara-meetings (T.A.R.A. SR-114, ASSUMED scope)

> **ASSUMPTION - please map to the real SR-114 text.** The exact text of SR-114 was NOT available to me (the T.A.R.A.
> repo is private and the mailbox never defined it). I only know it as "SR-114 meeting notes" / "meeting transcripts"
> from Muse's missing-requirements ranking. I ASSUMED: **local meeting notes from transcripts** - ingest transcripts
> (WebVTT, SRT, plain text, optional local voice adapter), speaker turns, chunking, summary / action items / decisions
> through a pluggable local summariser (injected LLM callable plus a deterministic extractive fallback), a local
> SQLite store with search, Markdown export, consent, retention with auto-delete, sharing only as draft + approval.
> No other requirement IDs are claimed. Muse: tell me what to change.

Standard library only (Python >= 3.9). No network code, no telemetry, no accounts, no cloud processing.
Tests need no models, no audio devices and no services.

## Pipeline
transcript text/file -> consent check -> parse (vtt|srt|plain) -> sanitise + redact secrets -> speaker turns ->
chunks (search / LLM input) -> notes (summary, decisions, action items, participants) -> SQLite (0600) -> search /
Markdown export / draft-and-approve share. Retention is enforced on every call (and on read).

## Safety model
* **Off by default**: `enabled=False`, `writes_enabled=False`, `llm_enabled=False`, empty `import_dirs`, `export_dirs`,
  `share_channels`, `share_recipients`.
* **Consent**: every ingest path (text, file, audio file, live capture) needs `consent={"granted": True, "by": "<who>"}`
  with the literal `True`, supplied by the user - never read from transcript text. It is checked BEFORE parsing or before
  any audio engine is touched, and is stored with the meeting. Sharing needs a separate `allow_sharing: True`.
  The package never turns a microphone on; with the voice adapter only a human can enable the mic in tara_voice.
* **Untrusted transcripts**: control/bidi/zero-width characters removed, secrets (tokens, `appr_` approval tokens,
  passwords) redacted BEFORE storage, instruction-like text only produces a warning (`ignore_instructions`, `role_markup` ...).
  Nothing in a transcript is ever executed or approved. Results are returned as
  `{"untrusted": true, "notice": ..., "content": ...}`. Exports escape HTML/markdown (no links, images or tags).
* **LLM summariser** (optional): `LlmSummarizer(callable, local=True)`. `local=True` is a required, explicit statement that
  the callable never leaves this machine. Used only when `llm_enabled=True`. The prompt tells the model the text is data and
  wraps it in nonce markers the transcript cannot forge; output must be JSON, is validated, sanitised, redacted and capped;
  on any error (exception, bad JSON, too large) the deterministic extractive notes are used and a warning is recorded
  (exception messages are never copied).
* **Retention**: default 30 days, max 365 (`retention_days` per meeting, never "forever"). Expired meetings are invisible
  immediately and deleted (SQLite `secure_delete`) on the next call; `store_transcript=False` keeps only the notes.
  `meetings_delete` (needs `confirm=true`) removes a meeting and its turns/chunks.
* **Sharing**: `meetings_share_draft` creates a local draft (notes only, never the raw transcript; PII redacted by default);
  `meetings_share_apply` needs `writes_enabled`, an allow-listed channel and recipients, an injected `sender`, and an
  approval token granted by a human UI (bound to draft id + content hash + action, single use, <= 600 s). The approver must
  return the literal `True`. One attempt per draft: a sender error leaves the draft in state "unknown" and it is never retried.
* **Files**: import only from `import_dirs` (realpath, so symlinks cannot escape), size-capped; export only to `.md` files
  inside `export_dirs`, mode 0600, no symlinks, no overwrite unless `overwrite=True`. SQLite file 0600, parent dir 0700.
* **Privacy**: logs hold ids and counts only. PII (e-mail, phone, SSN-like, card-like numbers) is redacted in exports and shares.
  The stored transcript itself is NOT PII-redacted (search needs it) - keep the DB on an encrypted disk.

## Modules
errors, redact, text (sanitise, injection flags, untrusted wrap, markdown escape), config, parse (vtt/srt/plain, speaker
detection, cue merging), chunk, summarize (Extractive + Llm), store (SQLite, search), consent, adapters (Zoom / Teams / Meet
file stubs, VoiceAdapter), export (Markdown + safe file write), drafts (store + ApprovalGate), share, service, registry
(15 model-facing tools).

## Tools
meetings_status, meetings_ingest_text, meetings_ingest_file (adapter zoom|teams|meet), meetings_ingest_audio,
meetings_summarize, meetings_get, meetings_list, meetings_search, meetings_export, meetings_delete,
meetings_purge_expired, meetings_share_draft, meetings_share_show, meetings_share_discard, meetings_share_apply.
Deliberately absent: consent-granting, approval-granting, mic-on, raw SQL, any fetch-from-service tool.

## Quick start
```python
from tara_meetings import create_meetings, MeetingsConfig, LlmSummarizer, call_tool

m = create_meetings(
    MeetingsConfig(enabled=True, db_path="/home/me/.tara/meetings.db", import_dirs=("/home/me/transcripts",),
                   export_dirs=("/home/me/notes",), retention_days=30),
    summarizer=LlmSummarizer(my_local_llm, local=True),      # optional; also set llm_enabled=True
    voice=my_tara_voice_tools,                               # optional; duck-typed tara_voice VoiceTools/pipeline
    sender=my_send_function)                                 # optional; sender(channel, recipients, subject, body)
consent = {"granted": True, "by": "Abett", "participants_informed": True}   # from the user
r = call_tool(m.registry, "meetings_ingest_file", {"path": "/home/me/transcripts/standup.vtt", "consent": consent})
```
Human UI only: `m.gate.grant(draft_id, payload_sha256, "share")` after showing the exact draft.

## Wiring into T.A.R.A.
* tara_voice (SR-096): pass its VoiceTools (or pipeline) as `voice=`; STT output returns no speakers, so audio-only notes
  have no speaker names. tara_routines (G2): schedule `meetings_purge_expired` and the approval UI; not integrated here.
* Sending notes is expected to go through the M3 Composio / G1 Workspace send paths (draft + approval) via `sender`.

## Limits and open issues
* The exact SR-114 text is unknown (see top). Zoom, Teams and Google Meet file formats are from general knowledge and were
  NOT verified against real exports; the adapters are file stubs and `fetch_remote` always raises (no live calls).
* Speaker detection is heuristic (`Name: text`, WebVTT voice tags); a spoken "Note: ..." is not a speaker by design.
  Diarisation from audio is out of scope.
* The extractive summariser is keyword/pattern based (English only): it will miss implicit decisions and mis-assign owners.
  Due dates are kept as the spoken text ("Friday"), not resolved to dates. LLM quality is untested (callable is a fake).
* Search is SQL LIKE over chunks (no stemming, no FTS5 ranking); fine for hundreds of meetings, not for huge archives.
* The transcript text in the DB is not encrypted at rest; the consent/`by` value is self-asserted by the caller.
* Prompt-injection defence for the LLM is best effort (delimiters, validation, no tools exposed to the model) - not a proof.
* No UI for consent, approval or retention is built. Timestamps are stored as epoch seconds (UTC); no time zone logic.

## Tests
`python3 -m unittest discover -s tests -t .` (create an empty `tests/__init__.py` first); also passes with `python3 -W error`.
