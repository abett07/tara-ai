"""Local SQLite ledger: bookings I made, one row per operation (idempotency key), and spend per day.
Spend counts every operation that is sending, unknown or done; only a definite failure releases it."""
import json
import os
import sqlite3
import threading
import time
from datetime import datetime, timedelta, timezone

from .errors import BadRequest, CapExceeded

_SCHEMA = """
CREATE TABLE IF NOT EXISTS ops(idem_key TEXT PRIMARY KEY, draft_id TEXT, draft_sha TEXT, action TEXT,
  provider TEXT, target TEXT, booking_id TEXT, spend_minor INTEGER, day TEXT, state TEXT, detail TEXT,
  payment_ref TEXT, result_json TEXT, created REAL, updated REAL, payload_json TEXT);
CREATE TABLE IF NOT EXISTS bookings(booking_id TEXT PRIMARY KEY, provider TEXT, provider_ref TEXT, category TEXT,
  title TEXT, start TEXT, end TEXT, currency TEXT, total_minor INTEGER, status TEXT, offer_json TEXT,
  hold_expires TEXT, created REAL, updated REAL);
"""
COUNTED = ("sending", "unknown", "done")


class Ledger:
    def __init__(self, path=":memory:", clock=time.time, utc_offset_minutes=0):
        self._clock, self._off = clock, utc_offset_minutes
        self._lock = threading.RLock()
        if path != ":memory:":
            os.close(os.open(path, os.O_CREAT | os.O_RDWR, 0o600))   # owner-only file
        self._db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        self._db.row_factory = sqlite3.Row
        self._db.executescript(_SCHEMA)

    def close(self):
        with self._lock:
            self._db.close()

    def day_key(self):
        tz = timezone(timedelta(minutes=self._off))
        return datetime.fromtimestamp(self._clock(), tz).strftime("%Y-%m-%d")

    def spent_today(self, exclude_key=None):
        with self._lock:
            r = self._db.execute(
                "SELECT COALESCE(SUM(spend_minor),0) FROM ops WHERE day=? AND state IN (?,?,?) AND idem_key IS NOT ?",
                (self.day_key(),) + COUNTED + (exclude_key,)).fetchone()
            return int(r[0])

    # ---- operations ----
    def reserve(self, key, draft_id, draft_sha, action, provider, target, booking_id, spend, daily_cap, payload=None):
        """Atomically claim an idempotency key. Returns ("new"|"replay"|"blocked", row dict or None)."""
        with self._lock:
            self._db.execute("BEGIN IMMEDIATE")
            try:
                row = self._db.execute("SELECT * FROM ops WHERE idem_key=?", (key,)).fetchone()
                if row is not None:
                    if row["draft_sha"] != draft_sha:
                        raise BadRequest("idempotency key was already used for a different operation")
                    if row["state"] == "done":
                        self._db.execute("COMMIT")
                        return "replay", dict(row)
                    if row["state"] in ("sending", "unknown"):
                        self._db.execute("COMMIT")
                        return "blocked", dict(row)
                spent = self.spent_today(exclude_key=key)
                if spend > 0 and spent + spend > daily_cap:
                    raise CapExceeded("daily spend cap would be exceeded", details={
                        "spent_today_minor": spent, "this_minor": spend, "daily_cap_minor": daily_cap})
                now = self._clock()
                pj = json.dumps(payload, sort_keys=True) if payload is not None else None
                if row is None:
                    self._db.execute("INSERT INTO ops VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (
                        key, draft_id, draft_sha, action, provider, target, booking_id, spend, self.day_key(),
                        "sending", None, None, None, now, now, pj))
                else:
                    self._db.execute("UPDATE ops SET state='sending', spend_minor=?, day=?, detail=NULL, updated=?, "
                                     "payload_json=COALESCE(?,payload_json) WHERE idem_key=?", (spend, self.day_key(), now, pj, key))
                self._db.execute("COMMIT")
                return "new", None
            except BaseException:
                if self._db.in_transaction:
                    self._db.execute("ROLLBACK")
                raise

    def finish(self, key, state, detail=None, payment_ref=None, result=None):
        with self._lock:
            self._db.execute("UPDATE ops SET state=?, detail=COALESCE(?,detail), payment_ref=COALESCE(?,payment_ref), "
                             "result_json=COALESCE(?,result_json), updated=? WHERE idem_key=?",
                             (state, detail, payment_ref, json.dumps(result) if result is not None else None,
                              self._clock(), key))

    def get_op(self, key):
        with self._lock:
            r = self._db.execute("SELECT * FROM ops WHERE idem_key=?", (key,)).fetchone()
            return dict(r) if r else None

    def pending(self, booking_id=None, target=None):
        """Operations that may still be in flight or have an unknown outcome."""
        with self._lock:
            q, args = "SELECT * FROM ops WHERE state IN ('sending','unknown') AND (", []
            conds = []
            if booking_id:
                conds.append("booking_id=?"); args.append(booking_id)
            if target:
                conds.append("target=?"); args.append(target)
            if not conds:
                return []
            return [dict(r) for r in self._db.execute(q + " OR ".join(conds) + ")", args)]

    # ---- bookings ----
    def put_booking(self, b):
        with self._lock:
            now = self._clock()
            self._db.execute("INSERT OR REPLACE INTO bookings VALUES (?,?,?,?,?,?,?,?,?,?,?,?,COALESCE((SELECT created FROM "
                             "bookings WHERE booking_id=?),?),?)", (
                b["booking_id"], b["provider"], b.get("provider_ref"), b["category"], b["title"], b["start"], b["end"],
                b["currency"], b["total_minor"], b["status"], json.dumps(b.get("offer") or {}, sort_keys=True),
                b.get("hold_expires"), b["booking_id"], now, now))

    def _row(self, r):
        d = dict(r)
        d["offer"] = json.loads(d.pop("offer_json") or "{}")
        return d

    def get_booking(self, booking_id):
        with self._lock:
            r = self._db.execute("SELECT * FROM bookings WHERE booking_id=?", (booking_id,)).fetchone()
            return self._row(r) if r else None

    def list_bookings(self, status=None, limit=25):
        with self._lock:
            q, args = "SELECT * FROM bookings", []
            if status:
                q += " WHERE status=?"; args.append(status)
            q += " ORDER BY start ASC LIMIT ?"; args.append(int(limit))
            return [self._row(r) for r in self._db.execute(q, args)]

    def active_for(self, provider, offer_id):
        with self._lock:
            return [self._row(r) for r in self._db.execute(
                "SELECT * FROM bookings WHERE provider=? AND status IN ('confirmed','requested','held','unknown')",
                (provider,)) if json.loads(r["offer_json"] or "{}").get("offer_id") == offer_id]
