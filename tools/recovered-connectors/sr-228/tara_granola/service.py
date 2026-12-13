"""GranolaService: list / import / get / search / action items over a read-only source, with consent + retention."""
import time

from .actions import extract_action_items
from .config import GranolaConfig
from .consent import normalize_consent
from .errors import Disabled, NotAvailable
from .model import make_id
from .redact import redact
from .sr114 import sr114_payload
from .store import MeetingStore
from .text import wrap_untrusted


def _int(v, name, lo, hi, default):
    if v is None:
        return default
    if isinstance(v, bool) or not isinstance(v, int) or not lo <= v <= hi:
        raise ValueError("%s must be an integer %d..%d" % (name, lo, hi))
    return v


class GranolaService:
    def __init__(self, cfg, source, store=None, clock=time.time):
        self.cfg, self.source, self.clock = cfg.validate(), source, clock
        self.store = store or MeetingStore(clock, cfg.max_store_meetings)

    def _enter(self, purge=True):
        if not self.cfg.enabled:
            raise Disabled("tara_granola is disabled (enabled=False)")
        if purge:
            self.store.purge_expired()

    def status(self):
        return {"enabled": self.cfg.enabled, "writes_enabled": self.cfg.writes_enabled, "source": self.source.name,
                "source_verified": self.source.verified, "stored_meetings": self.store.count() if self.cfg.enabled else 0,
                "handoff_targets": list(self.cfg.handoff_targets), "retention_days_default": self.cfg.retention_days,
                "persistence": "none (memory only)", "network": "none"}

    def list_source(self, limit=50, offset=0):
        self._enter()
        limit, offset = _int(limit, "limit", 1, 200, 50), _int(offset, "offset", 0, 10 ** 6, 0)
        return wrap_untrusted({"meetings": self.source.list_meetings(limit, offset)}, adapter=self.source.name,
                              source_verified=self.source.verified)

    def import_meeting(self, ref, consent, retention_days=None, store_transcript=True):
        self._enter()
        c = normalize_consent(consent, self.clock)
        days = _int(retention_days, "retention_days", 1, self.cfg.max_retention_days, self.cfg.retention_days)
        if not isinstance(ref, str) or not ref or len(ref) > 200:
            raise ValueError("ref must be a non-empty string")
        m = self.source.get_meeting(ref)
        mid = make_id(m["source"], m["ref"])
        keep = store_transcript is not False
        if not keep:
            m = dict(m, turns=[], warnings=m["warnings"] + ["transcript-not-stored"])
        self.store.put(mid, m, c, days, keep and bool(m["turns"]))
        rec = self.store.get(mid)
        return wrap_untrusted({"meeting_id": mid, "title": m["title"], "turns_kept": len(m["turns"]),
                               "action_items_found": len(extract_action_items(m, self.cfg.max_action_items)),
                               "retention_until": rec["retention_until"], "warnings": m["warnings"]})

    def list(self, limit=50, offset=0):
        self._enter()
        return wrap_untrusted({"meetings": self.store.list(_int(limit, "limit", 1, 200, 50), _int(offset, "offset", 0, 10 ** 6, 0))})

    def get(self, meeting_id, include_transcript=False, offset=0, limit=200):
        self._enter()
        rec = self.store.get(meeting_id)
        m = rec["meeting"]
        out = {"meeting_id": meeting_id, "title": m["title"], "created": m["created"], "participants": m["participants"],
               "notes": m["notes"], "action_items": extract_action_items(m, self.cfg.max_action_items),
               "warnings": m["warnings"], "retention_until": rec["retention_until"], "consent_by": rec["consent"]["by"],
               "transcript_kept": rec["transcript_kept"], "source": m["source"]}
        if include_transcript is True:
            offset, limit = _int(offset, "offset", 0, 10 ** 6, 0), _int(limit, "limit", 1, 500, 200)
            if not rec["transcript_kept"]:
                raise NotAvailable("no transcript was stored for this meeting")
            out["turns"] = m["turns"][offset:offset + limit]
            out["turns_total"] = len(m["turns"])
        return wrap_untrusted(out)

    def search(self, query, limit=20):
        self._enter()
        if not isinstance(query, str) or not query.strip() or len(query) > 200:
            raise ValueError("query must be a non-empty string of at most 200 characters")
        return wrap_untrusted({"hits": self.store.search(query, _int(limit, "limit", 1, 50, 20))})

    def action_items(self, meeting_id):
        self._enter()
        items = extract_action_items(self.store.get(meeting_id)["meeting"], self.cfg.max_action_items)
        return wrap_untrusted({"meeting_id": meeting_id, "items": [dict(i, index=n) for n, i in enumerate(items)]},
                              note="explicit = listed in the notes; heuristic = guessed from wording, verify.")

    def delete(self, meeting_id):
        self._enter()
        return {"deleted": self.store.delete(meeting_id)}

    def purge_expired(self):
        self._enter(purge=False)
        return {"purged": self.store.purge_expired()}

    def sr114(self, meeting_id, consent, redact_pii=False):
        self._enter()
        return wrap_untrusted(sr114_payload(self.store.get(meeting_id), consent, self.clock, redact_pii is True),
                              note="Arguments for SR-114 meetings_ingest_text. Nothing was sent or ingested.")
