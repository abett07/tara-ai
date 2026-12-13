import unittest
from datetime import datetime, timedelta, timezone

from tara_booking import CancellationPolicy, InvalidOffer, Offer
from tara_booking.model import fmt_money, iso, minor, parse_dt, parse_cancel_quote, parse_modify_quote
from tests.helpers import POLICY, offer


class TestTime(unittest.TestCase):
    def test_parse_z_and_offset(self):
        self.assertEqual(iso(parse_dt("2026-12-20T15:00:00Z")), "2026-12-20T15:00:00Z")
        self.assertEqual(iso(parse_dt("2026-12-20T09:00:00-06:00")), "2026-12-20T15:00:00Z")

    def test_naive_refused(self):
        with self.assertRaises(ValueError):
            parse_dt("2026-12-20T15:00:00")
        with self.assertRaises(ValueError):
            parse_dt(12345)

    def test_money(self):
        self.assertEqual(minor(0), 0)
        for bad in (1.5, True, -1, "5", 10 ** 10, None):
            with self.assertRaises(InvalidOffer):
                minor(bad)
        self.assertEqual(fmt_money(12345, "USD"), "USD 123.45")
        self.assertEqual(fmt_money(5, "USD"), "USD 0.05")


class TestPolicy(unittest.TestCase):
    def setUp(self):
        self.p = CancellationPolicy.from_dict(POLICY)
        self.start = datetime(2026, 12, 20, 15, tzinfo=timezone.utc)

    def test_tiers(self):
        self.assertEqual(self.p.refund_pct(self.start, self.start - timedelta(hours=72)), 100)
        self.assertEqual(self.p.refund_pct(self.start, self.start - timedelta(hours=48)), 100)
        self.assertEqual(self.p.refund_pct(self.start, self.start - timedelta(hours=30)), 50)
        self.assertEqual(self.p.refund_pct(self.start, self.start - timedelta(hours=2)), 0)

    def test_non_refundable(self):
        p = CancellationPolicy.from_dict({"non_refundable": True, "tiers": [{"hours_before": 0, "refund_pct": 100}]})
        self.assertEqual(p.refund_pct(self.start, self.start - timedelta(days=30)), 0)
        self.assertIn("Non-refundable", p.describe())

    def test_required_and_validated(self):
        for bad in (None, {}, {"text": "x"}, {"tiers": [{"hours_before": -1, "refund_pct": 10}]},
                    {"tiers": [{"hours_before": 1, "refund_pct": 101}]}, {"tiers": [{"hours_before": 1}]},
                    {"tiers": [{"hours_before": True, "refund_pct": 5}]}):
            with self.assertRaises(InvalidOffer):
                CancellationPolicy.from_dict(bad)

    def test_describe_mentions_tiers(self):
        d = self.p.describe()
        self.assertIn("100% refund", d)
        self.assertIn("48h", d)


class TestOffer(unittest.TestCase):
    def test_total_and_dict(self):
        o = Offer.from_dict("fake", offer())
        self.assertEqual(o.total_minor, 22500)
        self.assertEqual(o.to_dict()["total_minor"], 22500)

    def test_total_mismatch_refused(self):
        with self.assertRaises(InvalidOffer):
            Offer.from_dict("fake", offer(total_minor=1))

    def test_missing_and_bad_fields(self):
        for kw in ({"start": "2026-12-20T15:00:00"}, {"currency": "usd"}, {"mode": "weird"}, {"base": 1.5},
                   {"offer_id": "bad id!"}, {"cat": "Bad Cat"}, {"end": "2026-12-20T14:00:00Z"}, {"party_size": 0}):
            with self.assertRaises(InvalidOffer, msg=str(kw)):
                Offer.from_dict("fake", offer(**kw))
        d = offer()
        del d["title"]
        with self.assertRaises(InvalidOffer):
            Offer.from_dict("fake", d)
        with self.assertRaises(InvalidOffer):
            Offer.from_dict("fake", "nope")

    def test_cancellation_required(self):
        d = offer()
        del d["cancellation"]
        with self.assertRaises(InvalidOffer):
            Offer.from_dict("fake", d)

    def test_card_numbers_and_invisibles_cleaned(self):
        o = Offer.from_dict("fake", offer(title="Room 4111 1111 1111 1111 x\u200by"))
        self.assertNotIn("4111", o.title)
        self.assertNotIn("\u200b", o.title)

    def test_fingerprint_ignores_expiry_only(self):
        a = Offer.from_dict("fake", offer(expires="2026-12-13T19:00:00Z"))
        b = Offer.from_dict("fake", offer(expires="2026-12-13T20:00:00Z"))
        c = Offer.from_dict("fake", offer(fees=501))
        self.assertEqual(a.fingerprint(), b.fingerprint())
        self.assertNotEqual(a.fingerprint(), c.fingerprint())

    def test_policy_change_changes_fingerprint(self):
        a = Offer.from_dict("fake", offer())
        b = Offer.from_dict("fake", offer(policy={"non_refundable": True}))
        self.assertNotEqual(a.fingerprint(), b.fingerprint())

    def test_quotes_validated(self):
        q = parse_modify_quote("fake", {"offer": offer(), "charge_minor": 5, "refund_minor": 0})
        self.assertEqual(q["charge_minor"], 5)
        with self.assertRaises(InvalidOffer):
            parse_modify_quote("fake", {"charge_minor": 5})
        with self.assertRaises(InvalidOffer):
            parse_cancel_quote({"fee_minor": 1.5})
        with self.assertRaises(InvalidOffer):
            parse_cancel_quote(None)
        self.assertEqual(parse_cancel_quote({"fee_minor": 0})["refund_minor"], 0)
