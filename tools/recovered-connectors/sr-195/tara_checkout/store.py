"""Local order log in SQLite (file created chmod 600, or :memory:). Stores: order JSON (items, totals, URL), state,
opaque payment_ref label, provider reference, redacted event notes. NEVER card numbers/CVV (nothing in the package
can receive them). Stays on this machine.
States: draft -> charging -> succeeded | failed | unknown ; draft -> discarded.
"charging" found at start-up means the process died mid-payment: it becomes "unknown" (never retried).
Spend (daily/monthly limits) counts charging + succeeded + unknown orders, so an unresolved payment keeps its reserve."""
import calendar
import json
import os
import sqlite3
import threading
import time

from .config import minor
from .errors import DraftStateError, DuplicateOrder, LimitExceeded, NotFound
from .models import Order
from .redact import redact

SCHEMA = """CREATE TABLE IF NOT EXISTS orders (
  order_id TEXT PRIMARY KEY, idem_key TEXT NOT NULL UNIQUE, order_hash TEXT NOT NULL, state TEXT NOT NULL,
  merchant TEXT NOT NULL, currency TEXT NOT NULL, total TEXT NOT NULL, total_minor INTEGER NOT NULL,
  payload TEXT NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL, reserved_at INTEGER,
  provider_ref TEXT, detail TEXT, receipt TEXT);
CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY AUTOINCREMENT, order_id TEXT NOT NULL, ts INTEGER NOT NULL,
  event TEXT NOT NULL, detail TEXT);
CREATE INDEX IF NOT EXISTS orders_reserved ON orders (currency, reserved_at);"""
SPENDING = ("charging", "succeeded", "unknown")


class StoredOrder:
    def __init__(self, row):
        (self.order_id, self.idem_key, self.order_hash, self.state, self.merchant, self.currency, self.total,
         self.total_minor, payload, self.created, self.updated, self.reserved_at, self.provider_ref, self.detail,
         receipt) = row
        self.order = Order.from_canonical(json.loads(payload))
        self.receipt = json.loads(receipt) if receipt else None

    def summary(self):
        return {"order_id": self.order_id, "state": self.state, "merchant": self.merchant, "total": self.total,
                "currency": self.currency, "created": self.created, "updated": self.updated,
                "provider_ref": self.provider_ref, "detail": self.detail, "order_hash": self.order_hash}


def day_start(now):
    t = time.gmtime(now)
    return calendar.timegm((t.tm_year, t.tm_mon, t.tm_mday, 0, 0, 0))


def month_start(now):
    t = time.gmtime(now)
    return calendar.timegm((t.tm_year, t.tm_mon, 1, 0, 0, 0))


class OrderStore:
    COLS = ("order_id, idem_key, order_hash, state, merchant, currency, total, total_minor, payload, created, updated, "
            "reserved_at, provider_ref, detail, receipt")

    def __init__(self, path=":memory:", clock=time.time):
        self.clock, self.lock = clock, threading.RLock()
        if path != ":memory:":
            fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
            os.close(fd)
            try:
                os.chmod(path, 0o600)
            except OSError:
                pass
        self.db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        self.db.executescript(SCHEMA)
        for (oid,) in self.db.execute("SELECT order_id FROM orders WHERE state='charging'").fetchall():
            self._set(oid, "unknown", "interrupted: process stopped during payment; outcome unknown", event="interrupted")

    def close(self):
        self.db.close()

    def __del__(self):
        try:
            self.db.close()
        except Exception:
            pass

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def _event(self, order_id, event, detail=None):
        self.db.execute("INSERT INTO events (order_id, ts, event, detail) VALUES (?,?,?,?)",
                        (order_id, int(self.clock()), event, redact(detail)[:300] if detail else None))

    def _set(self, order_id, state, detail=None, event=None, provider_ref=None, receipt=None):
        self.db.execute("UPDATE orders SET state=?, updated=?, detail=?, provider_ref=COALESCE(?, provider_ref), "
                        "receipt=COALESCE(?, receipt) WHERE order_id=?",
                        (state, int(self.clock()), redact(detail)[:300] if detail else None, provider_ref,
                         json.dumps(receipt, sort_keys=True) if receipt else None, order_id))
        self._event(order_id, event or state, detail)

    def get(self, order_id):
        with self.lock:
            row = self.db.execute("SELECT %s FROM orders WHERE order_id=?" % self.COLS, (order_id,)).fetchone() \
                if isinstance(order_id, str) else None
        if not row:
            raise NotFound("no such order")
        return StoredOrder(row)

    def by_key(self, key):
        with self.lock:
            row = self.db.execute("SELECT %s FROM orders WHERE idem_key=?" % self.COLS, (key,)).fetchone()
        return StoredOrder(row) if row else None

    def insert_draft(self, order_id, order, max_open=100):
        """Idempotent on the key: same key + same hash returns the existing order; same key + other content raises."""
        with self.lock:
            old = self.by_key(order.idempotency_key)
            if old:
                if old.order_hash != order.order_hash:
                    raise DuplicateOrder("idempotency key already used for a different order")
                return old, False
            open_n = self.db.execute("SELECT COUNT(*) FROM orders WHERE state='draft'").fetchone()[0]
            if open_n >= max_open:
                raise DraftStateError("too many open drafts; apply or discard some first")
            now = int(self.clock())
            self.db.execute("INSERT INTO orders (order_id, idem_key, order_hash, state, merchant, currency, total, total_minor,"
                            " payload, created, updated) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                            (order_id, order.idempotency_key, order.order_hash, "draft", order.merchant, order.currency,
                             str(order.total), minor(order.total, order.currency),
                             json.dumps(order.canonical(), sort_keys=True), now, now))
            self._event(order_id, "drafted", "total %s %s" % (order.total, order.currency))
            return self.get(order_id), True

    def spent(self, currency, since):
        with self.lock:
            q = ("SELECT COALESCE(SUM(total_minor),0) FROM orders WHERE currency=? AND state IN (?,?,?) AND reserved_at>=?")
            return self.db.execute(q, (currency,) + SPENDING + (int(since),)).fetchone()[0]

    def check_limits(self, order, limits):
        """Raise LimitExceeded unless this order fits per-order, daily and monthly limits (minor units, UTC windows)."""
        lim = limits.get(order.currency)
        if lim is None:
            raise LimitExceeded("no spend limits configured for %s" % order.currency)
        now, tot = self.clock(), minor(order.total, order.currency)
        if tot > minor(lim["per_order"], order.currency):
            raise LimitExceeded("order total is above the per-order limit")
        if self.spent(order.currency, day_start(now)) + tot > minor(lim["daily"], order.currency):
            raise LimitExceeded("order would exceed the daily limit")
        if self.spent(order.currency, month_start(now)) + tot > minor(lim["monthly"], order.currency):
            raise LimitExceeded("order would exceed the monthly limit")

    def reserve(self, order_id, limits):
        """ATOMIC: re-check limits and move draft -> charging in one IMMEDIATE transaction (no double spend by races)."""
        with self.lock:
            self.db.execute("BEGIN IMMEDIATE")
            try:
                cur = self.get(order_id)
                if cur.state != "draft":
                    raise DraftStateError("order is %s, not a draft" % cur.state)
                self.check_limits(cur.order, limits)
                self.db.execute("UPDATE orders SET state='charging', reserved_at=?, updated=? WHERE order_id=?",
                                (int(self.clock()), int(self.clock()), order_id))
                self._event(order_id, "charging", "reserved %s %s" % (cur.total, cur.currency))
                self.db.execute("COMMIT")
            except BaseException:
                self.db.execute("ROLLBACK")
                raise

    def finish(self, order_id, state, detail=None, provider_ref=None, receipt=None, event=None, expect=("charging",)):
        with self.lock:
            cur = self.get(order_id)
            if cur.state not in expect:
                raise DraftStateError("order is %s" % cur.state)
            self._set(order_id, state, detail, event, provider_ref, receipt)

    def note(self, order_id, event, detail=None):
        with self.lock:
            self._event(order_id, event, detail)

    def events(self, order_id):
        with self.lock:
            return [{"ts": ts, "event": e, "detail": d} for ts, e, d in self.db.execute(
                "SELECT ts, event, detail FROM events WHERE order_id=? ORDER BY id", (order_id,))]

    def list(self, limit=50, state=None):
        with self.lock:
            q, args = "SELECT %s FROM orders" % self.COLS, []
            if state:
                q, args = q + " WHERE state=?", [state]
            rows = self.db.execute(q + " ORDER BY created DESC, rowid DESC LIMIT ?", args + [max(1, min(int(limit), 200))]).fetchall()
        return [StoredOrder(r) for r in rows]
