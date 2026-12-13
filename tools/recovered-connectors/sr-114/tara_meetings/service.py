"""MeetingNotes: ingest -> parse -> chunk -> notes -> store -> search/export/share. All local."""
import hashlib
import os
import time

from .adapters import ADAPTERS, VoiceAdapter
from .chunk import chunk_turns
from .consent import normalize_consent
from .errors import (AdapterError, Disabled, LimitExceeded, NotFound, PathNotAllowed)
from .export import render_markdown, write_export
from .parse import parse_transcript
from .redact import redact
from .summarize import ExtractiveSummarizer, participants
from .text import injection_flags, sanitize, wrap_untrusted

DAY = 86400.0


class MeetingNotes:
    def __init__(self, cfg, store, summarizer=None, voice=None, clock=time.time, log=None):
        self.cfg, self.store, self.clock, self.log = cfg, store, clock, log
        self._purged = 0
        self.extractive = ExtractiveSummarizer(max_items=cfg.max_items, max_summary_chars=cfg.max_summary_chars)
        self.summarizer = summarizer or self.extractive
        self.voice = VoiceAdapter(voice) if voice is not None and not isinstance(voice, VoiceAdapter) else voice

    # --- helpers -------------------------------------------------------------------------------------------
    def _enter(self):
        if not self.cfg.enabled:
            raise Disabled("meeting notes are disabled")
        self._purged = self.store.purge_expired()   # retention: expired meetings are deleted on every call

    def _log(self, event, **kv):             # ids and counts only - never transcript text
        if self.log:
            self.log(event, kv)

    def _notes(self, turns):
        s, warn = self.summarizer, []
        if getattr(s, "is_llm", False) and not self.cfg.llm_enabled:
            s, warn = self.extractive, ["llm_disabled"]
        try:
            notes = s.summarize(turns)
        except Exception as e:
            notes = self.extractive.summarize(turns)
            warn.append("summarizer_failed:" + type(e).__name__)
        notes["warnings"] = list(notes.get("warnings", [])) + warn
        notes["participants"] = participants(turns)
        return notes

    def _view(self, m, notes=True):
        v = {"id": m["id"], "title": m["title"], "source": m["source"], "created": m["created"],
             "retention_until": m["retention_until"], "turns": m["turn_count"], "chunks": m["chunk_count"],
             "chars": m["char_count"], "transcript_stored": m["transcript_stored"],
             "consent_by": m["consent"].get("by"), "allow_sharing": m["consent"].get("allow_sharing", False)}
        if notes:
            v["notes"] = m["notes"]
        return v

    def _days(self, days):
        d = self.cfg.retention_days if days is None else days
        if isinstance(d, bool) or not isinstance(d, int) or not 1 <= d <= self.cfg.max_retention_days:
            raise ValueError("retention_days must be an integer in 1..%d" % self.cfg.max_retention_days)
        return d

    # --- ingest --------------------------------------------------------------------------------------------
    def ingest_text(self, text, title=None, fmt="auto", source="paste", consent=None, retention_days=None,
                    store_transcript=True, summarize=True):
        self._enter()
        c = normalize_consent(consent, self.clock)          # first: nothing is parsed or kept without consent
        if not isinstance(text, str):
            raise ValueError("transcript must be a string")
        if len(text.encode("utf-8", "replace")) > self.cfg.max_transcript_bytes:
            raise LimitExceeded("transcript too large")
        days = self._days(retention_days)
        flags = injection_flags(text)
        turns = parse_transcript(text, fmt, self.cfg.max_turns, self.cfg.max_turn_chars)
        chunks = chunk_turns(turns, self.cfg.chunk_chars, self.cfg.chunk_overlap_turns)
        notes = self._notes(turns) if summarize else None
        if notes is not None and flags:
            notes["warnings"].append("transcript_has_instruction_like_text:" + ",".join(flags))
        meeting = {"title": sanitize(redact(title), 120) if isinstance(title, str) and title.strip() else "Untitled meeting",
                   "source": sanitize(redact(source), 40) or "paste", "retention_until": self.clock() + days * DAY,
                   "consent": c, "notes": notes, "char_count": sum(len(t.text) for t in turns),
                   "sha256": hashlib.sha256("\n".join("%s|%s" % (t.speaker, t.text) for t in turns).encode()).hexdigest()}
        keep_t = bool(store_transcript)
        mid = self.store.add(meeting, turns if keep_t else [], chunks if keep_t else [])
        self._log("ingested", id=mid, turns=len(turns), source=meeting["source"])
        return wrap_untrusted(self._view(self.store.get(mid)))

    def _read_allowed(self, path):
        if not isinstance(path, str) or not path or "\x00" in path:
            raise PathNotAllowed("bad path")
        real = os.path.realpath(path)
        dirs = [os.path.realpath(d) for d in self.cfg.import_dirs]
        if not any(real == d or real.startswith(d + os.sep) for d in dirs):
            raise PathNotAllowed("path is outside the allowed import directories")
        if not os.path.isfile(real):
            raise NotFound("file not found")
        with open(real, "rb") as f:
            data = f.read(self.cfg.max_transcript_bytes + 1)
        if len(data) > self.cfg.max_transcript_bytes:
            raise LimitExceeded("file too large")
        return real, data.decode("utf-8-sig", errors="replace")

    def ingest_file(self, path, adapter=None, title=None, consent=None, **kw):
        self._enter()
        normalize_consent(consent, self.clock)
        ad = None
        if adapter is not None:
            ad = ADAPTERS.get(adapter) if isinstance(adapter, str) else None
            if ad is None:
                raise ValueError("unknown adapter (use zoom, teams or meet)")
        real, text = self._read_allowed(path)
        ext = os.path.splitext(real)[1].lower()
        fmt = {".vtt": "vtt", ".srt": "srt"}.get(ext, "auto")      # anything else: content-sniffed
        return self.ingest_text(text, title or os.path.splitext(os.path.basename(real))[0], fmt,
                                ad.source if ad else "file", consent, **kw)

    def ingest_audio_file(self, path, consent=None, lang=None, title=None, **kw):
        self._enter()
        normalize_consent(consent, self.clock)               # consent BEFORE any audio is touched
        if self.voice is None:
            raise AdapterError("no voice adapter configured")
        return self.ingest_text(self.voice.transcribe_file(path, lang), title, "plain", "voice-file", consent, **kw)

    def ingest_voice_capture(self, consent=None, max_seconds=None, lang=None, title=None, **kw):
        self._enter()
        normalize_consent(consent, self.clock)
        if self.voice is None:
            raise AdapterError("no voice adapter configured")
        return self.ingest_text(self.voice.capture(max_seconds, lang), title, "plain", "voice-live", consent, **kw)

    # --- read / manage -------------------------------------------------------------------------------------
    def summarize(self, meeting_id):
        self._enter()
        m = self.store.get(meeting_id)
        if not m["transcript_stored"]:
            raise NotFound("transcript was not stored for this meeting; cannot re-summarise")
        from .parse import Turn
        rows = self.store.turns(meeting_id, 0, self.cfg.max_turns)
        notes = self._notes([Turn(r["speaker"], r["start"], r["end"], r["text"]) for r in rows])
        self.store.set_notes(meeting_id, notes)
        return wrap_untrusted(self._view(self.store.get(meeting_id)))

    def get(self, meeting_id, include_transcript=False, offset=0, limit=100):
        self._enter()
        m = self.store.get(meeting_id)
        v = self._view(m)
        if include_transcript:
            limit = max(1, min(int(limit), 500))
            v["transcript"] = self.store.turns(meeting_id, int(offset), limit) if m["transcript_stored"] else []
        return wrap_untrusted(v)

    def list(self, limit=20, offset=0):
        self._enter()
        limit = max(1, min(int(limit), self.cfg.max_results))
        return wrap_untrusted([self._view(m, notes=False) for m in self.store.list(limit, max(0, int(offset)))])

    def search(self, query, limit=10):
        self._enter()
        return wrap_untrusted(self.store.search(query, max(1, min(int(limit), self.cfg.max_results))))

    def delete(self, meeting_id):
        self._enter()
        return {"deleted": self.store.delete(meeting_id)}

    def purge_expired(self):
        self._enter()
        return {"purged": self._purged}      # _enter() just purged; explicit tool for the UI / routines

    def export_markdown(self, meeting_id, include_transcript=False):
        self._enter()
        m = self.store.get(meeting_id)
        turns = self.store.turns(meeting_id, 0, self.cfg.max_turns) if include_transcript and m["transcript_stored"] else None
        return render_markdown(m, turns, self.cfg.redact_pii_in_exports)

    def export_file(self, meeting_id, path, include_transcript=False, overwrite=False):
        text = self.export_markdown(meeting_id, include_transcript)
        return write_export(text, path, self.cfg.export_dirs, overwrite is True)

    def status(self):
        self._enter()
        return {"enabled": True, "meetings": self.store.count(), "retention_days_default": self.cfg.retention_days,
                "summarizer": getattr(self.summarizer, "name", "custom"),
                "llm_in_use": bool(getattr(self.summarizer, "is_llm", False) and self.cfg.llm_enabled),
                "voice_adapter": self.voice is not None, "writes_enabled": self.cfg.writes_enabled,
                "import_dirs": len(self.cfg.import_dirs), "export_dirs": len(self.cfg.export_dirs)}
