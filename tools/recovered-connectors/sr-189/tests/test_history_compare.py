import os
import stat
import tempfile
import unittest

from tara_shopping import Offer, PriceHistory, build_summary, compare_offers
from tara_shopping.errors import NotFound

from .helpers import Clock

URL = "https://alpha-shop.example/p/1"
DAY = 86400


def off(price, cur="USD", avail="in_stock", seller="S", cond="unknown", **kw):
    return Offer(title="Widget", price=price, currency=cur, availability=avail, seller=seller, condition=cond,
                 url=URL, source_url=URL, **kw)


class HistoryTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock(1000000.0)
        self.h = PriceHistory(":memory:", self.clock, retention_days=365, dedupe_seconds=3600, max_rows=500)

    def tearDown(self):
        self.h.close()

    def rec(self, price, step=DAY, **kw):
        self.clock.t += step
        return self.h.record(URL, off(price, **kw))

    def test_record_and_read_back(self):
        self.assertTrue(self.rec("100.00"))
        self.assertTrue(self.rec("90.00"))
        obs = self.h.observations(URL)
        self.assertEqual([o["price"] for o in obs], ["100.00", "90.00"])
        self.assertEqual(obs[0]["seller"], "S")

    def test_tracking_variants_share_history(self):
        self.rec("100.00")
        self.assertEqual(len(self.h.observations(URL + "?utm_source=x")), 1)

    def test_dedupe_identical_within_window_only(self):
        self.assertTrue(self.rec("100.00"))
        self.assertFalse(self.rec("100.00", step=60))
        self.assertTrue(self.rec("100.00", step=7200))
        self.assertTrue(self.rec("100.00", step=60, avail="out_of_stock"))

    def test_skips_offers_without_price_or_currency(self):
        self.assertFalse(self.h.record(URL, None))
        self.assertFalse(self.h.record(URL, Offer(price="5.00")))
        self.assertFalse(self.h.record(URL, Offer(currency="USD")))
        self.assertEqual(self.h.observations(URL), [])

    def test_pick_prefers_cheapest_available(self):
        offers = [off("5.00", avail="out_of_stock"), off("9.00"), off("8.00"), Offer(price="1.00")]
        self.assertEqual(PriceHistory.pick(offers).price, "8.00")
        self.assertEqual(PriceHistory.pick([off("5.00", avail="out_of_stock")]).price, "5.00")
        self.assertIsNone(PriceHistory.pick([Offer(price="1.00")]))

    def test_drop_detected(self):
        self.rec("100.00")
        self.rec("90.00")
        r = self.h.check_drop(URL)
        self.assertTrue(r["dropped"])
        self.assertEqual((r["previous"], r["latest"], r["pct_vs_previous"]), ("100.00", "90.00", -10.0))
        self.assertTrue(r["is_window_low"])
        self.assertEqual(r["window_high"], "100.00")

    def test_drop_thresholds(self):
        self.rec("100.00")
        self.rec("96.00")
        self.assertFalse(self.h.check_drop(URL)["dropped"])             # 4% < default 5%
        self.assertTrue(self.h.check_drop(URL, min_drop_percent=3)["dropped"])
        self.assertTrue(self.h.check_drop(URL, min_drop_amount=4)["dropped"])
        self.assertFalse(self.h.check_drop(URL, min_drop_amount=5)["dropped"])

    def test_increase_is_not_a_drop(self):
        self.rec("100.00")
        self.rec("120.00")
        r = self.h.check_drop(URL)
        self.assertFalse(r["dropped"])
        self.assertFalse(r["is_window_low"])
        self.assertEqual(r["pct_vs_previous"], 20.0)

    def test_single_observation(self):
        self.rec("100.00")
        r = self.h.check_drop(URL)
        self.assertEqual((r["dropped"], r["previous"], r["pct_vs_previous"]), (False, None, None))
        self.assertFalse(r["is_window_low"])

    def test_target_price(self):
        self.rec("100.00")
        self.assertTrue(self.h.check_drop(URL, target_price="100")["at_or_below_target"])
        self.assertFalse(self.h.check_drop(URL, target_price=99.99)["at_or_below_target"])

    def test_window_limits_high(self):
        self.rec("200.00")
        self.rec("100.00", step=40 * DAY)
        self.rec("90.00")
        r = self.h.check_drop(URL, window_days=30)
        self.assertEqual(r["window_high"], "100.00")
        self.assertEqual(self.h.check_drop(URL, window_days=90)["window_high"], "200.00")

    def test_currency_change_is_not_compared(self):
        self.rec("100.00", cur="USD")
        self.rec("50.00", cur="EUR")
        r = self.h.check_drop(URL)
        self.assertEqual(r["currency"], "EUR")
        self.assertIsNone(r["previous"])
        self.assertTrue(r["mixed_currency_history"])

    def test_not_found(self):
        with self.assertRaises(NotFound):
            self.h.check_drop(URL)
        with self.assertRaises(NotFound):
            self.h.stats(URL)

    def test_stats(self):
        self.rec("100.00")
        self.rec("80.00")
        self.rec("90.00")
        s = self.h.stats(URL)
        self.assertEqual((s["observations"], s["lowest"], s["highest"], s["latest"]), (3, "80.00", "100.00", "90.00"))

    def test_retention_prunes_old_rows(self):
        h = PriceHistory(":memory:", self.clock, retention_days=10, dedupe_seconds=0)
        h.record(URL, off("5.00"))
        self.clock.t += 11 * DAY
        h.record(URL, off("6.00"))
        self.assertEqual([o["price"] for o in h.observations(URL)], ["6.00"])

    def test_row_cap_per_page(self):
        h = PriceHistory(":memory:", self.clock, dedupe_seconds=0, max_rows=10)
        for i in range(25):
            self.clock.t += 10
            h.record(URL, off("%d.00" % (i + 1)))
        obs = h.observations(URL, 1000)
        self.assertEqual((len(obs), obs[-1]["price"]), (10, "25.00"))

    def test_forget_one_and_all(self):
        self.rec("100.00")
        self.h.record("https://alpha-shop.example/p/2", off("5.00"))
        self.assertEqual(self.h.forget(URL), 1)
        self.assertEqual(self.h.observations(URL), [])
        self.assertEqual(self.h.forget(), 1)

    def test_prune(self):
        self.rec("100.00")
        self.clock.t += 100 * DAY
        self.assertEqual(self.h.prune(30), 1)

    def test_sql_metacharacters_are_data(self):
        o = off("5.00")
        o.title = "x'); DROP TABLE observations;--"
        self.assertTrue(self.h.record(URL, o))
        self.assertEqual(self.h.observations(URL)[0]["title"], o.title)
        self.assertEqual(self.h.observations(URL + "?a=1'%20OR%201=1"), [])

    def test_file_permissions_and_persistence(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "h.db")
            h = PriceHistory(path, self.clock)
            h.record(URL, off("5.00"))
            h.close()
            self.assertEqual(stat.S_IMODE(os.stat(path).st_mode), 0o600)
            h2 = PriceHistory(path, self.clock)
            self.assertEqual(len(h2.observations(URL)), 1)
            h2.close()

    def test_only_expected_columns_stored(self):
        cols = [r[1] for r in self.h._db.execute("PRAGMA table_info(observations)")]
        self.assertEqual(cols, ["id", "product_key", "url", "title", "seller", "price", "currency", "availability", "observed_at"])


class CompareTests(unittest.TestCase):
    def test_ranking_best_and_stats(self):
        offers = [off("19.99", seller="A"), off("17.50", seller="B"), off("21.00", seller="C", avail="out_of_stock")]
        (g,) = compare_offers(offers)["groups"]
        self.assertEqual([r["offer"].seller for r in g["rows"]], ["B", "A", "C"])
        self.assertEqual(g["best"].seller, "B")
        self.assertEqual((g["min"], g["max"], g["median"], g["count"]), ("17.50", "21.00", "19.99", 3))
        self.assertEqual(g["rows"][1]["vs_best_pct"], 14.2)
        self.assertIn("not_available_now:out_of_stock", g["rows"][2]["flags"])

    def test_cheapest_out_of_stock_is_not_best(self):
        offers = [off("5.00", avail="out_of_stock"), off("9.00")]
        self.assertEqual(compare_offers(offers)["groups"][0]["best"].price, "9.00")

    def test_no_available_offer(self):
        (g,) = compare_offers([off("5.00", avail="out_of_stock")])["groups"]
        self.assertIsNone(g["best"])
        self.assertIsNone(g["rows"][0]["vs_best_pct"])

    def test_used_not_best_when_new_exists(self):
        offers = [off("50.00", cond="used"), off("80.00", cond="new")]
        (g,) = compare_offers(offers)["groups"]
        self.assertEqual(g["best"].price, "80.00")
        self.assertIn("condition_used", g["rows"][0]["flags"])

    def test_only_used_available_is_best(self):
        (g,) = compare_offers([off("50.00", cond="used")])["groups"]
        self.assertEqual(g["best"].price, "50.00")

    def test_currencies_never_mixed(self):
        groups = compare_offers([off("10.00", cur="USD"), off("9.00", cur="EUR"), off("11.00", cur="USD")])["groups"]
        self.assertEqual([(g["currency"], g["count"]) for g in groups], [("EUR", 1), ("USD", 2)])

    def test_no_currency_and_unpriced_counted(self):
        r = compare_offers([Offer(price="5.00"), Offer(), off("1.00")])
        self.assertEqual((r["no_currency"], r["unpriced"], len(r["groups"])), (1, 1, 1))

    def test_outlier_flag_needs_three_offers(self):
        two = compare_offers([off("1.00"), off("100.00")])["groups"][0]["rows"]
        self.assertFalse(any("suspicious" in f for r in two for f in r["flags"]))
        three = compare_offers([off("1.00"), off("100.00"), off("110.00")])["groups"][0]["rows"]
        self.assertTrue(any("suspicious" in f and "estimate" in f for f in three[0]["flags"]))

    def test_range_flag_and_empty(self):
        row = compare_offers([off("5.00", price_is_from=True)])["groups"][0]["rows"][0]
        self.assertIn("price_is_low_end_of_range", row["flags"])
        self.assertEqual(compare_offers([])["groups"], [])

    def test_even_count_median(self):
        (g,) = compare_offers([off("10.00"), off("20.00")])["groups"]
        self.assertEqual(g["median"], "15.00")


class SummaryTests(unittest.TestCase):
    def test_citations_and_text(self):
        a = off("19.99", seller="A")
        b = off("17.50", seller="B")
        b.source_url = "https://beta-store.example/x"
        s = build_summary("acme widget", [a, b], errors=[{"url": "https://x-y.example/", "code": "fetch_error", "message": "m"}], now=5)
        self.assertEqual([c["url"] for c in s["citations"]], ["https://beta-store.example/x", URL])
        self.assertIn("[1]", s["text"])
        self.assertIn("17.50 USD from B [1]", s["text"])
        self.assertIn("Could not read https://x-y.example/", s["text"])
        self.assertGreaterEqual(len(s["caveats"]), 3)
        self.assertEqual(s["groups"][0]["best_cite"], 1)

    def test_every_row_has_a_citation_even_for_api_offers(self):
        o = Offer(title="T", price="5.00", currency="USD", availability="in_stock", source="api_x")
        s = build_summary("q", [o])
        self.assertEqual(s["citations"][0]["url"], "adapter:api_x")
        self.assertEqual(s["groups"][0]["rows"][0]["cite"], 1)

    def test_empty(self):
        s = build_summary("nothing", [])
        self.assertIn("No comparable priced offers", s["text"])
        self.assertEqual(s["citations"], [])

    def test_query_cleaned(self):
        self.assertNotIn("\u202e", build_summary("a\u202eb", [])["query"])


if __name__ == "__main__":
    unittest.main()
