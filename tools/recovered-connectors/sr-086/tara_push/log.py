"""Local delivery log + pending queue in SQLite (file created chmod 600). Never stores notification text."""
import os
import sqlite3
import threading

SENT_LIKE = ("sent", "uncertain")
LIVE = ("sent", "uncertain", "queued_digest", "deferred_quiet", "rate_queued")

_SCHEMA = """
CREATE TABLE IF NOT EXISTS events(
  id INTEGER PRIMARY KEY AUTOINCREMENT, ts REAL NOT NULL, category TEXT, priority INTEGER, backend TEXT,
  mode TEXT, status TEXT NOT NULL, attempts INTEGER DEFAULT 0, http_status INTEGER, error_code TEXT, dedup TEXT);
CREATE INDEX IF NOT EXISTS ev_ts ON events(ts);
CREATE INDEX IF NOT EXISTS ev_dedup ON events(dedup, ts);
CREATE TABLE IF NOT EXISTS pending(
  id INTEGER PRIMARY KEY AUTOINCREMENT, ts REAL NOT NULL, category TEXT NOT NULL, priority INTEGER NOT NULL,
  reason TEXT NOT NULL, ref TEXT, dedup TEXT);
"""


class DeliveryLog:
    def __init__(self, path=":memory:"):
        self.path, self.lock = path, threading.RLock()
        if path != ":memory:":
            fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
            os.close(fd)
            os.chmod(path, 0o600)
        self.db = sqlite3.connect(path, check_same_thread=False)
        self.db.executescript(_SCHEMA)

    def close(self):
        with self.lock:
            self.db.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def record(self, ts, category, priority, backend, mode, status, attempts=0, http_status=None, error_code=None,
               dedup=None):
        with self.lock, self.db:
            cur = self.db.execute(
                "INSERT INTO events(ts,category,priority,backend,mode,status,attempts,http_status,error_code,dedup)"
                " VALUES(?,?,?,?,?,?,?,?,?,?)",
                (ts, category, priority, backend, mode, status, attempts, http_status, error_code, dedup))
            return cur.lastrowid

    def count_sent_since(self, since):
        with self.lock:
            r = self.db.execute("SELECT COUNT(*) FROM events WHERE ts>=? AND status IN ('sent','uncertain')", (since,))
            return r.fetchone()[0]

    def seen_dedup(self, dedup, since):
        with self.lock:
            q = "SELECT 1 FROM events WHERE dedup=? AND ts>=? AND status IN (%s) LIMIT 1" % ",".join("?" * len(LIVE))
            return self.db.execute(q, (dedup, since) + LIVE).fetchone() is not None

    def add_pending(self, ts, category, priority, reason, ref, dedup):
        with self.lock, self.db:
            self.db.execute("INSERT INTO pending(ts,category,priority,reason,ref,dedup) VALUES(?,?,?,?,?,?)",
                            (ts, category, priority, reason, ref, dedup))

    def pending_count(self):
        with self.lock:
            return self.db.execute("SELECT COUNT(*) FROM pending").fetchone()[0]

    def pending_rows(self, limit):
        with self.lock:
            cur = self.db.execute("SELECT id,ts,category,priority,reason,ref FROM pending ORDER BY id LIMIT ?", (limit,))
            return [dict(zip(("id", "ts", "category", "priority", "reason", "ref"), r)) for r in cur.fetchall()]

    def delete_pending(self, ids):
        ids = list(ids)
        if not ids:
            return
        with self.lock, self.db:
            self.db.execute("DELETE FROM pending WHERE id IN (%s)" % ",".join("?" * len(ids)), ids)

    def recent(self, limit=50):
        with self.lock:
            cur = self.db.execute(
                "SELECT ts,category,priority,backend,mode,status,attempts,http_status,error_code FROM events"
                " ORDER BY id DESC LIMIT ?", (max(1, min(int(limit), 500)),))
            cols = ("ts", "category", "priority", "backend", "mode", "status", "attempts", "http_status", "error_code")
            return [dict(zip(cols, r)) for r in cur.fetchall()]

    def purge(self, now, retention_days, max_rows):
        with self.lock, self.db:
            self.db.execute("DELETE FROM events WHERE ts<?", (now - retention_days * 86400,))
            self.db.execute("DELETE FROM events WHERE id NOT IN (SELECT id FROM events ORDER BY id DESC LIMIT ?)", (max_rows,))
            self.db.execute("DELETE FROM pending WHERE ts<?", (now - retention_days * 86400,))

    def forget_all(self):
        with self.lock, self.db:
            self.db.execute("DELETE FROM events")
            self.db.execute("DELETE FROM pending")
