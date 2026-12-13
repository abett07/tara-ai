"""Local SQLite store for inbound/outbound messages, per-number state and opt-outs. Parameterised SQL only.
Everything stays on this computer. Message text is stored in clear (no encryption at rest: see README)."""
import sqlite3
import threading
import time

_SCHEMA = """
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  wamid TEXT NOT NULL UNIQUE,
  wa_id TEXT NOT NULL,
  direction TEXT NOT NULL CHECK (direction IN ('in','out')),
  mtype TEXT NOT NULL,
  text TEXT NOT NULL DEFAULT '',
  ts INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT '',
  media_id TEXT,
  media_mime TEXT,
  received INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_messages_conv ON messages (wa_id, ts);
CREATE TABLE IF NOT EXISTS contacts (
  wa_id TEXT PRIMARY KEY,
  profile_name TEXT NOT NULL DEFAULT '',
  last_inbound INTEGER NOT NULL DEFAULT 0,
  opted_out INTEGER NOT NULL DEFAULT 0,
  opted_out_at INTEGER NOT NULL DEFAULT 0
);
"""
STATUS_ORDER = {"": 0, "accepted": 1, "sent": 2, "delivered": 3, "read": 4, "failed": 5}


def _like_escape(s):
    return s.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")


class MessageStore:
    def __init__(self, path=":memory:", clock=time.time, max_messages=50000, retention_days=90):
        self._clock, self.max_messages, self.retention_days = clock, max_messages, retention_days
        self._lock = threading.RLock()
        self._db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        self._db.row_factory = sqlite3.Row
        self._db.executescript(_SCHEMA)

    def close(self):
        with self._lock:
            self._db.close()

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self.close()

    # ---- writes -------------------------------------------------------------------------------------
    def add_message(self, wamid, wa_id, direction, mtype, text, ts, status="", media_id=None, media_mime=None):
        """Insert a message. Returns True if new, False if this wamid was already stored (Meta retries)."""
        with self._lock:
            cur = self._db.execute(
                "INSERT OR IGNORE INTO messages (wamid, wa_id, direction, mtype, text, ts, status, media_id, "
                "media_mime, received) VALUES (?,?,?,?,?,?,?,?,?,?)",
                (wamid, wa_id, direction, mtype, text, int(ts), status, media_id, media_mime, int(self._clock())))
            inserted = cur.rowcount == 1
            if inserted and direction == "in":
                self._db.execute(
                    "INSERT INTO contacts (wa_id, last_inbound) VALUES (?, ?) "
                    "ON CONFLICT(wa_id) DO UPDATE SET last_inbound = MAX(last_inbound, excluded.last_inbound)",
                    (wa_id, int(ts)))
            if inserted:
                self._enforce_caps()
            return inserted

    def set_profile_name(self, wa_id, name):
        with self._lock:
            self._db.execute(
                "INSERT INTO contacts (wa_id, profile_name) VALUES (?, ?) "
                "ON CONFLICT(wa_id) DO UPDATE SET profile_name = excluded.profile_name", (wa_id, name))

    def update_status(self, wamid, status):
        """Statuses only move forward (sent < delivered < read); 'failed' always wins. Returns True if changed."""
        with self._lock:
            row = self._db.execute("SELECT status FROM messages WHERE wamid = ? AND direction = 'out'",
                                   (wamid,)).fetchone()
            if row is None:
                return False
            old = row["status"]
            if status != "failed" and STATUS_ORDER.get(status, 0) <= STATUS_ORDER.get(old, 0):
                return False
            self._db.execute("UPDATE messages SET status = ? WHERE wamid = ?", (status, wamid))
            return True

    def set_optout(self, wa_id, flag, ts=None):
        with self._lock:
            ts = int(self._clock() if ts is None else ts)
            self._db.execute(
                "INSERT INTO contacts (wa_id, opted_out, opted_out_at) VALUES (?, ?, ?) "
                "ON CONFLICT(wa_id) DO UPDATE SET opted_out = excluded.opted_out, opted_out_at = excluded.opted_out_at",
                (wa_id, 1 if flag else 0, ts if flag else 0))

    def prune(self):
        """Delete messages older than retention_days (0 = keep). Returns the number deleted."""
        if not self.retention_days:
            return 0
        cutoff = int(self._clock()) - self.retention_days * 86400
        with self._lock:
            return self._db.execute("DELETE FROM messages WHERE ts < ?", (cutoff,)).rowcount

    def _enforce_caps(self):
        n = self._db.execute("SELECT COUNT(*) FROM messages").fetchone()[0]
        if n > self.max_messages:
            self._db.execute("DELETE FROM messages WHERE id IN (SELECT id FROM messages ORDER BY ts ASC, id ASC "
                             "LIMIT ?)", (n - self.max_messages,))

    def delete_conversation(self, wa_id):
        """Erase all stored messages and the profile name for a number (opt-out flag is kept)."""
        with self._lock:
            n = self._db.execute("DELETE FROM messages WHERE wa_id = ?", (wa_id,)).rowcount
            self._db.execute("UPDATE contacts SET profile_name = '' WHERE wa_id = ?", (wa_id,))
            return n

    # ---- reads --------------------------------------------------------------------------------------
    def count(self):
        with self._lock:
            return self._db.execute("SELECT COUNT(*) FROM messages").fetchone()[0]

    def contact(self, wa_id):
        with self._lock:
            r = self._db.execute("SELECT * FROM contacts WHERE wa_id = ?", (wa_id,)).fetchone()
            return dict(r) if r else None

    def last_inbound(self, wa_id):
        c = self.contact(wa_id)
        return c["last_inbound"] if c else 0

    def is_opted_out(self, wa_id):
        c = self.contact(wa_id)
        return bool(c and c["opted_out"])

    def optouts(self, limit=100):
        with self._lock:
            rows = self._db.execute("SELECT wa_id, opted_out_at FROM contacts WHERE opted_out = 1 "
                                    "ORDER BY opted_out_at DESC LIMIT ?", (int(limit),)).fetchall()
            return [dict(r) for r in rows]

    def conversations(self, numbers, limit=25):
        """One row per number in 'numbers' that has stored messages, newest activity first."""
        numbers = list(numbers)
        if not numbers:
            return []
        marks = ",".join("?" * len(numbers))
        with self._lock:
            rows = self._db.execute(
                "SELECT m.wa_id AS wa_id, COUNT(*) AS messages, MAX(m.ts) AS last_ts, "
                "COALESCE(c.profile_name,'') AS profile_name, COALESCE(c.last_inbound,0) AS last_inbound, "
                "COALESCE(c.opted_out,0) AS opted_out FROM messages m LEFT JOIN contacts c ON c.wa_id = m.wa_id "
                "WHERE m.wa_id IN (%s) GROUP BY m.wa_id ORDER BY last_ts DESC LIMIT ?" % marks,
                numbers + [int(limit)]).fetchall()
            return [dict(r) for r in rows]

    def messages(self, wa_id, limit=20, before_ts=None):
        """Newest 'limit' messages of a conversation, returned oldest first."""
        with self._lock:
            if before_ts is None:
                rows = self._db.execute("SELECT * FROM messages WHERE wa_id = ? ORDER BY ts DESC, id DESC LIMIT ?",
                                        (wa_id, int(limit))).fetchall()
            else:
                rows = self._db.execute("SELECT * FROM messages WHERE wa_id = ? AND ts < ? ORDER BY ts DESC, "
                                        "id DESC LIMIT ?", (wa_id, int(before_ts), int(limit))).fetchall()
            return [dict(r) for r in reversed(rows)]

    def search(self, numbers, query, limit=20):
        numbers = list(numbers)
        if not numbers:
            return []
        marks = ",".join("?" * len(numbers))
        with self._lock:
            rows = self._db.execute(
                "SELECT * FROM messages WHERE wa_id IN (%s) AND text LIKE ? ESCAPE '\\' ORDER BY ts DESC, id DESC "
                "LIMIT ?" % marks, numbers + ["%" + _like_escape(query) + "%", int(limit)]).fetchall()
            return [dict(r) for r in rows]

    def get_message(self, wamid):
        with self._lock:
            r = self._db.execute("SELECT * FROM messages WHERE wamid = ?", (wamid,)).fetchone()
            return dict(r) if r else None
