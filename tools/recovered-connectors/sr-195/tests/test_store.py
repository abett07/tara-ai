import os
import stat
import tempfile
import threading
import unittest

from tara_checkout import CheckoutConfig, DraftStateError, DuplicateOrder, LimitExceeded, NotFound, OrderStore, build_order
from tests.helpers import Clock, LIMITS, M, items

CFG = CheckoutConfig(merchants=[M], limits=LIMITS, max_open_drafts=3)
LIM = CFG.limits


def order(key="key-000001", price="10.00", qty=2):
    it = items(); it[0]["unit_price"], it[0]["qty"] = price, qty
    return build_order(CFG, M, "USD", it, "1.60", "5.00", "30 days", None, key)


class StoreTests(unittest.TestCase):
    def setUp(self):
        self.c = Clock()
        self.s = OrderStore(":memory:", self.c)

    def test_insert_is_idempotent_on_key(self):
        a, created = self.s.insert_draft("ord_1", order())
        b, created2 = self.s.insert_draft("ord_2", order())
        self.assertEqual((created, created2, a.order_id, b.order_id), (True, False, "ord_1", "ord_1"))
        with self.assertRaises(DuplicateOrder):
            self.s.insert_draft("ord_3", order(price="11.00"))

    def test_open_draft_cap(self):
        for i in range(3):
            self.s.insert_draft("ord_%d" % i, order("key-00000%d" % i), 3)
        with self.assertRaises(DraftStateError):
            self.s.insert_draft("ord_x", order("key-000009"), 3)

    def test_get_unknown(self):
        for bad in ("nope", None, 5):
            with self.assertRaises(NotFound):
                self.s.get(bad)

    def reserve(self, key, **kw):
        o = order(key, **kw)
        self.s.insert_draft("ord_" + key, o)
        self.s.reserve("ord_" + key, LIM)
        return "ord_" + key

    def test_limits_per_order_daily_monthly(self):
        with self.assertRaises(LimitExceeded):
            self.s.check_limits(order(price="50.00"), LIM)          # 106.60 > 100 per order
        for i in range(5):
            self.reserve("key-10000%d" % i)                          # 5 x 26.60 = 133.00
        with self.assertRaises(LimitExceeded) as c:
            self.s.check_limits(order("key-199999"), LIM)             # 159.60 > 150 daily
        self.assertIn("daily", str(c.exception))
        self.c.advance(86400)                                         # next UTC day: daily resets, monthly 133 + 26.6 ok
        self.s.check_limits(order("key-199999"), LIM)

    def test_monthly_limit_blocks_and_new_month_resets(self):
        lim = CheckoutConfig(merchants=[M], limits={"USD": {"per_order": "30", "daily": "30", "monthly": "60"}}).limits
        for day in range(2):
            self.s.insert_draft("ord_a%d" % day, order("key-a000%d" % day)); self.s.reserve("ord_a%d" % day, lim)
            self.c.advance(86400)
        with self.assertRaises(LimitExceeded) as c:
            self.s.check_limits(order("key-a9999"), lim)
        self.assertIn("monthly", str(c.exception))
        self.c.advance(20 * 86400)                                    # February
        self.s.check_limits(order("key-a9999"), lim)

    def test_failed_and_discarded_do_not_count_but_unknown_does(self):
        a = self.reserve("key-b00001")
        self.s.finish(a, "failed")
        self.assertEqual(self.s.spent("USD", 0), 0)
        b = self.reserve("key-b00002")
        self.s.finish(b, "unknown")
        self.assertEqual(self.s.spent("USD", 0), 2660)
        c = self.reserve("key-b00003")
        self.s.finish(c, "succeeded")
        self.assertEqual(self.s.spent("USD", 0), 5320)

    def test_reserve_requires_draft_and_is_atomic_under_threads(self):
        self.s.insert_draft("ord_t", order("key-c00001"))
        res = []

        def go():
            try:
                self.s.reserve("ord_t", LIM)
                res.append("ok")
            except DraftStateError:
                res.append("state")
        ts = [threading.Thread(target=go) for _ in range(8)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        self.assertEqual(sorted(res), ["ok"] + ["state"] * 7)
        self.assertEqual(self.s.spent("USD", 0), 2660)

    def test_limit_failure_leaves_draft_untouched(self):
        self.s.insert_draft("ord_big", order("key-d00001", price="60.00"))
        with self.assertRaises(LimitExceeded):
            self.s.reserve("ord_big", LIM)
        self.assertEqual(self.s.get("ord_big").state, "draft")
        with self.assertRaises(LimitExceeded):
            self.s.reserve("ord_big", {})

    def test_interrupted_payment_becomes_unknown_after_restart(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "orders.db")
            s = OrderStore(p, self.c)
            s.insert_draft("ord_i", order("key-e00001")); s.reserve("ord_i", LIM)
            self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
            s.close()
            s2 = OrderStore(p, self.c)
            self.assertEqual(s2.get("ord_i").state, "unknown")
            self.assertEqual(s2.events("ord_i")[-1]["event"], "interrupted")
            self.assertEqual(s2.spent("USD", 0), 2660)
            s2.close()

    def test_events_are_redacted_and_ordered(self):
        self.s.insert_draft("ord_ev", order("key-f00001"))
        self.s.note("ord_ev", "x", "card 4111 1111 1111 1111 and token=abc123456 https://a.example/p?secret=1")
        ev = self.s.events("ord_ev")
        self.assertEqual([e["event"] for e in ev], ["drafted", "x"])
        self.assertNotIn("4111", ev[1]["detail"])
        self.assertNotIn("abc123456", ev[1]["detail"])
        self.assertNotIn("secret=1", ev[1]["detail"])

    def test_list_filters_and_caps(self):
        for i in range(3):
            self.s.insert_draft("ord_l%d" % i, order("key-g0000%d" % i), 10)
        self.assertEqual(len(self.s.list(2)), 2)
        self.assertEqual(len(self.s.list(50, "draft")), 3)
        self.assertEqual(self.s.list(50, "succeeded"), [])


if __name__ == "__main__":
    unittest.main()
