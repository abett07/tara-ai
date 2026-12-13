"""Local "requests" adapter: offers come from a slot list YOU configure (minus busy times from an iCal file),
and booking = recording a REQUEST in a local SQLite table (status "requested"). Nothing is ever sent:
export_request_text() renders text the user can send themselves. No network, no accounts."""
import json
import os
import sqlite3
import threading
import secrets
import time
from datetime import datetime, timezone

from .errors import NotFound, Unavailable
from .model import CancellationPolicy, Offer, iso, parse_dt
from .provider import BookingProvider

_SCHEMA = """
CREATE TABLE IF NOT EXISTS requests(ref TEXT PRIMARY KEY, offer_id TEXT, status TEXT, offer_json TEXT, created REAL);
CREATE TABLE IF NOT EXISTS holds(ref TEXT PRIMARY KEY, offer_id TEXT, expires REAL);
CREATE TABLE IF NOT EXISTS opkeys(key TEXT PRIMARY KEY, result_json TEXT);
"""


class LocalRequestsProvider(BookingProvider):
    supports_writes = True

    def __init__(self, slots, freebusy=None, clock=time.time, path=":memory:", hold_ttl=900,
                 name="local_requests"):
        self.name = name
        self._slots = {}
        for s in slots:
            o = Offer.from_dict(name, s)
            self._slots[o.offer_id] = (o, int(s.get("capacity", 1)))
        self.categories = tuple(sorted({o.category for o, _ in self._slots.values()}))
        self._fb, self._clock, self._hold_ttl = freebusy, clock, hold_ttl
        self._lock = threading.RLock()
        if path != ":memory:":
            os.close(os.open(path, os.O_CREAT | os.O_RDWR, 0o600))   # owner-only file
        self._db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        self._db.executescript(_SCHEMA)

    def close(self):
        self._db.close()

    # ---- helpers ----
    def _used(self, offer_id, exclude_ref=None):
        n = self._db.execute("SELECT COUNT(*) FROM requests WHERE offer_id=? AND status='requested' AND ref IS NOT ?",
                             (offer_id, exclude_ref)).fetchone()[0]
        h = self._db.execute("SELECT COUNT(*) FROM holds WHERE offer_id=? AND expires>? AND ref IS NOT ?",
                             (offer_id, self._clock(), exclude_ref)).fetchone()[0]
        return n + h

    def _available(self, offer_id, exclude_ref=None):
        if offer_id not in self._slots:
            raise Unavailable("no such slot")
        o, cap = self._slots[offer_id]
        if self._used(offer_id, exclude_ref) >= cap:
            raise Unavailable("slot is full")
        if o.start.timestamp() <= self._clock():
            raise Unavailable("slot already started")
        if self._fb is not None and not self._fb.is_free(o.start, o.end):
            raise Unavailable("slot conflicts with a busy time in your calendar")
        return o

    def _offer(self, o, party_size):
        d = o.to_dict()
        d["party_size"] = party_size
        return d

    def _once(self, key, fn):
        with self._lock:
            row = self._db.execute("SELECT result_json FROM opkeys WHERE key=?", (key,)).fetchone()
            if row:
                return json.loads(row[0])
            res = fn()
            self._db.execute("INSERT INTO opkeys VALUES (?,?)", (key, json.dumps(res)))
            return res

    # ---- reads ----
    def search(self, category, start, end, query, party_size, limit):
        s, e = parse_dt(start), parse_dt(end)
        out = []
        for oid, (o, _cap) in sorted(self._slots.items(), key=lambda kv: kv[1][0].start):
            if o.category != category or o.start < s or o.end > e:
                continue
            if query and query.lower() not in o.title.lower():
                continue
            try:
                self._available(oid)
            except Unavailable:
                continue
            out.append(self._offer(o, party_size))
            if len(out) >= limit:
                break
        return out

    def quote(self, offer_id, party_size):
        with self._lock:
            return self._offer(self._available(offer_id), party_size)

    def quote_modify(self, booking, new_offer_id):
        with self._lock:
            ref = booking.get("provider_ref")
            new = self._available(new_offer_id, exclude_ref=ref)
            old_total, new_total = booking["total_minor"], new.total_minor
            return {"offer": self._offer(new, booking["offer"].get("party_size", 1)),
                    "charge_minor": max(0, new_total - old_total), "refund_minor": max(0, old_total - new_total)}

    def quote_cancel(self, booking):
        pol = CancellationPolicy.from_dict(booking["offer"]["cancellation"])
        total = booking["total_minor"]
        refund = total * pol.refund_pct(parse_dt(booking["start"]), now_dt(self._clock())) // 100
        return {"fee_minor": 0, "refund_minor": refund, "forfeited_minor": total - refund}

    def lookup(self, idempotency_key):
        with self._lock:
            row = self._db.execute("SELECT result_json FROM opkeys WHERE key=?", (idempotency_key,)).fetchone()
            return (json.loads(row[0]) if row else None), True

    # ---- writes (local records only) ----
    def hold(self, offer, idempotency_key, party_size):
        def go():
            self._available(offer["offer_id"])
            ref = "hold_" + secrets.token_hex(5)
            exp = self._clock() + self._hold_ttl
            self._db.execute("INSERT INTO holds VALUES (?,?,?)", (ref, offer["offer_id"], exp))
            return {"hold_ref": ref, "expires": iso_now(exp)}
        return self._once(idempotency_key, go)

    def book(self, offer, idempotency_key, party_size, payment_ref=None, hold_ref=None):
        def go():
            ref = None
            if hold_ref:
                h = self._db.execute("SELECT offer_id, expires FROM holds WHERE ref=?", (hold_ref,)).fetchone()
                if not h or h[0] != offer["offer_id"] or h[1] <= self._clock():
                    raise Unavailable("hold missing or expired")
                self._db.execute("DELETE FROM holds WHERE ref=?", (hold_ref,))
            self._available(offer["offer_id"])
            ref = "req_" + secrets.token_hex(5)
            self._db.execute("INSERT INTO requests VALUES (?,?,?,?,?)", (
                ref, offer["offer_id"], "requested", json.dumps(offer, sort_keys=True), self._clock()))
            return {"provider_ref": ref, "status": "requested"}
        return self._once(idempotency_key, go)

    def modify(self, booking, new_offer, idempotency_key, payment_ref=None):
        def go():
            ref = booking["provider_ref"]
            if not self._db.execute("SELECT 1 FROM requests WHERE ref=? AND status='requested'", (ref,)).fetchone():
                raise NotFound("no such open request")
            self._available(new_offer["offer_id"], exclude_ref=ref)
            self._db.execute("UPDATE requests SET offer_id=?, offer_json=? WHERE ref=?",
                             (new_offer["offer_id"], json.dumps(new_offer, sort_keys=True), ref))
            return {"provider_ref": ref, "status": "requested"}
        return self._once(idempotency_key, go)

    def cancel(self, booking, idempotency_key):
        def go():
            ref = booking["provider_ref"]
            self._db.execute("UPDATE requests SET status='cancelled' WHERE ref=?", (ref,))
            self._db.execute("DELETE FROM holds WHERE ref=?", (ref,))
            return {"status": "cancelled"}
        return self._once(idempotency_key, go)

    def export_request_text(self, provider_ref):
        """Plain text the USER may send themselves. This package never sends it and holds no contact data."""
        row = self._db.execute("SELECT offer_json, status FROM requests WHERE ref=?", (provider_ref,)).fetchone()
        if not row:
            raise NotFound("no such request")
        o = json.loads(row[0])
        return ("Request (%s) - please confirm availability:\n%s\nWhen: %s to %s (UTC)\nWhere: %s\n"
                "Party size: %s\nReference: %s\n(Add your own contact details before sending.)\n") % (
            row[1], o["title"], o["start"], o["end"], o.get("location") or "n/a", o.get("party_size", 1), provider_ref)


def now_dt(t):
    return datetime.fromtimestamp(t, timezone.utc)


def iso_now(t):
    return iso(now_dt(t))
