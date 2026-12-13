import unittest
from decimal import Decimal

from tara_checkout import ApprovalGate, CheckoutConfig, Observation, PriceMismatch, ShoppingPriceVerifier, build_order, verify_order
from tests.helpers import Clock, FakeVerifier, M, items

PREV = {"order_hash": "h1", "total": "26.60", "action": "apply"}


class ApprovalTests(unittest.TestCase):
    def setUp(self):
        self.c = Clock()
        self.g = ApprovalGate(self.c)

    def test_single_use(self):
        t = self.g.grant("o1", "h1", "26.60")
        self.assertIs(self.g("o1", t, PREV), True)
        self.assertIs(self.g("o1", t, PREV), False)

    def test_bound_to_order_hash_total_action_and_not_consumed_by_mismatch(self):
        t = self.g.grant("o1", "h1", "26.60")
        for order_id, prev in (("o2", PREV), ("o1", dict(PREV, order_hash="h2")), ("o1", dict(PREV, total="26.61")),
                               ("o1", dict(PREV, action="reconcile")), ("o1", {})):
            self.assertIs(self.g(order_id, t, prev), False)
        self.assertIs(self.g("o1", t, PREV), True)

    def test_reconcile_token_cannot_apply(self):
        t = self.g.grant("o1", "h1", "26.60", "reconcile")
        self.assertIs(self.g("o1", t, PREV), False)
        self.assertIs(self.g("o1", t, dict(PREV, action="reconcile")), True)

    def test_expiry_600s(self):
        t = self.g.grant("o1", "h1", "26.60")
        self.c.advance(599)
        t2 = self.g.grant("o1", "h1", "26.60")
        self.assertIs(self.g("o1", t, PREV), True)
        self.c.advance(2)
        self.assertIs(self.g("o1", t2, PREV), True)
        t3 = self.g.grant("o1", "h1", "26.60")
        self.c.advance(601)
        self.assertIs(self.g("o1", t3, PREV), False)

    def test_ttl_is_capped_at_600(self):
        g = ApprovalGate(self.c, ttl=99999)
        t = g.grant("o1", "h1", "26.60")
        self.c.advance(601)
        self.assertIs(g("o1", t, PREV), False)

    def test_garbage_tokens(self):
        for bad in (None, 1, "", "appr_x", ["a"], {"a": 1}, True):
            self.assertIs(self.g("o1", bad, PREV), False)

    def test_revoke_and_cap(self):
        t = self.g.grant("o1", "h1", "26.60")
        self.g.revoke_all()
        self.assertIs(self.g("o1", t, PREV), False)
        g = ApprovalGate(self.c, max_grants=2)
        g.grant("a", "h", "1"); g.grant("b", "h", "1")
        with self.assertRaises(RuntimeError):
            g.grant("c", "h", "1")
        self.c.advance(601)
        g.grant("c", "h", "1")


def order():
    return build_order(CheckoutConfig(merchants=[M]), M, "USD", items(), "1.60", "5.00", "30 days", None, "key-000001")


class VerifyTests(unittest.TestCase):
    def check(self, obs, tol=Decimal(0)):
        v = FakeVerifier()
        v.set("https://alpha-shop.example/p/1", obs)
        return verify_order(order(), v, tol)

    def test_exact_match_passes(self):
        self.assertEqual(self.check(None)["verified_items"], 1)

    def test_price_changes_fail_both_directions(self):
        for p in ("10.01", "9.99"):
            with self.assertRaises(PriceMismatch):
                self.check(Observation(Decimal(p), "USD", True, "Alpha"))

    def test_tolerance(self):
        self.check(Observation(Decimal("10.10"), "USD", True, "Alpha"), Decimal("0.02"))
        with self.assertRaises(PriceMismatch):
            self.check(Observation(Decimal("10.30"), "USD", True, "Alpha"), Decimal("0.02"))

    def test_currency_availability_seller_and_errors(self):
        for o in (Observation(Decimal("10.00"), "EUR", True, "Alpha"), Observation(Decimal("10.00"), "USD", False, "Alpha"),
                  Observation(Decimal("10.00"), "USD", True, "Mallory"), RuntimeError("secret page text"),
                  PriceMismatch("no matching offer"), "not an observation"):
            with self.assertRaises(PriceMismatch, msg=repr(o)):
                self.check(o)

    def test_error_text_does_not_leak_exception_message(self):
        try:
            self.check(RuntimeError("secret page text"))
        except PriceMismatch as e:
            self.assertNotIn("secret page text", str(e))

    def test_every_item_is_checked(self):
        two = items() + [dict(items()[0], url="https://alpha-shop.example/p/2")]
        o = build_order(CheckoutConfig(merchants=[M]), M, "USD", two, idempotency_key="key-000001")
        v = FakeVerifier()
        v.set("https://alpha-shop.example/p/2", Observation(Decimal("11"), "USD", True, "Alpha"))
        with self.assertRaises(PriceMismatch) as c:
            verify_order(o, v)
        self.assertIn("item 2", str(c.exception))
        self.assertEqual(len(v.calls), 2)


class FakeShopping:
    def __init__(self, offers):
        self.offers, self.calls = offers, []

    def fetch_product(self, url, record=True):
        self.calls.append((url, record))
        return {"untrusted": True, "offers": self.offers}


def offer(price="10.00", cur="USD", av="in_stock", seller="Alpha", cond="new"):
    return {"price": price, "currency": cur, "availability": av, "seller": seller, "condition": cond}


class ShoppingAdapterTests(unittest.TestCase):
    def run_it(self, offers, seller="Alpha"):
        it = items(); it[0]["seller"] = seller
        o = build_order(CheckoutConfig(merchants=[M]), M, "USD", it, idempotency_key="key-000001")
        t = FakeShopping(offers)
        return ShoppingPriceVerifier(t)(o.items[0], o), t

    def test_reads_without_recording_history(self):
        obs, t = self.run_it([offer()])
        self.assertEqual((obs.unit_price, obs.currency, obs.available), (Decimal("10.00"), "USD", True))
        self.assertEqual(t.calls, [("https://alpha-shop.example/p/1", False)])

    def test_filters_seller_and_condition(self):
        obs, _ = self.run_it([offer("5.00", seller="Other"), offer("4.00", cond="used"), offer("10.00")])
        self.assertEqual(obs.unit_price, Decimal("10.00"))

    def test_fails_closed_when_ambiguous_or_missing(self):
        for offers in ([], [offer("9.00"), offer("10.00")], [{"title": "no price"}]):
            with self.assertRaises(PriceMismatch):
                self.run_it(offers)

    def test_out_of_stock(self):
        obs, _ = self.run_it([offer(av="out_of_stock")])
        self.assertFalse(obs.available)


if __name__ == "__main__":
    unittest.main()
