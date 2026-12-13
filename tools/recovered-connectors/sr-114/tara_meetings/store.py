"""Local SQLite store: meetings, turns, chunks. File mode 0600, secure_delete on, retention enforced on read."""
import json
import os
import re
import secrets
import sqlite3
import threading
import time

from .errors import LimitExceeded, NotFound

_ID = re.compile(r"^mtg_[0-9a-f]{12}$")
_SCHEMA = """
CREATE TABLE IF NOT EXISTS meetings (id TEXT PRIMARY KEY, title TEXT NOT NULL, source TEXT NOT NULL,
  created REAL NOT NULL, retention_until REAL NOT NULL, consent TEXT NOT NULL, notes TEXT,
  turn_count INTEGER NOT NULL, chunk_count INTEGER NOT NULL, char_count INTEGER NOT NULL,
  sha256 TEXT NOT NULL, transcript_stored INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS turns (meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE, idx INTEGER NOT NULL,
  speaker TEXT, start REAL, end REAL, text TEXT NOT NULL, PRIMARY KEY (meeting_id, idx));
CREATE TABLE IF NOT EXISTS chunks (meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE, idx INTEGER NOT NULL,
  text TEXT NOT NULL, start REAL, end REAL, speakers TEXT NOT NULL, PRIMARY KEY (meeting_id, idx));
CREATE INDEX IF NOT EXISTS meetings_retention ON meetings(retention_until);
"""
_COLS = "id, title, source, created, retention_until, consent, notes, turn_count, chunk_count, char_count, sha256, transcript_stored"


def _meeting(r):
    return {"id": r[0], "title": r[1], "source": r[2], "created": r[3], "retention_until": r[4],
            "consent": json.loads(r[5]), "notes": json.loads(r[6]) if r[6] else None, "turn_count": r[7],
            "chunk_count": r[8], "char_count": r[9], "sha256": r[10], "transcript_stored": bool(r[11])}


def _esc(term):
    return term.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")


def snippet(text, terms, width=240):
    low = text.lower()
    pos = [low.find(t) for t in terms if low.find(t) >= 0]
    a = max(0, (min(pos) if pos else 0) - width // 4)
    s = text[a:a + width]
    return ("..." if a else "") + s + ("..." if a + width < len(text) else "")


class MeetingStore:
    def __init__(self, path=":memory:", clock=time.time, max_meetings=500):
        self.clock, self.max_meetings, self.lock = clock, max_meetings, threading.RLock()
        if path != ":memory:":
            d = os.path.dirname(os.path.abspath(path))
            os.makedirs(d, mode=0o700, exist_ok=True)
            os.close(os.open(path, os.O_RDWR | os.O_CREAT, 0o600))
            os.chmod(path, 0o600)
        self.db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        self.db.execute("PRAGMA foreign_keys=ON")
        self.db.execute("PRAGMA secure_delete=ON")
        self.db.executescript(_SCHEMA)

    def __del__(self):
        try:
            self.db.close()
        except Exception:
            pass

    def close(self):
        with self.lock:
            self.db.close()

    def count(self):
        with self.lock:
            return self.db.execute("SELECT COUNT(*) FROM meetings WHERE retention_until > ?", (self.clock(),)).fetchone()[0]

    def add(self, meeting, turns, chunks):
        """meeting: dict(title, source, retention_until, consent, notes, char_count, sha256). Returns the new id."""
        with self.lock:
            if self.count() >= self.max_meetings:
                raise LimitExceeded("too many stored meetings; delete some or wait for retention to expire")
            mid = "mtg_" + secrets.token_hex(6)
            self.db.execute("BEGIN")
            try:
                self.db.execute("INSERT INTO meetings (%s) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)" % _COLS, (
                    mid, meeting["title"], meeting["source"], self.clock(), meeting["retention_until"],
                    json.dumps(meeting["consent"]), json.dumps(meeting["notes"]) if meeting.get("notes") else None,
                    len(turns), len(chunks), meeting["char_count"], meeting["sha256"], 1 if turns else 0))
                self.db.executemany("INSERT INTO turns VALUES (?,?,?,?,?,?)",
                                    [(mid, i, t.speaker, t.start, t.end, t.text) for i, t in enumerate(turns)])
                self.db.executemany("INSERT INTO chunks VALUES (?,?,?,?,?,?)", [
                    (mid, c["idx"], c["text"], c["start"], c["end"], json.dumps(c["speakers"])) for c in chunks])
                self.db.execute("COMMIT")
            except Exception:
                self.db.execute("ROLLBACK")
                raise
            return mid

    def get(self, mid):
        with self.lock:
            r = self.db.execute("SELECT %s FROM meetings WHERE id=? AND retention_until > ?" % _COLS,
                                (mid, self.clock())).fetchone() if isinstance(mid, str) and _ID.match(mid) else None
            if r is None:
                raise NotFound("no such meeting (it may have expired)")
            return _meeting(r)

    def list(self, limit=20, offset=0):
        with self.lock:
            rows = self.db.execute("SELECT %s FROM meetings WHERE retention_until > ? ORDER BY created DESC, id LIMIT ? OFFSET ?"
                                   % _COLS, (self.clock(), int(limit), int(offset))).fetchall()
            return [_meeting(r) for r in rows]

    def turns(self, mid, offset=0, limit=200):
        self.get(mid)
        with self.lock:
            rows = self.db.execute("SELECT idx, speaker, start, end, text FROM turns WHERE meeting_id=? AND idx>=? "
                                   "ORDER BY idx LIMIT ?", (mid, int(offset), int(limit))).fetchall()
        return [{"idx": r[0], "speaker": r[1], "start": r[2], "end": r[3], "text": r[4]} for r in rows]

    def set_notes(self, mid, notes):
        self.get(mid)
        with self.lock:
            self.db.execute("UPDATE meetings SET notes=? WHERE id=?", (json.dumps(notes), mid))

    def delete(self, mid):
        with self.lock:
            if not (isinstance(mid, str) and _ID.match(mid)):
                return False
            return self.db.execute("DELETE FROM meetings WHERE id=?", (mid,)).rowcount > 0

    def purge_expired(self):
        with self.lock:
            return self.db.execute("DELETE FROM meetings WHERE retention_until <= ?", (self.clock(),)).rowcount

    def search(self, query, limit=10):
        terms = []
        for t in re.findall(r"\w{2,}", str(query).lower()):
            if t not in terms:
                terms.append(t)
        terms = terms[:8]
        if not terms:
            raise ValueError("query needs at least one word of 2+ characters")
        where = " OR ".join("LOWER(c.text) LIKE ? ESCAPE '\\'" for _ in terms)
        sql = ("SELECT c.meeting_id, c.idx, c.text, c.start, m.title FROM chunks c JOIN meetings m ON m.id=c.meeting_id "
               "WHERE m.retention_until > ? AND (%s) LIMIT 2000" % where)
        with self.lock:
            rows = self.db.execute(sql, [self.clock()] + ["%" + _esc(t) + "%" for t in terms]).fetchall()
        hits = []
        for mid, idx, text, start, title in rows:
            low = text.lower()
            found = [t for t in terms if t in low]
            hits.append(((-len(found), -sum(low.count(t) for t in found), mid, idx),
                         {"meeting_id": mid, "title": title, "chunk": idx, "start": start,
                          "snippet": snippet(text, found), "matched": found}))
        hits.sort(key=lambda h: h[0])
        return [h[1] for h in hits[:int(limit)]]
