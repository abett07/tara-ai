"""Local SQLite store: messages (dedupe by message id), per-number consent records (opt-in with evidence, opt-out)
and a capability cache. Parameterised SQL only. Everything stays on this computer. Message text is stored in clear
(no encryption at rest: see README)."""
import sqlite3
import threading
import time

_SCHEMA = """
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  msg_id TEXT NOT NULL UNIQUE,
  number TEXT NOT NULL,
  direction TEXT NOT NULL CHECK (direction IN ('in','out')),
  mtype TEXT NOT NULL,
  text TEXT NOT NULL DEFAULT '',
  ts INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT '',
  received INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_messages_conv ON messages (number, ts);
CREATE TABLE IF NOT EXISTS contacts (
  number TEXT PRIMARY KEY,
  last_inbound INTEGER NOT NULL DEFAULT 0,
  opted_in INTEGER NOT NULL DEFAULT 0,
  opted_in_at INTEGER NOT NULL DEFAULT 0,
  optin_source TEXT NOT NULL DEFAULT '',
  opted_out INTEGER NOT NULL DEFAULT 0,
  opted_out_at INTEGER NOT NULL DEFAULT 0,
  capable INTEGER,
  capable_checked INTEGER NOT NULL DEFAULT 0,
  features TEXT NOT NULL DEFAULT ''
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

    # ---- messages -----------------------------------------------------------------------------------
    def add_message(self, msg_id, number, direction, mtype, text, ts, status=""):
        """Insert a message. Returns True if new, False if this id was already stored (webhook retries)."""
        if direction not in ("in", "out"):
            raise ValueError("direction must be 'in' or 'out'")      # INSERT OR IGNORE would hide a CHECK failure
        with self._lock:
            cur = self._db.execute(
                "INSERT OR IGNORE INTO messages (msg_id, number, direction, mtype, text, ts, status, received) "
                "VALUES (?,?,?,?,?,?,?,?)",
                (msg_id, number, direction, mtype, text, int(ts), status, int(self._clock())))
            inserted = cur.rowcount == 1
            if inserted and direction == "in":
                self._db.execute(
                    "INSERT INTO contacts (number, last_inbound) VALUES (?, ?) "
                    "ON CONFLICT(number) DO UPDATE SET last_inbound = MAX(last_inbound, excluded.last_inbound)",
                    (number, int(ts)))
            if inserted:
                self._enforce_caps()
            return inserted

    def update_status(self, msg_id, status):
        """Statuses only move forward (sent < delivered < read); 'failed' always wins. True if changed."""
        with self._lock:
            row = self._db.execute("SELECT status FROM messages WHERE msg_id = ? AND direction = 'out'",
                                   (msg_id,)).fetchone()
            if row is None:
                return False
            old = row["status"]
            if status != "failed" and STATUS_ORDER.get(status, 0) <= STATUS_ORDER.get(old, 0):
                return False
            self._db.execute("UPDATE messages SET status = ? WHERE msg_id = ?", (status, msg_id))
            return True

    def prune(self):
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

    def delete_conversation(self, number):
        """Erase all stored messages for a number (consent records are kept)."""
        with self._lock:
            return self._db.execute("DELETE FROM messages WHERE number = ?", (number,)).rowcount

    def count(self):
        with self._lock:
            return self._db.execute("SELECT COUNT(*) FROM messages").fetchone()[0]

    def get_message(self, msg_id):
        with self._lock:
            r = self._db.execute("SELECT * FROM messages WHERE msg_id = ?", (msg_id,)).fetchone()
            return dict(r) if r else None

    def messages(self, number, limit=20, before_ts=None):
        """Newest 'limit' messages of a conversation, returned oldest first."""
        with self._lock:
            if before_ts is None:
                rows = self._db.execute("SELECT * FROM messages WHERE number = ? ORDER BY ts DESC, id DESC LIMIT ?",
                                        (number, int(limit))).fetchall()
            else:
                rows = self._db.execute("SELECT * FROM messages WHERE number = ? AND ts < ? ORDER BY ts DESC, "
                                        "id DESC LIMIT ?", (number, int(before_ts), int(limit))).fetchall()
            return [dict(r) for r in reversed(rows)]

    def search(self, numbers, query, limit=20):
        numbers = list(numbers)
        if not numbers:
            return []
        marks = ",".join("?" * len(numbers))
        with self._lock:
            rows = self._db.execute(
                "SELECT * FROM messages WHERE number IN (%s) AND text LIKE ? ESCAPE '\\' ORDER BY ts DESC, id DESC "
                "LIMIT ?" % marks, numbers + ["%" + _like_escape(query) + "%", int(limit)]).fetchall()
            return [dict(r) for r in rows]

    def conversations(self, numbers, limit=25):
        numbers = list(numbers)
        if not numbers:
            return []
        marks = ",".join("?" * len(numbers))
        with self._lock:
            rows = self._db.execute(
                "SELECT m.number AS number, COUNT(*) AS messages, MAX(m.ts) AS last_ts, "
                "COALESCE(c.opted_in,0) AS opted_in, COALESCE(c.opted_out,0) AS opted_out "
                "FROM messages m LEFT JOIN contacts c ON c.number = m.number "
                "WHERE m.number IN (%s) GROUP BY m.number ORDER BY last_ts DESC LIMIT ?" % marks,
                numbers + [int(limit)]).fetchall()
            return [dict(r) for r in rows]

    # ---- consent -------------------------------------------------------------------------------------
    def contact(self, number):
        with self._lock:
            r = self._db.execute("SELECT * FROM contacts WHERE number = ?", (number,)).fetchone()
            return dict(r) if r else None

    def set_optin(self, number, source, ts=None):
        """Record an opt-in with evidence text. Does NOT clear an opt-out (see clear_optout)."""
        with self._lock:
            ts = int(self._clock() if ts is None else ts)
            self._db.execute(
                "INSERT INTO contacts (number, opted_in, opted_in_at, optin_source) VALUES (?, 1, ?, ?) "
                "ON CONFLICT(number) DO UPDATE SET opted_in = 1, opted_in_at = excluded.opted_in_at, "
                "optin_source = excluded.optin_source", (number, ts, source))

    def set_optout(self, number, ts=None):
        """An opt-out also withdraws the opt-in. Honoured for any number."""
        with self._lock:
            ts = int(self._clock() if ts is None else ts)
            self._db.execute(
                "INSERT INTO contacts (number, opted_out, opted_out_at) VALUES (?, 1, ?) "
                "ON CONFLICT(number) DO UPDATE SET opted_out = 1, opted_out_at = excluded.opted_out_at, "
                "opted_in = 0", (number, ts))

    def clear_optout(self, number, source, ts=None):
        """Only the webhook calls this, for an inbound opt-in keyword from that same number."""
        with self._lock:
            ts = int(self._clock() if ts is None else ts)
            self._db.execute(
                "INSERT INTO contacts (number, opted_in, opted_in_at, optin_source) VALUES (?, 1, ?, ?) "
                "ON CONFLICT(number) DO UPDATE SET opted_out = 0, opted_out_at = 0, opted_in = 1, "
                "opted_in_at = excluded.opted_in_at, optin_source = excluded.optin_source", (number, ts, source))

    def is_opted_out(self, number):
        c = self.contact(number)
        return bool(c and c["opted_out"])

    def is_opted_in(self, number, max_age_seconds=0):
        c = self.contact(number)
        if not c or not c["opted_in"] or c["opted_out"]:
            return False
        if max_age_seconds and int(self._clock()) - c["opted_in_at"] > max_age_seconds:
            return False
        return True

    def optouts(self, limit=100):
        with self._lock:
            rows = self._db.execute("SELECT number, opted_out_at FROM contacts WHERE opted_out = 1 "
                                    "ORDER BY opted_out_at DESC LIMIT ?", (int(limit),)).fetchall()
            return [dict(r) for r in rows]

    # ---- capability cache ----------------------------------------------------------------------------
    def set_capability(self, number, capable, features=""):
        with self._lock:
            self._db.execute(
                "INSERT INTO contacts (number, capable, capable_checked, features) VALUES (?, ?, ?, ?) "
                "ON CONFLICT(number) DO UPDATE SET capable = excluded.capable, "
                "capable_checked = excluded.capable_checked, features = excluded.features",
                (number, None if capable is None else (1 if capable else 0), int(self._clock()), features))

    def capability(self, number, max_age):
        """Return (capable_or_None, features_csv, age_seconds) or None when unknown/stale."""
        c = self.contact(number)
        if not c or not c["capable_checked"] or c["capable"] is None:
            return None
        age = int(self._clock()) - c["capable_checked"]
        if age > max_age:
            return None
        return bool(c["capable"]), c["features"], age
