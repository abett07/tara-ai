"""In-memory store of imported meetings with consent + retention. Nothing is ever written to disk by this package
(privacy): after a restart the user imports again. Expired meetings are invisible at once and dropped on the next call."""
import copy
import re
import threading
import time

from .errors import LimitExceeded, NotFound

_ID = re.compile(r"^gm_[0-9a-f]{12}$")
_WORD = re.compile(r"[a-z0-9][a-z0-9'\-]+")


class MeetingStore:
    def __init__(self, clock=time.time, max_meetings=200):
        self._clock, self.max_meetings = clock, max_meetings
        self._m, self.lock = {}, threading.RLock()

    def put(self, meeting_id, meeting, consent, retention_days, transcript_kept):
        with self.lock:
            self.purge_expired()
            if meeting_id not in self._m and len(self._m) >= self.max_meetings:
                raise LimitExceeded("store is full; delete some meetings first")
            now = self._clock()
            self._m[meeting_id] = {"id": meeting_id, "meeting": copy.deepcopy(meeting), "consent": dict(consent),
                                   "imported": now, "retention_days": retention_days,
                                   "retention_until": now + retention_days * 86400, "transcript_kept": transcript_kept}
            return meeting_id

    def get(self, meeting_id):
        with self.lock:
            self.purge_expired()
            rec = self._m.get(meeting_id) if isinstance(meeting_id, str) and _ID.match(meeting_id) else None
            if rec is None:
                raise NotFound("no such meeting")
            return copy.deepcopy(rec)

    def list(self, limit=50, offset=0):
        with self.lock:
            self.purge_expired()
            recs = sorted(self._m.values(), key=lambda r: (-r["imported"], r["id"]))[offset:offset + limit]
            return [{"meeting_id": r["id"], "title": r["meeting"]["title"], "created": r["meeting"]["created"],
                     "imported": r["imported"], "retention_until": r["retention_until"],
                     "transcript_kept": r["transcript_kept"]} for r in recs]

    def delete(self, meeting_id):
        with self.lock:
            return self._m.pop(meeting_id, None) is not None

    def purge_expired(self):
        with self.lock:
            now = self._clock()
            dead = [k for k, r in self._m.items() if r["retention_until"] <= now]
            for k in dead:
                del self._m[k]
            return len(dead)

    def count(self):
        with self.lock:
            self.purge_expired()
            return len(self._m)

    def search(self, query, limit=20):
        words = _WORD.findall(str(query).lower())[:8]
        if not words:
            return []
        hits = []
        with self.lock:
            self.purge_expired()
            for r in self._m.values():
                m = r["meeting"]
                segs = [("title", m["title"], None)]
                segs += [("notes", p, None) for p in m["notes"].split("\n") if p.strip()]
                segs += [("transcript", t["text"], t["start"]) for t in m["turns"]]
                for where, text, start in segs:
                    low = text.lower()
                    if all(w in low for w in words):
                        i = max(0, low.find(words[0]) - 60)
                        hits.append({"meeting_id": r["id"], "title": m["title"], "where": where, "start": start,
                                     "snippet": text[i:i + 240], "score": sum(low.count(w) for w in words)})
        hits.sort(key=lambda h: (-h["score"], h["meeting_id"], h["where"]))
        return hits[:limit]
