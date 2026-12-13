"""Local SQLite store. Holds ONLY: SHA-256 keys of processed Message-IDs (dedupe), IMAP position, a send log used for
rate limits (hashed recipients), timestamps. No addresses, subjects or bodies are ever written. File mode 0600.
Retention: purge() deletes rows older than the retention period; a row cap trims the oldest rows."""
import hashlib
import os
import sqlite3
import stat
import threading
import time

from .errors import StoreError

SCHEMA = (
    "CREATE TABLE IF NOT EXISTS processed (key TEXT PRIMARY KEY, seen REAL NOT NULL, state TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS sent (id INTEGER PRIMARY KEY AUTOINCREMENT, ts REAL NOT NULL, rcpt TEXT NOT NULL, draft TEXT NOT NULL)",
    "CREATE INDEX IF NOT EXISTS sent_ts ON sent (ts)",
    "CREATE INDEX IF NOT EXISTS processed_seen ON processed (seen)",
)


def sha(text):
    return hashlib.sha256(text.encode("utf-8", "replace")).hexdigest()


class ProcessedStore:
    def __init__(self, path=":memory:", clock=time.time, max_rows=50000):
        self._clock, self.max_rows, self.path = clock, max_rows, path
        self._lock = threading.RLock()
        if path != ":memory:":
            self._prepare_file(path)
        try:
            self._db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
            for stmt in SCHEMA:
                self._db.execute(stmt)
        except sqlite3.Error:
            raise StoreError("cannot open the local store") from None

    @staticmethod
    def _prepare_file(path):
        try:
            if os.path.exists(path):
                st = os.stat(path)
                if os.name == "posix" and st.st_mode & (stat.S_IRWXG | stat.S_IRWXO):
                    raise StoreError("store file permissions too open (use chmod 600)")
            else:
                os.close(os.open(path, os.O_CREAT | os.O_WRONLY | os.O_EXCL, 0o600))
        except OSError:
            raise StoreError("cannot create the local store file") from None

    def close(self):
        with self._lock:
            try:
                self._db.close()
            except sqlite3.Error:
                pass

    def _x(self, sql, args=()):
        with self._lock:
            try:
                return self._db.execute(sql, args)
            except sqlite3.Error:
                raise StoreError("local store error") from None

    # ---- dedupe ----
    def is_processed(self, key):
        return self._x("SELECT 1 FROM processed WHERE key=?", (key,)).fetchone() is not None

    def mark(self, key, state="ok"):
        self._x("INSERT OR REPLACE INTO processed (key, seen, state) VALUES (?,?,?)", (key, self._clock(), state))
        n = self._x("SELECT COUNT(*) FROM processed").fetchone()[0]
        if n > self.max_rows:
            self._x("DELETE FROM processed WHERE key IN (SELECT key FROM processed ORDER BY seen ASC LIMIT ?)",
                    (n - self.max_rows,))

    def count_processed(self):
        return self._x("SELECT COUNT(*) FROM processed").fetchone()[0]

    # ---- meta ----
    def get_meta(self, k, default=None):
        r = self._x("SELECT v FROM meta WHERE k=?", (k,)).fetchone()
        return r[0] if r else default

    def set_meta(self, k, v):
        self._x("INSERT OR REPLACE INTO meta (k, v) VALUES (?,?)", (k, str(v)))

    # ---- send log (rate limits) ----
    def record_send(self, draft_id, rcpt_hashes, ts=None):
        ts = self._clock() if ts is None else ts
        for h in rcpt_hashes:
            self._x("INSERT INTO sent (ts, rcpt, draft) VALUES (?,?,?)", (ts, h, draft_id))

    def sent_messages_since(self, since):
        """Number of distinct sends (drafts) since the given time."""
        return self._x("SELECT COUNT(DISTINCT draft) FROM sent WHERE ts>?", (since,)).fetchone()[0]

    def sent_to_since(self, rcpt_hash, since):
        return self._x("SELECT COUNT(*) FROM sent WHERE rcpt=? AND ts>?", (rcpt_hash, since)).fetchone()[0]

    def send_times_since(self, since):
        return [r[0] for r in self._x("SELECT MIN(ts) FROM sent WHERE ts>? GROUP BY draft ORDER BY 1", (since,))]

    def recipient_times_since(self, rcpt_hash, since):
        return [r[0] for r in self._x("SELECT ts FROM sent WHERE rcpt=? AND ts>? ORDER BY ts", (rcpt_hash, since))]

    # ---- retention ----
    def purge(self, retention_days):
        cutoff = self._clock() - retention_days * 86400.0
        p = self._x("DELETE FROM processed WHERE seen<?", (cutoff,)).rowcount
        s = self._x("DELETE FROM sent WHERE ts<?", (cutoff,)).rowcount
        return {"processed_deleted": p, "send_log_deleted": s}

    def stats(self):
        return {"processed": self.count_processed(),
                "send_log_rows": self._x("SELECT COUNT(*) FROM sent").fetchone()[0]}
