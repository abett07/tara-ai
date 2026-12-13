import unittest

from tara_booking import (ApprovalRequired, CapExceeded, DraftStateError, NotFound, OutcomeUnknown, PaymentRequired, PriceChanged,
                          TransportError, BadRequest)
from tests.helpers import PM, approve, book, make


class Base(unittest.TestCase):
    def setUp(self):
        self.t, self.prov, self.gate, self.clock, self.pay, self.sleeps = make()
        self.prov.add(oid="h1")                                    # 225.00
        self.prov.add(oid="h2", base=30000, start="2026-12-21T15:00:00Z", end="2026-12-21T17:00:00Z", title="Suite")   # 325.00
        self.prov.add(oid="h3", base=12000, taxes=0, fees=0, start="2026-12-22T15:00:00Z", end="2026-12-22T17:00:00Z")  # 120.00
        _d, res = book(self.t, self.gate, "h1")
        self.bid = res["booking"]["booking_id"]
        self.pay.calls.clear()

    def run_draft(self, d):
        return self.t.apply_draft(d["draft_id"], approve(self.t, self.gate, d))


class TestModify(Base):
    def test_upgrade_charges_only_the_difference(self):
        d = self.t.draft_modify(self.bid, "h2", payment_method_ref=PM)
        s = d["summary"]
        self.assertEqual((s["charge_now"], s["total"], s["counts_against_caps"]), ("USD 100.00", "USD 325.00", "USD 100.00"))
        self.assertIn("Suite", s["item"])
        self.assertIn("was USD 225.00", s["from"])
        self.assertEqual(d["payload"]["charge_minor"], 10000)
        res = self.run_draft(d)
        self.assertEqual((res["booking"]["title"], res["booking"]["total_minor"], res["booking"]["status"]), ("Suite", 32500, "confirmed"))
        self.assertEqual(self.pay.calls[0][0], 10000)
        self.assertEqual(res["booking"]["booking_id"], self.bid)
        self.assertEqual(self.t.list_bookings()["count"], 1)
        self.assertEqual(self.t.ledger.spent_today(), 22500 + 10000)

    def test_downgrade_is_free_and_notes_refund_is_not_ours(self):
        d = self.t.draft_modify(self.bid, "h3")
        self.assertEqual(d["payload"]["charge_minor"], 0)
        self.assertTrue(any("refund" in w and "not here" in w for w in d["warnings"]))
        res = self.run_draft(d)
        self.assertEqual((res["booking"]["total_minor"], self.pay.calls), (12000, []))

    def test_payment_ref_needed_when_charge_due(self):
        with self.assertRaises(PaymentRequired):
            self.t.draft_modify(self.bid, "h2")

    def test_caps(self):
        self.prov.add(oid="big", base=80000, start="2026-12-23T15:00:00Z", end="2026-12-23T17:00:00Z")
        with self.assertRaises(CapExceeded):
            self.t.draft_modify(self.bid, "big", payment_method_ref=PM)

    def test_price_change_between_draft_and_apply(self):
        d = self.t.draft_modify(self.bid, "h2", payment_method_ref=PM)
        tok = approve(self.t, self.gate, d)
        self.prov.offers["h2"]["base_minor"] = 31000
        with self.assertRaises(PriceChanged):
            self.t.apply_draft(d["draft_id"], tok)
        self.assertEqual((self.t.get_booking(self.bid)["booking"]["total_minor"], self.pay.calls), (22500, []))

    def test_requires_approval(self):
        d = self.t.draft_modify(self.bid, "h2", payment_method_ref=PM)
        with self.assertRaises(ApprovalRequired):
            self.t.apply_draft(d["draft_id"], None)
        self.assertEqual(self.prov.n("modify"), 0)

    def test_target_validation(self):
        for bid, exc in (("bkg_ffffffffffff", NotFound), ("nope", ValueError), (None, ValueError)):
            with self.assertRaises(exc):
                self.t.draft_modify(bid, "h2", payment_method_ref=PM)
        with self.assertRaises(ValueError):
            self.t.draft_modify(self.bid, "bad id!", payment_method_ref=PM)
        with self.assertRaises(Exception):
            self.t.draft_modify(self.bid, "missing", payment_method_ref=PM)

    def test_unknown_outcome_blocks_further_changes(self):
        self.prov.fail["modify"] = TransportError("timeout")
        d = self.t.draft_modify(self.bid, "h2", payment_method_ref=PM)
        with self.assertRaises(OutcomeUnknown):
            self.run_draft(d)
        self.assertEqual((self.prov.n("modify"), self.pay.voids), (1, []))
        for fn in (lambda: self.t.draft_cancel(self.bid), lambda: self.t.draft_modify(self.bid, "h3")):
            with self.assertRaises(OutcomeUnknown):
                fn()
        self.assertEqual(self.t.get_booking(self.bid)["booking"]["title"], "Test Hotel Room")     # not guessed

    def test_idempotent_replay(self):
        d = self.t.draft_modify(self.bid, "h3")
        self.run_draft(d)
        self.assertTrue(self.t.apply_draft(d["draft_id"], None)["replayed"])
        self.assertEqual(self.prov.n("modify"), 1)


class TestCancel(Base):
    def test_draft_shows_fee_refund_policy(self):
        d = self.t.draft_cancel(self.bid)
        s = d["summary"]
        self.assertEqual((s["cancellation_fee"], s["refund_quoted"], s["forfeited"]), ("USD 0.00", "USD 225.00", "USD 0.00"))
        self.assertIn("100% refund", s["cancellation_policy"])
        self.assertEqual(d["warnings"], [])
        self.assertEqual(self.prov.n("cancel"), 0)

    def test_apply_cancels_and_suggests_calendar_removal(self):
        res = self.run_draft(self.t.draft_cancel(self.bid))
        self.assertEqual(res["booking"]["status"], "cancelled")
        self.assertEqual(res["calendar_draft"]["operation"], "remove_suggested")
        self.assertEqual(self.t.ledger.spent_today(), 22500)          # booking spend stays (conservative)
        with self.assertRaises(DraftStateError):
            self.t.draft_cancel(self.bid)
        with self.assertRaises(DraftStateError):
            self.t.draft_modify(self.bid, "h2", payment_method_ref=PM)
        d = self.t.draft_booking("fake", "h1", payment_method_ref=PM)            # re-booking after cancel is allowed
        self.assertEqual(d["state"], "open")

    def test_quote_contradicting_policy_warns(self):
        self.prov.cancel_quote = {"fee_minor": 0, "refund_minor": 0, "forfeited_minor": 22500}
        d = self.t.draft_cancel(self.bid)
        self.assertTrue(any("differs from the stored policy" in w for w in d["warnings"]))

    def test_fee_counts_against_caps(self):
        self.prov.cancel_quote = {"fee_minor": 4000, "refund_minor": 18500, "forfeited_minor": 0}
        d = self.t.draft_cancel(self.bid)
        self.assertEqual(d["payload"]["spend_minor"], 4000)
        self.run_draft(d)
        self.assertEqual(self.t.ledger.spent_today(), 22500 + 4000)
        self.prov.cancel_quote = {"fee_minor": 60000}
        t2, prov2, gate2, *_ = make()
        prov2.add(oid="h1")
        _d, r = book(t2, gate2)
        prov2.cancel_quote = {"fee_minor": 60000}
        with self.assertRaises(CapExceeded):
            t2.draft_cancel(r["booking"]["booking_id"])

    def test_fee_change_needs_reapproval(self):
        d = self.t.draft_cancel(self.bid)
        tok = approve(self.t, self.gate, d)
        self.prov.cancel_quote = {"fee_minor": 500, "refund_minor": 22000, "forfeited_minor": 0}
        with self.assertRaises(PriceChanged):
            self.t.apply_draft(d["draft_id"], tok)
        self.assertEqual(self.t.get_booking(self.bid)["booking"]["status"], "confirmed")
        self.assertEqual(self.prov.n("cancel"), 0)

    def test_bad_quote_is_rejected(self):
        self.prov.cancel_quote = {"fee_minor": 1.5}
        with self.assertRaises(Exception):
            self.t.draft_cancel(self.bid)

    def test_unknown_outcome_leaves_booking_untouched(self):
        self.prov.fail["cancel"] = TransportError("timeout")
        d = self.t.draft_cancel(self.bid)
        with self.assertRaises(OutcomeUnknown):
            self.run_draft(d)
        self.assertEqual(self.t.get_booking(self.bid)["booking"]["status"], "confirmed")
        self.prov.commit_on_fail = False
        r = self.t.reconcile(d["draft_id"])
        self.assertEqual(r["status"], "failed")                          # provider says nothing happened
        self.prov.fail.clear()
        self.assertEqual(self.run_draft(d)["booking"]["status"], "cancelled")

    def test_started_booking_cannot_be_changed(self):
        self.clock.t += 8 * 86400
        for fn in (lambda: self.t.draft_cancel(self.bid), lambda: self.t.draft_modify(self.bid, "h2", payment_method_ref=PM)):
            with self.assertRaises(DraftStateError):
                fn()

    def test_booking_changed_since_draft(self):
        d = self.t.draft_cancel(self.bid)
        tok = approve(self.t, self.gate, d)
        b = self.t.ledger.get_booking(self.bid)
        b["status"] = "cancelled"
        self.t.ledger.put_booking(b)
        with self.assertRaises(DraftStateError):
            self.t.apply_draft(d["draft_id"], tok)
