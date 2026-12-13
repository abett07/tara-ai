"""Test helpers: fake clock, fake price verifier, fake payment provider (tara_checkout.MockPaymentProvider). No network."""
import copy
import logging
from decimal import Decimal

from tara_checkout import (ApprovalGate, CheckoutConfig, CheckoutService, MockPaymentProvider, Observation, contains_card_data)

M = "alpha-shop.example"
CARD = "4111 1111 1111 1111"          # well-known FAKE test number (Luhn-valid)
ITEMS = [{"title": "Widget", "url": "https://alpha-shop.example/p/1", "qty": 2, "unit_price": "10.00", "seller": "Alpha"}]
LIMITS = {"USD": {"per_order": "100", "daily": "150", "monthly": "300"}}


def items():
    return copy.deepcopy(ITEMS)


class Clock:
    def __init__(self, t=1800000000.0):          # 2027-01-15 08:00:00 UTC
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


class FakeVerifier:
    """Echoes the drafted price unless overridden: set(url, Observation | Exception)."""

    def __init__(self):
        self.over, self.calls = {}, []

    def set(self, url, value):
        self.over[url] = value

    def __call__(self, item, order):
        self.calls.append(item.url)
        v = self.over.get(item.url)
        if isinstance(v, Exception):
            raise v
        return v or Observation(item.unit_price, order.currency, True, item.seller)


class Env:
    def __init__(self, enabled=True, writes=True, script=None, limits=None, db=":memory:", kill_path=None, tolerance="0",
                 verifier=True, clock=None, **cfg):
        self.clock = clock or Clock()
        self.cfg = CheckoutConfig(enabled=enabled, writes_enabled=writes, merchants=[M], limits=limits or LIMITS,
                                  db_path=db, kill_switch_path=kill_path, price_tolerance=tolerance, **cfg)
        self.provider = MockPaymentProvider(script)
        self.verifier = FakeVerifier() if verifier else None
        self.gate = ApprovalGate(self.clock)
        self.svc = CheckoutService(self.cfg, self.provider, self.verifier, self.gate, clock=self.clock)

    def draft(self, **kw):
        args = dict(merchant=M, currency="USD", items=items(), tax="1.60", shipping="5.00", return_policy="30 days",
                    idempotency_key="key-" + str(len(self.svc.store.list(200)) + 1).zfill(6))
        args.update(kw)
        return self.svc.create_draft(**args)

    def approve(self, d, action="apply"):
        return self.gate.grant(d["order_id"], d["payload_sha256"], d["preview"]["total"], action)

    def buy(self, **kw):
        d = self.draft(**kw)
        return d, self.svc.apply(d["order_id"], self.approve(d))


class LogCapture(logging.Handler):
    def __init__(self):
        super().__init__(logging.DEBUG)
        self.lines = []

    def emit(self, record):
        self.lines.append(self.format(record))

    def __enter__(self):
        self.lg = logging.getLogger("tara_checkout")
        self.old = self.lg.level
        self.lg.setLevel(logging.DEBUG)
        self.lg.addHandler(self)
        return self

    def __exit__(self, *a):
        self.lg.removeHandler(self)
        self.lg.setLevel(self.old)


def dump_db(svc):
    return "\n".join(svc.store.db.iterdump())
