import unittest

from tara_booking import (BadRequest, BookingConfig, BookingTools, CapExceeded, CardDataRejected, DraftStateError, DuplicateBooking,
                          FreeBusy, InvalidOffer, NotFound, OutcomeUnknown, PaymentRequired, TargetNotAllowed, TransportError, Unavailable)
from tara_booking.sanitize import contains_card_number
from tests.helpers import FakeProvider, PM, book, make, offer


class TestBookingDraft(unittest.TestCase):
    def setUp(self):
        self.t, self.prov, self.gate, self.clock, self.pay, self.sleeps = make()
        self.prov.add(oid="h1")

    def test_draft_shows_everything_and_books_nothing(self):
        d = self.t.draft_booking("fake", "h1", party_size=2, payment_method_ref=PM)
        s = d["summary"]
        self.assertEqual(s["item"], "Test Hotel Room")
        self.assertIn("2026-12-20T15:00:00Z", s["when"])
        self.assertEqual(s["price"], {"base": "USD 200.00", "taxes": "USD 20.00", "fees": "USD 5.00"})
        self.assertEqual(s["total"], "USD 225.00")
        self.assertIn("100% refund", s["cancellation_policy"])
        self.assertEqual((s["party_size"], s["counts_against_caps"]), (2, "USD 225.00"))
        self.assertEqual((d["state"], d["action"], d["kind"]), ("open", "apply", "book"))
        self.assertEqual(d["payload"]["offer"]["total_minor"], 22500)
        self.assertTrue(d["untrusted"])
        self.assertEqual(len(d["payload_sha256"]), 64)
        self.assertEqual(self.prov.n("book"), 0)
        self.assertEqual(self.pay.calls, [])
        self.assertEqual(self.t.list_bookings()["count"], 0)

    def test_hash_changes_with_price(self):
        a = self.t.draft_booking("fake", "h1", payment_method_ref=PM, idempotency_key="idem-fixed-1")
        self.prov.offers["h1"]["fees_minor"] = 600
        b = self.t.draft_booking("fake", "h1", payment_method_ref=PM, idempotency_key="idem-fixed-1")
        self.assertNotEqual(a["payload_sha256"], b["payload_sha256"])

    def test_show_and_discard(self):
        d = self.t.draft_booking("fake", "h1", payment_method_ref=PM)
        self.assertEqual(self.t.show_draft(d["draft_id"])["payload_sha256"], d["payload_sha256"])
        self.assertEqual(self.t.discard_draft(d["draft_id"]), {"discarded": True})
        self.assertEqual(self.t.discard_draft(d["draft_id"]), {"discarded": False})

    def test_provider_offer_and_arg_checks(self):
        for args, exc in ((("other", "h1"), TargetNotAllowed), (("fake", "nope"), Unavailable)):
            with self.assertRaises(exc):
                self.t.draft_booking(*args, payment_method_ref=PM)
        with self.assertRaises(ValueError):
            self.t.draft_booking("fake", "bad id!")
        with self.assertRaises(ValueError):
            self.t.draft_booking("fake", "h1", party_size=0, payment_method_ref=PM)
        with self.assertRaises(ValueError):
            self.t.draft_booking("fake", "h1", idempotency_key="short", payment_method_ref=PM)
        self.prov.offers["h1"]["offer_id"] = "zzz"
        with self.assertRaises(InvalidOffer):
            self.t.draft_booking("fake", "h1", payment_method_ref=PM)

    def test_foreign_currency_past_and_disallowed_category(self):
        self.prov.add(oid="eur", currency="EUR")
        self.prov.add(oid="old", start="2026-12-01T10:00:00Z", end="2026-12-01T11:00:00Z")
        self.prov.add(oid="fl", cat="flight")
        for oid in ("eur", "old", "fl"):
            with self.assertRaises((InvalidOffer, TargetNotAllowed)):
                self.t.draft_booking("fake", oid, payment_method_ref=PM)

    def test_caps_checked_at_draft(self):
        self.prov.add(oid="big", base=60000, taxes=0, fees=0)
        with self.assertRaises(CapExceeded) as cm:
            self.t.draft_booking("fake", "big", payment_method_ref=PM)
        self.assertEqual(cm.exception.details["per_booking_cap_minor"], 50000)

    def test_zero_caps_refuse_paid_but_allow_free(self):
        t, prov, *_ = make(per_booking_cap_minor=0, daily_cap_minor=0)
        prov.add(oid="paid")
        prov.add(oid="free", base=0, taxes=0, fees=0, mode="none")
        with self.assertRaises(CapExceeded):
            t.draft_booking("fake", "paid", payment_method_ref=PM)
        self.assertEqual(t.draft_booking("fake", "free")["summary"]["total"], "USD 0.00")

    def test_online_payment_needs_component_and_ref(self):
        with self.assertRaises(PaymentRequired):
            self.t.draft_booking("fake", "h1")
        t2, prov2, *_ = make(payment=None)
        prov2.add(oid="h1")
        with self.assertRaises(PaymentRequired):
            t2.draft_booking("fake", "h1", payment_method_ref=PM)

    def test_at_venue_needs_no_payment_but_counts_toward_caps(self):
        t, prov, *_ = make(payment=None)
        prov.add(oid="v", mode="at_venue")
        d = t.draft_booking("fake", "v")
        self.assertEqual((d["payload"]["pay_online"], d["payload"]["spend_minor"]), (False, 22500))
        self.assertIn("venue", d["summary"]["pay"])

    def test_card_data_refused_everywhere(self):
        card = "4111 1111 1111 1111"
        with self.assertRaises(CardDataRejected) as cm:
            self.t.draft_booking("fake", "h1", payment_method_ref="4111111111111111")
        self.assertNotIn("4111", str(cm.exception))
        for bad_ref in ("pm_", "pm_x", "card_123456", "pm_" + "a" * 50, 5):
            with self.assertRaises(CardDataRejected):
                self.t.draft_booking("fake", "h1", payment_method_ref=bad_ref)
        with self.assertRaises(CardDataRejected) as cm:
            self.t.draft_booking("fake", "h1", payment_method_ref=PM, notes="my card is " + card)
        self.assertNotIn("4111", str(cm.exception))
        with self.assertRaises(ValueError):
            self.t.draft_booking("fake", "h1", payment_method_ref=PM, notes="x" * 501)
        with self.assertRaises(ValueError):
            self.t.draft_booking("fake", "h1", payment_method_ref=PM, notes=5)

    def test_idempotency_keys(self):
        a = self.t.draft_booking("fake", "h1", payment_method_ref=PM)
        b = self.t.draft_booking("fake", "h1", payment_method_ref=PM)
        self.assertNotEqual(a["payload"]["idempotency_key"], b["payload"]["idempotency_key"])
        self.assertTrue(a["payload"]["idempotency_key"].startswith("idem_"))
        c = self.t.draft_booking("fake", "h1", payment_method_ref=PM, idempotency_key="my-key-0001")
        self.assertEqual(c["payload"]["idempotency_key"], "my-key-0001")

    def test_calendar_conflict_warning(self):
        fb = FreeBusy.from_ics_text("BEGIN:VEVENT\nDTSTART:20261220T153000Z\nDTEND:20261220T160000Z\nEND:VEVENT\n")
        t, prov, *_ = make(freebusy=fb)
        prov.add(oid="h1")
        d = t.draft_booking("fake", "h1", payment_method_ref=PM)
        self.assertTrue(any("busy time" in w for w in d["warnings"]))

    def test_duplicate_booking_guard(self):
        book(self.t, self.gate)
        with self.assertRaises(DuplicateBooking):
            self.t.draft_booking("fake", "h1", payment_method_ref=PM)
        self.assertEqual(self.t.draft_booking("fake", "h1", payment_method_ref=PM, allow_duplicate=True)["state"], "open")

    def test_unresolved_attempt_blocks_new_drafts(self):
        self.prov.fail["book"] = TransportError("timeout")
        d = self.t.draft_booking("fake", "h1", payment_method_ref=PM)
        with self.assertRaises(OutcomeUnknown):
            self.t.apply_draft(d["draft_id"], self.gate.grant(d["draft_id"], d["payload_sha256"]))
        with self.assertRaises(OutcomeUnknown):
            self.t.draft_booking("fake", "h1", payment_method_ref=PM, allow_duplicate=True)

    def test_daily_cap_counts_at_draft(self):
        t, prov, gate, *_ = make(daily_cap_minor=30000)
        prov.add(oid="a")
        prov.add(oid="b", start="2026-12-21T15:00:00Z", end="2026-12-21T16:00:00Z")
        book(t, gate, "a")
        with self.assertRaises(CapExceeded):
            t.draft_booking("fake", "b", payment_method_ref=PM)

    def test_hold_draft_is_free(self):
        t, prov, *_ = make(per_booking_cap_minor=0, daily_cap_minor=0, payment=None)
        prov.add(oid="h1")
        d = t.draft_hold("fake", "h1")
        self.assertEqual((d["kind"], d["payload"]["spend_minor"], d["payload"]["pay_online"]), ("hold", 0, False))

    def test_hold_id_must_match(self):
        t, prov, gate, *_ = make()
        prov.add(oid="h1")
        prov.add(oid="h2", start="2026-12-21T15:00:00Z", end="2026-12-21T16:00:00Z")
        h = t.draft_hold("fake", "h1")
        res = t.apply_draft(h["draft_id"], gate.grant(h["draft_id"], h["payload_sha256"]))
        hid = res["booking"]["booking_id"]
        with self.assertRaises(BadRequest):
            t.draft_booking("fake", "h2", payment_method_ref=PM, hold_id=hid)
        with self.assertRaises(NotFound):
            t.draft_booking("fake", "h1", payment_method_ref=PM, hold_id="bkg_ffffffffffff")
