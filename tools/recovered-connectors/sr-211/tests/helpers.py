"""Test helpers: fake provider / payment (no network), fixed clock. All tokens and refs here are FAKE."""
import copy
import unittest
from datetime import datetime, timezone

from tara_booking import (ApprovalGate, BookingConfig, BookingProvider, BookingTools, PaymentComponent, Unavailable)

NOW = datetime(2026, 12, 13, 18, 0, tzinfo=timezone.utc).timestamp()
PM = "pm_FAKE0001"
POLICY = {"tiers": [{"hours_before": 48, "refund_pct": 100}, {"hours_before": 24, "refund_pct": 50}],
          "text": "Free cancellation until 48h before"}


def offer(oid="h1", base=20000, taxes=2000, fees=500, start="2026-12-20T15:00:00Z", end="2026-12-20T17:00:00Z",
          mode="online", cat="hotel", policy=None, title="Test Hotel Room", **kw):
    d = {"offer_id": oid, "category": cat, "title": title, "start": start, "end": end, "currency": "USD",
         "base_minor": base, "taxes_minor": taxes, "fees_minor": fees, "cancellation": policy or POLICY,
         "payment_mode": mode, "location": "1 Example St"}
    d.update(kw)
    return d


class Clock:
    def __init__(self, t=NOW):
        self.t = t

    def __call__(self):
        return self.t


class FakeProvider(BookingProvider):
    name = "fake"
    categories = ("hotel", "appointment")
    supports_writes = True

    def __init__(self):
        self.offers, self.calls, self.fail, self.done = {}, [], {}, {}
        self.commit_on_fail, self.authoritative, self.cancel_quote = False, True, None
        self.reply = {}

    def add(self, **kw):
        d = offer(**kw)
        self.offers[d["offer_id"]] = d
        return d

    def _maybe(self, m):
        e = self.fail.get(m)
        if e is not None:
            if isinstance(e, list):
                e = e.pop(0) if e else None
            if e is not None:
                raise e

    def _q(self, offer_id, party=1):
        if offer_id not in self.offers:
            raise Unavailable("gone")
        return dict(copy.deepcopy(self.offers[offer_id]), party_size=party)

    def search(self, category, start, end, query, party_size, limit):
        self.calls.append(("search", category))
        self._maybe("search")
        return [self._q(k, party_size) for k, v in self.offers.items() if v["category"] == category]

    def quote(self, offer_id, party_size):
        self.calls.append(("quote", offer_id))
        self._maybe("quote")
        return self._q(offer_id, party_size)

    def _once(self, kind, key, fn):
        self.calls.append((kind, key))
        if key in self.done:
            return self.done[key]
        try:
            self._maybe(kind)
        except Exception:
            if self.commit_on_fail:
                self.done[key] = fn()
            raise
        self.done[key] = self.reply.get(kind) or fn()
        return self.done[key]

    def hold(self, offer, idempotency_key, party_size):
        return self._once("hold", idempotency_key, lambda: {"hold_ref": "H-" + idempotency_key, "expires": "2026-12-13T18:15:00Z"})

    def book(self, offer, idempotency_key, party_size, payment_ref=None, hold_ref=None):
        self.last_book = dict(offer=offer, payment_ref=payment_ref, hold_ref=hold_ref)
        return self._once("book", idempotency_key, lambda: {"provider_ref": "P-" + idempotency_key, "status": "confirmed"})

    def quote_modify(self, booking, new_offer_id):
        self.calls.append(("quote_modify", new_offer_id))
        self._maybe("quote_modify")
        n = self._q(new_offer_id)
        tot = n["base_minor"] + n["taxes_minor"] + n["fees_minor"]
        return {"offer": n, "charge_minor": max(0, tot - booking["total_minor"]), "refund_minor": max(0, booking["total_minor"] - tot)}

    def modify(self, booking, new_offer, idempotency_key, payment_ref=None):
        return self._once("modify", idempotency_key, lambda: {"provider_ref": booking["provider_ref"], "status": "confirmed"})

    def quote_cancel(self, booking):
        self.calls.append(("quote_cancel", booking["booking_id"]))
        self._maybe("quote_cancel")
        return self.cancel_quote or {"fee_minor": 0, "refund_minor": booking["total_minor"], "forfeited_minor": 0}

    def cancel(self, booking, idempotency_key):
        return self._once("cancel", idempotency_key, lambda: {"status": "cancelled"})

    def lookup(self, idempotency_key):
        self.calls.append(("lookup", idempotency_key))
        self._maybe("lookup")
        return self.done.get(idempotency_key), self.authoritative

    def n(self, kind):
        return sum(1 for c in self.calls if c[0] == kind)


class FakePayment(PaymentComponent):
    def __init__(self, result=None, exc=None):
        self.calls, self.voids, self.result, self.exc = [], [], result, exc

    def authorize(self, amount_minor, currency, reference, idempotency_key, method_ref):
        self.calls.append((amount_minor, currency, reference, idempotency_key, method_ref))
        if self.exc:
            raise self.exc
        return self.result or {"status": "authorized", "auth_ref": "auth_FAKE1"}

    def void(self, auth_ref, idempotency_key):
        self.voids.append(auth_ref)


def make(payment=True, freebusy=None, **cfg):
    """-> (tools, provider, gate, clock, payment, sleeps)."""
    clock = Clock()
    gate = ApprovalGate(clock=clock)
    kw = dict(enabled=True, writes_enabled=True, approver=gate, allowed_providers=("fake",),
              allowed_categories=("hotel", "appointment"), per_booking_cap_minor=50000, daily_cap_minor=80000)
    kw.update(cfg)
    prov, pay, sleeps = FakeProvider(), (FakePayment() if payment is True else payment), []
    tools = BookingTools(BookingConfig(**kw), {"fake": prov}, payment=pay or None, freebusy=freebusy,
                         clock=clock, sleep=sleeps.append)
    unittest.addModuleCleanup(tools.close)
    return tools, prov, gate, clock, pay, sleeps


def approve(tools, gate, draft):
    return gate.grant(draft["draft_id"], draft["payload_sha256"])


def book(tools, gate, oid="h1", **kw):
    """draft + approve + apply a booking. Returns (draft, result)."""
    kw.setdefault("payment_method_ref", PM)
    d = tools.draft_booking("fake", oid, **kw)
    return d, tools.apply_draft(d["draft_id"], approve(tools, gate, d))


def read_src(module):
    with open(module.__file__, "r", encoding="utf-8") as f:
        return f.read()
